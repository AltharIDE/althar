//! A bringing in the runtime never got, said in the project's conversation as the runtime says what it got and couldn't
//! bring in (`not_brought_in`; the renderer's `features/elsewhere/UnsentBringIn.tsx`): what was picked, by name, why it
//! didn't go, and Try again. Gone through, the line goes; the runtime says from then on what didn't come in.
//!
//! Not ported: the kit's `NotBroughtIn` it draws on.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::{Workspace, command_id};
use althar_contract::{BringInPayload, calls};
use althar_words::words;

use super::unsent::{Unsent, UnsentBringIns};
use crate::model::Scope;

pub struct UnsentBringIn {
    workspace: Rc<Workspace>,
    unsent: UnsentBringIns,
    scope: Scope,
    project_id: String,
    trying: Rc<Cell<bool>>,
    listening: u64,
}

impl UnsentBringIn {
    pub fn new(
        workspace: Rc<Workspace>,
        unsent: UnsentBringIns,
        project_id: &str,
        scope: &Scope,
    ) -> UnsentBringIn {
        let told = scope.clone();
        let listening = unsent.listen(move || told.changed());
        UnsentBringIn {
            workspace,
            unsent,
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            trying: Rc::new(Cell::new(false)),
            listening,
        }
    }

    /// What is kept for the project; none says nothing.
    pub fn kept(&self) -> Option<Unsent> {
        self.unsent.of(&self.project_id)
    }

    pub fn title(&self) -> &'static str {
        words().app.connections.unsent_bring_in.title
    }

    pub fn trying(&self) -> bool {
        self.trying.get()
    }

    /// Why it didn't go, until another try is under way.
    pub fn error(&self) -> Option<String> {
        if self.trying.get() {
            return None;
        }
        self.kept().map(|kept| kept.why)
    }

    pub fn try_again(&self) {
        let Some(kept) = self.kept() else { return };
        self.trying.set(true);
        self.scope.changed();
        let send = self
            .workspace
            .calls()
            .call::<calls::BringIn>(BringInPayload {
                command_id: command_id(),
                conversations: kept.conversations.clone(),
                project_id: self.project_id.clone(),
                setups: kept.setups.clone(),
                steps: Vec::new(),
                worktrees: kept.worktrees.clone(),
                ..Default::default()
            });
        let (trying, unsent, scope, project_id) = (
            self.trying.clone(),
            self.unsent.clone(),
            self.scope.clone(),
            self.project_id.clone(),
        );
        self.scope.detach(async move {
            match send.await {
                Ok(_) => {
                    trying.set(false);
                    unsent.drop_of(&project_id);
                }
                // Not gone through again: Try again stands, with why.
                Err(failed) => {
                    trying.set(false);
                    unsent.keep(Unsent {
                        why: failed.words(),
                        ..kept
                    });
                }
            }
            scope.changed();
        });
    }
}

impl Drop for UnsentBringIn {
    fn drop(&mut self) {
        self.unsent.unlisten(self.listening);
    }
}
