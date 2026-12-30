//! From sessions to the list of asks, in time order. Pure.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use skein_harness::claude::{AnsweredQuestion, InputItem, InputKind};
use skein_harness::opencode::v2::store::{
    ContentItem, MessageKind, StoredMessage, ToolItem, ToolStatus,
};

use crate::nudge;
use crate::skein::{self, Comment, Mail, Tool};
use crate::store::{Content, Session};

const MAIL_UNREADABLE: &str = "a director message could not be read in full.";
const COMMENT_UNREADABLE: &str = "a review comment could not be read in full.";
const NO_TEXT: &str = "(no text; it may have been an image)";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    User {
        text: String,
        images: usize,
        /// Sent by a program (`promptSource` `sdk`), not typed.
        program: bool,
    },
    Command {
        name: String,
        args: String,
        images: usize,
    },
    Answers {
        questions: Vec<AnsweredQuestion>,
        response: Option<String>,
    },
    Declined {
        questions: Vec<String>,
        result: String,
    },
    Director {
        room: String,
        body: String,
    },
    Review(Comment),
    Compaction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub time_ms: Option<i64>,
    /// The session it was read from.
    pub source: String,
    pub ask: Ask,
}

#[derive(Debug, Default)]
pub struct Report {
    pub entries: Vec<Entry>,
    /// Messages left out as coming from rooms other than the director. With
    /// no director this is 0 and a warning counts them.
    pub other_mail: usize,
    /// Presses of an edited Skein button, left out.
    pub edited_presses: usize,
    /// The distinct texts added to those buttons, first seen first.
    pub added_texts: Vec<String>,
    pub warnings: Vec<String>,
}

impl Report {
    /// Entries without the compaction markers.
    pub fn asks(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.ask != Ask::Compaction)
            .count()
    }
}

#[derive(Default)]
struct Collector {
    entries: Vec<Entry>,
    mail: BTreeMap<String, (Mail, String)>,
    comments: BTreeMap<(String, i64), (Comment, String)>,
    /// Rows already taken, since a forked session repeats them.
    seen: HashSet<String>,
    edited_presses: usize,
    added_texts: Vec<String>,
    warnings: Vec<String>,
}

impl Collector {
    fn push(&mut self, time_ms: Option<i64>, source: &str, ask: Ask) {
        self.entries.push(Entry {
            time_ms,
            source: source.to_owned(),
            ask,
        });
    }

    /// Like `push`, but a press of an edited button is only counted.
    fn push_prompt(&mut self, time_ms: Option<i64>, source: &str, ask: Ask) {
        if let Ask::User {
            text, images: 0, ..
        } = &ask
            && let Some(added) = nudge::edited_button(text)
        {
            self.edited_presses += 1;
            if !self.added_texts.iter().any(|t| t == added) {
                self.added_texts.push(added.to_owned());
            }
            return;
        }
        self.push(time_ms, source, ask);
    }

    fn warn(&mut self, warning: &str) {
        if !self.warnings.iter().any(|w| w == warning) {
            self.warnings.push(warning.to_owned());
        }
    }

    /// A successful result of one of Skein's tools. `cut` says the harness
    /// did not keep all of it.
    fn skein_result(&mut self, tool: Tool, text: &str, cut: bool, source: &str) {
        match tool {
            Tool::Mail => match skein::parse_mail(text).filter(|_| !cut) {
                Some(mail) => {
                    for m in mail {
                        self.mail.insert(m.id.clone(), (m, source.to_owned()));
                    }
                }
                None => self.warn(MAIL_UNREADABLE),
            },
            Tool::Comments => match skein::parse_comments(text).filter(|_| !cut) {
                // Sessions come in time order, so the newest text wins.
                Some(comments) => {
                    for c in comments {
                        let key = (c.thread_id.clone(), c.created_ms);
                        self.comments.insert(key, (c, source.to_owned()));
                    }
                }
                None => self.warn(COMMENT_UNREADABLE),
            },
        }
    }

