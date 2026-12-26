//! What other tools left, for a project's welcome step or a new project's tab (the renderer's
//! `features/elsewhere/useElsewhere.ts`): read once as it opens (by the project, or by the folders chosen before it is
//! made), picked on the tiles, and brought in by the project once it is made. Nothing is taken at first: a press takes
//! a whole tool. Bringing in goes out at once and the window moves on; the board shows what came in as it comes, and the
//! project's conversation what didn't, with Try again.
//!
//! The reads are calls (`LookElsewhere`), not reads of the cache: it is read once for where it looks, and again only
//! where that changes (`look_at`).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use althar_client::{Workspace, command_id};
use althar_contract::{
    BringInPayload, BroughtIn, Elsewhere, LookElsewherePayload, PlanStep, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;

use super::tiles::{Picks, Tile, name_of, picked, picks_of, tiles_of};
use super::unsent::{Unsent, UnsentBringIns};
use crate::model::{Scope, State, Task};

/// Where to look: a project made, or the grants of the folders chosen for one.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Project(String),
    Grants(Vec<String>),
}

impl At {
    /// What stands for where it looks, so it is read again only where it changes.
    fn where_(&self) -> String {
        match self {
            At::Project(id) => format!("project:{id}"),
            At::Grants(grants) => format!("grants:{}", grants.join("\n")),
        }
    }
}

/// Several reads (a new project's folders), as one: what two of them found is found once.
pub fn merged(all: &[Elsewhere]) -> Elsewhere {
    fn once<A: Clone>(items: impl Iterator<Item = A>, key: impl Fn(&A) -> String) -> Vec<A> {
        let mut seen: Vec<(String, A)> = Vec::new();
        for one in items {
            let at = key(&one);
            // As a `Map` does: the later takes the place of the earlier, which keeps its position.
            match seen.iter_mut().find(|(was, _)| *was == at) {
                Some(slot) => slot.1 = one,
                None => seen.push((at, one)),
            }
        }
        seen.into_iter().map(|(_, one)| one).collect()
    }
    Elsewhere {
        worktrees: once(all.iter().flat_map(|one| one.worktrees.clone()), |one| {
            one.key.clone()
        }),
        setups: once(all.iter().flat_map(|one| one.setups.clone()), |one| {
            one.key.clone()
        }),
        conversations: once(
            all.iter().flat_map(|one| one.conversations.clone()),
            |one| one.key.clone(),
        ),
        ..Default::default()
    }
}

/// What was picked, by name, as the tiles showed it.
fn names_of(found: &Elsewhere, chosen: &Picks) -> Vec<String> {
    let text = words().app.connections.elsewhere;
    let mut names = Vec::new();
    names.extend(
        found
            .worktrees
            .iter()
            .filter(|one| chosen.worktrees.contains(&one.key))
            .map(|one| one.name.clone()),
    );
    names.extend(
        found
            .setups
            .iter()
            .filter(|one| chosen.setups.contains(&one.key))
            .map(|one| text.setup_for(name_of(&one.tool), &one.repository)),
    );
    names.extend(
        found
            .conversations
            .iter()
            .filter(|one| chosen.conversations.contains(&one.key))
            .map(|one| text.conversation(&one.title)),
    );
    names
}

pub struct ElsewhereModel {
    workspace: Rc<Workspace>,
    unsent: UnsentBringIns,
    scope: Scope,
    /// What was found; none while it is read, and where nothing could be.
    found: State<Option<Rc<Elsewhere>>>,
    keys: State<BTreeSet<String>>,
    at: RefCell<Option<String>>,
    reading: RefCell<Vec<Task>>,
}

impl ElsewhereModel {
    pub fn new(
        workspace: Rc<Workspace>,
        unsent: UnsentBringIns,
        at: Option<At>,
        scope: &Scope,
    ) -> ElsewhereModel {
        let model = ElsewhereModel {
            workspace,
            unsent,
            scope: scope.clone(),
            found: State::new(None, scope),
            keys: State::new(BTreeSet::new(), scope),
            at: RefCell::new(None),
            reading: RefCell::new(Vec::new()),
        };
        model.look_at(at);
        model
    }

