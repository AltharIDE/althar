//! A thread's item as a placeholder conversation shows it: who said it, and its words as plain text (the kit's thread
//! components draw each kind properly in wave 3).

use althar_store::wire::KeptObject;
use indexmap::IndexSet;
use serde_json::Value;

/// Who an item is from, as the conversation tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// What the person said.
    You,
    /// What the agent said.
    Agent,
    /// What the agent thought on its way.
    Thinking,
    /// A tool the agent ran.
    Tool,
    /// Anything else in the thread: a notice, a plan, a step, what Althar says.
    Althar,
}

/// One item of a thread, as its row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemRow {
    pub id: String,
    pub who: Who,
    /// Its kind, as the item says it.
    pub kind: String,
    pub text: String,
    /// A message on its way: shown by the press that sends it, until the workspace's own is here.
    pub pending: bool,
}

/// An item object's row; none for one whose item this client can't show. `pressed` are the commands of the presses
/// held, which name what they made: a message on its way has its command's id.
pub fn row_of(object: &KeptObject, pressed: &IndexSet<String>) -> Option<ItemRow> {
    let item = object.item()?;
    let kind = item.get("kind").and_then(Value::as_str).unwrap_or_default();
    let who = match kind {
        "user_message" => Who::You,
        "agent_message" => Who::Agent,
        "agent_thought" => Who::Thinking,
        "tool_call" => Who::Tool,
        _ => Who::Althar,
    };
    Some(ItemRow {
        id: object.id().to_owned(),
        who,
        kind: kind.to_owned(),
        text: text_of(item),
        pending: pressed.contains(object.id()),
    })
}

/// What an item says, as text: its words, else its title, else what describes it.
pub fn text_of(item: &Value) -> String {
    let content = item.get("content");
    ["text", "title", "description"]
        .iter()
        .find_map(|field| {
            content
                .and_then(|content| content.get(*field))
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
        })
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_store::testing::message;
    use serde_json::json;

    fn kept(value: Value) -> KeptObject {
        KeptObject::from_json(value).expect("an object")
    }

    #[test]
    fn says_who_said_each_item_and_its_words() {
        let none = IndexSet::new();
        let said = row_of(
            &kept(message("i1", "t1", 1, 1, "Hello there", false)),
            &none,
        )
        .unwrap();
        assert_eq!(
            (said.who, said.text.as_str(), said.pending),
            (Who::You, "Hello there", false)
        );
        let tool = kept(json!({
            "kind": "item", "id": "i2", "threadId": "t1", "at": 2,
            "item": { "id": "i2", "kind": "tool_call", "sequence": 2, "content": { "title": "Ran `bun run check`" } },
        }));
        let tool = row_of(&tool, &none).unwrap();
        assert_eq!(
            (tool.who, tool.text.as_str()),
            (Who::Tool, "Ran `bun run check`")
        );
    }

    #[test]
    fn shows_none_for_an_item_it_cant_show_and_marks_one_on_its_way() {
        let unknown =
            kept(json!({ "kind": "item", "id": "i3", "threadId": "t1", "at": 3, "item": null }));
        assert!(row_of(&unknown, &IndexSet::new()).is_none());
        let pressed: IndexSet<String> = ["cmd_1".to_owned()].into_iter().collect();
        let mine = row_of(
            &kept(message("cmd_1", "t1", 4, 0, "On its way", false)),
            &pressed,
        )
        .unwrap();
        assert!(mine.pending);
    }
}
