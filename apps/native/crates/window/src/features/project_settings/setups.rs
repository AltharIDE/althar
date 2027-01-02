//! Each repository's setup as the person changes it in Running (the renderer's `useSetups.ts`): shown at once, kept by the
//! runtime, and the repositories read again either way, so one that didn't hold goes back as it was, and says why.
//!
//! Each change sends the whole setup, so they go one after another, never side by side: an older one landing late would
//! undo a newer. Until the last of a repository's is kept and read back, the newest is what shows, whatever a read in
//! between says; and it shows the moment it is made, so the next change, to the other lines, is built on it.

use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Workspace, command_id};
use althar_contract::{KeptSetup, KeptSetupBy, Lane, RepositorySetup, SetRepositoryPayload, calls};

use crate::data::in_turn::InTurn;
use crate::model::{Scope, State};

/// The lines of a setup, as the person has them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub copy: Vec<String>,
    pub commands: Vec<String>,
    pub teardown: Vec<String>,
}

struct Pending {
    setup: Option<KeptSetup>,
    /// Which of its changes it is: only the last reads back.
    turn: u64,
}

#[derive(Default)]
struct Held {
    pending: HashMap<String, Pending>,
    failed: Option<String>,
}

/// A project's, kept by its settings while the project is open.
#[derive(Clone)]
pub struct SetupsModel {
    workspace: Rc<Workspace>,
    project_id: String,
    held: State<Held>,
    queue: InTurn,
}

impl SetupsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> SetupsModel {
        SetupsModel {
            held: State::new(Held::default(), scope),
            queue: InTurn::new(scope),
            project_id: project_id.to_owned(),
            workspace,
        }
    }

    /// The setup to show for a repository: the person's newest change while it is on its way, else the one kept.
    pub fn shown(&self, repository_id: &str, kept: Option<&KeptSetup>) -> Option<KeptSetup> {
        self.held
            .read(|held| match held.pending.get(repository_id) {
                Some(pending) => pending.setup.clone(),
                None => kept.cloned(),
            })
    }

    /// Why the last change didn't hold.
    pub fn failed(&self) -> Option<String> {
        self.held.read(|held| held.failed.clone())
    }

    /// Keeps the person's edit of a repository's setup, or with none clears it for a lead to record again.
    pub fn change(&self, repository_id: &str, lines: Option<Lines>) {
        let turn = self.held.update(|held| {
            held.failed = None;
            let turn = held
                .pending
                .get(repository_id)
                .map_or(1, |before| before.turn + 1);
            let setup = lines.clone().map(|lines| KeptSetup {
                by: KeptSetupBy::Person,
                commands: lines.commands,
                copy: lines.copy,
                teardown: Some(lines.teardown),
                extra: Default::default(),
            });
            held.pending
                .insert(repository_id.to_owned(), Pending { setup, turn });
            turn
        });
        let (workspace, held) = (self.workspace.clone(), self.held.clone());
        let (project_id, id) = (self.project_id.clone(), repository_id.to_owned());
        self.queue.then(move || async move {
            let kept = workspace
                .calls()
                .call::<calls::SetRepository>(SetRepositoryPayload {
                    command_id: command_id(),
                    project_id: project_id.clone(),
                    repository_id: id.clone(),
                    setup: Some(lines.map(|lines| RepositorySetup {
                        commands: lines.commands,
                        copy: lines.copy,
                        teardown: Some(lines.teardown),
                        extra: Default::default(),
                    })),
                    ..Default::default()
                })
                .await;
            if let Err(failure) = kept {
                held.update(|held| held.failed = Some(failure.words()));
            }
            let last = || {
                held.read(|held| {
                    held.pending
                        .get(&id)
                        .is_some_and(|pending| pending.turn == turn)
                })
            };
            if !last() {
                return;
            }
            let read = keys::repositories(&project_id);
            // One under way may have begun before the last was kept, and would show the setup without it.
            let _ = (workspace.reads().fetch_since(&read, Lane::Immediate)).await;
            if last() {
                held.update(|held| held.pending.remove(&id));
            }
        });
    }
}
