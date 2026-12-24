//! The JSON that Skein's mail and review tools return.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Mail,
    Comments,
}

/// Matches on the suffix: the prefix differs per harness and version.
pub fn tool(name: &str) -> Option<Tool> {
    if !name.contains("skein") {
        return None;
    }
    let is = |suffix: &str| name.ends_with(suffix);
    if is("read_messages") || is("message_history") {
        Some(Tool::Mail)
    } else if is("list_comments") || is("get_comment") {
        Some(Tool::Comments)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub id: String,
    pub from_room_id: String,
    pub from_room_name: Option<String>,
    pub body: String,
    pub created_ms: i64,
}

/// One of the human reviewer's comments or replies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub thread_id: String,
    pub file: Option<String>,
    pub line_start: Option<u64>,
    pub line_end: Option<u64>,
    pub body: String,
    pub created_ms: i64,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Inbound messages of a `read_messages` or `message_history` result; `None`
/// when it is not that shape.
pub fn parse_mail(result: &str) -> Option<Vec<Mail>> {
    let json: Value = serde_json::from_str(result).ok()?;
    json.get("messages")?
        .as_array()?
        .iter()
        .filter(|m| m.get("direction").and_then(Value::as_str) != Some("outbound"))
        .map(|m| {
            Some(Mail {
                id: text(m, "id")?,
                from_room_id: text(m, "fromRoomId")?,
                from_room_name: text(m, "fromRoomName"),
                body: text(m, "body")?,
                created_ms: m.get("createdMs")?.as_i64()?,
            })
        })
        .collect()
}

/// The reviewer's comments of a `list_comments` or `get_comment` result;
/// `None` when it is not that shape.
pub fn parse_comments(result: &str) -> Option<Vec<Comment>> {
    let json: Value = serde_json::from_str(result).ok()?;
    let threads = match json.get("threads") {
        Some(threads) => threads.as_array()?.iter().collect(),
        None => vec![&json],
    };
    let mut out = Vec::new();
    for thread in threads {
        let thread_id = text(thread, "thread_id")?;
        for comment in thread.get("comments")?.as_array()? {
            // The agent's own replies carry its harness label.
            if text(comment, "author")? != "reviewer" {
                continue;
            }
            out.push(Comment {
                thread_id: thread_id.clone(),
                file: text(thread, "file"),
                line_start: thread.get("line_start").and_then(Value::as_u64),
                line_end: thread.get("line_end").and_then(Value::as_u64),
                body: text(comment, "body")?,
                created_ms: comment.get("created_ms")?.as_i64()?,
            });
        }
    }
    Some(out)
}
