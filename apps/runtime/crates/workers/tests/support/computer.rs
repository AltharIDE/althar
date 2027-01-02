//! A computer of the person's that does what a worker does (apps/worker), with git and a shell for real and none of its sandbox: it
//! keeps each task's folder, runs what it is told to there, and keeps both while its workspace is away.
#![allow(dead_code, reason = "each test uses its own of it")]
#![allow(
    clippy::disallowed_methods,
    reason = "it stands for another computer, whose work is not this one's to name"
)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use althar_rt_workers::codes::Grant;
use althar_worker::wire;
use althar_worker::wire::agent_home_frame::Payload as Said;
use althar_worker::wire::agent_worker_frame::Payload as Says;
use althar_worker::wire::worker_control_service_client::WorkerControlServiceClient;
use futures_util::future::BoxFuture;
use rcgen::{KeyPair, PublicKeyData};
use ring::digest::{SHA256, digest};
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Streaming;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity};

const SNAPSHOT: &str = "refs/althar/worker-snapshot";
const HEAD: &str = "refs/althar/worker-head";

/// A look at a folder takes no lock in it: the task may be committing there as it is looked at, and would be refused.
pub fn git(at: &Path, args: &[&str]) -> String {
    let ran = Command::new("git")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .current_dir(at)
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(
        ran.status.success(),
        "git {args:?} in {}: {said}",
        at.display()
    );
    String::from_utf8(ran.stdout).unwrap().trim_end().to_owned()
}

fn is_git(at: &Path, args: &[&str]) -> bool {
    let ran = Command::new("git")
        .current_dir(at)
        .args(args)
        .output()
        .unwrap();
    ran.status.success()
}

fn sha(bytes: &[u8]) -> Vec<u8> {
    digest(&SHA256, bytes).as_ref().to_vec()
}

/// How what it says of itself differs from a worker of now.
pub type Hello = Arc<dyn Fn(&mut wire::AgentWorkerHello) + Send + Sync>;

/// Something it runs in a folder.
struct Running {
    pid: i32,
    input: Option<std::process::ChildStdin>,
    printed: Vec<u8>,
    ended: Option<(wire::AgentRunOutcome, Option<u32>)>,
    is_stopping: bool,
    /// A helper's own copy.
    copy: Option<PathBuf>,
}

struct Run {
    folder: PathBuf,
    /// Its repositories, by their folder's id: the one of a run of one by none.
    repositories: Vec<(String, String)>,
    on: Option<mpsc::UnboundedSender<wire::AgentWorkerFrame>>,
    is_task_folder: bool,
    running: HashMap<String, Running>,
}

#[derive(Default)]
struct State {
    runs: HashMap<String, Run>,
    /// The streams of the connection it has now.
    streams: Vec<tokio::task::JoinHandle<()>>,
    /// The stream that waits for work.
    waiting: Option<mpsc::UnboundedSender<wire::AgentWorkerFrame>>,
    connection: u32,
    heard: Vec<Said>,
    starts: usize,
    cuts_keeping: bool,
    /// Where its workspace answers now, where that isn't where it first did.
    port: Option<u16>,
}

struct Shared {
    root: tempfile::TempDir,
    grant: Grant,
    key: String,
    hello: Hello,
    state: Mutex<State>,
}

/// What it still runs goes with it, however a test ended.
impl Drop for Shared {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        for running in state.runs.values().flat_map(|run| run.running.values()) {
            if running.ended.is_none() {
                kills(running.pid);
            }
        }
    }
}

#[derive(Clone)]
pub struct Computer(Arc<Shared>);

/// A key of its own, and its public half as its workspace is given it.
pub fn key() -> (String, Vec<u8>) {
    let pair = KeyPair::generate().unwrap();
    (pair.serialize_pem(), pair.subject_public_key_info())
}

/// What arrives of a start before it can be opened.
struct Coming {
    start: wire::AgentRunStart,
    checkouts: Vec<u8>,
    others: usize,
}

impl Coming {
    fn size(source: Option<&wire::AgentWorkspaceSource>) -> usize {
        source.map_or(0, |one| one.size as usize)
    }

    fn is_whole(&self) -> bool {
        let start = &self.start;
        let of = |one: &Option<wire::AgentWorkspaceSetupSource>| {
            one.as_ref().map_or(0, |one| one.size as usize)
        };
        let set = start
            .repositories
            .iter()
            .map(|one| Self::size(one.source.as_ref()));
        self.checkouts.len() == Self::size(start.source.as_ref()) + set.sum::<usize>()
            && self.others == of(&start.setup) + of(&start.skills)
    }
}

