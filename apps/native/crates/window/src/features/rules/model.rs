//! The project rules screen's view model (the renderer's `useRules.ts`): the rules as they are, each change saved at once
//! as a new revision, and the agents with their accounts. A pattern for names is saved only once Althar can follow it;
//! until then the screen says why it can't.
//!
//! The screen's changes go one after another. Each is worked out as it goes, from the rules the runtime last said, so one
//! made quickly after another builds on it rather than on what the screen showed before it was saved; the screen shows
//! each at once, and keeps showing those still on their way over what the runtime answers. A change that replaces a list
//! names the revision it was worked out from, so a rule a permission card kept meanwhile isn't dropped: the runtime
//! refuses it, the changes after it are let go, and the screen reads the rules again.

use std::collections::VecDeque;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Workspace, command_id, refusal_of};
use althar_contract::{
    AgentStatus, Lane, ProjectList, ProjectRulesView, SetProjectRulesPayload, Status, calls,
};
use serde::Serialize;
use serde_json::{Value, json};

use super::lists::Lists;
use crate::data::in_turn::InTurn;
use crate::model::{Scope, State};
use crate::shared::words::names::{NameKind, pattern_problem};

/// What of the rules is replaced whole when it changes: a list.
const LISTS: [&str; 5] = ["alwaysAsk", "never", "alwaysAllow", "commands", "sandbox"];

/// A change, as what `SetProjectRules` is told of it.
pub type Change = Value;

/// A change worked out from the rules as they are when it is saved; none where nothing is left to change.
type Edit = Rc<dyn Fn(&ProjectRulesView) -> Option<Change>>;

/// What a change that wasn't kept does.
type Unkept = Box<dyn FnOnce()>;

/// One thing the rules say, changed.
pub fn one(rule: &str, value: impl Serialize) -> Change {
    json!({ rule: value })
}

impl From<Lists> for Change {
    fn from(lists: Lists) -> Change {
        json!({
            "never": lists.never,
            "alwaysAsk": lists.always_ask,
            "alwaysAllow": lists.always_allow,
        })
    }
}

/// What a sandbox list shows with the person's edits changed: what they added there, short of what they took out.
fn sandbox_shown(sandbox: &mut Value, change: &Value) {
    for list in ["commands", "hosts"] {
        let Some(edits) = change.get(list) else {
            continue;
        };
        let named = |part: &str| edits[part].as_array().cloned().unwrap_or_default();
        let mut shown = sandbox[list].as_array().cloned().unwrap_or_default();
        for each in named("added") {
            if !shown.contains(&each) {
                shown.push(each);
            }
        }
        let removed = named("removed");
        shown.retain(|each| !removed.contains(each));
        sandbox[list] = shown.into();
        sandbox["edits"][list] = edits.clone();
    }
}

/// The rules with a change made, as the runtime keeps it: what it gives in place of what was, the sandbox's lists by their
/// edits.
pub fn with_change(rules: &ProjectRulesView, change: Option<Change>) -> ProjectRulesView {
    let mut all = serde_json::to_value(rules).unwrap_or_default();
    let (Some(Value::Object(change)), Some(_)) = (change, all.as_object()) else {
        return rules.clone();
    };
    for (rule, value) in change {
        if rule == "sandbox" {
            sandbox_shown(&mut all["sandbox"], &value);
        } else {
            all[rule] = value;
        }
    }
    serde_json::from_value(all).unwrap_or_else(|_| rules.clone())
}

/// The project's changes on their way, one after another, and its rules as the runtime last said them.
#[derive(Default)]
struct Saving {
    pending: VecDeque<Edit>,
    confirmed: Option<ProjectRulesView>,
}

#[derive(Default)]
struct Inner {
    saving: Saving,
    failed: Option<String>,
    branch: Option<String>,
    title: Option<String>,
}

#[derive(Clone)]
pub struct RulesModel {
    workspace: Rc<Workspace>,
    project_id: String,
    rules: Rc<Watch<ProjectRulesView>>,
    projects: Rc<Watch<ProjectList>>,
    status: Rc<Watch<Status>>,
    inner: State<Inner>,
    queue: InTurn,
}

