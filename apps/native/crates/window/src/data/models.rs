//! The models each agent offers, read once for the window and shared by every picker in it (the renderer's
//! `data/models.ts`): read again when a picker appears, shortly after while an agent is still being asked, when the
//! agents' sign-ins are checked again (one found signed in is asked its models afresh), and after the person sets a
//! default effort, switches a model off or on, or turns a whole agent off or on.
//!
//! What the person changes shows in every picker at once, ahead of the runtime (docs/decisions/foundations.md, "The UI is
//! instant"): it is held beside what was read, by model and by what changed, until a read that began after the runtime
//! took it lands, so a read from before it never takes it back. Changes made one after another to the same model are
//! written in turn, the latest last, and the window settles on the latest. One the runtime doesn't take is taken back, and
//! its caller told so.
//!
//! One [`Models`] a workspace (the renderer's one store a client): made once and cloned to whoever needs it.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use althar_client::{Calls, Workspace};
use althar_contract::{
    AgentModels, AgentModelsDefault, NoPayload, SetAgentOffPayload, SetDefaultEffortPayload,
    SetModelBlockedPayload, calls,
};
use indexmap::IndexMap;

use althar_store::sync::Runtime;
use futures_lite::future::{BoxedLocal, FutureExt};

/// How soon an agent still being asked is read again, in milliseconds.
const AGAIN: u64 = 2000;

/// What the person can change of a model: its default effort, and whether it is switched off; and of an agent, whether it
/// is off.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Setting {
    Effort(String),
    Blocked(bool),
    Off(bool),
}

impl Setting {
    fn kind(&self) -> &'static str {
        match self {
            Setting::Effort(_) => "effort",
            Setting::Blocked(_) => "blocked",
            Setting::Off(_) => "off",
        }
    }
}

/// The model an agent's own switch is kept under, as no model of the agent's has an empty id.
const WHOLE: &str = "";

/// One model's setting the person changed, held until a read confirms it.
struct Change {
    agent_id: String,
    model: String,
    /// What the person wants now: the latest they chose.
    wanted: Setting,
    /// Counts the person's changes to it, so a write answering knows whether a later one came since.
    count: u64,
    /// A write of it is on its way.
    writing: bool,
    /// Taken by the runtime: a read begun after this many confirms it. None until then.
    after: Option<u64>,
    /// The latest the runtime took of it, and how many reads had begun then: where a later write isn't taken, this is what
    /// shows, held until a read begun after it lands, never a read from before it. None while it has taken none.
    taken: Option<(Setting, u64)>,
    /// Tells the latest change's caller it was taken back; an earlier one's says nothing, as a later one speaks for the
    /// model.
    failed: Rc<dyn Fn()>,
}

struct Store {
    /// As last read.
    read: Option<Rc<Vec<AgentModels>>>,
    /// As shown: as read, with the person's changes held over it.
    known: Option<Rc<Vec<AgentModels>>>,
    /// How many reads have begun.
    begun: u64,
    changes: IndexMap<String, Rc<RefCell<Change>>>,
    reading: bool,
    /// Asked for while a read was on its way: read again after it.
    again: bool,
    /// A read is to come in a moment, as an agent is still asked what it offers: one, however many read meanwhile.
    later: bool,
    listeners: Vec<(u64, Rc<dyn Fn()>)>,
    next_listener: u64,
}

/// The window's models, as far as they are known, and what the person changes of them.
#[derive(Clone)]
pub struct Models {
    store: Rc<RefCell<Store>>,
    calls: Calls,
    runtime: Runtime,
}

/// A picker's hold on the models: dropped as the picker goes.
#[must_use = "dropping it lets the models go unwatched"]
pub struct Watching {
    models: Models,
    id: u64,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.models
            .store
            .borrow_mut()
            .listeners
            .retain(|(id, _)| *id != self.id);
    }
}