impl Computer {
    pub fn new(grant: Grant, key: String, hello: Hello) -> Self {
        Self(Arc::new(Shared {
            root: tempfile::tempdir().unwrap(),
            grant,
            key,
            hello,
            state: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn channel(&self) -> Channel {
        let grant = &self.0.grant;
        let tls = ClientTlsConfig::new()
            .ca_certificate(Certificate::from_pem(&grant.authority))
            .identity(Identity::from_pem(&grant.certificate, &self.0.key))
            .domain_name(&grant.server_name);
        let port = self.state().port.unwrap_or(grant.port);
        let to = Endpoint::from_shared(format!("https://127.0.0.1:{port}")).unwrap();
        to.tls_config(tls).unwrap().connect().await.unwrap()
    }

    /// Its workspace answers there from now on: its own port may be another test's by the time it starts again.
    pub fn finds_it_at(&self, port: u16) {
        self.state().port = Some(port);
    }

    /// Comes in, and beats until it goes.
    pub async fn connects(&self) {
        let client = WorkerControlServiceClient::new(self.channel().await);
        self.state().connection += 1;
        self.opens(client.clone()).await;
        let own = Arc::downgrade(&self.0);
        let connection = self.state().connection;
        let beats = tokio::spawn(async move {
            // Counted on each stream by itself.
            let mut last: Option<(mpsc::WeakUnboundedSender<wire::AgentWorkerFrame>, u32)> = None;
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(own) = own.upgrade().map(Self) else {
                    return;
                };
                let state = own.state();
                if state.connection != connection {
                    return;
                }
                if let Some(on) = &state.waiting {
                    let on_it = last
                        .take()
                        .filter(|(one, _)| one.upgrade().is_some_and(|one| one.same_channel(on)));
                    let sequence = on_it.map_or(1, |(_, sequence)| sequence + 1);
                    last = Some((on.downgrade(), sequence));
                    let beat = wire::AgentWorkerHeartbeat {
                        sequence,
                        ..Default::default()
                    };
                    say(on, Says::Heartbeat(beat));
                }
            }
        });
        self.state().streams.push(beats);
    }

    /// Its connection is cut: what runs there goes on.
    pub fn drops(&self) {
        let mut state = self.state();
        state.connection += 1;
        state.waiting = None;
        for run in state.runs.values_mut() {
            run.on = None;
        }
        for stream in state.streams.drain(..) {
            stream.abort();
        }
    }

    /// It starts again: what ran there is gone, and its folders stay.
    pub fn restarts(&self) {
        self.drops();
        for (_, run) in std::mem::take(&mut self.state().runs) {
            for running in run.running.values() {
                kills(running.pid);
            }
        }
    }

    /// What its workspace has said to it since it was last asked.
    pub fn heard(&self) -> Vec<Said> {
        std::mem::take(&mut self.state().heard)
    }

    /// Its stream ends as it is next told which folders to keep, before it hears it, and it comes back at once.
    pub fn cuts_keeping(&self) {
        self.state().cuts_keeping = true;
    }

    /// How many folders it was asked to open.
    pub fn starts(&self) -> usize {
        self.state().starts
    }

    pub fn runs(&self) -> usize {
        self.state().runs.len()
    }

    /// Where it keeps a task's folder.
    pub fn folder(&self, folder_id: &str) -> PathBuf {
        self.0.root.path().canonicalize().unwrap().join(folder_id)
    }

    /// Boxed, as a stream that takes work opens the next.
    fn opens(&self, client: WorkerControlServiceClient<Channel>) -> BoxFuture<'_, ()> {
        Box::pin(self.opens_one(client))
    }

    /// The copy of the project's history it keeps.
    fn history(&self) -> PathBuf {
        self.folder("history.git")
    }

    async fn opens_one(&self, client: WorkerControlServiceClient<Channel>) {
        let connection = self.state().connection;
        let (says, frames) = mpsc::unbounded_channel();
        say(&says, Says::Hello(self.hello()));
        let mut to = client.clone();
        let heard = to.run_agent(UnboundedReceiverStream::new(frames)).await;
        let Ok(heard) = heard else { return };
        let mut state = self.state();
        if state.connection != connection {
            // Its connection was cut meanwhile.
            return;
        }
        state.waiting = Some(says.clone());
        let own = Arc::downgrade(&self.0);
        let serves = tokio::spawn(serves(own, client, says, heard.into_inner()));
        state.streams.push(serves);
    }

    fn hello(&self) -> wire::AgentWorkerHello {
        let state = self.state();
        let mut hello = wire::AgentWorkerHello {
            worker_id: self.0.grant.worker_id.clone(),
            version: 2,
            capabilities: vec![wire::AgentWorkerCapability {
                project_id: "*".to_owned(),
                provider_id: "codex".to_owned(),
                workspace_setup: true,
                managed_commands: true,
                managed_preview: true,
                workspace_sets: true,
                helper_agents: true,
                skill_files: true,
                helper_skill_files: true,
                helper_checkouts: true,
                file_reads: true,
                workspace_index: true,
                file_writes: true,
                many_commands: true,
                terminals: true,
                folder_files: true,
                folder_runs: true,
                ref_puts: true,
                kept_helpers: true,
                file_parts: true,
            }],
            journal_id: format!("wjn_{}", "6".repeat(32)),
            any_project: true,
            side_by_side: true,
            connection_id: format!("wcn_{:032x}", state.connection),
            readiness: Some(wire::AgentWorkerReadiness {
                sandbox_starts: true,
                agents: vec![wire::AgentWorkerAgentStart {
                    provider_id: "codex".to_owned(),
                    starts: true,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            keeps_history: true,
            keeps_task_folders: true,
            brings_home: true,
            updates_on_request: true,
            takes_named_release: true,
            detached_runs: state.runs.keys().cloned().collect(),
            ..Default::default()
        };
        (self.0.hello)(&mut hello);
        hello
    }

    /// Opens a run's folder from what was sent of it.
    fn makes(&self, coming: Coming) -> wire::AgentRunReady {
        let Coming {
            start, checkouts, ..
        } = coming;
        let folder = match start.task_folder {
            true => self.folder(&start.workspace_id),
            false => self.folder(&start.run_id),
        };
        let mut from = 0;
        let mut set_aside = Vec::new();
        let mut takes = |id: &str, directory: &str, source: &wire::AgentWorkspaceSource| {
            let bytes = &checkouts[from..from + source.size as usize];
            from += source.size as usize;
            let at = folder.join(directory);
            makes(&self.history(), &at, source, bytes, &start.run_id);
            let kept = git(
                &at,
                &[
                    "for-each-ref",
                    "--format=%(refname) %(objectname)",
                    "refs/althar/set-aside/",
                ],
            );
            for line in kept.lines() {
                let (name, commit) = line.split_once(' ').unwrap();
                set_aside.push(wire::AgentSetAside {
                    workspace_id: id.to_owned(),
                    commit: commit.to_owned(),
                    run_id: name.rsplit_once('/').unwrap().1.to_owned(),
                });
            }
        };
        let mut repositories = Vec::new();
        if let Some(source) = &start.source {
            takes("", "", source);
        }
        for one in &start.repositories {
            takes(
                &one.workspace_id,
                &one.directory,
                one.source.as_ref().unwrap(),
            );
            repositories.push((one.workspace_id.clone(), one.directory.clone()));
        }
        let ready = wire::AgentRunReady {
            run_id: start.run_id.clone(),
            workspace_path: folder.to_string_lossy().into_owned(),
            tools_port: if start.tools { 4200 } else { 0 },
            setup: start.setup.map(|_| wire::AgentWorkspaceSetupResult {
                output_tail: b"set up".to_vec(),
                ..Default::default()
            }),
            set_aside,
            ..Default::default()
        };
        let run = Run {
            folder,
            repositories,
            on: None,
            is_task_folder: start.task_folder,
            running: HashMap::new(),
        };
        let mut state = self.state();
        state.starts += 1;
        state.runs.insert(start.run_id, run);
        ready
    }

    fn says(&self, run_id: &str, payload: Says) {
        let state = self.state();
        if let Some(on) = state.runs.get(run_id).and_then(|run| run.on.as_ref()) {
            say(on, payload);
        }
    }

    fn runs_in(
        &self,
        managed: &wire::AgentManagedRef,
        directory: &str,
        command: &str,
        copy: Option<PathBuf>,
    ) {
        let mut state = self.state();
        let run = state.runs.get_mut(&managed.run_id).unwrap();
        let at = copy.clone().unwrap_or_else(|| run.folder.join(directory));
        let mut child: Child = Command::new("/bin/sh")
            .args(["-c", command])
            .current_dir(at)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .unwrap();
        let running = Running {
            pid: child.id().try_into().unwrap(),
            input: child.stdin.take(),
            printed: Vec::new(),
            ended: None,
            is_stopping: false,
            copy,
        };
        run.running.insert(managed.command_id.clone(), running);
        if let Some(on) = &run.on {
            say(on, Says::ManagedReady(managed.clone()));
        }
        drop(state);
        let (own, managed) = (Arc::downgrade(&self.0), managed.clone());
        std::thread::spawn(move || follows(&own, &managed, child));
    }

    fn prints(&self, managed: &wire::AgentManagedRef, bytes: &[u8]) {
        self.with(managed, |running, on| {
            running.printed.extend_from_slice(bytes);
            tells(on, managed, bytes);
        });
    }

    fn ends(&self, managed: &wire::AgentManagedRef, code: Option<i32>) {
        self.with(managed, |running, on| {
            let ended = match running.is_stopping {
                true => (wire::AgentRunOutcome::Stopped, None),
                false => (
                    wire::AgentRunOutcome::Exited,
                    Some(code.unwrap_or(137).try_into().unwrap()),
                ),
            };
            running.ended = Some(ended);
            exits(on, managed, ended);
        });
    }

    fn with(
        &self,
        managed: &wire::AgentManagedRef,
        does: impl FnOnce(&mut Running, Option<&mpsc::UnboundedSender<wire::AgentWorkerFrame>>),
    ) {
        let mut state = self.state();
        let Some(run) = state.runs.get_mut(&managed.run_id) else {
            return;
        };
        if let Some(running) = run.running.get_mut(&managed.command_id) {
            does(running, run.on.as_ref());
        }
    }

    /// A repository's checkout of a run's, or a helper's own copy.
    fn checkout(&self, run_id: &str, folder_id: &str) -> PathBuf {
        let state = self.state();
        let run = &state.runs[run_id];
        if let Some(copy) = run.running.get(folder_id).and_then(|one| one.copy.clone()) {
            return copy;
        }
        let mut its = run.repositories.iter();
        let directory = its.find(|(id, _)| id == folder_id).map_or("", |(_, at)| at);
        run.folder.join(directory)
    }

    fn does(
        &self,
        on: &mpsc::UnboundedSender<wire::AgentWorkerFrame>,
        frame: Said,
        puts: &mut Puts,
    ) {
        match frame {
            Said::ManagedStart(start) => {
                let managed = start.managed.unwrap();
                self.runs_in(&managed, &start.directory, &start.command, None);
            }
            Said::HelperStart(start) => {
                let managed = start.managed.clone().unwrap();
                match start.checkout {
                    None => self.runs_in(&managed, &start.directory, "exec cat", None),
                    Some(_) => puts.helper = Some((start, Vec::new())),
                }
            }
            Said::HelperCheckoutChunk(chunk) => {
                let (start, bytes) = puts.helper.as_mut().unwrap();
                bytes.extend(chunk.data);
                let source = start.checkout.as_ref().unwrap();
                if bytes.len() == source.size as usize {
                    let managed = start.managed.clone().unwrap();
                    let beside = self.state().runs[&managed.run_id].folder.clone();
                    let name = format!("{}-{}", managed.run_id, managed.command_id);
                    let copy = beside.with_file_name(name);
                    makes(&self.history(), &copy, source, bytes, &managed.run_id);
                    self.runs_in(&managed, "", "exec cat", Some(copy));
                    puts.helper = None;
                }
            }
            Said::HelperInput(input) => self.with(&input.managed.unwrap(), |running, _| {
                let to = running.input.as_mut().unwrap();
                to.write_all(&input.data).unwrap();
            }),
            Said::ManagedStop(managed) => self.with(&managed, |running, _| {
                running.is_stopping = true;
                kills(running.pid);
            }),
            Said::Snapshot(asked) => {
                let at = self.checkout(&asked.run_id, &asked.workspace_id);
                let asks = wire::AgentReconcileCheckout {
                    workspace_id: asked.workspace_id,
                    base_tree: asked.base_tree,
                    base_head: asked.base_head,
                    holds: asked.holds,
                    patch_from_head: asked.patch_from_head,
                    ..Default::default()
                };
                sends_back(on, &at, &asked.run_id, &asks);
            }
            Said::FilePut(put) => {
                let file = put.file.clone().unwrap();
                let at = self
                    .checkout(&file.run_id, &put.workspace_id)
                    .join(&put.relative_path);
                puts.file = Some((file, at, put.size as usize, Vec::new()));
                puts.puts(on);
            }
            Said::FilePutChunk(chunk) => {
                puts.file.as_mut().unwrap().3.extend(chunk.data);
                puts.puts(on);
            }
            Said::FileList(asked) => {
                let file = asked.file.unwrap();
                let at = self
                    .checkout(&file.run_id, &asked.workspace_id)
                    .join(&asked.relative_path);
                say(on, Says::FileListing(listing(file, &at)));
            }
            Said::FileRequest(asked) => {
                let file = asked.file.unwrap();
                let at = self
                    .checkout(&file.run_id, &asked.workspace_id)
                    .join(&asked.relative_path);
                sends_file(on, file, &at, asked.part.as_ref());
            }
            Said::RefsPut(put) => {
                let file = put.file.clone().unwrap();
                puts.refs = Some((put, Vec::new()));
                assert!(!file.run_id.is_empty());
            }
            Said::RefsChunk(chunk) => {
                let (put, bytes) = puts.refs.as_mut().unwrap();
                bytes.extend(chunk.data);
                if bytes.len() == put.size as usize {
                    let file = put.file.clone().unwrap();
                    let at = self.checkout(&file.run_id, &put.workspace_id);
                    let bundle = at.join(".git/refs.bundle");
                    fs::write(&bundle, &bytes).unwrap();
                    let refs = put.refs.iter().map(|one| format!("+{0}:{0}", one.name));
                    let refs: Vec<String> = refs.collect();
                    let mut args = vec!["fetch", "--quiet", bundle.to_str().unwrap()];
                    args.extend(refs.iter().map(String::as_str));
                    git(&at, &args);
                    let done = wire::AgentRefsResult {
                        file: Some(file),
                        ..Default::default()
                    };
                    say(on, Says::RefsResult(done));
                    puts.refs = None;
                }
            }
            Said::BranchPush(push) => {
                let at = self.checkout(&push.run_id, &push.workspace_id);
                let what = format!("{}:refs/heads/{}", push.commit, push.branch);
                let args = ["push", "--quiet", &push.url, &what];
                let ran = Command::new("git")
                    .current_dir(&at)
                    .args(args)
                    .output()
                    .unwrap();
                let pushed = wire::AgentBranchPushed {
                    run_id: push.run_id,
                    push_id: push.push_id,
                    pushed: ran.status.success(),
                    problem: String::from_utf8_lossy(&ran.stderr).trim().to_owned(),
                };
                say(on, Says::BranchPushed(pushed));
            }
            Said::FoldersKeep(keep) => {
                let kept: HashSet<String> = keep
                    .folders
                    .iter()
                    .map(|one| one.workspace_id.clone())
                    .collect();
                let mut dropped = Vec::new();
                for entry in fs::read_dir(self.0.root.path()).unwrap() {
                    let name = entry.unwrap().file_name().into_string().unwrap();
                    if name.starts_with("ws_") && !kept.contains(&name) {
                        fs::remove_dir_all(self.folder(&name)).unwrap();
                        dropped.push(wire::AgentTaskFolder {
                            project_id: keep.project_ids[0].clone(),
                            workspace_id: name,
                        });
                    }
                }
                let told = wire::AgentTaskFoldersKept {
                    keep_id: keep.keep_id,
                    dropped,
                    torn: Vec::new(),
                };
                say(on, Says::FoldersKept(told));
            }
            _ => {}
        }
    }
}

/// What it is taking in, on a stream.
#[derive(Default)]
struct Puts {
    file: Option<(wire::AgentFileRef, PathBuf, usize, Vec<u8>)>,
    refs: Option<(wire::AgentRefsPut, Vec<u8>)>,
    helper: Option<(wire::AgentHelperStart, Vec<u8>)>,
}

impl Puts {
    fn puts(&mut self, on: &mpsc::UnboundedSender<wire::AgentWorkerFrame>) {
        if let Some((file, at, _, bytes)) = self
            .file
            .take_if(|(_, _, size, bytes)| bytes.len() == *size)
        {
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, bytes).unwrap();
            let done = wire::AgentFileResult {
                file: Some(file),
                ..Default::default()
            };
            say(on, Says::FilePutResult(done));
        }
    }
}

fn say(on: &mpsc::UnboundedSender<wire::AgentWorkerFrame>, payload: Says) {
    // The stream may have ended.
    let _ = on.send(wire::AgentWorkerFrame {
        payload: Some(payload),
    });
}

fn kills(pid: i32) {
    let _ = Command::new("kill")
        .args(["-9", "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

fn tells(
    on: Option<&mpsc::UnboundedSender<wire::AgentWorkerFrame>>,
    managed: &wire::AgentManagedRef,
    bytes: &[u8],
) {
    let Some(on) = on else { return };
    for data in bytes.chunks(2_048) {
        let output = wire::AgentManagedOutput {
            managed: Some(managed.clone()),
            data: data.to_vec(),
        };
        say(on, Says::ManagedOutput(output));
    }
}

fn exits(
    on: Option<&mpsc::UnboundedSender<wire::AgentWorkerFrame>>,
    managed: &wire::AgentManagedRef,
    (outcome, exit_code): (wire::AgentRunOutcome, Option<u32>),
) {
    let Some(on) = on else { return };
    let exit = wire::AgentManagedExit {
        managed: Some(managed.clone()),
        outcome: outcome.into(),
        exit_code,
    };
    say(on, Says::ManagedExit(exit));
}

fn follows(own: &Weak<Shared>, managed: &wire::AgentManagedRef, mut child: Child) {
    let mut output = child.stdout.take().unwrap();
    let mut bytes = [0; 4096];
    while let Ok(count @ 1..) = output.read(&mut bytes) {
        let Some(own) = own.upgrade().map(Computer) else {
            break;
        };
        own.prints(managed, &bytes[..count]);
    }
    let ended = child.wait().unwrap();
    if let Some(own) = own.upgrade().map(Computer) {
        own.ends(managed, ended.code());
    }
}

/// Keeps what a send brought in the computer's copy of the history, with the files it carried as a commit both sides make alike.
fn keeps_history(history: &Path, at: &Path) {
    git(
        history,
        &[
            "fetch",
            "--quiet",
            at.to_str().unwrap(),
            &format!("+{SNAPSHOT}:{SNAPSHOT}"),
        ],
    );
    let tree = format!("{SNAPSHOT}^{{tree}}");
    let made = Command::new("git")
        .current_dir(history)
        .args([
            "commit-tree",
            "--no-gpg-sign",
            &tree,
            "-m",
            "Althar worker basis",
        ])
        .envs([
            ("GIT_AUTHOR_NAME", "Althar"),
            ("GIT_COMMITTER_NAME", "Althar"),
        ])
        .envs([
            ("GIT_AUTHOR_EMAIL", "althar@localhost"),
            ("GIT_COMMITTER_EMAIL", "althar@localhost"),
        ])
        .envs([
            ("GIT_AUTHOR_DATE", "1700000000 +0000"),
            ("GIT_COMMITTER_DATE", "1700000000 +0000"),
        ])
        .output()
        .unwrap();
    let basis = String::from_utf8(made.stdout).unwrap();
    git(
        history,
        &[
            "update-ref",
            &format!("refs/bases/{}", basis.trim()),
            basis.trim(),
        ],
    );
}

/// Makes a checkout of what was sent, or brings the one kept there to it, what it had besides set aside first.
fn makes(
    history: &Path,
    at: &Path,
    source: &wire::AgentWorkspaceSource,
    bytes: &[u8],
    run_id: &str,
) {
    if at.join(".git").exists() {
        git(at, &["add", "-A"]);
        let (head, tree) = (git(at, &["rev-parse", "HEAD"]), git(at, &["write-tree"]));
        let is_clean = tree == git(at, &["rev-parse", "HEAD^{tree}"]);
        if !is_clean || !(source.known.contains(&head) || source.head == head) {
            let commit = git(at, &["commit-tree", &tree, "-p", &head, "-m", "Set aside"]);
            git(
                at,
                &[
                    "update-ref",
                    &format!("refs/althar/set-aside/{run_id}"),
                    &commit,
                ],
            );
        }
    } else {
        fs::create_dir_all(at).unwrap();
        git(at, &["init", "--quiet", "-b", "main"]);
        git(at, &["config", "user.name", "A worker"]);
        git(at, &["config", "user.email", "worker@example.invalid"]);
        git(at, &["config", "commit.gpgsign", "false"]);
    }
    if history.exists() {
        // The history it keeps, and what it was sent of the task before, are here for a send that builds on them.
        git(
            at,
            &[
                "fetch",
                "--quiet",
                history.to_str().unwrap(),
                "+refs/*:refs/history/*",
            ],
        );
    } else {
        fs::create_dir_all(history).unwrap();
        git(history, &["init", "--quiet", "--bare"]);
    }
    let bundle = at.join(".git/sent.bundle");
    fs::write(&bundle, bytes).unwrap();
    let refs = format!("+{SNAPSHOT}:{SNAPSHOT}");
    git(at, &["fetch", "--quiet", bundle.to_str().unwrap(), &refs]);
    git(
        at,
        &["checkout", "--quiet", "--force", "--detach", &source.head],
    );
    git(at, &["read-tree", "-u", "--reset", SNAPSHOT]);
    git(at, &["read-tree", &source.head]);
    keeps_history(history, at);
}

fn listing(file: wire::AgentFileRef, at: &Path) -> wire::AgentFileListing {
    fn walk(root: &Path, at: &Path, found: &mut Vec<wire::AgentListedFile>) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, found);
            } else {
                found.push(wire::AgentListedFile {
                    path: path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    size: fs::metadata(&path).unwrap().len().try_into().unwrap(),
                });
            }
        }
    }
    let mut files = Vec::new();
    let unavailable = !at.is_dir();
    if !unavailable {
        walk(at, at, &mut files);
    }
    wire::AgentFileListing {
        file: Some(file),
        unavailable,
        files,
        problem: String::new(),
    }
}

fn sends_file(
    on: &mpsc::UnboundedSender<wire::AgentWorkerFrame>,
    file: wire::AgentFileRef,
    at: &Path,
    part: Option<&wire::AgentFilePart>,
) {
    let Ok(whole) = fs::read(at) else {
        let none = wire::AgentFileResult {
            file: Some(file),
            unavailable: true,
            ..Default::default()
        };
        return say(on, Says::FileResult(none));
    };
    let (from, to) = part.map_or((0, whole.len()), |part| {
        let from = (part.offset as usize).min(whole.len());
        (from, (from + part.length as usize).min(whole.len()))
    });
    let sent = &whole[from..to];
    let result = wire::AgentFileResult {
        file: Some(file.clone()),
        size: sent.len().try_into().unwrap(),
        sha256: sha(sent),
        total: if part.is_some() {
            whole.len() as u64
        } else {
            0
        },
        version: if part.is_some() {
            "v1".to_owned()
        } else {
            String::new()
        },
        ..Default::default()
    };
    say(on, Says::FileResult(result));
    for data in sent.chunks(2_048) {
        say(
            on,
            Says::FileChunk(wire::AgentFileChunk {
                file: Some(file.clone()),
                data: data.to_vec(),
            }),
        );
    }
}

/// Answers for a checkout's changes since a base.
fn sends_back(
    on: &mpsc::UnboundedSender<wire::AgentWorkerFrame>,
    at: &Path,
    run_id: &str,
    asked: &wire::AgentReconcileCheckout,
) {
    if !at.join(".git").exists() {
        let none = wire::AgentSnapshotResult {
            run_id: run_id.to_owned(),
            workspace_id: asked.workspace_id.clone(),
            unavailable: true,
            ..Default::default()
        };
        return say(on, Says::Snapshot(none));
    }
    git(at, &["add", "-A"]);
    let (head, tree) = (git(at, &["rev-parse", "HEAD"]), git(at, &["write-tree"]));
    let from = match asked.patch_from_head {
        true => format!("{head}^{{tree}}"),
        false => asked.base_tree.clone(),
    };
    let diff = [
        "diff",
        "--binary",
        "--full-index",
        "--no-renames",
        &from,
        &tree,
    ];
    let patch = Command::new("git")
        .current_dir(at)
        .args(diff)
        .output()
        .unwrap()
        .stdout;
    let mut commits = Vec::new();
    if head != asked.base_head {
        let bundle = at.join(".git/back.bundle");
        git(at, &["update-ref", HEAD, &head]);
        let not = format!("^{}", asked.base_head);
        git(
            at,
            &[
                "bundle",
                "create",
                "--quiet",
                bundle.to_str().unwrap(),
                HEAD,
                &not,
            ],
        );
        commits = fs::read(bundle).unwrap();
    }
    let result = wire::AgentSnapshotResult {
        run_id: run_id.to_owned(),
        workspace_id: asked.workspace_id.clone(),
        tree,
        head,
        size: patch.len().try_into().unwrap(),
        sha256: sha(&patch),
        commits_size: commits.len().try_into().unwrap(),
        commits_sha256: sha(&commits),
        patch_from_head: asked.patch_from_head,
        ..Default::default()
    };
    say(on, Says::Snapshot(result));
    let of = |data: &[u8]| wire::AgentRunBytes {
        run_id: run_id.to_owned(),
        data: data.to_vec(),
    };
    for data in patch.chunks(2_048) {
        say(on, Says::Patch(of(data)));
    }
    for data in commits.chunks(2_048) {
        say(on, Says::Commits(of(data)));
    }
}

/// Serves a stream until its workspace ends it: it waits for work, and once it has some another stream waits beside it.
async fn serves(
    own: Weak<Shared>,
    client: WorkerControlServiceClient<Channel>,
    on: mpsc::UnboundedSender<wire::AgentWorkerFrame>,
    mut heard: Streaming<wire::AgentHomeFrame>,
) {
    let mut coming: Option<Coming> = None;
    let mut puts = Puts::default();
    let mut takes: Vec<wire::AgentHelperResume> = Vec::new();
    while let Ok(Some(frame)) = heard.message().await {
        let Some(own) = own.upgrade().map(Computer) else {
            return;
        };
        let frame = frame.payload.unwrap();
        let is_bytes = matches!(
            frame,
            Said::Checkout(_) | Said::SetupChunk(_) | Said::SkillsChunk(_) | Said::Heartbeat(_)
        );
        if !is_bytes {
            own.state().heard.push(frame.clone());
        }
        let is_work = matches!(frame, Said::Start(_) | Said::Resume(_) | Said::Reconcile(_));
        if is_work
            && own
                .state()
                .waiting
                .as_ref()
                .is_some_and(|waiting| waiting.same_channel(&on))
        {
            // Beside what it does now, as a worker's is: what it answers this one goes first.
            own.state().waiting = None;
            let (own, client) = (own.clone(), client.clone());
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(5)).await;
                own.opens(client).await;
            });
        }
        if matches!(frame, Said::FoldersKeep(_)) && std::mem::take(&mut own.state().cuts_keeping) {
            // Gone with what it was asked on it, and another in its place a moment later.
            own.state().waiting = None;
            drop(on);
            tokio::time::sleep(Duration::from_millis(50)).await;
            own.opens(client).await;
            return;
        }
        match frame {
            Said::Start(start) => {
                coming = Some(Coming {
                    start,
                    checkouts: Vec::new(),
                    others: 0,
                });
            }
            Said::Checkout(bytes) => coming.as_mut().unwrap().checkouts.extend(bytes.data),
            Said::SetupChunk(bytes) | Said::SkillsChunk(bytes) => {
                coming.as_mut().unwrap().others += bytes.data.len();
            }
            Said::Resume(resume) => {
                takes.extend(resume.helpers);
                if resume.more {
                    continue;
                }
                let mut state = own.state();
                // It started again since: it has the run no more, and its folder still, so it can't confirm how that ended.
                let Some(run) = state.runs.get_mut(&resume.run_id) else {
                    drop(state);
                    takes.clear();
                    let outcome = wire::AgentRunOutcome::Unconfirmed.into();
                    let exit = wire::AgentRunExit {
                        outcome,
                        ..stopped(resume.run_id)
                    };
                    say(&on, Says::Exit(exit));
                    continue;
                };
                run.on = Some(on.clone());
                let wanted: HashSet<String> =
                    takes.iter().map(|one| one.command_id.clone()).collect();
                for (id, running) in &mut run.running {
                    if !wanted.contains(id) {
                        running.is_stopping = true;
                        kills(running.pid);
                    }
                }
                run.running.retain(|id, _| wanted.contains(id));
                let its = takes
                    .iter()
                    .filter(|one| run.running.contains_key(&one.command_id));
                let its = its.map(|one| wire::AgentHelperResumed {
                    command_id: one.command_id.clone(),
                    ..Default::default()
                });
                let ready = wire::AgentRunReady {
                    run_id: resume.run_id.clone(),
                    workspace_path: run.folder.to_string_lossy().into_owned(),
                    tools_port: 4200,
                    helpers: its.collect(),
                    ..Default::default()
                };
                say(&on, Says::Resumed(ready));
                for one in takes.drain(..) {
                    let Some(running) = run.running.get(&one.command_id) else {
                        continue;
                    };
                    let managed = wire::AgentManagedRef {
                        run_id: resume.run_id.clone(),
                        command_id: one.command_id.clone(),
                    };
                    tells(
                        Some(&on),
                        &managed,
                        &running.printed[one.output_received as usize..],
                    );
                    if let Some(ended) = running.ended {
                        exits(Some(&on), &managed, ended);
                    }
                }
            }
            Said::Stop(stop) => {
                let run = own.state().runs.remove(&stop.run_id);
                if let Some(run) = run {
                    for running in run.running.values() {
                        kills(running.pid);
                    }
                    if !run.is_task_folder {
                        let _ = fs::remove_dir_all(&run.folder);
                    }
                }
                say(&on, Says::Exit(stopped(stop.run_id)));
            }
            Said::Reconcile(asked) => {
                let kept = own.state().runs.remove(&asked.run_id);
                for running in kept.iter().flat_map(|run| run.running.values()) {
                    kills(running.pid);
                }
                let folder = own.folder(&asked.workspace_id);
                for one in &asked.checkouts {
                    sends_back(&on, &folder.join(&one.directory), &asked.run_id, one);
                }
                if let Some(file) = asked.canvases {
                    let at = folder.join(".althar/canvases");
                    let listed = listing(file.clone(), &at);
                    let files = listed.files.clone();
                    say(&on, Says::FileListing(listed));
                    for one in files {
                        sends_file(&on, file.clone(), &at.join(one.path), None);
                    }
                }
                say(&on, Says::Exit(stopped(asked.run_id)));
            }
            frame => own.does(&on, frame, &mut puts),
        }
        if let Some(whole) = coming.take_if(|coming| coming.is_whole()) {
            let run_id = whole.start.run_id.clone();
            let ready = own.makes(whole);
            own.state().runs.get_mut(&run_id).unwrap().on = Some(on.clone());
            own.says(&run_id, Says::Ready(ready));
        }
    }
}

fn stopped(run_id: String) -> wire::AgentRunExit {
    wire::AgentRunExit {
        run_id,
        outcome: wire::AgentRunOutcome::Stopped.into(),
        ..Default::default()
    }
}

pub fn is_update(said: &Said) -> bool {
    matches!(said, Said::Update(_))
}
