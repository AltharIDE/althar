//! A task's files copied from its worker to a folder here, and a program of the person's run in the copy
//! (apps/cli/src/workers/workerCopy.ts).

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use althar_agents::processes::{ProcessExit, Processes, SpawnOptions};
use althar_agents::registry::LaunchSpec;
use althar_agents::system::Variables;
use althar_contract::snapshots::{Installs, install_worker_snapshot, worker_copy_folder};
use althar_contract::{
    Client, PrepareWorkerSnapshotPayload, ReleaseWorkerSnapshotPayload, WorkerSnapshot,
    WorkerSnapshotSource,
};
use althar_kit::background::Background;
use althar_kit::js::Decoder;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::timeout;

use super::options::Program;
use super::{printed_line, said};
use crate::failure::Failure;
use crate::here::over;
use crate::terminal::Output;

/// How long the workspace has to let go of what it prepared, as long as a copy called off has to go.
const RELEASES_WITHIN: Duration = Duration::from_secs(3);
/// How long the program has to stop once it is asked to, and how long what it wrote last is waited for.
const GRACE: Duration = Duration::from_secs(2);

/// What calls a copy off: whoever runs this stopped it.
#[derive(Clone, Default)]
struct Stopped(Arc<AtomicBool>);

impl Installs for Stopped {
    fn called_off(&self) -> Option<String> {
        let is_off = self.0.load(Ordering::Acquire);
        is_off.then(|| "The copy was stopped.".to_owned())
    }

    fn git(
        &self,
        args: &[String],
        environment: &HashMap<String, String>,
    ) -> Result<String, String> {
        let mut git = Command::new("git");
        git.args(args).env_clear().envs(environment);
        let ran = git.stdin(Stdio::null()).output();
        let ran = ran.map_err(|error| error.to_string())?;
        let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match ran.status.success() {
            true => Ok(said(&ran.stdout)),
            false => Err(said(&ran.stderr)),
        }
    }
}

/// A copy of a task's files, to be made in a folder here.
pub struct Copies<'a> {
    pub client: &'a Client,
    /// Its project and the task.
    pub task: (String, String),
    /// The repository the program runs in, where it isn't the first.
    pub folder_id: Option<String>,
    pub into: PathBuf,
}

impl Copies<'_> {
    /// Copies the files, runs the program in them and says where they are: kept whatever it came to. None where it was stopped.
    pub async fn tests(
        &self,
        program: &Program,
        out: &Output,
        stopped: watch::Receiver<bool>,
    ) -> Result<Option<String>, Failure> {
        let asked = PrepareWorkerSnapshotPayload {
            project_id: self.task.0.clone(),
            task_id: self.task.1.clone(),
            source: WorkerSnapshotSource::Worker,
            extra: Default::default(),
        };
        let snapshot = tokio::select! {
            biased;
            () = over(stopped.clone()) => return Ok(None),
            snapshot = self.client.prepare_worker_snapshot(asked) => snapshot?,
        };
        let copied = self.copied(&snapshot, stopped.clone()).await;
        let release = ReleaseWorkerSnapshotPayload {
            id: snapshot.id.clone(),
            ..Default::default()
        };
        let _ = timeout(
            RELEASES_WITHIN,
            self.client.release_worker_snapshot(release),
        )
        .await;
        let Some(location) = copied? else {
            return Ok(None);
        };
        let _ = writeln!(std::io::stderr(), "Testing in {}", json!(location));
        let ran = runs(&location, program, out, stopped).await?;
        Ok(ran.then(|| printed_line(&[("path", json!(location))])))
    }

    /// The copy's folder of the repository asked for; none where it was stopped, and then nothing is left of it.
    async fn copied(
        &self,
        snapshot: &WorkerSnapshot,
        stopped: watch::Receiver<bool>,
    ) -> Result<Option<PathBuf>, Failure> {
        let (project_id, task_id) = &self.task;
        let is_its = snapshot.source == WorkerSnapshotSource::Worker
            && (&snapshot.project_id, &snapshot.task_id) == (project_id, task_id);
        if !is_its {
            return Err(Failure::said(
                "The workspace returned a snapshot for a different task.",
            ));
        }
        let wanted = self.folder_id.as_deref();
        let mut all = snapshot.repositories.iter();
        let Some(repository) = all.find(|one| wanted.is_none_or(|wanted| one.folder_id == wanted))
        else {
            return Err(Failure::said(
                "That repository is not part of the worker copy.",
            ));
        };
        let (calls_off, client) = (Stopped::default(), self.client.clone());
        let (snapshot, into, installs) = (snapshot.clone(), self.into.clone(), calls_off.clone());
        let handle = Handle::current();
        let copying = tokio::task::spawn_blocking(move || {
            // The workspace's own words for a chunk it doesn't give, kept for the person.
            let mut refused = None;
            let mut read = |chunk| {
                let read = handle.block_on(client.read_worker_snapshot_chunk(chunk));
                read.map_err(|error| {
                    let words = Failure::from(error);
                    let said = words.words();
                    refused = Some(words);
                    said
                })
            };
            let copied = install_worker_snapshot(&snapshot, &into, &mut read, &installs);
            copied.map_err(|words| refused.unwrap_or_else(|| Failure::said(words)))
        });
        tokio::pin!(copying);
        let copied = tokio::select! {
            copied = &mut copying => copied.unwrap_or_else(|failed| Err(said(failed)))?,
            () = over(stopped) => {
                calls_off.0.store(true, Ordering::Release);
                let _ = timeout(RELEASES_WITHIN, copying).await;
                return Ok(None);
            }
        };
        Ok(Some(copied.join(worker_copy_folder(&repository.name))))
    }
}