/// The models as read, with each change the person made that no read has confirmed yet held over them.
fn held(
    read: &Rc<Vec<AgentModels>>,
    changes: &IndexMap<String, Rc<RefCell<Change>>>,
) -> Rc<Vec<AgentModels>> {
    if changes.is_empty() {
        return read.clone();
    }
    Rc::new(
        read.iter()
            .map(|offered| {
                let mine: Vec<&Rc<RefCell<Change>>> = changes
                    .values()
                    .filter(|change| change.borrow().agent_id == offered.agent_id)
                    .collect();
                if mine.is_empty() {
                    return offered.clone();
                }
                let mut held = offered.clone();
                for change in mine {
                    let change = change.borrow();
                    match &change.wanted {
                        Setting::Effort(effort) => {
                            held.defaults.retain(|one| one.model != change.model);
                            held.defaults.push(AgentModelsDefault {
                                model: change.model.clone(),
                                effort: effort.clone(),
                                ..Default::default()
                            });
                        }
                        Setting::Off(off) => held.off = Some(*off),
                        Setting::Blocked(true) => {
                            if !held.blocked.contains(&change.model) {
                                held.blocked.push(change.model.clone());
                            }
                        }
                        Setting::Blocked(false) => held.blocked.retain(|one| *one != change.model),
                    }
                }
                held
            })
            .collect(),
    )
}

fn key_of(agent_id: &str, model: &str, kind: &str) -> String {
    serde_json::json!([agent_id, model, kind]).to_string()
}

thread_local! {
    /// The one [`Models`] of each workspace open (the renderer's `stores`, by client).
    static SHARED: RefCell<Vec<(std::rc::Weak<Workspace>, Models)>> = const { RefCell::new(Vec::new()) };
}

impl Models {
    /// A workspace's models, the same for everything in the window that reads them.
    pub fn of(workspace: &Rc<Workspace>) -> Models {
        SHARED.with(|shared| {
            let mut shared = shared.borrow_mut();
            shared.retain(|(of, _)| of.strong_count() > 0);
            if let Some((_, models)) = shared
                .iter()
                .find(|(of, _)| of.upgrade().is_some_and(|of| Rc::ptr_eq(&of, workspace)))
            {
                return models.clone();
            }
            let models = Models::new(workspace);
            shared.push((Rc::downgrade(workspace), models.clone()));
            models
        })
    }

    pub fn new(workspace: &Workspace) -> Models {
        Models {
            store: Rc::new(RefCell::new(Store {
                read: None,
                known: None,
                begun: 0,
                changes: IndexMap::new(),
                reading: false,
                again: false,
                later: false,
                listeners: Vec::new(),
                next_listener: 0,
            })),
            calls: workspace.calls().clone(),
            runtime: workspace.runtime().clone(),
        }
    }

    /// Every agent's models, as far as they are known; None until first read.
    pub fn known(&self) -> Option<Rc<Vec<AgentModels>>> {
        self.store.borrow().known.clone()
    }