impl RulesModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> RulesModel {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        RulesModel {
            rules: Rc::new(reads.watch(&keys::rules(project_id), true, told())),
            projects: Rc::new(reads.watch(&keys::projects(), true, told())),
            status: Rc::new(reads.watch(&keys::status(), true, told())),
            inner: State::new(Inner::default(), scope),
            queue: InTurn::new(scope),
            project_id: project_id.to_owned(),
            workspace,
        }
    }

    /// The project's name.
    pub fn project(&self) -> Option<String> {
        self.projects
            .data()?
            .projects
            .iter()
            .find(|one| one.id == self.project_id)
            .map(|one| one.name.clone())
    }

    /// The rules as they are, with what the person changed on its way; none until they are read.
    pub fn rules(&self) -> Option<Rc<ProjectRulesView>> {
        self.rules.data()
    }

    pub fn agents(&self) -> Vec<AgentStatus> {
        self.status
            .data()
            .map(|status| status.agents.clone())
            .unwrap_or_default()
    }

    /// Why the last change didn't hold, or the rules couldn't be read.
    pub fn error(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.failed.clone())
            .or_else(|| self.rules.failed().map(|failure| failure.words()))
    }

    /// Why the pattern last given for branches or titles wasn't saved.
    pub fn pattern_error(&self, kind: NameKind) -> Option<String> {
        self.inner.read(|inner| match kind {
            NameKind::Branch => inner.branch.clone(),
            NameKind::Title => inner.title.clone(),
        })
    }

    /// Saves the person's pattern for branches or titles, or takes it back with none.
    pub fn set_pattern(&self, kind: NameKind, pattern: Option<&str>) {
        let problem = pattern.and_then(|pattern| pattern_problem(kind, pattern));
        let refused = problem.is_some();
        self.inner.update(|inner| match kind {
            NameKind::Branch => inner.branch = problem,
            NameKind::Title => inner.title = problem,
        });
        if !refused {
            self.set(match kind {
                NameKind::Branch => one("branchPattern", pattern),
                NameKind::Title => one("titlePattern", pattern),
            });
        }
    }

    /// Saves a change as it is.
    pub fn set(&self, change: Change) {
        self.change(move |_| Some(change.clone()));
    }

    /// What the screen shows: the rules as last said, with the changes still on their way.
    fn show(&self, rules: Option<&ProjectRulesView>) {
        let Some(rules) = rules else {
            return;
        };
        let pending: Vec<Edit> = self
            .inner
            .read(|inner| inner.saving.pending.iter().cloned().collect());
        let shown = pending.iter().fold(rules.clone(), |rules, edit| {
            with_change(&rules, edit(&rules))
        });
        self.workspace
            .reads()
            .set(&keys::rules(&self.project_id).key, move |_| Some(shown));
    }

    /// Saves a change, worked out from the rules as they are when it is saved; the screen shows it at once, and the rules
    /// as kept once saved.
    pub fn change(&self, edit: impl Fn(&ProjectRulesView) -> Option<Change> + 'static) {
        self.change_or(edit, || {});
    }

    /// [`RulesModel::change`], doing `unkept` where the runtime doesn't keep it, or it was let go with one before it.
    pub fn change_or(
        &self,
        edit: impl Fn(&ProjectRulesView) -> Option<Change> + 'static,
        unkept: impl FnOnce() + 'static,
    ) {
        let unkept: Unkept = Box::new(unkept);
        let edit: Edit = Rc::new(edit);
        let read = self.rules.data();
        self.inner.update(|inner| {
            inner.failed = None;
            let saving = &mut inner.saving;
            // With nothing on its way, what the screen read is what the runtime last said, unless a read begun earlier
            // landed after a save.
            if saving.pending.is_empty()
                && let Some(read) = &read
                && saving
                    .confirmed
                    .as_ref()
                    .is_none_or(|kept| read.revision.0 >= kept.revision.0)
            {
                saving.confirmed = Some((**read).clone());
            }
            saving.pending.push_back(edit.clone());
        });
        if let Some(read) = read {
            let shown = with_change(&read, edit(&read));
            self.workspace
                .reads()
                .set(&keys::rules(&self.project_id).key, move |_| Some(shown));
        }
        let me = self.clone();
        self.queue.then(move || me.save(edit, unkept));
    }

    /// Saves the first of the changes on their way.
    async fn save(self, edit: Edit, unkept: Unkept) {
        let base = self.inner.read(|inner| inner.saving.confirmed.clone());
        let next = base.as_ref().and_then(|base| edit(base));
        let answered = |inner: &mut Inner| {
            inner.saving.pending.pop_front();
        };
        let (Some(base), Some(mut next)) = (base.clone(), next) else {
            self.inner.update(answered);
            if base.is_none() {
                unkept();
            }
            return self.show(base.as_ref());
        };
        if LISTS.iter().any(|list| next.get(list).is_some()) {
            next["expectedRevision"] = json!(base.revision);
        }
        next["projectId"] = json!(self.project_id);
        next["commandId"] = json!(command_id());
        let key = keys::rules(&self.project_id).key;
        let Ok(payload) = serde_json::from_value::<SetProjectRulesPayload>(next) else {
            self.inner.update(answered);
            unkept();
            return self.show(Some(&base));
        };
        let reads = self.workspace.reads();
        match self
            .workspace
            .calls()
            .call::<calls::SetProjectRules>(payload)
            .await
        {
            Ok(kept) => {
                // A read begun before this was saved could put back the rules without it, and one that landed first may
                // be newer still, as when a card kept a rule since: either way they are read again once this is shown.
                let again = self.rules.reading()
                    || self
                        .rules
                        .data()
                        .is_some_and(|read| read.revision.0 > kept.revision.0);
                self.inner.update(|inner| {
                    answered(inner);
                    inner.saving.confirmed = Some(kept.clone());
                });
                self.show(Some(&kept));
                if again {
                    // Never the read under way itself, which may have begun before this was kept.
                    reads.read_over(&key, Lane::Immediate);
                }
            }
            Err(failure) => {
                unkept();
                let moved = refusal_of(failure.error())
                    .is_some_and(|refusal| refusal.is("RulesChanged", &[]));
                self.inner.update(|inner| {
                    answered(inner);
                    inner.failed = Some(failure.words());
                    if moved {
                        // Moved on meanwhile: what comes after was worked out from the same rules, so it goes too, and
                        // the rules are read as they are.
                        inner.saving.confirmed = None;
                    }
                });
                if moved {
                    reads.invalidate(&key, Again::Shown, Lane::Immediate);
                } else {
                    self.show(Some(&base));
                }
            }
        }
    }
}
