//! The class, cause and carried input of one user action. The definitions are
//! those of `docs/interaction-deep-dive.md`, reduced to what a rule can tell.

use room_asks::nudge;
use serde_json::Value;
use skein_harness::claude::AnsweredQuestion;

/// Whether an action brought anything the agent did not already have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    No,
    Yes,
    Unclassified,
}

macro_rules! labelled {
    ($name:ident { $($variant:ident => $label:literal,)+ }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            pub fn label(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }
        }
    };
}

labelled!(Kind {
    Dialog => "Question dialog",
    FreeText => "Free-text message",
    Button => "Review button",
    BareGo => "Bare go or yes",
    StartAgain => "Session start-again",
    Stop => "Session stop",
    Declined => "Declined dialog",
    Command => "Slash command",
    Interrupt => "Interrupt",
    Next => "What's next",
    Status => "Status check",
    Rejected => "Rejected tool call",
    Image => "Image only",
});

// `Unclassified` stays last: the report prints it there.
labelled!(Cause {
    Design => "Design and scope questions",
    Rooms => "Opening and closing rooms",
    Landing => "Sign-off and landing",
    Own => "The user's own initiative (new task, question, idea)",
    UserOnly => "Only the user can do it (hands-on test, login, device, account)",
    Outward => "Go for an outward step, release",
    Failure => "Agent or tool failure the user had to catch or unblock",
    Defer => "File an issue or defer",
    Steering => "Session steering (start again, stop, what's next)",
    Unclassified => "Unclassified (free text)",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Class {
    pub kind: Kind,
    pub cause: Cause,
    pub input: Input,
}

impl Class {
    pub const fn new(kind: Kind, cause: Cause, input: Input) -> Self {
        Self { kind, cause, input }
    }
}

pub const INTERRUPT: Class = Class::new(Kind::Interrupt, Cause::Failure, Input::Yes);

/// No "2", "b" or "both": those pick an option, which is a decision.
const GO_WORDS: &str = "go yes y ok okay sure yep proceed continue do it that please approved \
    approve lgtm done signed off sign accept accepted merge merged push pushed land landed ship \
    commit now all good fine agreed agree correct right thanks thank you the \
    recommended option ahead nice great perfect";

fn normalize(text: &str) -> String {
    text.trim().replace('’', "'")
}

/// The class of a typed or queued message; `None` when it is not the user's.
pub fn prompt(text: &str, origin_kind: Option<&str>, images: usize) -> Option<Class> {
    if origin_kind.is_some_and(|kind| kind != "human") {
        return None;
    }
    let text = text.trim();
    if nudge::is_mail_nudge(text) || nudge::is_context_nudge(text) || nudge::is_peer_message(text) {
        return None;
    }
    let cased = normalize(text);
    if cased.is_empty() {
        return (images > 0).then_some(Class::new(Kind::Image, Cause::Own, Input::Yes));
    }
    if nudge::starts_with_review_button(&cased) {
        // One short added line is the button as the user set it up in Skein;
        // more than that may be a request.
        let pressed = nudge::is_skein_nudge(&cased) || nudge::edited_button(&cased).is_some();
        let input = if pressed && images == 0 {
            Input::No
        } else {
            Input::Unclassified
        };
        return Some(Class::new(Kind::Button, Cause::Landing, input));
    }
    let text = cased.to_lowercase();
    let starts = |phrases: &[&str]| phrases.iter().any(|p| text.starts_with(p));
    let steering = |kind, input| Some(Class::new(kind, Cause::Steering, input));
    // Anywhere in the text: it is usually typed as "let's continue from ...".
    let again = [
        "continue from our last session",
        "continue from last session",
        "where were we",
    ];
    if again.iter().any(|p| text.contains(p)) {
        return steering(Kind::StartAgain, Input::Yes);
    }
    if starts(&["let's stop", "lets stop", "stop for "]) {
        return steering(Kind::Stop, Input::Yes);
    }
    if starts(&["what's next", "whats next", "what next", "next?"]) {
        return steering(Kind::Next, Input::Yes);
    }
    // With an image, neither of the next two is empty of input.
    if images == 0 && is_status_check(&text) {
        return steering(Kind::Status, Input::No);
    }
    if images == 0 && is_bare_go(&text) {
        return Some(Class::new(Kind::BareGo, Cause::Outward, Input::No));
    }
    Some(Class::new(
        Kind::FreeText,
        Cause::Unclassified,
        Input::Unclassified,
    ))
}

/// Only a status phrase and nothing else: "add a progress bar" is a task.
fn is_status_check(text: &str) -> bool {
    let phrases = [
        "status",
        "any update",
        "still running",
        "is it still running",
        "are you done",
        "progress",
    ];
    phrases.contains(&text.trim_end_matches(['?', ' ']))
}

fn is_bare_go(text: &str) -> bool {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    !text.contains('?')
        && (1..=5).contains(&words.len())
        && words
            .iter()
            .all(|w| GO_WORDS.split_whitespace().any(|g| g == *w))
}

/// The class of a tool result that records something the user did.
pub fn tool_result(name: Option<&str>, text: &str, is_error: bool) -> Option<Class> {
    if !is_error {
        return None;
    }
    let kind = if name == Some("AskUserQuestion") {
        if text.starts_with("<tool_use_error>") {
            return None;
        }
        Kind::Declined
    } else if text
        .trim_start()
        .starts_with("The user doesn't want to proceed")
    {
        Kind::Rejected
    } else {
        return None;
    };
    Some(Class::new(kind, Cause::Failure, Input::Yes))
}

/// An answered question dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dialog {
    pub questions: usize,
    pub all_recommended: bool,
}

/// `asked` is the `questions` list of the `tool_use` input, when it was seen.
pub fn dialog(
    answered: &[AnsweredQuestion],
    response: Option<&str>,
    asked: Option<&[Value]>,
) -> (Class, Dialog) {
    let typed = response.is_some_and(|r| !r.trim().is_empty());
    let all_recommended = !typed
        && !answered.is_empty()
        && asked.is_some_and(|asked| {
            answered
                .iter()
                .all(|a| find(asked, &a.question).is_some_and(|q| took_recommended(a, q)))
        });
    let input = match asked {
        None => Input::Unclassified,
        Some(_) if all_recommended => Input::No,
        Some(_) => Input::Yes,
    };
    let cause = answered.first().map_or(Cause::Design, |first| {
        let options = asked.and_then(|asked| find(asked, &first.question));
        let labels: Vec<&str> = options.map(labels).unwrap_or_default();
        topic(&first.question, first.header.as_deref(), &labels)
    });
    let dialog = Dialog {
        questions: answered.len(),
        all_recommended,
    };
    (Class::new(Kind::Dialog, cause, input), dialog)
}

fn find<'a>(asked: &'a [Value], question: &str) -> Option<&'a Value> {
    asked
        .iter()
        .find(|q| q.get("question").and_then(Value::as_str) == Some(question))
}

