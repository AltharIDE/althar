//! The project's Run, beside its header's ⋯ (`features/runs`): each run's card in the coordinator's thread.

use std::rc::Rc;

use althar_client::{Failed, Workspace};
use althar_contract::{BoardSnapshot, CoordinatorSnapshot};
use futures_lite::future::BoxedLocal;

use super::room::{ProjectRoom, RunRef};
use crate::features::runs::dialogs_view::{OnAsk, RunDialog, RunDialogs};
use crate::features::runs::model::RunsModel;
use crate::features::runs::places::BranchChoice;
use crate::features::runs::running::{Have, Running, RunsFor};
use crate::features::runs::running_view::{OnTerminal, RunsView};
use crate::model::{Scope, State};
use crate::state::Saved;
use crate::views::{Goes, Going};

/// Runs of the project, on its room.
struct ProjectRuns(ProjectRoom);

impl RunsFor for ProjectRuns {
    fn run(&self, runnable_id: &str, task_id: Option<&str>) -> BoxedLocal<bool> {
        self.0
            .run_project(task_id, Some(runnable_id), &RunRef::default())
    }

    fn run_ref(
        &self,
        runnable_id: &str,
        at: &BranchChoice,
    ) -> Option<BoxedLocal<Result<(), Failed>>> {
        let mut to = RunRef {
            repository: at.repository().map(str::to_owned),
            ..RunRef::default()
        };
        match at {
            BranchChoice::Pull { number, .. } => to.pull_request = Some(number.to_string()),
            BranchChoice::Branch { branch, .. } => to.branch = Some(branch.clone()),
        }
        Some(self.0.run_ref(runnable_id, &to))
    }

    fn runs_refs(&self) -> bool {
        true
    }

    fn stop(&self, launch_id: &str) {
        self.0.stop_launch(launch_id);
    }

    fn clear(&self, launch_id: &str) {
        self.0.clear_launch(launch_id);
    }
}

/// Where the project's Run leads.
pub struct RunsLead {
    /// Asks the coordinator to work out what it runs.
    pub on_ask: OnAsk,
    pub on_terminal: OnTerminal,
}

/// The project's Run.
pub fn runs_of(
    room: ProjectRoom,
    workspace: &Rc<Workspace>,
    project_id: &str,
    saved: &Saved,
    goes: Goes,
    leads: RunsLead,
    scope: &Scope,
) -> RunsView {
    let does = Rc::new(ProjectRuns(room));
    RunsView {
        running: Running::new(workspace.clone(), saved, project_id, None, does, scope),
        dialogs: RunDialogs {
            opened: Rc::default(),
            model: RunsModel::new(workspace.clone(), project_id, scope),
            showing: State::new(None, scope),
            on_ask: leads.on_ask,
            after_edit: Some(RunDialog::List),
        },
        on_connect: Some(Rc::new(move |_, cx| {
            goes.tell(Going::OpenSettings(Some("connections".into())), cx);
        })),
        on_terminal: leads.on_terminal,
    }
}

/// What the project has of runs now. Its tasks run in their worktrees: those under way with a branch, not a review,
/// which runs nothing of what it reads, nor an artifact's chat, which draws.
pub fn have_of(
    project: &str,
    head: &CoordinatorSnapshot,
    board: Option<&BoardSnapshot>,
    now: &str,
) -> Have {
    let tasks = board.map(|board| {
        let works = board.tasks.iter().filter(|task| {
            task.settled_at.is_none()
                && task.branch.is_some()
                && task.reviewing.is_none()
                && task.artifact.is_none()
        });
        works
            .map(|task| (task.task_id.clone(), task.title.clone()))
            .collect()
    });
    Have {
        project: project.to_owned(),
        runnables: head.runnables.clone(),
        launches: head.launches.clone(),
        tasks,
        now: now.to_owned(),
    }
}
