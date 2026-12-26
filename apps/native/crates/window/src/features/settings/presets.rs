//! The person's presets, as Settings › Tasks changes them (the renderer's `PresetsSection.tsx`): the built-in ones and
//! their own. A built-in one names no model; the person can tune its lead, reviewer, their efforts and its brief as their
//! own, and reset it. Their own, saved from a task or kept from the coordinator's offer, can be edited here and removed.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Workspace};
use althar_contract::rpc::Call;
use althar_contract::{Lane, Preset, PresetParts, calls};
use serde_json::{Value, json};

use crate::data::gone_at_once::GoneAtOnce;
use crate::model::{Scope, State};
use crate::shared::conversation::model::command;
use crate::shared::models::Choice;

/// A preset's `agent/model` as the model picker takes it; `default` is the agent's own model.
pub fn choice_of(named: Option<&str>, effort: Option<&str>) -> Option<Choice> {
    let named = named?;
    let (agent, model) = match named.split_once('/') {
        Some((agent, model)) => (agent, Some(model)),
        None => (named, None),
    };
    Some(Choice {
        agent_id: agent.to_owned(),
        model: model.filter(|model| *model != "default").map(str::to_owned),
        effort: effort.map(str::to_owned),
    })
}

/// A choice as a preset names it.
pub fn named_of(choice: &Choice) -> String {
    let model = choice.model.as_deref().unwrap_or("default");
    format!("{}/{model}", choice.agent_id)
}

/// A built-in preset as its row opens to tune it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    pub lead: Option<Choice>,
    pub reviewer: Option<Choice>,
    pub brief: String,
}

/// One of the person's own, as its row opens to edit it.
#[derive(Clone, Debug, PartialEq)]
pub struct Editing {
    pub name: String,
    pub parts: PresetParts,
    /// Kept to the project of the task it came from.
    pub only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    Tune(Tuning),
    Edit(Editing),
}

/// The row that is open, and why it couldn't be kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub id: String,
    pub open: Open,
    pub failed: Option<String>,
}

#[derive(Default)]
struct Inner {
    opened: Option<Opened>,
    /// The row just kept, drawn one frame more beside what keeping it added to the row: Tab goes on from its Save, which
    /// comes after that.
    kept: Option<Opened>,
    failed: Option<String>,
}

pub struct PresetsModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    read: Watch<Vec<Preset>>,
    gone: Rc<GoneAtOnce>,
    /// Built-in ones the person reset, shown as built in until a read with it untuned lands.
    reset: Rc<RefCell<HashSet<String>>>,
    /// How many times the open row was written in, for a save to know of what came after it.
    wrote: Cell<u64>,
    inner: State<Inner>,
}

