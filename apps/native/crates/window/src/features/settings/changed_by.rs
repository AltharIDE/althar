//! Who changed a section's settings last, where an agent did (ADR-097, `ChangedBy.tsx`): the coordinator, or a task's
//! lead, and when, while each setting stays as it left it, and what each moved in the plain words its line in the
//! thread says. Changed since, by the person or anyone, a setting is theirs again and isn't named here.

use std::collections::BTreeSet;

use althar_client::Workspace;
use althar_client::reads::{Watch, keys};
use althar_contract::SettingChanged;
use althar_words::args::AppSettingsChangedByWhoBy;
use althar_words::words;
use indexmap::IndexMap;
use jiff::Timestamp;

use crate::model::{Scope, State};
use crate::shared::words::ago;

/// The lines a change reads in full under its sentence, before the rest wait behind Show all.
pub const FEW: usize = 3;

/// One agent's change: its sentence, then what it moved, a line each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Whose it is, among the section's.
    pub key: String,
    pub says: String,
    /// What it moved: the first few, or all once shown.
    pub lines: Vec<String>,
    /// Show all, or Hide, where there are more than a few; and whether all are shown.
    pub more: Option<(String, bool)>,
}

/// What agents changed of the settings, Althar's own or a project's.
pub struct ChangedBy {
    /// None where the workspace doesn't share its settings' history with this window: nothing to say there.
    changes: Option<Watch<Vec<SettingChanged>>>,
    /// Those shown whole.
    whole: State<BTreeSet<String>>,
}

impl ChangedBy {
    pub fn new(workspace: &Workspace, project_id: Option<&str>, scope: &Scope) -> ChangedBy {
        let told = scope.clone();
        let changes = workspace.calls().can_call("GetSettingChanges").then(|| {
            let read = keys::setting_changes(project_id);
            (workspace.reads()).watch(&read, true, move || told.changed())
        });
        ChangedBy {
            changes,
            whole: State::new(BTreeSet::new(), scope),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        if let Some(changes) = &self.changes {
            changes.set_shown(shown);
        }
    }

    /// Shows all of one agent's lines, or the first few again.
    pub fn toggle(&self, key: &str) {
        self.whole.update(|whole| {
            if !whole.remove(key) {
                whole.insert(key.to_owned());
            }
        });
    }

    /// What they changed of a section, by its address: `althar/tasks`, or `project/rules` with its project. One line for
    /// each agent, its settings in the order Settings changed them, the latest time.
    pub fn shown(&self, section: &str, now: Timestamp) -> Vec<Change> {
        let changes = self.changes.as_ref().and_then(Watch::data);
        let mut by_who: IndexMap<String, Vec<&SettingChanged>> = IndexMap::new();
        for one in
            (changes.iter().flat_map(|changes| changes.iter())).filter(|one| one.section == section)
        {
            let task = one.by.task_id.as_deref().unwrap_or_default();
            let key = format!("{}:{task}", one.by.kind.as_str());
            by_who.entry(key).or_default().push(one);
        }
        let t = words().app.settings.changed_by;
        let whole = self.whole.get();
        by_who
            .into_iter()
            .map(|(key, changes)| {
                let who = t.who(&AppSettingsChangedByWhoBy {
                    kind: changes[0].by.kind.as_str(),
                    title: changes[0].by.title.as_deref(),
                });
                let labels: Vec<&str> = changes.iter().map(|one| one.label.as_str()).collect();
                let at = (changes.iter().map(|one| one.at.as_str()).max()).unwrap_or_default();
                let mut lines: Vec<String> = (changes.iter())
                    .flat_map(|one| one.changes.iter().flatten().cloned())
                    .collect();
                let all = whole.contains(&key);
                let more = (lines.len() > FEW).then(|| {
                    let says = if all {
                        t.hide.to_owned()
                    } else {
                        t.show(lines.len() as f64)
                    };
                    (says, all)
                });
                if !all {
                    lines.truncate(FEW);
                }
                Change {
                    says: t.line(&who, &labels, &ago(at, now)),
                    lines,
                    more,
                    key,
                }
            })
            .collect()
    }
}
