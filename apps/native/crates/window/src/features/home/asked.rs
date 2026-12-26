//! Where the person last asked from the home, and who answered a chat there: kept by this window across launches, as
//! their habit, and picked again as the home next opens. A project since gone, or an agent that can't answer now, is
//! the home's own pick again (`ask`). What can't be read keeps nothing.

use serde_json::{Value, json};

use crate::shared::models::Choice;
use crate::state::Saved;

const STORED: &str = "althar.home.ask";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The project it went to; none for a chat on no project.
    pub place: Option<String>,
    /// Who answered a chat on no project, as its picker said it; none where none was picked.
    pub lead: Option<Choice>,
}

/// Text, or null: none where it is neither.
fn text_or_null(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        _ => None,
    }
}

fn choice_of(value: Option<&Value>) -> Option<Choice> {
    let value = value?.as_object()?;
    Some(Choice {
        agent_id: value.get("agentId")?.as_str()?.to_owned(),
        model: text_or_null(value.get("model"))?,
        effort: text_or_null(value.get("effort"))?,
    })
}

/// Where the person last asked, and on whom; none where nothing is kept.
pub fn asked_before(saved: &Saved) -> Option<Asked> {
    let parsed = saved.get_json::<Value>(STORED)?;
    let parsed = parsed.as_object()?;
    Some(Asked {
        place: text_or_null(parsed.get("place"))?,
        lead: choice_of(parsed.get("lead")),
    })
}

/// Keeps where the person asked, and on whom, for the next time.
pub fn keep_asked(saved: &Saved, asked: &Asked) {
    let lead = asked.lead.as_ref().map(
        |lead| json!({ "agentId": lead.agent_id, "model": lead.model, "effort": lead.effort }),
    );
    saved.set_json(STORED, &json!({ "place": asked.place, "lead": lead }));
}
