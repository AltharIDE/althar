//! A project's Talk room (`useProject`): the project as it is listed, and the coordinator's conversation, as every
//! thread with a composer has it (`shared::conversation`: its thread's head, what the person says to the coordinator,
//! and the agent it runs on). What is the room's own beyond that (changing, holding or starting a plan before it starts
//! on its own, clearing the thread's view, the project's runs) is made of the conversation's presses as it is ported.

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{CoordinatorSnapshot, ProjectList, ProjectSummary};

use super::rooms::{Room, is_home};
use crate::model::Scope;
use crate::shared::conversation::{Conversation, ConversationOf};

pub struct ProjectModel {
    workspace: Rc<Workspace>,
    project_id: String,
    projects: Watch<ProjectList>,
    /// The coordinator's thread: its head, and what the person does in it.
    conversation: Conversation<CoordinatorSnapshot>,
    shown: bool,
}

impl ProjectModel {
    /// A project of `workspace`, hidden until it is shown.
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> ProjectModel {
        let told = scope.clone();
        ProjectModel {
            projects: workspace
                .reads()
                .watch(&keys::projects(), false, move || told.changed()),
            conversation: Conversation::new(
                workspace.clone(),
                ConversationOf {
                    head: keys::coordinator(project_id),
                    thread_id: None,
                    // A pick before the coordinator runs is what it starts on, said with the first message.
                    pick_starts: false,
                },
                scope,
                false,
            ),
            workspace,
            project_id: project_id.to_owned(),
            shown: false,
        }
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// It shows, or no longer does: kept hidden, its reads go behind everything else.
    pub fn set_shown(&mut self, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.projects.set_shown(shown);
        self.conversation.set_shown(shown);
    }

    /// The project as it is listed; none before the projects are read, or once it is gone.
    pub fn project(&self) -> Option<ProjectSummary> {
        self.projects
            .data()?
            .projects
            .iter()
            .find(|project| project.id == self.project_id)
            .cloned()
    }

    /// Its name, as the store's project says it before the projects are read.
    pub fn name(&self) -> Option<String> {
        self.project().map(|project| project.name).or_else(|| {
            let snapshot = self.workspace.synced().snapshot();
            let project = snapshot.projects.get(&self.project_id)?;
            let name = project.field("project")?.get("name")?.as_str()?;
            Some(name.to_owned())
        })
    }

    /// The coordinator's conversation.
    pub fn conversation(&self) -> &Conversation<CoordinatorSnapshot> {
        &self.conversation
    }

    /// The coordinator's thread, as its head says it, or as the store's project names it before the head is read.
    pub fn coordinator_thread_id(&self) -> Option<String> {
        self.conversation.thread_id().or_else(|| {
            let snapshot = self.workspace.synced().snapshot();
            let project = snapshot.projects.get(&self.project_id)?;
            project.coordinator_thread_id().map(str::to_owned)
        })
    }

    /// What went wrong in the conversation, else why the projects couldn't be read.
    pub fn error(&self) -> Option<String> {
        self.conversation
            .error()
            .or_else(|| self.projects.failed().map(|failed| failed.words()))
    }

    /// What its page says over its panes, in `room`: why the projects couldn't be read, on its home. What failed in the
    /// conversation is said over its composer, beside the board or under it, and nowhere else.
    pub fn said_over(&self, room: Room) -> Option<String> {
        self.error()
            .filter(|_| is_home(room) && self.conversation.error().is_none())
    }
}
