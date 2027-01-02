//! A run of a task that works on a worker (`launchIn`, packages/runtime/src/workspace/launches/launches.ts): a command in the task's
//! folder there, held as a run here is, what it serves read through its worker. One that can't start there says so on its card, beside
//! Run again, rather than only once where the person pressed Run.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::processes::{ProcessExit, StderrTail};
use althar_kit::background::{Loop, Scope};
use althar_kit::errors::LaunchRefusedWhy;
use althar_kit::files::FolderMark;
use althar_kit::js::Decoder;
use althar_record::Writing;
use althar_record::json::Json;
use althar_rt_store::items::add_item;
use althar_rt_store::{ActError, ReadError, content};
use althar_rt_workers::execution::{At, Started};
use althar_rt_workers::runs::commands::{Kind, Managed, Outcome, Starts};
use futures_util::future::BoxFuture;

use althar_rules::shell::short_command;

use super::launch::{Launch, ShownLaunch, ended_card, locked};
use super::places::{Facts, refused_saying, refused_with};
use super::preview::{Duplex, OpensPreview, Preview};
use super::printed::Printed;
use super::run_process::line_of;
use super::running::{AsWhat, Process, ToRun};
use super::{Launches, on_disk};
use crate::setups::on_worker::there;

/// Opens what a run on a worker serves there.
struct Serves(Managed);

impl OpensPreview for Serves {
    fn open(&self, port: u16) -> BoxFuture<'static, io::Result<Box<dyn Duplex>>> {
        let process = self.0.clone();
        Box::pin(async move {
            let opened = process.preview(port).await;
            let opened = opened.map_err(|error| io::Error::other(error.message))?;
            Ok(Box::new(opened) as Box<dyn Duplex>)
        })
    }
}

/// Why a run didn't start on its worker: refused, and in words, which its card says.
struct NotThere {
    refused: ActError,
    words: String,
}

impl Launches {
    /// Starts a run in its task's folder on a worker, `worktree` its repository's here.
    pub(super) async fn launch_there(
        &self,
        asked: ToRun,
        worker_id: &str,
        worktree: &Path,
    ) -> Result<ShownLaunch, ActError> {
        let folder = asked.folder.clone();
        let mark = on_disk(move || {
            FolderMark::of(&folder)
                .map_err(|error| ReadError::unreadable(folder.to_string_lossy(), error))
        });
        let mark = mark.await??;
        let printed = Arc::new(Mutex::new(Printed::default()));
        let started = self
            .started_there(&asked, worker_id, worktree, &printed)
            .await?;
        let started = match started {
            Ok(started) => started,
            Err(NotThere { refused, words }) => {
                self.says_not_there(&asked, words).await;
                return Err(refused);
            }
        };
        let execution = &self.0.parts.openings.execution;
        let previews = execution.previews(worker_id, &asked.project_id);
        let as_what = AsWhat {
            pid: None,
            started_at: self.0.parts.ledger.making().timestamp()?,
            stderr: StderrTail::default(),
            preview: previews.then(|| Preview::new(Arc::new(Serves(started.process.clone())))),
            printed,
            process: Process::There(started),
        };
        self.goes(asked, as_what, mark, None).await
    }

