//! Telling text that Skein or the harness wrote from text the user wrote.
//! Every rule matches the whole text: a message that only contains such a
//! sentence is the user's and is kept.

/// Skein's fixed texts from its review buttons (`app/src/nudgeRegistry.ts`).
/// A user's edited version is their own words and is not listed.
const REVIEW_BUTTONS: [&str; 3] = [
    "The review is signed off. Land this branch per this repo's conventions.",
    "I approved an earlier commit; review has lapsed since you committed. Check review_status.",
    "Read the open review comments in Skein (list_comments) and address them.",
];

/// What follows "set in Skein" in the context-limit text before skein#843.
const LEGACY_CONTEXT_TAIL: &str = ". Tell the user it is time to hand over or start a fresh \
                                   session. Do not compact or restart on your own.";

/// Tags that open a row the harness made.
const BLOCK_TAGS: [&str; 7] = [
    "local-command-stdout",
    "local-command-stderr",
    "local-command-caveat",
    "bash-input",
    "bash-stdout",
    "bash-stderr",
    "task-notification",
];

const PEER_TAGS: [&str; 3] = [
    "<teammate-message",
    "<agent-message",
    "<cross-session-message",
];

/// One of Skein's own automatic nudges.
pub fn is_skein_nudge(text: &str) -> bool {
    let text = text.trim();
    is_mail_nudge(text) || is_context_nudge(text) || REVIEW_BUTTONS.contains(&text)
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

fn is_context_nudge(text: &str) -> bool {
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

/// Command output, shell mode, task notices and other sessions' messages.
pub fn is_harness_block(text: &str) -> bool {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("Another Claude session sent a message:") {
        let rest = rest.trim_start();
        return PEER_TAGS.iter().any(|t| rest.starts_with(t));
    }
    let opens = PEER_TAGS.iter().any(|t| text.starts_with(t))
        || BLOCK_TAGS
            .iter()
            .chain(&["system-reminder"])
            .any(|t| text.starts_with(&format!("<{t}>")));
    // Both ends: a prompt may quote a tag and go on in prose.
    opens && text.ends_with('>')
}