    fn claude(&mut self, items: &[InputItem], source: &str) {
        for item in items {
            let time = item.timestamp_ms;
            let ask = match &item.kind {
                InputKind::Prompt {
                    text,
                    origin_kind,
                    prompt_source,
                    images,
                } => {
                    let program = prompt_source.as_deref() == Some("sdk");
                    (program || matches!(origin_kind.as_deref(), None | Some("human")))
                        .then(|| user(text, *images, program))
                        .flatten()
                }
                InputKind::QueuedPrompt { text, images, .. } => user(text, *images, false),
                InputKind::Command { name, args, images } => (!args.is_empty() || *images > 0)
                    .then(|| Ask::Command {
                        name: name.clone(),
                        args: args.clone(),
                        images: *images,
                    }),
                InputKind::QuestionAnswer {
                    questions,
                    response,
                    ..
                } => Some(Ask::Answers {
                    questions: questions.clone(),
                    response: response.clone(),
                }),
                InputKind::ToolResult {
                    name: Some(name),
                    input,
                    text,
                    is_error,
                    persisted,
                    ..
                } => {
                    if name == "AskUserQuestion" {
                        // A `<tool_use_error>` never reached the user.
                        (*is_error && !text.trim_start().starts_with("<tool_use_error>"))
                            .then(|| declined(input, text))
                    } else {
                        if let Some(tool) = skein::tool(name).filter(|_| !is_error) {
                            self.skein_result(tool, text, *persisted, source);
                        }
                        None
                    }
                }
                InputKind::ToolResult { name: None, .. } => None,
                InputKind::Compaction => Some(Ask::Compaction),
            };
            if let Some(ask) = ask {
                let repeated = item
                    .uuid
                    .as_ref()
                    .is_some_and(|id| !self.seen.insert(id.clone()));
                if !repeated {
                    self.push_prompt(time, source, ask);
                }
            }
        }
    }

    fn opencode(&mut self, messages: &[StoredMessage], source: &str) {
        for message in messages {
            let time = Some(message.time_created);
            match &message.kind {
                MessageKind::User { text } => {
                    // The crate has no attachments, so an image leaves no trace.
                    let text = if text.trim().is_empty() {
                        NO_TEXT
                    } else {
                        text
                    };
                    if let Some(ask) = user(text, 0, false) {
                        self.push_prompt(time, source, ask);
                    }
                }
                MessageKind::Assistant(step) => {
                    for item in &step.content {
                        if let ContentItem::Tool(tool) = item {
                            self.opencode_tool(tool, time, source);
                        }
                    }
                }
                MessageKind::Other { kind } if kind == "compaction" => {
                    self.push(time, source, Ask::Compaction);
                }
                _ => {}
            }
        }
    }

    fn opencode_tool(&mut self, tool: &ToolItem, time: Option<i64>, source: &str) {
        let time = tool.completed.or(time);
        if tool.name == "question" {
            let ask = match tool.status {
                ToolStatus::Completed => Ask::Answers {
                    questions: opencode_answers(&tool.input, &tool.metadata),
                    response: None,
                },
                ToolStatus::Error => {
                    let result = tool.error.as_deref().or(tool.result.as_deref());
                    declined(&tool.input, result.unwrap_or_default())
                }
                ToolStatus::Other => return,
            };
            self.push(time, source, ask);
        } else if tool.status == ToolStatus::Completed
            && let Some(kind) = skein::tool(&tool.name)
        {
            let cut = tool.metadata.get("truncated").and_then(Value::as_bool) == Some(true);
            let text = tool.result.as_deref().unwrap_or_default();
            self.skein_result(kind, text, cut, source);
        }
    }
}

/// `None` when the text is not the user's.
fn user(text: &str, images: usize, program: bool) -> Option<Ask> {
    (!nudge::is_skein_nudge(text) && !nudge::is_peer_message(text)).then(|| Ask::User {
        text: text.to_owned(),
        images,
        program,
    })
}