    async fn started_there(
        &self,
        asked: &ToRun,
        worker_id: &str,
        worktree: &Path,
        printed: &Arc<Mutex<Printed>>,
    ) -> Result<Result<Started, NotThere>, ReadError> {
        let openings = &self.0.parts.openings;
        let worktree = worktree.to_string_lossy();
        let at = At {
            worker_id,
            project_id: &asked.project_id,
            worktree: &worktree,
        };
        let task_id = asked.task_id.as_deref().unwrap_or_default();
        // What really keeps it from running there now: away, or at work on another task.
        if let Some(words) = openings.command_refusal(task_id, at).await? {
            let why = LaunchRefusedWhy::WorkerRefused;
            let refused = refused_saying(why, words.clone());
            return Ok(Err(NotThere { refused, words }));
        }
        let decoder = Mutex::new(Decoder::default());
        let into = printed.clone();
        let starts = Starts {
            id: asked.id.clone(),
            directory: there(asked.binding.within.as_deref()),
            kind: Kind::Command(line_of(&asked.run)),
            hears: Arc::new(move |bytes| {
                let mut decoder = decoder.lock().unwrap_or_else(PoisonError::into_inner);
                locked(&into).add(&decoder.read(bytes));
            }),
        };
        // Nothing of the task open there, as with its lead stopped: it opens as its lead's start would open it.
        let how = openings.for_command(&asked.project_id, task_id, worker_id);
        let started = openings
            .execution
            .starts_command(at, Some(how), starts)
            .await;
        Ok(started.map_err(|error| {
            if !error.worker_busy {
                let words = error.message;
                let refused = refused_saying(LaunchRefusedWhy::WorkerSaid, words.clone());
                return NotThere { refused, words };
            }
            let worker = openings.called(&asked.project_id, worker_id);
            let words = format!(
                "{worker} took another task just now, and its release works on one task at a time. Update it to run tasks side by side, or run this once that’s done."
            );
            let facts = Facts {
                worker: Some(worker),
                ..Facts::default()
            };
            let refused = refused_with(LaunchRefusedWhy::WorkerTaken, facts);
            NotThere { refused, words }
        }))
    }

    /// The card of a run that didn't start on its worker: failed, with why as its last line.
    async fn says_not_there(&self, asked: &ToRun, words: String) {
        let Some(thread_id) = &asked.thread_id else {
            return;
        };
        let at = match self.0.parts.ledger.making().timestamp() {
            Ok(at) => at,
            Err(error) => return tracing::warn!(%error, "Could not post a run’s card"),
        };
        let name = asked.kept.name.clone();
        let card = content!(Run;
            "launchId" => asked.id.as_str(),
            "taskId" => asked.task_id.as_deref(),
            "branch" => Json::Null,
            "ref" => Json::Null,
            "runnableId" => asked.kept.id.as_str(),
            "name" => name.unwrap_or_else(|| short_command(&asked.run.command)),
            "where" => asked.at.as_str(),
            "command" => asked.run.command.as_str(),
            "url" => Json::Null,
            "startedAt" => at.as_str(),
            "ended" => ended_card(at.clone(), None, false, Some(words)),
        );
        let to = althar_rt_store::items::At::of(&asked.project_id, thread_id);
        let post = move |writing: &Writing<'_>| add_item(writing, &to, &card).map(drop);
        if let Err(error) = self.0.parts.ledger.write::<_, ActError>(None, post).await {
            tracing::warn!(%error, "Could not post a run’s card");
        }
    }

    /// Holds a run on a worker until it is over, and has it over there.
    pub(super) async fn held_there(&self, launch: &Arc<Launch>, started: Started, looping: Loop) {
        let parts = &self.0.parts;
        let beside = Scope::new();
        let watch = (self.clone(), launch.clone());
        let serving = launch.preview.as_ref().map(|_| {
            let (this, launch) = watch.clone();
            parts
                .background
                .run("Launches.serving", &beside, |looping| async move {
                    this.watch_serving(&launch, looping).await;
                })
        });
        let folder = parts
            .background
            .run("Launches.folder", &beside, |looping| async move {
                watch.0.watch_folder(&watch.1, looping).await;
            });
        let exit = tokio::select! {
            biased;
            exit = started.process.exit.known_then() => Some(exit),
            () = launch.stop.wait() => None,
            () = parts.scope.closing() => None,
        };
        if let Some(serving) = serving {
            serving.interrupt();
        }
        folder.interrupt();
        let ending = async {
            started.held.close().await;
            launch.closed.open();
            let Some(exit) = exit else { return };
            let exit = exit
                .ok()
                .filter(|exit| exit.outcome != Outcome::Unconfirmed);
            if exit.is_none() {
                let gone =
                    "\nThe worker disconnected before it confirmed this command had stopped.\n";
                locked(&launch.printed).add(gone);
            }
            launch.posted.wait().await;
            let exit = ProcessExit {
                code: exit.and_then(|exit| exit.code).map(i64::from),
                ..ProcessExit::default()
            };
            self.ended(launch, exit).await;
        };
        looping.round(ending).await;
    }
}