/// Runs the program in the copy, with nothing to read on its input: the project can supply neither a command nor an environment.
/// Whether it ran to its end; not where it was stopped.
async fn runs(
    location: &Path,
    program: &Program,
    out: &Output,
    stopped: watch::Receiver<bool>,
) -> Result<bool, Failure> {
    let processes = Processes::new(Background::process(), Variables::of_this_process());
    let spec = LaunchSpec::new(program.command.as_str(), program.args.clone());
    let options = SpawnOptions {
        stderr: Some(Arc::new(|text: &str, _, _| {
            let _ = std::io::stderr().write_all(text.as_bytes());
        })),
        stop_with_owner: true,
        ..Default::default()
    };
    let mut child = processes
        .spawn(&spec, location, options)
        .await
        .map_err(said)?;
    let Some((input, output)) = child.take_stdio() else {
        return Err(Failure::said("The local command couldn’t be heard."));
    };
    drop(input);
    let (exited, errors) = (child.exited(), child.take_stderr());
    let mut writing = Box::pin(writes(output, out));
    let mut written = None;
    let ended = async {
        // What it writes is passed on while it runs.
        let exited = exited.wait();
        tokio::pin!(exited);
        loop {
            tokio::select! {
                ended = &mut exited => return ended,
                done = &mut writing, if written.is_none() => written = Some(done),
            }
        }
    };
    let ended = tokio::select! {
        biased;
        () = over(stopped) => None,
        ended = ended => Some(ended),
    };
    // What it started ends with it, before the last it wrote is read out.
    child.stop(GRACE).await;
    let Some(ended) = ended else {
        return Ok(false);
    };
    let written = match written {
        Some(written) => written,
        None => timeout(GRACE, writing).await.unwrap_or(Ok(())),
    };
    if let Some(errors) = errors {
        errors.over(GRACE).await;
    }
    written?;
    came_to(&ended).map(|()| true)
}

fn came_to(ended: &ProcessExit) -> Result<(), Failure> {
    let how = match (ended.code, &ended.signal) {
        (Some(0), _) => return Ok(()),
        (_, Some(signal)) => format!("was stopped by {signal}"),
        (Some(code), None) => format!("exited with status {code}"),
        (None, None) => "exited with status unknown".to_owned(),
    };
    Err(Failure::said(format!("The local command {how}.")))
}

/// Passes on what a program writes, whole letters at a time, until it writes no more.
async fn writes(mut from: impl AsyncRead + Unpin, out: &Output) -> Result<(), Failure> {
    let (mut decoder, mut piece) = (Decoder::default(), vec![0; 16 * 1024]);
    loop {
        match from.read(&mut piece).await {
            Ok(read @ 1..) => out.write(&decoder.read(&piece[..read])).await?,
            _ => return out.write(&decoder.end()).await,
        }
    }
}