fn questions_of(input: &Value) -> impl Iterator<Item = &Value> {
    input
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn question_text(question: &Value) -> String {
    question
        .get("question")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn declined(input: &Value, result: &str) -> Ask {
    Ask::Declined {
        questions: questions_of(input).map(question_text).collect(),
        result: result.to_owned(),
    }
}

/// `metadata.answers` is a list of lists parallel to `input.questions`.
fn opencode_answers(input: &Value, metadata: &Value) -> Vec<AnsweredQuestion> {
    questions_of(input)
        .enumerate()
        .map(|(i, question)| AnsweredQuestion {
            question: question_text(question),
            header: None,
            answers: metadata
                .pointer(&format!("/answers/{i}"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_owned))
                .collect(),
            notes: None,
            preview: None,
        })
        .collect()
}

/// Whether the first thing the user did in a session is Skein's mail nudge.
/// A command, an answer or an image is a first thing too.
fn starts_with_mail(session: &Session) -> bool {
    let first = match &session.content {
        Content::Claude(items) => items.iter().find_map(|i| match &i.kind {
            InputKind::Prompt {
                text,
                origin_kind,
                prompt_source,
                ..
            } => {
                let from_user = prompt_source.as_deref() == Some("sdk")
                    || matches!(origin_kind.as_deref(), None | Some("human"));
                (from_user && !nudge::is_peer_message(text)).then_some(text.as_str())
            }
            InputKind::QueuedPrompt { text, .. } => {
                (!nudge::is_peer_message(text)).then_some(text.as_str())
            }
            InputKind::Command { .. } | InputKind::QuestionAnswer { .. } => Some(""),
            InputKind::ToolResult { .. } | InputKind::Compaction => None,
        }),
        Content::OpenCode(messages) => messages.iter().find_map(|m| match &m.kind {
            MessageKind::User { text } if !nudge::is_peer_message(text) => Some(text.as_str()),
            _ => None,
        }),
    };
    first.is_some_and(nudge::is_mail_nudge)
}

/// `sessions` in start order. `from_start` says they belong to one piece of
/// work and include the folder's earliest session; only then can there be a
/// director.
pub fn assemble(sessions: &[Session], from_start: bool) -> Report {
    let mut c = Collector::default();
    let mut unreadable_rows = 0;
    for session in sessions {
        unreadable_rows += session.unreadable_rows;
        let short: String = session.id.chars().take(12).collect();
        let source = format!("{} {short}", session.harness.label());
        match &session.content {
            Content::Claude(items) => c.claude(items, &source),
            Content::OpenCode(messages) => c.opencode(messages, &source),
        }
    }

    // A room a director opened starts with Skein's mail nudge.
    let opened_by_mail = from_start && sessions.first().is_some_and(starts_with_mail);
    let director = opened_by_mail
        .then(|| {
            c.mail
                .values()
                .min_by_key(|(m, _)| (m.created_ms, &m.id))
                .map(|(m, _)| m.from_room_id.clone())
        })
        .flatten();

    let mut other_mail = 0;
    for (mail, source) in std::mem::take(&mut c.mail).into_values() {
        if Some(&mail.from_room_id) != director.as_ref() {
            other_mail += 1;
            continue;
        }
        let ask = Ask::Director {
            room: mail.from_room_name.unwrap_or(mail.from_room_id),
            body: mail.body,
        };
        c.push(Some(mail.created_ms), &source, ask);
    }
    for (comment, source) in std::mem::take(&mut c.comments).into_values() {
        c.push(Some(comment.created_ms), &source, Ask::Review(comment));
    }

    // An entry without a time stays after the one before it.
    let mut last = None;
    for entry in &mut c.entries {
        entry.time_ms = entry.time_ms.or(last);
        last = entry.time_ms;
    }
    c.entries.sort_by_key(|e| e.time_ms);
    c.entries
        .dedup_by(|a, b| a.ask == Ask::Compaction && b.ask == Ask::Compaction);

    // Without a director, what was left out may be what was asked.
    if director.is_none() && other_mail > 0 {
        c.warnings.push(format!(
            "messages from rooms left out because no director could be recognised: \
             {other_mail}; they may include the director's."
        ));
        other_mail = 0;
    }
    if unreadable_rows > 0 {
        c.warnings.insert(
            0,
            format!("{unreadable_rows} lines or rows of the session files could not be read."),
        );
    }
    Report {
        entries: c.entries,
        other_mail,
        edited_presses: c.edited_presses,
        added_texts: c.added_texts,
        warnings: c.warnings,
    }
}
