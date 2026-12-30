//! Telling text that Skein or the harness wrote from text the user wrote.
//! The rules match the whole text, so a message that only contains such a
//! sentence is kept. Only the two rules for edited buttons allow more after it.

/// Skein's fixed texts from its review buttons (`app/src/nudgeRegistry.ts`).
/// The user can edit them in Skein, which this tool cannot read.
const REVIEW_BUTTONS: [&str; 3] = [
    "The review is signed off. Land this branch per this repo's conventions.",
    "I approved an earlier commit; review has lapsed since you committed. Check review_status.",
    "Read the open review comments in Skein (list_comments) and address them.",
];

/// Longer additions are taken to be something the user asks for.
const MAX_ADDED_CHARS: usize = 200;

/// What follows "set in Skein" in the context-limit text before skein#843.
const LEGACY_CONTEXT_TAIL: &str = ". Tell the user it is time to hand over or start a fresh \
                                   session. Do not compact or restart on your own.";

/// Tags of another session's message.
const PEER_TAGS: [&str; 3] = [
    "<teammate-message",
    "<agent-message",
    "<cross-session-message",
];

/// Whether `text` starts with a review button's text, whatever follows.
pub fn starts_with_review_button(text: &str) -> bool {
    let text = text.trim_start();
    REVIEW_BUTTONS.iter().any(|b| text.starts_with(b))
}

/// One of Skein's own automatic nudges.
pub fn is_skein_nudge(text: &str) -> bool {
    let text = text.trim();
    is_mail_nudge(text) || is_context_nudge(text) || REVIEW_BUTTONS.contains(&text)
}

/// The line added to a review button's text, if `text` is a button with one
/// short line after it.
pub fn edited_button(text: &str) -> Option<&str> {
    let text = text.trim();
    let rest = REVIEW_BUTTONS.iter().find_map(|b| text.strip_prefix(b))?;
    let added = rest.trim();
    (rest.starts_with(char::is_whitespace)
        && !added.is_empty()
        && !added.contains(['\n', '\r'])
        && added.chars().count() <= MAX_ADDED_CHARS)
        .then_some(added)
}

/// `You have 2 new messages in Skein from A, B. Call read_messages.`
pub fn is_mail_nudge(text: &str) -> bool {
    let Some(rest) = text
        .trim()
        .strip_prefix("You have ")
        .and_then(strip_number)
        .and_then(|r| {
            r.strip_prefix(" new message")
                .map(|r| r.strip_prefix('s').unwrap_or(r))
        })
        .and_then(|r| r.strip_prefix(" in Skein"))
        .and_then(|r| r.strip_suffix(". Call read_messages."))
    else {
        return false;
    };
    rest.is_empty() || (rest.starts_with(" from ") && !rest.contains('\n'))
}

/// Skein's context-limit nudge; `text` must be trimmed.
pub fn is_context_nudge(text: &str) -> bool {
    let Some(rest) = text
        .strip_prefix("Your context is at ")
        .and_then(strip_number)
        .and_then(|r| r.strip_prefix(" tokens, over the limit of "))
        .and_then(strip_number)
        .and_then(|r| r.strip_prefix(" set in Skein"))
    else {
        return false;
    };
    if rest == LEGACY_CONTEXT_TAIL {
        return true;
    }
    rest.strip_prefix(" for ")
        .and_then(|r| r.strip_suffix('.'))
        .is_some_and(|agent| {
            agent == "this harness" || (!agent.is_empty() && !agent.contains(char::is_whitespace))
        })
}

fn strip_number(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
    (rest.len() < text.len()).then_some(rest)
}

/// Another session's message, in the two shapes `skein-harness` returns as a
/// prompt. It leaves out rows made wholly of the harness tags it knows, so
/// command output, shell mode and task notices are not looked for here; it
/// does not know `agent-message`, nor look past the sentence that may come
/// before a peer's tag.
pub fn is_peer_message(text: &str) -> bool {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("Another Claude session sent a message:") {
        let rest = rest.trim_start();
        return PEER_TAGS.iter().any(|t| rest.starts_with(t));
    }
    // One element and nothing after it: a prompt may quote one and go on.
    text.starts_with("<agent-message")
        && text
            .split_once("</agent-message>")
            .is_some_and(|(_, after)| after.is_empty())
}
