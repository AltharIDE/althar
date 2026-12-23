//! Where new tasks' folders go, chosen in Settings (`window.althar.taskFolders`, Electron's part of `places.ts`), on the
//! shell's own keeping of it. Every look is off the window's thread, as it touches the disk; the runtime is told each
//! time the person chooses.

use std::path::Path;
use std::sync::Arc;

use althar_shell::places::task_folders::{From, Problem, Root, TaskFolders, earlier_in};
use althar_shell::runtime::{Runtime, ToRuntime};
use althar_shell::services::Services;
use althar_shell::system::open::open_external;
use althar_window::host::{PlaceTrouble, PlacedBy, TaskFolderPlace, TaskFoldersHost};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{AsyncApp, PathPromptOptions};

use crate::window_host::{a_folder, picking};

pub struct AppTaskFolders {
    pub root: Arc<Root>,
    pub services: Arc<Services>,
    pub runtime: Arc<Runtime>,
    pub cx: AsyncApp,
}

fn shown(now: TaskFolders) -> TaskFolderPlace {
    TaskFolderPlace {
        shown: now.shown,
        crumbs: now.crumbs,
        in_use: now.in_use,
        default_folder: now.default_folder,
        default_crumbs: now.default_crumbs,
        from: match now.from {
            From::Environment => PlacedBy::Environment,
            From::Setting => PlacedBy::Setting,
            From::Default => PlacedBy::Default,
            From::Sandboxed => PlacedBy::Sandboxed,
        },
        trouble: now.problem.map(|problem| match problem {
            Problem::Missing => PlaceTrouble::Missing,
            Problem::Unwritable => PlaceTrouble::Unwritable,
        }),
        free: now.free,
        earlier: now.earlier,
    }
}

impl AppTaskFolders {
    fn behind<A: Send + 'static>(
        &self,
        work: impl FnOnce(&Root, &Services, &Runtime) -> A + Send + 'static,
    ) -> BoxedLocal<A> {
        let (root, services, runtime) = (
            self.root.clone(),
            self.services.clone(),
            self.runtime.clone(),
        );
        (self.cx.background_executor())
            .spawn(async move { work(&root, &services, &runtime) })
            .boxed_local()
    }
}

/// Tells the runtime the folder chosen, and the log.
fn told(services: &Services, runtime: &Runtime, chosen: Option<&Path>) {
    let chosen = chosen.map(|chosen| chosen.to_string_lossy().into_owned());
    let said = chosen.clone().map_or(
        althar_shell::diagnostics::logs::Field::Null,
        althar_shell::diagnostics::logs::Field::Text,
    );
    services
        .log()
        .info("Task folders chosen", &[("chosen", said)]);
    runtime.post(ToRuntime::TaskRoot { chosen });
}

impl TaskFoldersHost for AppTaskFolders {
    fn read(&self) -> BoxedLocal<Result<TaskFolderPlace, String>> {
        self.behind(|root, services, _| Ok(shown(root.state(&earlier_in(services.preferences())))))
    }

    fn choose(&self) -> BoxedLocal<Result<Option<TaskFolderPlace>, String>> {
        if let Some(why) = self.root.set_outside() {
            return async { Err(why) }.boxed_local();
        }
        let asks = AppTaskFolders {
            root: self.root.clone(),
            services: self.services.clone(),
            runtime: self.runtime.clone(),
            cx: self.cx.clone(),
        };
        async move {
            // Beside the folder in use.
            let beside = asks.behind(|root, _, _| root.now().parent().map(Path::to_owned));
            let said = words().main.app.task_folders;
            let options = PathPromptOptions {
                title: Some(said.title.into()),
                message: Some(said.message.into()),
                prompt: Some(said.choose.into()),
                directory: beside.await,
                ..a_folder()
            };
            let picked = picking(options, &asks.cx);
            let Some(folder) = picked.await.into_iter().next() else {
                return Ok(None);
            };
            asks.behind(move |root, services, runtime| {
                let now = root.choose(&folder, services.preferences(), |chosen| {
                    told(services, runtime, chosen);
                })?;
                Ok(Some(shown(now)))
            })
            .await
        }
        .boxed_local()
    }

    fn use_default(&self) -> BoxedLocal<Result<TaskFolderPlace, String>> {
        self.behind(|root, services, runtime| {
            let now = root.keep(None, services.preferences(), |chosen| {
                told(services, runtime, chosen);
            })?;
            Ok(shown(now))
        })
    }

    fn show(&self) -> BoxedLocal<Result<(), String>> {
        self.behind(|root, services, _| {
            let folder = root.state(&earlier_in(services.preferences())).folder;
            // The system's opener starts whatever is there, so a folder gone is said here.
            std::fs::metadata(&folder).map_err(|error| error.to_string())?;
            open_external(&folder.to_string_lossy()).map_err(|error| error.to_string())
        })
    }
}
