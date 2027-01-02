//! Which microphone dictation hears (`microphones.ts`). The system's default unless the person chose another; the choice
//! is kept across launches, by its id and its name, since an id may not outlive the app (nor the move from Electron,
//! whose ids are Chromium's own). A chosen microphone that isn't there (pulled out, or renamed) is heard as the default,
//! and comes back when it does.

use althar_client::dictation::Microphone;
use serde_json::{Value, json};

use crate::state::Saved;

/// Where the choice is kept, as the renderer kept it.
pub const STORED: &str = "althar.dictation.microphone";

/// The chosen microphone; none for the system's default.
pub fn chosen(saved: &Saved) -> Option<Microphone> {
    let kept: Value = saved.get_json(STORED)?;
    let field = |name: &str| kept.get(name)?.as_str().map(str::to_owned);
    Some(Microphone {
        id: field("id")?,
        label: field("label")?,
    })
}

/// Chooses a microphone for dictation; none for the system's default.
pub fn choose(saved: &Saved, microphone: Option<&Microphone>) {
    match microphone {
        Some(Microphone { id, label }) => {
            saved.set_json(STORED, &json!({ "id": id, "label": label }))
        }
        None => saved.remove(STORED),
    }
}

/// The microphone to hear: the chosen one where it is there, by id or else by name; the default (none) where it isn't.
/// While the system names none, the chosen one's id, which the recorder hears if it can and passes over if not.
pub fn to_use(chosen: Option<&Microphone>, there: &[Microphone]) -> Option<String> {
    let chosen = chosen?;
    if there.is_empty() {
        return Some(chosen.id.clone());
    }
    there
        .iter()
        .find(|one| one.id == chosen.id)
        .or_else(|| there.iter().find(|one| one.label == chosen.label))
        .map(|one| one.id.clone())
}