fn labels(question: &Value) -> Vec<&str> {
    let options = question.get("options").and_then(Value::as_array);
    options
        .into_iter()
        .flatten()
        .filter_map(|o| o.get("label").and_then(Value::as_str))
        .collect()
}

fn took_recommended(answer: &AnsweredQuestion, asked: &Value) -> bool {
    if answer
        .notes
        .as_deref()
        .is_some_and(|n| !n.trim().is_empty())
    {
        return false;
    }
    let mut recommended: Vec<&str> = labels(asked)
        .into_iter()
        .filter(|l| l.to_lowercase().contains("(recommended)"))
        .collect();
    if recommended.is_empty() {
        return false;
    }
    if asked.get("multiSelect").and_then(Value::as_bool) != Some(true) {
        return matches!(answer.answers.as_slice(), [one] if recommended.contains(&one.as_str()));
    }
    // Labels may hold commas, so take each one out rather than split.
    let mut rest = answer.answers.join(", ");
    recommended.sort_by_key(|l| std::cmp::Reverse(l.len()));
    for label in recommended {
        let Some(at) = rest.find(label) else {
            return false;
        };
        rest.replace_range(at..at + label.len(), ",");
    }
    rest.chars().all(|c| c == ',' || c.is_whitespace())
}

const ROOMS: &[&str] = &[
    "archive",
    "worktree sweep",
    "delete the branch",
    "close the room",
    "close room",
    "clean up the room",
    "tidy",
    "rooms should i open",
    "new room",
    "next room",
    "start a room",
    "both rooms",
    "own room",
    "combined room",
    "handover",
    "open them",
    "which mode",
    "autonomous",
    "guided",
    "which agent",
    "which harness",
    "open a harness",
];
const DEFER_ANYWHERE: &[&str] = &[
    "file an issue",
    "file issue",
    "file one issue",
    "file a follow-up",
    "file it",
    "open an issue",
];
const RELEASE: &[&str] = &["release", "version bump", "publish", "changelog"];
const LANDING: &[&str] = &[
    "push",
    "merge",
    "pull request",
    "fast-forward",
    "land it",
    "land this",
    "land the",
    "land now",
    "how should i land",
    "force",
    "sign-off",
    "sign off",
    "signed off",
    "stale",
];
const DEFER_ASKED: &[&str] = &[
    "follow-up",
    "follow up",
    "backlog",
    "priority",
    "comment on",
    "as a comment",
    "close the issue",
    "track in",
];
const USER_ONLY: &[&str] = &[
    "log in",
    "login",
    "credential",
    "password",
    "api key",
    "permission",
    "sudo",
    "run it yourself",
    "i run it myself",
    "by hand",
    "manually",
    "playtest",
    "denied",
    "auto mode",
    "safety check",
    "safety guard",
    "may i install",
    "may i now install",
];