    /// The agents the person turned off as a whole, by id: none of them is ever asked to be signed in to.
    pub fn agents_off(&self) -> BTreeSet<String> {
        self.known()
            .map(|known| {
                known
                    .iter()
                    .filter(|agent| agent.off == Some(true))
                    .map(|agent| agent.agent_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A picker appears: it is told as the models change, and they are read (`useModels`).
    pub fn watch(&self, listener: impl Fn() + 'static) -> Watching {
        let id = {
            let mut store = self.store.borrow_mut();
            store.next_listener += 1;
            let id = store.next_listener;
            store.listeners.push((id, Rc::new(listener)));
            id
        };
        self.read(false);
        Watching {
            models: self.clone(),
            id,
        }
    }

    fn spawn(&self, work: BoxedLocal<()>) {
        self.runtime.spawn.spawn(work);
    }

    /// Reads the models, unless a read is on its way; `again` reads once more after it, for something that changed since
    /// it began.
    fn read(&self, again: bool) {
        let begun = {
            let mut store = self.store.borrow_mut();
            if store.reading {
                store.again |= again;
                return;
            }
            store.reading = true;
            store.begun += 1;
            store.begun
        };
        let models = self.clone();
        let reading = self.calls.call::<calls::GetModels>(NoPayload);
        self.spawn(
            async move {
                match reading.await {
                    Ok(known) => {
                        {
                            let mut store = models.store.borrow_mut();
                            store.read = Some(Rc::new(known.clone()));
                            // A change this read began after the runtime took is in it: from here the read says.
                            store.changes.retain(|_, change| {
                                !change.borrow().after.is_some_and(|after| begun > after)
                            });
                        }
                        models.show();
                        let probing = known.iter().any(|agent| agent.probing);
                        if !models.done() && probing && models.waits() {
                            let later = models.clone();
                            models.spawn(
                                async move {
                                    later.runtime.clock.sleep(AGAIN).await;
                                    later.store.borrow_mut().later = false;
                                    later.read(false);
                                }
                                .boxed_local(),
                            );
                        }
                    }
                    // A picker without them offers each agent's own default.
                    Err(_) => {
                        models.done();
                    }
                }
            }
            .boxed_local(),
        );
    }

    /// A read ended: read again where it was asked for meanwhile. Whether it did.
    fn done(&self) -> bool {
        let again = {
            let mut store = self.store.borrow_mut();
            store.reading = false;
            std::mem::take(&mut store.again)
        };
        if again {
            self.read(false);
        }
        again
    }

    /// Whether a read is to come in a moment from here on: someone hears of the models, and none was to come yet.
    fn waits(&self) -> bool {
        let mut store = self.store.borrow_mut();
        !store.listeners.is_empty() && !std::mem::replace(&mut store.later, true)
    }

    /// Shows what was read with the changes held over it, in every picker, where that is something else than what shows.
    fn show(&self) {
        let listeners: Vec<Rc<dyn Fn()>> = {
            let mut store = self.store.borrow_mut();
            let now = store.read.as_ref().map(|read| held(read, &store.changes));
            if now == store.known {
                return;
            }
            store.known = now;
            store
                .listeners
                .iter()
                .map(|(_, listener)| listener.clone())
                .collect()
        };
        for listener in listeners {
            listener();
        }
    }

    fn send(&self, change: &Change) -> BoxedLocal<Result<(), althar_client::Failed>> {
        let command_id = althar_client::command_id();
        let (agent_id, model) = (change.agent_id.clone(), change.model.clone());
        match &change.wanted {
            Setting::Effort(effort) => {
                self.calls
                    .call::<calls::SetDefaultEffort>(SetDefaultEffortPayload {
                        agent_id,
                        model,
                        effort: effort.clone(),
                        command_id,
                        ..Default::default()
                    })
            }
            Setting::Off(off) => self.calls.call::<calls::SetAgentOff>(SetAgentOffPayload {
                agent_id,
                off: *off,
                command_id,
                ..Default::default()
            }),
            Setting::Blocked(blocked) => {
                self.calls
                    .call::<calls::SetModelBlocked>(SetModelBlockedPayload {
                        agent_id,
                        model,
                        blocked: *blocked,
                        command_id,
                        ..Default::default()
                    })
            }
        }
    }

    /// Writes what the person wants of one model's setting; once it is answered, a later change is written next.
    fn write(&self, key: String, change: Rc<RefCell<Change>>) {
        let (count, sent) = {
            let mut now = change.borrow_mut();
            now.writing = true;
            (now.count, now.wanted.clone())
        };
        let sending = self.send(&change.borrow());
        let models = self.clone();
        self.spawn(
            async move {
                let taken = sending.await.is_ok();
                models.answered(key, change, count, sent, taken);
            }
            .boxed_local(),
        );
    }

    fn answered(
        &self,
        key: String,
        change: Rc<RefCell<Change>>,
        count: u64,
        sent: Setting,
        taken: bool,
    ) {
        change.borrow_mut().writing = false;
        let current = self
            .store
            .borrow()
            .changes
            .get(&key)
            .is_some_and(|now| Rc::ptr_eq(now, &change));
        if !current {
            return;
        }
        let begun = self.store.borrow().begun;
        if taken {
            change.borrow_mut().taken = Some((sent, begun));
        }
        // Changed again while this was on its way: that one is written now, and it says how it ends.
        if change.borrow().count != count {
            return self.write(key, change);
        }
        if taken {
            change.borrow_mut().after = Some(begun);
        } else {
            let taken_before = change.borrow().taken.clone();
            match taken_before {
                None => {
                    // Not taken, nor any before it: shown as last read.
                    self.store.borrow_mut().changes.shift_remove(&key);
                    self.show();
                }
                Some((setting, after)) => {
                    // Not taken, but an earlier one was: that shows, until a read begun after it says, never a read from
                    // before it.
                    {
                        let mut change = change.borrow_mut();
                        change.wanted = setting;
                        change.after = Some(after);
                    }
                    self.show();
                }
            }
        }
        // Either way the runtime's word is read afresh.
        self.read(true);
        if !taken {
            let failed = change.borrow().failed.clone();
            failed();
        }
    }

    /// Shows a change to one model's setting at once, in every picker, then writes it; `failed` is told if it isn't taken
    /// and was taken back.
    fn change(&self, agent_id: &str, model: &str, wanted: Setting, failed: Rc<dyn Fn()>) {
        let key = key_of(agent_id, model, wanted.kind());
        let now = self.store.borrow().changes.get(&key).cloned();
        if let Some(now) = now {
            // A later change speaks for this model from here.
            let writing = {
                let mut now = now.borrow_mut();
                now.wanted = wanted;
                now.count += 1;
                now.after = None;
                now.failed = failed;
                now.writing
            };
            self.show();
            if !writing {
                self.write(key, now);
            }
            return;
        }
        let made = Rc::new(RefCell::new(Change {
            agent_id: agent_id.to_owned(),
            model: model.to_owned(),
            wanted,
            count: 0,
            writing: false,
            after: None,
            taken: None,
            failed,
        }));
        self.store
            .borrow_mut()
            .changes
            .insert(key.clone(), made.clone());
        self.show();
        self.write(key, made);
    }

    /// Reads the models ahead, as the window opens, so the first picker shows them.
    pub fn read_ahead(&self) {
        self.read(false);
    }

    /// Reads the models again, after something that may change them, such as an agent found signed in or newly installed.
    pub fn read_again(&self) {
        let reads = {
            let store = self.store.borrow();
            store.reading || store.read.is_some() || !store.listeners.is_empty()
        };
        if reads {
            self.read(true);
        }
    }

    /// Sets the person's default effort for one of an agent's models: every picker shows it at once, and takes it back,
    /// telling `failed`, if it isn't set.
    pub fn set_default_effort(
        &self,
        agent_id: &str,
        model: &str,
        effort: &str,
        failed: impl Fn() + 'static,
    ) {
        self.change(
            agent_id,
            model,
            Setting::Effort(effort.to_owned()),
            Rc::new(failed),
        );
    }

    /// Switches one of an agent's models off, or on again: every picker and plan leaves it out or offers it at once, and
    /// takes it back, telling `failed`, if it isn't switched.
    pub fn set_model_blocked(
        &self,
        agent_id: &str,
        model: &str,
        blocked: bool,
        failed: impl Fn() + 'static,
    ) {
        self.change(agent_id, model, Setting::Blocked(blocked), Rc::new(failed));
    }

    /// Turns an agent off as a whole, or on again: every picker leaves its models out or offers them at once, and the
    /// switch goes back, telling `failed`, if the runtime doesn't take it. Its models' own switches stay as they were.
    pub fn set_agent_off(&self, agent_id: &str, off: bool, failed: impl Fn() + 'static) {
        self.change(agent_id, WHOLE, Setting::Off(off), Rc::new(failed));
    }
}
