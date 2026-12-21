//! A bringing in the runtime never got (the renderer's `features/elsewhere/unsent.ts`): refused before it answered
//! (gone, restarting), so it can say nothing of it in the project's conversation. The window has moved on by then, so
//! the window keeps it, by project, past the screen it was picked on and a reload, and the project's conversation says
//! it with Try again until another try goes through.
//!
//! The renderer kept it in a module-level store over `localStorage`; here it is what `Saved` holds under the same key,
//! given to whoever needs it (`state::Saved`), and `reset` is not ported: a test makes a `Saved::in_memory()`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::Saved;

/// What a window keeps them under, the renderer's key.
pub const STORED: &str = "althar.unsentBringIns";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unsent {
    #[serde(rename = "projectId")]
    pub project_id: String,
    /// What was picked, by name, as the tiles showed it.
    pub names: Vec<String>,
    pub worktrees: Vec<String>,
    pub setups: Vec<String>,
    pub conversations: Vec<String>,
    /// Why it didn't go, in a line.
    pub why: String,
}

fn strings(value: Option<&Value>) -> Option<Vec<String>> {
    value?
        .as_array()?
        .iter()
        .map(|one| one.as_str().map(str::to_owned))
        .collect()
}

fn one_of(value: &Value) -> Option<Unsent> {
    let one = value.as_object()?;
    Some(Unsent {
        project_id: one.get("projectId")?.as_str()?.to_owned(),
        why: one.get("why")?.as_str()?.to_owned(),
        names: strings(one.get("names"))?,
        worktrees: strings(one.get("worktrees"))?,
        setups: strings(one.get("setups"))?,
        conversations: strings(one.get("conversations"))?,
    })
}

/// What the window's storage kept, as much of it as reads as it should.
pub fn unsent_from(raw: Option<&str>) -> BTreeMap<String, Unsent> {
    let Some(parsed) = raw.and_then(|raw| serde_json::from_str::<Value>(raw).ok()) else {
        return BTreeMap::new();
    };
    let values: Vec<&Value> = match &parsed {
        Value::Object(map) => map.values().collect(),
        Value::Array(list) => list.iter().collect(),
        _ => return BTreeMap::new(),
    };
    values
        .into_iter()
        .filter_map(one_of)
        .map(|one| (one.project_id.clone(), one))
        .collect()
}

/// The bringings in kept, by project.
#[derive(Clone)]
pub struct UnsentBringIns {
    saved: Saved,
}

impl UnsentBringIns {
    pub fn new(saved: Saved) -> UnsentBringIns {
        UnsentBringIns { saved }
    }

    fn all(&self) -> BTreeMap<String, Unsent> {
        unsent_from(self.saved.get(STORED).as_deref())
    }

    fn set(&self, next: &BTreeMap<String, Unsent>) {
        self.saved.set_json(STORED, next);
    }

    /// Keeps one the runtime never got; a later one for the same project takes in what both picked.
    pub fn keep(&self, one: Unsent) {
        let mut all = self.all();
        let was = all.get(&one.project_id);
        let both = |a: Option<&Vec<String>>, b: &[String]| {
            let mut all: Vec<String> = Vec::new();
            for name in a.into_iter().flatten().chain(b) {
                if !all.contains(name) {
                    all.push(name.clone());
                }
            }
            all
        };
        let merged = Unsent {
            names: both(was.map(|was| &was.names), &one.names),
            worktrees: both(was.map(|was| &was.worktrees), &one.worktrees),
            setups: both(was.map(|was| &was.setups), &one.setups),
            conversations: both(was.map(|was| &was.conversations), &one.conversations),
            ..one
        };
        all.insert(merged.project_id.clone(), merged);
        self.set(&all);
    }

    /// Gone through on another try: the runtime says from then on what didn't come in.
    pub fn drop_of(&self, project_id: &str) {
        let mut all = self.all();
        if all.remove(project_id).is_some() {
            self.set(&all);
        }
    }

    pub fn of(&self, project_id: &str) -> Option<Unsent> {
        self.all().remove(project_id)
    }

    /// Hears each change to what is kept, until `unlisten`.
    pub fn listen(&self, listener: impl Fn() + 'static) -> u64 {
        self.saved.listen(move |key| {
            if key == STORED {
                listener();
            }
        })
    }

    pub fn unlisten(&self, id: u64) {
        self.saved.unlisten(id);
    }
}
