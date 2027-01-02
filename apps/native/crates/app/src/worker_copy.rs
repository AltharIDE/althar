//! A task's files copied from its worker to a folder the person picks here (Electron's `main/workspaces/workerSnapshot.ts`):
//! read through the connection of the window's own workspace, laid out by `althar_shell::workspaces::worker_snapshot`, and
//! shown in the file manager. Where the worker can't give them now, the workspace's own copy is offered, as of its last
//! checkpoint. The places the workspace names never reach the picker or the file manager.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use althar_client::Calls;
use althar_contract::{
    ErrorCode, PrepareWorkerSnapshotPayload, ReadWorkerSnapshotChunkPayload,
    ReleaseWorkerSnapshotPayload, WorkerSnapshot, WorkerSnapshotChunk, WorkerSnapshotSource, calls,
};
use althar_shell::workspaces::run::Cancel;
use althar_shell::workspaces::worker_snapshot::install_worker_snapshot;
use althar_window::host::WorkerCopies;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt as _, or};
use gpui_kit::{AsyncApp, PathPromptOptions, PromptButton, PromptLevel};

use crate::here::show_in_folder;
use crate::window_host::{a_folder, picking};

thread_local! {
    /// The tasks whose files are being copied, by their ids.
    static COPYING: RefCell<HashSet<String>> = RefCell::default();
}

/// How long the workspace has to let go of what it prepared.
const RELEASES_WITHIN: Duration = Duration::from_secs(3);

/// A chunk asked of the workspace by the thread that writes the copy, and where its answer goes.
type Wanted = (
    ReadWorkerSnapshotChunkPayload,
    mpsc::Sender<Result<WorkerSnapshotChunk, String>>,
);

pub struct AppWorkerCopies {
    pub cx: AsyncApp,
}

/// Calls the copying off once nothing waits on it, as the window that asked closes.
struct WhenDropped(Cancel);

impl Drop for WhenDropped {
    fn drop(&mut self) {
        self.0.cancel("The window that asked has closed.");
    }
}

/// A dialog of the system's over the window in front: which button the person pressed.
pub(crate) async fn asked(
    level: PromptLevel,
    message: &str,
    detail: &str,
    buttons: &[PromptButton],
    cx: &mut AsyncApp,
) -> Option<usize> {
    let prompt = cx.update(|cx| {
        let window = (cx.active_window()).or_else(|| cx.windows().first().copied())?;
        window
            .update(cx, |_, window, cx| {
                window.prompt(level, message, Some(detail), buttons, cx)
            })
            .ok()
    })?;
    prompt.await.ok()
}

/// What the workspace prepares of the task's files: its worker's, or, where the worker can't give them and the person
/// says so, its own copy. None where they don't.
async fn prepared(
    calls: &Calls,
    asks: PrepareWorkerSnapshotPayload,
    cx: &mut AsyncApp,
) -> Result<Option<WorkerSnapshot>, String> {
    let fresh = calls.call::<calls::PrepareWorkerSnapshot>(asks.clone());
    let failed = match fresh.await {
        Ok(snapshot) => return Ok(Some(snapshot)),
        Err(failed) => failed,
    };
    // The worker away with the task's folder open, or gone before its last changes came back.
    let Some(ErrorCode::FolderSnapshotRefused(_)) = &failed.error().code else {
        return Err(failed.words());
    };
    let said = words().main.app.worker_snapshot;
    // Cancel first: the first button is the one Enter presses.
    let buttons = [
        PromptButton::cancel(said.cancel),
        PromptButton::new(said.home_copy),
    ];
    let message = format!("{}\n\n{}", said.workspace_copy_title, failed.words());
    let detail = said.workspace_copy_detail;
    if asked(PromptLevel::Info, &message, detail, &buttons, cx).await != Some(1) {
        return Ok(None);
    }
    let own = calls.call::<calls::PrepareWorkerSnapshot>(PrepareWorkerSnapshotPayload {
        source: WorkerSnapshotSource::HomeCopy,
        ..asks
    });
    own.await.map(Some).map_err(|failed| failed.words())
}

/// The snapshot copied into `folder`, on a thread of its own, each chunk it wants read through `calls`: where it is.
async fn copied(
    calls: &Calls,
    snapshot: WorkerSnapshot,
    folder: PathBuf,
) -> Result<PathBuf, String> {
    let cancel = Cancel::new();
    let _off = WhenDropped(cancel.clone());
    let (want, wanted) = async_channel::unbounded::<Wanted>();
    let (tell, told) = async_channel::bounded(1);
    let writing = std::thread::Builder::new().name("althar-worker-copy".into());
    writing
        .spawn(move || {
            let gone = || "The window that asked has closed.".to_owned();
            let mut read = |asked: ReadWorkerSnapshotChunkPayload| {
                let (answer, answered) = mpsc::channel();
                want.send_blocking((asked, answer)).map_err(|_| gone())?;
                answered.recv().map_err(|_| gone())?
            };
            let path = install_worker_snapshot(&snapshot, &folder, &mut read, &cancel);
            let _ = tell.send_blocking(path);
        })
        .map_err(|error| error.to_string())?;
    // Ends as the thread does, which holds the other end.
    while let Ok((asked, answer)) = wanted.recv().await {
        let read = calls.call::<calls::ReadWorkerSnapshotChunk>(asked).await;
        let _ = answer.send(read.map_err(|failed| failed.words()));
    }
    told.recv().await.map_err(|error| error.to_string())?
}

async fn save(calls: Calls, asks: PrepareWorkerSnapshotPayload, cx: &mut AsyncApp) {
    let said = words().main.app.worker_snapshot;
    let Some(folder) = picking(
        PathPromptOptions {
            title: Some(said.title.into()),
            message: Some(said.message.into()),
            prompt: Some(said.copy_here.into()),
            ..a_folder()
        },
        cx,
    )
    .await
    .into_iter()
    .next() else {
        return;
    };
    let path = match prepared(&calls, asks, cx).await {
        Ok(None) => return,
        Ok(Some(snapshot)) => {
            let id = snapshot.id.clone();
            let path = copied(&calls, snapshot, folder).await;
            let release =
                calls.call::<calls::ReleaseWorkerSnapshot>(ReleaseWorkerSnapshotPayload {
                    id,
                    ..Default::default()
                });
            let late = cx.background_executor().timer(RELEASES_WITHIN);
            or(async { drop(release.await) }, late).await;
            path
        }
        Err(why) => Err(why),
    };
    match path {
        Ok(path) => show_in_folder(Path::new(&path)),
        Err(why) => {
            eprintln!("a worker's files weren't copied: {why}");
            let buttons = [PromptButton::ok(words().main.app.updates.ok)];
            let (failed, detail) = (said.failed, said.failed_detail);
            asked(PromptLevel::Critical, failed, detail, &buttons, cx).await;
        }
    }
}

impl WorkerCopies for AppWorkerCopies {
    fn save(&self, calls: Calls, project_id: &str, task_id: &str) -> BoxedLocal<()> {
        let asks = PrepareWorkerSnapshotPayload {
            project_id: project_id.to_owned(),
            task_id: task_id.to_owned(),
            source: WorkerSnapshotSource::Worker,
            extra: Default::default(),
        };
        let mut cx = self.cx.clone();
        async move {
            let of = asks.task_id.clone();
            // One at a time of a task: its tab closed and opened again doesn't know of the one under way.
            if !COPYING.with_borrow_mut(|going| going.insert(of.clone())) {
                return;
            }
            save(calls, asks, &mut cx).await;
            COPYING.with_borrow_mut(|going| going.remove(&of));
        }
        .boxed_local()
    }
}
