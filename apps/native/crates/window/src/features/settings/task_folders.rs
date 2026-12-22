//! Finished tasks' folders, as Work on this computer shows them (ADR-056, `useTaskFolders.ts`): when they go, the disk
//! they are on, those Clean up takes and those held back, each with why. A new choice of when shows at once; one the
//! runtime can't keep reads again, and says so, as the other settings do. Clean up and Remove say what they freed,
//! measured after, until the next change. Remove sends what the person was told holds the folder: where more would be
//! lost now, or something runs from it, the runtime's words say so, and the list reads again.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AppSettings, CleanUpFoldersPayload, ErrorCode, FinishedFolder, FolderWait, FoldersFreed, Lane,
    RemoveTaskFolderPayload, SetFolderWaitPayload, TaskFolders, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};

use crate::data::setting::Setting;
use crate::model::{Scope, State};
use crate::shared::computers::polled::Again;

/// What a Clean up is, among what is being removed: else a folder, by its task.
pub const CLEAN: &str = "clean";

/// How often they are read again while they are measured, in milliseconds.
const MEASURING: u64 = 1_500;

#[derive(Clone, Debug, Default, PartialEq)]
struct Doing {
    /// What the last Clean up or Remove freed, in bytes.
    freed: Option<f64>,
    busy: Option<String>,
    /// What went wrong, in words.
    error: Option<String>,
}

pub struct TaskFoldersModel {
    workspace: Rc<Workspace>,
    /// When they go, among Althar's settings.
    wait: Setting,
    /// None where the workspace doesn't list them to this window: only when they go is known.
    folders: Option<Watch<TaskFolders>>,
    doing: State<Doing>,
    measuring: Again,
    shown: Cell<bool>,
}

impl TaskFoldersModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<TaskFoldersModel> {
        let lists = workspace.calls().can_call("GetTaskFolders");
        let told = scope.clone();
        let folders = lists.then(|| {
            workspace
                .reads()
                .watch(&keys::folders(), true, move || told.changed())
        });
        Rc::new(TaskFoldersModel {
            wait: Setting::new(workspace.clone(), scope, true),
            folders,
            doing: State::new(Doing::default(), scope),
            measuring: Again::new(MEASURING, scope),
            shown: Cell::new(true),
            workspace,
        })
    }

    /// Read again until all of them are measured, while they show: the section draws.
    pub fn look(&self) {
        let measuring = self.folders().is_some_and(|folders| folders.measuring);
        let workspace = self.workspace.clone();
        self.measuring.set(measuring && self.shown.get(), move || {
            (workspace.reads()).refetch(&keys::folders().key, Lane::Background);
        });
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.look();
        self.wait.set_shown(shown);
        if let Some(folders) = &self.folders {
            folders.set_shown(shown);
        }
    }

    /// When they go; none until both the settings and, where it lists them, the folders are read.
    pub fn wait(&self) -> Option<FolderWait> {
        let settings = self.wait.settings()?;
        if (self.folders.as_ref()).is_some_and(|folders| folders.data().is_none()) {
            return None;
        }
        Some(settings.folder_wait)
    }

    /// The folders as read; none where the workspace doesn't list them to this window.
    pub fn folders(&self) -> Option<Rc<TaskFolders>> {
        self.folders.as_ref()?.data()
    }

    pub fn freed(&self) -> Option<f64> {
        self.doing.read(|doing| doing.freed)
    }

    /// What is being removed: [`CLEAN`], or one folder by its task's id.
    pub fn busy(&self) -> Option<String> {
        self.doing.read(|doing| doing.busy.clone())
    }

    pub fn error(&self) -> Option<String> {
        let unkept = || {
            let failed = words().app.settings.task_folders.wait_failed;
            self.wait.failed().then(|| failed.to_owned())
        };
        self.doing.read(|doing| doing.error.clone()).or_else(unkept)
    }

    /// Whether this window may remove them: not one whose workspace leaves removing folders, and what they hold, to the
    /// person at it.
    pub fn removes(&self) -> bool {
        let calls = self.workspace.calls();
        self.folders.is_some()
            && calls.can_call("RemoveTaskFolder")
            && calls.can_call("CleanUpFolders")
    }

    fn read_again(workspace: &Workspace) {
        (workspace.reads()).refetch(&keys::folders().key, Lane::Immediate);
    }

    pub fn set_wait(&self, wait: FolderWait) {
        self.doing.update_if(|doing| doing.error.take().is_some());
        let sent = self
            .workspace
            .calls()
            .call::<calls::SetFolderWait>(SetFolderWaitPayload {
                command_id: command_id(),
                wait,
                extra: Default::default(),
            });
        let workspace = self.workspace.clone();
        self.wait.change(
            move |was| AppSettings {
                folder_wait: wait,
                ..was.clone()
            },
            async move { sent.await.map(|_| ()) }.boxed_local(),
            Some(Box::new(move || TaskFoldersModel::read_again(&workspace))),
        );
    }

    /// Runs a removal, its button busy from the press: the folders go once the runtime has removed them and they are
    /// read again.
    fn removing(&self, doing: &str, removed: BoxedLocal<Result<FoldersFreed, Failed>>) {
        self.doing.update(|state| {
            state.busy = Some(doing.to_owned());
            state.error = None;
        });
        let (state, workspace) = (self.doing.clone(), self.workspace.clone());
        self.doing.scope().detach(async move {
            let done = removed.await;
            let t = words().app.settings.task_folders;
            state.update(|state| {
                state.busy = None;
                match done {
                    Ok(done) => {
                        state.freed = Some(state.freed.unwrap_or_default() + done.freed.get());
                        state.error = (done.failed > 0).then(|| t.some_failed(done.failed as f64));
                    }
                    Err(failed) => {
                        // Said by the runtime, where more would be lost now or something runs from it.
                        let told = matches!(
                            failed.error().code,
                            Some(ErrorCode::ChangedSinceSeen(_) | ErrorCode::TaskRefused(_))
                        );
                        state.error = Some(if told {
                            failed.words()
                        } else {
                            t.failed.to_owned()
                        });
                    }
                }
            });
            TaskFoldersModel::read_again(&workspace);
        });
    }

    pub fn clean_up(&self) {
        let removed = self
            .workspace
            .calls()
            .call::<calls::CleanUpFolders>(CleanUpFoldersPayload {
                command_id: command_id(),
                extra: Default::default(),
            });
        self.removing(CLEAN, removed);
    }

    fn folder(&self, task_id: &str) -> Option<FinishedFolder> {
        let folders = self.folders()?;
        (folders.folders.iter())
            .find(|one| one.task_id == task_id)
            .cloned()
    }

    /// Removes one, by its task, as the person was told it is held.
    pub fn remove(&self, task_id: &str) {
        let removed =
            self.workspace
                .calls()
                .call::<calls::RemoveTaskFolder>(RemoveTaskFolderPayload {
                    command_id: command_id(),
                    task_id: task_id.to_owned(),
                    seen: self.folder(task_id).and_then(|folder| folder.held),
                    extra: Default::default(),
                });
        self.removing(task_id, removed);
    }

    /// The thread of a folder's task, to open it.
    pub fn thread_of(&self, task_id: &str) -> Option<String> {
        self.folder(task_id).map(|folder| folder.thread_id)
    }
}