    /// Looks where it is told, read again only where that differs from where it looked.
    pub fn look_at(&self, at: Option<At>) {
        let where_ = at.as_ref().map(At::where_);
        if *self.at.borrow() == where_ && (where_.is_some() || self.found.get().is_none()) {
            return;
        }
        *self.at.borrow_mut() = where_;
        // What was read for the place before is let go, however far it got.
        self.reading.borrow_mut().clear();
        let Some(at) = at else {
            self.found.set(None);
            return;
        };
        let payloads: Vec<LookElsewherePayload> = match at {
            At::Project(id) => vec![LookElsewherePayload {
                project_id: Some(id),
                ..Default::default()
            }],
            At::Grants(grants) => grants
                .into_iter()
                .map(|grant| LookElsewherePayload {
                    grant: Some(grant),
                    ..Default::default()
                })
                .collect(),
        };
        let slots: Rc<RefCell<Vec<Option<Elsewhere>>>> =
            Rc::new(RefCell::new(vec![None; payloads.len()]));
        if payloads.is_empty() {
            self.found.set(Some(Rc::new(merged(&[]))));
            return;
        }
        let mut tasks = Vec::new();
        for (index, payload) in payloads.into_iter().enumerate() {
            let read = self.workspace.calls().call::<calls::LookElsewhere>(payload);
            let (slots, found) = (slots.clone(), self.found.clone());
            tasks.push(self.scope.spawn(async move {
                // One that can't be read finds nothing: the others are shown all the same.
                let read = read.await.unwrap_or_default();
                slots.borrow_mut()[index] = Some(read);
                let all = slots.borrow();
                if all.iter().all(Option::is_some) {
                    let all: Vec<Elsewhere> = all.iter().flatten().cloned().collect();
                    found.set(Some(Rc::new(merged(&all))));
                }
            }));
        }
        *self.reading.borrow_mut() = tasks;
    }

    pub fn found(&self) -> Option<Rc<Elsewhere>> {
        self.found.get().clone()
    }

    pub fn tiles(&self) -> Vec<Tile> {
        self.tiles_at(althar_words::clock::now())
    }

    pub fn tiles_at(&self, now: Timestamp) -> Vec<Tile> {
        self.found()
            .map(|found| tiles_of(&found, now))
            .unwrap_or_default()
    }

    pub fn picked(&self) -> BTreeSet<String> {
        self.keys.get().clone()
    }

    /// Takes or lets go of what the tiles name.
    pub fn on_pick(&self, keys: &[&str], on: bool) {
        let Some(found) = self.found() else { return };
        self.keys.update(|now| *now = picked(&found, now, keys, on));
    }

    fn chosen(&self) -> Option<Picks> {
        let found = self.found()?;
        Some(picks_of(&found, &self.keys.get()))
    }

    /// What the main button says: what bringing in would bring, counted; none with nothing picked.
    pub fn go(&self) -> Option<String> {
        let chosen = self.chosen()?;
        words().app.connections.elsewhere.bring(
            chosen.worktrees.len() as f64,
            chosen.setups.len() as f64,
            chosen.conversations.len() as f64,
        )
    }

    /// Reads a project now, as it is made, for a step that must know before it shows whether anything was found.
    pub fn load(&self, project_id: &str) -> BoxedLocal<Rc<Elsewhere>> {
        let read = self
            .workspace
            .calls()
            .call::<calls::LookElsewhere>(LookElsewherePayload {
                project_id: Some(project_id.to_owned()),
                ..Default::default()
            });
        let found = self.found.clone();
        async move {
            let read = Rc::new(read.await.unwrap_or_default());
            found.set(Some(read.clone()));
            read
        }
        .boxed_local()
    }

    /// Brings in what was picked, into the project; nothing where nothing was. It never fails: the window has moved on
    /// by then, so what didn't come in, or a bringing in that failed as a whole, is said in the project's conversation,
    /// with Try again: by the runtime where it got it, by the window where it never did (`unsent`); none then, as where
    /// nothing was picked.
    pub fn bring(&self, project_id: &str, steps: Vec<PlanStep>) -> BoxedLocal<Option<BroughtIn>> {
        let (Some(chosen), found) = (self.chosen(), self.found()) else {
            return async { None }.boxed_local();
        };
        if chosen.count() == 0 {
            return async { None }.boxed_local();
        }
        let send = self
            .workspace
            .calls()
            .call::<calls::BringIn>(BringInPayload {
                command_id: command_id(),
                conversations: chosen.conversations.clone(),
                project_id: project_id.to_owned(),
                setups: chosen.setups.clone(),
                steps,
                worktrees: chosen.worktrees.clone(),
                ..Default::default()
            });
        let (unsent, project_id) = (self.unsent.clone(), project_id.to_owned());
        async move {
            match send.await {
                Ok(brought) => Some(brought),
                Err(failed) => {
                    // Refused before the runtime answered, so it can't say so: the window keeps it, for the
                    // project's conversation to say with Try again. What the runtime got and couldn't bring in, it
                    // says itself.
                    unsent.keep(Unsent {
                        project_id,
                        names: found.map_or_else(Vec::new, |found| names_of(&found, &chosen)),
                        worktrees: chosen.worktrees,
                        setups: chosen.setups,
                        conversations: chosen.conversations,
                        why: failed.words(),
                    });
                    None
                }
            }
        }
        .boxed_local()
    }
}