/// What a question is about, by keywords; the first rule that matches.
pub fn topic(question: &str, header: Option<&str>, labels: &[&str]) -> Cause {
    let ask = normalize(&format!("{question}\n{}", header.unwrap_or_default())).to_lowercase();
    let all = format!("{ask}\n{}", normalize(&labels.join("\n")).to_lowercase());
    let has =
        |text: &str, phrases: &[&str]| phrases.iter().any(|p| starts(text, p).next().is_some());
    let whole = |word: &str| {
        starts(&all, word).any(|at| !all[at + word.len()..].starts_with(char::is_alphanumeric))
    };
    if has(&all, ROOMS) || removes_worktree(&all) || opens_room(&all) {
        Cause::Rooms
    } else if has(&all, DEFER_ANYWHERE) {
        Cause::Defer
    } else if has(&all, RELEASE) || whole("tag") || has_version(&all) {
        Cause::Outward
    } else if has(&all, LANDING) || whole("pr") {
        Cause::Landing
    } else if has(&ask, DEFER_ASKED) {
        Cause::Defer
    } else if has(&all, USER_ONLY) {
        Cause::UserOnly
    } else {
        Cause::Design
    }
}

/// Where `phrase` begins a word in `text`.
fn starts<'a>(text: &'a str, phrase: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(phrase)
        .map(|(at, _)| at)
        .filter(|&at| !text[..at].ends_with(char::is_alphanumeric))
}

/// `remove ... worktree` within one sentence, at most 40 characters between.
fn removes_worktree(text: &str) -> bool {
    starts(text, "remove").any(|at| {
        let rest = &text[at + "remove".len()..];
        starts(rest, "worktree").next().is_some_and(|end| {
            let between = &rest[..end];
            between.chars().count() <= 40
                && ![". ", "! ", "? ", "\n"].iter().any(|s| between.contains(s))
        })
    })
}

/// `open [a|an|one|the|both|two] [word] room(s)`.
fn opens_room(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let room = |i: usize| {
        words.get(i).is_some_and(|w| {
            let w = w.trim_end_matches(|c: char| !c.is_alphanumeric());
            w == "room" || w == "rooms"
        })
    };
    let plain = |i: usize| {
        words.get(i).is_some_and(|w| {
            w.chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        })
    };
    let tail = |i: usize| room(i) || (plain(i) && room(i + 1));
    words.iter().enumerate().any(|(i, word)| {
        word.trim_start_matches(|c: char| !c.is_alphanumeric()) == "open"
            && (tail(i + 1)
                || (words
                    .get(i + 1)
                    .is_some_and(|w| ["a", "an", "one", "the", "both", "two"].contains(w))
                    && tail(i + 2)))
    })
}

/// `vN.N.N`.
fn has_version(text: &str) -> bool {
    starts(text, "v").any(|at| {
        let mut parts = text[at + 1..].splitn(3, '.');
        let number = |p: Option<&str>| {
            p.is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        };
        number(parts.next())
            && number(parts.next())
            && parts
                .next()
                .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()))
    })
}
