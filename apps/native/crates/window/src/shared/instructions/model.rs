//! The person's own instructions (docs/decisions/the-persons-setup.md, "The person's instructions"; the renderer's
//! `shared/instructions/useInstructions.ts`): those for every project, in Settings, or a project's, in its settings,
//! with every project's beside them to read. What the person writes is held here until it is saved, so a look at another
//! section loses nothing: the page holds the model, not the section. A save shows at once; where the runtime can't keep
//! it, what they wrote comes back into the field, saying why, and what is kept is read again.
//!
//! The example ARCHITECTURE.md walks through: a read beside the store (`Reads`), a press on it (`Presses`), the words a
//! refusal is said in (`Failed::words`), and its tests on a fake workspace's calls.

use std::rc::Rc;

use althar_client::reads::{Again, Read, Watch, keys};
use althar_client::{Pressed, Presses, Workspace};
use althar_contract::{Instructions, InstructionsScope, Lane, SetInstructionsPayload, calls};

use crate::model::{Scope, State};

/// How long the person's instructions may be, in characters (the contract's `INSTRUCTIONS_LENGTH`).
pub const INSTRUCTIONS_LENGTH: usize = 4_000;

/// What the person is writing, and why the last save didn't hold.
#[derive(Clone, Debug, Default, PartialEq)]
struct Writing {
    draft: Option<String>,
    failed: Option<String>,
}

/// The person's instructions for every project, or, where a project is named, that project's.
pub struct InstructionsModel {
    workspace: Rc<Workspace>,
    project_id: Option<String>,
    read: Read<Vec<Instructions>>,
    /// None where the workspace can't be asked for them, being of an older release.
    sets: Option<Watch<Vec<Instructions>>>,
    writing: State<Writing>,
    /// Saves change one set: only the latest that fails comes back.
    presses: Presses,
}

/// Their words as the runtime keeps them, so what is shown at once is what it will keep.
pub fn said(body: &str) -> String {
    body.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
}

impl InstructionsModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: Option<String>,
        scope: &Scope,
        shown: bool,
    ) -> InstructionsModel {
        let read = keys::instructions(project_id.as_deref());
        let told = scope.clone();
        let sets = workspace
            .calls()
            .can_call(<calls::GetInstructions as althar_contract::Call>::RULES.tag)
            .then(|| {
                workspace
                    .reads()
                    .watch(&read, shown, move || told.changed())
            });
        InstructionsModel {
            workspace,
            project_id,
            read,
            sets,
            writing: State::new(Writing::default(), scope),
            presses: Presses::latest(),
        }
    }

    fn scope(&self) -> InstructionsScope {
        match self.project_id {
            None => InstructionsScope::Everywhere,
            Some(_) => InstructionsScope::Project,
        }
    }

    fn sets(&self) -> Option<Rc<Vec<Instructions>>> {
        self.sets.as_ref()?.data()
    }

    /// Every project's, as kept; none until read.
    pub fn everywhere(&self) -> Option<String> {
        self.sets()?
            .iter()
            .find(|set| set.scope == InstructionsScope::Everywhere)
            .map(|set| set.body.clone())
    }

    /// The set changed here as kept: every project's, or the project's; none until read.
    pub fn kept(&self) -> Option<String> {
        let sets = self.sets()?;
        let scope = self.scope();
        Some(
            sets.iter()
                .find(|set| set.scope == scope)
                .map(|set| set.body.clone())
                .unwrap_or_default(),
        )
    }

    /// What is in the field: what the person is writing, or what is kept.
    pub fn value(&self) -> String {
        self.writing
            .get()
            .draft
            .clone()
            .or_else(|| self.kept())
            .unwrap_or_default()
    }

    /// What is in the field differs from what is kept.
    pub fn changed(&self) -> bool {
        let writing = self.writing.get();
        writing
            .draft
            .as_deref()
            .is_some_and(|draft| said(draft) != said(&self.kept().unwrap_or_default()))
    }

    /// Why the last save didn't hold.
    pub fn failed(&self) -> Option<String> {
        self.writing.get().failed.clone()
    }

    pub fn write(&self, next: &str) {
        self.writing.set(Writing {
            draft: Some(next.to_owned()),
            failed: None,
        });
    }

    pub fn cancel(&self) {
        self.writing.set(Writing::default());
    }

    /// The screen shows, or is kept hidden.
    pub fn set_shown(&self, shown: bool) {
        if let Some(sets) = &self.sets {
            sets.set_shown(shown);
        }
    }

    /// Saves what is written: shown as kept at once, and the field emptied; where the runtime can't keep it, it comes
    /// back where it was written, saying why, and what is kept is read again.
    pub fn save(&self) {
        let Some(draft) = self.writing.get().draft.clone() else {
            return;
        };
        let body = said(&draft);
        let scope = self.scope();
        let reads = self.workspace.reads().clone();
        let key = self.read.key.clone();
        let writing = self.writing.clone();
        let shown_body = body.clone();
        let send = self
            .workspace
            .calls()
            .call::<calls::SetInstructions>(SetInstructionsPayload {
                body,
                command_id: althar_client::command_id(),
                project_id: self.project_id.clone(),
                ..Default::default()
            });
        let (back_reads, back_key, back_writing) =
            (reads.clone(), key.clone(), self.writing.clone());
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    reads.set::<Vec<Instructions>>(&key, |was| {
                        let was = was?;
                        Some(
                            was.iter()
                                .map(|set| {
                                    let mut set = set.clone();
                                    if set.scope == scope {
                                        set.body = shown_body.clone();
                                    }
                                    set
                                })
                                .collect(),
                        )
                    });
                    writing.set(Writing::default());
                },
                send,
                move |failed, _| {
                    // What they wrote, back where they wrote it, and what is kept read again. Written on since, it is
                    // what they have now, which began from this.
                    back_writing.update(|writing| {
                        writing.draft.get_or_insert(draft);
                        writing.failed = Some(failed.words());
                    });
                    back_reads.invalidate(&back_key, Again::Shown, Lane::Immediate);
                },
            ),
        );
    }
}
