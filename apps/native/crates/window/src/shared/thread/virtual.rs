//! What a thread drawn in part (the kit's VirtualBlocks) asks of its blocks when they aren't drawn: whether one holds an
//! item, for a search or a link that takes the person there, and where the person's own messages are, for the
//! navigator's stops (the renderer's `shared/thread/virtual.ts`). The blocks are read as data: only their `kind`, `id` and
//! the fields named below matter here.

use serde_json::Value;

/// How deep into a block an item's id is looked for: a round's work, its steps and their parts.
const DEPTH: usize = 8;

/// Whether a block holds an item, by the item's id: the block's own, or any id within it, as a turn's messages, a
/// round's report or a review's settling round are. What the drawn block marks with `data-item` or `data-items` is among
/// them.
pub fn holds_item(value: &Value, item_id: &str, depth: usize) -> bool {
    if depth > DEPTH {
        return false;
    }
    match value {
        Value::Array(many) => many.iter().any(|one| holds_item(one, item_id, depth + 1)),
        Value::Object(record) => {
            record.get("id").and_then(Value::as_str) == Some(item_id)
                || record
                    .values()
                    .any(|one| holds_item(one, item_id, depth + 1))
        }
        _ => false,
    }
}

/// A preview's length, as the navigator shows it.
const PREVIEW: usize = 280;

fn words(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(PREVIEW)
        .collect()
}

fn text_of(value: Option<&Value>) -> Option<&str> {
    value?.get("text")?.as_str()
}

/// What answered a message: a turn's words, or a round's acknowledgement or result.
fn reply_of(block: Option<&Value>) -> String {
    let Some(block) = block else {
        return String::new();
    };
    match block.get("kind").and_then(Value::as_str) {
        Some("turn") => words(
            &block
                .get("said")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|part| part.get("kind").and_then(Value::as_str) == Some("message"))
                .filter_map(|part| text_of(Some(part)))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        Some("round") => {
            let said = ["result", "ack", "writing"]
                .iter()
                .find_map(|field| text_of(block.get(*field)));
            words(said.unwrap_or_default())
        }
        _ => String::new(),
    }
}

/// The navigator's stop at a block: what the person said, and the start of its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub prompt: String,
    pub reply: String,
}

/// The navigator's stop at a block, where it is something the person said that was delivered, with the start of its
/// answer.
pub fn stop_of(blocks: &[Value], index: usize) -> Option<Stop> {
    let block = blocks.get(index)?;
    if block.get("kind").and_then(Value::as_str) != Some("you")
        || block.get("delivery").and_then(Value::as_str) == Some("queued")
    {
        return None;
    }
    Some(Stop {
        prompt: words(text_of(Some(block)).unwrap_or_default()),
        reply: reply_of(blocks.get(index + 1)),
    })
}