impl PresetsModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<PresetsModel> {
        let told = scope.clone();
        let read = keys::every_preset();
        Rc::new(PresetsModel {
            read: workspace
                .reads()
                .watch(&read, false, move || told.changed()),
            gone: Rc::default(),
            reset: Rc::default(),
            wrote: Cell::new(0),
            inner: State::new(Inner::default(), scope),
            scope: scope.clone(),
            workspace,
        })
    }

    pub fn set_shown(&self, shown: bool) {
        self.read.set_shown(shown);
    }

    /// Every preset as the person left it; none until they are read.
    pub fn shown(&self) -> Option<Vec<Preset>> {
        let read = self.read.data();
        let all = self
            .gone
            .shown(read.as_deref().map(Vec::as_slice), |one| one.id.clone())?;
        let mut reset = self.reset.borrow_mut();
        reset.retain(|id| {
            all.iter()
                .any(|one| one.id == *id && one.tuned == Some(true))
        });
        let as_built = |one: Preset| match &one.as_built {
            // The built-in names no model: the names that came with its tuning go with it.
            Some(built) if reset.contains(&one.id) => Preset {
                parts: built.parts.clone(),
                about: built.about.clone(),
                tuned: None,
                as_built: None,
                lead_name: None,
                reviewer_name: None,
                ..one
            },
            _ => one,
        };
        Some(all.into_iter().map(as_built).collect())
    }

    /// What couldn't be reset or removed, and why.
    pub fn failed(&self) -> Option<String> {
        self.inner.read(|inner| inner.failed.clone())
    }

    pub fn opened(&self) -> Option<Opened> {
        self.inner.read(|inner| inner.opened.clone())
    }

    /// Whether this window's workspace takes a call from it.
    pub fn takes<C: Call>(&self) -> bool {
        self.workspace.calls().can_call(C::RULES.tag)
    }

    /// Opens a preset's row, or closes it where it is the one open.
    pub fn toggle(&self, preset: &Preset) {
        let parts = &preset.parts;
        let effort = |of: &Option<Option<String>>| of.clone().flatten();
        let open = if preset.builtin {
            Open::Tune(Tuning {
                lead: choice_of(parts.lead.as_deref(), effort(&parts.effort).as_deref()),
                reviewer: choice_of(
                    parts.reviewer.as_deref(),
                    effort(&parts.reviewer_effort).as_deref(),
                ),
                brief: parts.brief.clone(),
            })
        } else {
            Open::Edit(Editing {
                name: preset.name.clone(),
                parts: parts.clone(),
                only: preset.kept_to.is_some(),
            })
        };
        self.inner.update(|inner| {
            let same = inner.opened.as_ref().is_some_and(|one| one.id == preset.id);
            inner.opened = (!same).then(|| Opened {
                id: preset.id.clone(),
                open,
                failed: None,
            });
        });
    }

    /// The row just kept, until it has been drawn once more ([`PresetsModel::left`]).
    pub fn kept(&self) -> Option<Opened> {
        self.inner.read(|inner| inner.kept.clone())
    }

    /// What was just kept was drawn beside what keeping it added.
    pub fn left(&self) {
        self.inner.update(|inner| inner.kept = None);
    }

    pub fn close(&self) {
        let was = self.inner.update(|inner| inner.opened.take());
        // Tuned again: the read is theirs to show, not a reset held from before.
        if let Some(was) = was {
            self.reset.borrow_mut().remove(&was.id);
        }
    }

    pub fn tune(&self, change: impl FnOnce(&mut Tuning)) {
        self.wrote.set(self.wrote.get() + 1);
        self.inner.update(|inner| {
            if let Some(Open::Tune(tuning)) = inner.opened.as_mut().map(|one| &mut one.open) {
                change(tuning);
            }
        });
    }

    pub fn edit(&self, change: impl FnOnce(&mut Editing)) {
        self.wrote.set(self.wrote.get() + 1);
        self.inner.update(|inner| {
            if let Some(Open::Edit(editing)) = inner.opened.as_mut().map(|one| &mut one.open) {
                change(editing);
            }
        });
    }

    fn read_again(&self) -> impl Future<Output = ()> + 'static {
        let workspace = self.workspace.clone();
        async move {
            let reads = workspace.reads();
            let every = keys::every_preset();
            // A project's own list, which its plans start from, has them too.
            for key in reads.keys("presets", None) {
                if key != every.key {
                    reads.invalidate(&key, Again::Shown, Lane::Immediate);
                }
            }
            let _ = reads.fetch_since(&every, Lane::Immediate).await;
        }
    }

    /// Keeps the row that is open: it stays open until kept, so a refusal lands in it. `project_only` is said only of one
    /// that came from a task.
    pub fn save(self: &Rc<Self>) {
        let Some(opened) = self.opened() else { return };
        let wrote = self.wrote.get();
        self.inner.update(|inner| {
            if let Some(now) = &mut inner.opened {
                now.failed = None;
            }
        });
        let me = self.clone();
        let from = self
            .shown()
            .and_then(|all| all.into_iter().find(|one| one.id == opened.id))
            .is_some_and(|one| one.from.is_some());
        self.scope.detach(async move {
            let went = match &opened.open {
                Open::Tune(tuning) => {
                    let effort = |choice: &Option<Choice>| {
                        choice.as_ref().and_then(|choice| choice.effort.clone())
                    };
                    me.sends::<calls::TunePreset>(json!({
                        "id": opened.id,
                        "tuning": {
                            "lead": tuning.lead.as_ref().map(named_of), "effort": effort(&tuning.lead),
                            "reviewer": tuning.reviewer.as_ref().map(named_of),
                            "reviewerEffort": effort(&tuning.reviewer), "brief": tuning.brief,
                        },
                    }))
                    .await
                }
                Open::Edit(editing) => {
                    let mut payload = json!({
                        "id": opened.id, "name": editing.name, "parts": editing.parts,
                    });
                    if from {
                        payload["projectOnly"] = json!(editing.only);
                    }
                    me.sends::<calls::EditPreset>(payload).await
                }
            };
            match went {
                Ok(()) => {
                    me.read_again().await;
                    // Written in since: it stays open, with what was written, to be kept too.
                    let more = me.wrote.get() != wrote;
                    if let Some(now) = me.opened().filter(|now| now.id == opened.id && !more) {
                        me.close();
                        me.inner.update(|inner| inner.kept = Some(now));
                    }
                }
                Err(failed) => me.inner.update(|inner| {
                    if let Some(now) = inner.opened.as_mut().filter(|now| now.id == opened.id) {
                        now.failed = Some(failed.words());
                    }
                }),
            }
        });
    }

    fn sends<C: Call>(&self, payload: Value) -> impl Future<Output = Result<(), Failed>> + 'static
    where
        C::Payload: serde::de::DeserializeOwned + 'static,
        C::Success: 'static,
    {
        let calls = self.workspace.calls().clone();
        async move {
            calls.call::<C>(command::<C>(payload)?).await?;
            Ok(())
        }
    }

    /// Back to the built-in, from the press; a refusal brings the tuning back, saying why.
    pub fn resets(self: &Rc<Self>, id: &str) {
        self.reset.borrow_mut().insert(id.to_owned());
        self.inner.update(|inner| {
            inner.failed = None;
            inner.opened = None;
        });
        let (me, id) = (self.clone(), id.to_owned());
        self.scope.detach(async move {
            if let Err(failed) = me.sends::<calls::ResetPreset>(json!({ "id": id })).await {
                me.reset.borrow_mut().remove(&id);
                me.inner.update(|inner| inner.failed = Some(failed.words()));
            }
            me.read_again().await;
        });
    }

    /// Removes one of the person's own: gone at once, and back, saying why, where the runtime kept it.
    pub fn removes(self: &Rc<Self>, id: &str) {
        self.gone.hide(&[id.to_owned()]);
        self.inner.update(|inner| inner.failed = None);
        let (me, id) = (self.clone(), id.to_owned());
        self.scope.detach(async move {
            if let Err(failed) = me.sends::<calls::RemovePreset>(json!({ "id": id })).await {
                me.gone.back(&id);
                me.inner.update(|inner| inner.failed = Some(failed.words()));
            }
            me.read_again().await;
        });
    }
}
