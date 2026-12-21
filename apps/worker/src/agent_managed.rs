//! What a run's home starts in its folder beside it: commands, helper agents and terminals, each a unit of its own. Each
//! is the worker's, as its run is: it goes on through its stream ending, what it says held for its home to take up again
//! with the run (agent_said.rs).

use std::{
    collections::HashMap,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use prost::Message;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, watch},
    task::JoinSet,
    time::timeout,
};
use tonic::transport::Channel;

use crate::{
    agent::{
        AgentUnit, CHUNK_BYTES, Failure, ORPHANED, Provider, STOP_TIMEOUT, Sender, WRITE_WITHIN,
        launch_failure, send, stop_group, unit_start, unit_write,
    },
    agent_preview::forward_preview,
    agent_said::{HELD, HelperLink},
    agent_setup::workspace_folder,
    agent_skills::{MAX_BYTES as MAX_SKILL_BYTES, SkillDirectory},
    agent_terminal::{FRONT, PRINTED, UNIT_FLOW, UNIT_SIZE, login_shell, side, terminal_args},
    agent_workspace::WorkspaceTransfer,
    althar_relay::PreviewPace,
    valid_id,
    wire::{
        AgentHelperResume, AgentHelperResumed, AgentHelperStart, AgentManagedExit,
        AgentManagedInput, AgentManagedOutput, AgentManagedRef, AgentManagedStart,
        AgentPreviewOpen, AgentRunOutcome, AgentSkillFiles, AgentTerminalFlow, AgentTerminalFront,
        AgentTerminalSize, AgentTerminalStart, AgentWorkspaceSetupSource, AgentWorkspaceSource,
        agent_worker_frame::Payload as WorkerMessage,
    },
};

/// What a helper may be sent before it reads it, in pieces: as much as its home keeps to send again (`RESENDABLE_INPUT` in
/// the worker protocol, 8 MiB), so a lead's first prompt, its brief and all, waits for an agent still starting rather than
/// stopping it. A terminal, which a paste can fill, a piece at a time as it is typed.
const HELPER_INPUT: usize = 8 * 1024 * 1024 / CHUNK_BYTES;
const TERMINAL_INPUT: usize = 1024;

pub(crate) struct ManagedCommands {
    run_id: String,
    root: PathBuf,
    parent: String,
    /// The tools the run's setup installs (`name@version`): each command and helper finds them first, as its agent does.
    tools: Vec<String>,
    outgoing: Sender,
    active: HashMap<String, ActiveCommand>,
    pending: Option<PendingHelper>,
    tasks: JoinSet<String>,
    previews: JoinSet<()>,
}

struct PendingHelper {
    managed: AgentManagedRef,
    directory: String,
    provider: Program,
    checkout: Option<CheckoutUpload>,
    skills: Option<SkillUpload>,
}

struct SkillUpload {
    descriptor: AgentWorkspaceSetupSource,
    bytes: Vec<u8>,
}

struct CheckoutUpload {
    destination: PathBuf,
    source: AgentWorkspaceSource,
    transfer: WorkspaceTransfer,
}

#[derive(Default)]
struct HelperFiles {
    checkout: Option<CheckoutUpload>,
    skills: Option<AgentSkillFiles>,
}

struct ActiveCommand {
    stop: watch::Sender<bool>,
    group: watch::Receiver<Option<PathBuf>>,
    input: Option<mpsc::Sender<Vec<u8>>>,
    /// A terminal's size and whether what it prints is held, as the home said them last.
    terminal: Option<watch::Sender<TerminalState>>,
    checkout: Option<PathBuf>,
    /// Where what it says goes, and what of it the home has, through its stream ending.
    link: Arc<HelperLink>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TerminalState {
    cols: u16,
    rows: u16,
    held: bool,
}

enum Program {
    Shell(String),
    Provider {
        executable: PathBuf,
        args: Vec<String>,
    },
    Terminal {
        cols: u16,
        rows: u16,
    },
}

impl ManagedCommands {
    pub(crate) fn new(
        run_id: &str,
        root: &Path,
        parent: &str,
        tools: &[String],
        outgoing: Sender,
    ) -> Self {
        Self {
            run_id: run_id.to_owned(),
            root: root.to_owned(),
            parent: parent.to_owned(),
            tools: tools.to_vec(),
            outgoing,
            active: HashMap::new(),
            pending: None,
            tasks: JoinSet::new(),
            previews: JoinSet::new(),
        }
    }

    pub(crate) fn has_commands(&self) -> bool {
        !self.tasks.is_empty() || !self.previews.is_empty()
    }

    /// Its stream ended, its run kept: its commands, helpers and terminals go on, what they say held for its home to take
    /// up again (`resume`); its previews stop, and a helper still uploading isn't started.
    pub(crate) fn detach(&mut self) {
        let (gone, _) = mpsc::channel(1);
        self.outgoing = gone;
        self.pending = None;
        self.previews.abort_all();
        for command in self.active.values() {
            command.link.detach();
        }
    }

    /// Taken up on a stream again: each command its home names goes on there, from what the home has of what it said; any
    /// other stops. What it took of what the home sent each, for the home to send the rest again.
    pub(crate) fn resume(
        &mut self,
        outgoing: Sender,
        wanted: &[AgentHelperResume],
    ) -> Vec<AgentHelperResumed> {
        self.outgoing = outgoing;
        let mut resumed = Vec::new();
        for (id, command) in &self.active {
            let named = wanted.iter().find(|one| &one.command_id == id);
            let link = &command.link;
            match named {
                Some(named) if !link.ended() && link.said().again_from(named.output_received) => {
                    resumed.push(AgentHelperResumed {
                        command_id: id.clone(),
                        input_received: link.input_received(),
                    });
                }
                _ => {
                    command.stop.send_replace(true);
                }
            }
        }
        resumed
    }

    /// The commands taken up go on to its stream, once it has said so: what each held first.
    pub(crate) fn attach(&self, resumed: &[AgentHelperResumed]) {
        for one in resumed {
            if let Some(command) = self.active.get(&one.command_id) {
                command.link.attach(self.outgoing.clone());
            }
        }
    }

    /// Opens a preview of a command's server over `channel`, at `pace` where it is given (agent_preview.rs).
    pub(crate) fn preview(
        &mut self,
        request: AgentPreviewOpen,
        channel: Channel,
        pace: Option<Arc<PreviewPace>>,
    ) {
        let Some(managed) = request
            .managed
            .filter(|managed| managed.run_id == self.run_id)
        else {
            return;
        };
        let Ok(port) = u16::try_from(request.port) else {
            return;
        };
        if port == 0 || !valid_id(&request.tunnel_id, "prv_") || self.previews.len() >= 4 {
            return;
        }
        let Some(command) = self.active.get(&managed.command_id) else {
            return;
        };
        if command.input.is_some() {
            return;
        }
        let Some(group) = command.group.borrow().clone() else {
            return;
        };
        let mut stopped = command.stop.subscribe();
        let mut process = command.group.clone();
        if *stopped.borrow_and_update() || process.borrow_and_update().is_none() {
            return;
        }
        self.previews.spawn(async move {
            tokio::select! {
                _ = stopped.changed() => {},
                _ = process.changed() => {},
                _ = forward_preview(channel, request.tunnel_id, group, port, pace) => {},
            }
        });
    }

    pub(crate) fn start(&mut self, request: AgentManagedStart) -> io::Result<()> {
        self.launch(
            request.managed,
            request.directory,
            Program::Shell(request.command),
            HelperFiles::default(),
        )
    }

    /// A terminal in the run's folder, `directory` within it: its shell in a pseudo-terminal of the size the home gave.
    pub(crate) fn terminal(&mut self, request: AgentTerminalStart) -> io::Result<()> {
        self.launch(
            request.managed,
            request.directory,
            Program::Terminal {
                cols: side(request.cols),
                rows: side(request.rows),
            },
            HelperFiles::default(),
        )
    }

    /// A terminal's new size, or what it prints held or let go: to its unit, as it next reads.
    pub(crate) fn terminal_size(&self, request: AgentTerminalSize) -> io::Result<()> {
        let terminal = self.terminal_of(request.managed)?;
        terminal.send_modify(|state| {
            state.cols = side(request.cols);
            state.rows = side(request.rows);
        });
        Ok(())
    }

    pub(crate) fn terminal_flow(&self, request: AgentTerminalFlow) -> io::Result<()> {
        let terminal = self.terminal_of(request.managed)?;
        terminal.send_modify(|state| state.held = request.paused);
        Ok(())
    }

    fn terminal_of(
        &self,
        managed: Option<AgentManagedRef>,
    ) -> io::Result<&watch::Sender<TerminalState>> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid worker terminal identity",
            )
        };
        let managed = managed
            .filter(|id| id.run_id == self.run_id && valid_id(&id.command_id, "proc_"))
            .ok_or_else(invalid)?;
        // One that ended in between: what was said for it is no longer anyone's.
        static ENDED: std::sync::OnceLock<watch::Sender<TerminalState>> =
            std::sync::OnceLock::new();
        Ok(match self.active.get(&managed.command_id) {
            Some(command) => command.terminal.as_ref().ok_or_else(invalid)?,
            None => ENDED.get_or_init(|| {
                watch::channel(TerminalState {
                    cols: 80,
                    rows: 24,
                    held: false,
                })
                .0
            }),
        })
    }

    pub(crate) fn helper(
        &mut self,
        request: AgentHelperStart,
        provider: &Provider,
    ) -> io::Result<()> {
        let program = Program::Provider {
            executable: provider.executable.clone(),
            args: provider.args.clone(),
        };
        if request.checkout.is_none() && request.skills.is_none() {
            return self.launch(
                request.managed,
                request.directory,
                program,
                HelperFiles::default(),
            );
        }
        let managed = self.validate(request.managed)?;
        if self.pending.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Another helper upload is pending",
            ));
        }
        let checkout = request
            .checkout
            .map(|source| {
                let scope = format!("{}-{}", managed.run_id, managed.command_id);
                let site = self
                    .root
                    .parent()
                    .ok_or_else(|| io::Error::other("No helper workspace root"))?;
                let destination = site.join(&scope);
                let transfer =
                    WorkspaceTransfer::create(destination.clone(), &scope, &source, site)?;
                Ok::<_, io::Error>(CheckoutUpload {
                    destination,
                    source,
                    transfer,
                })
            })
            .transpose()?;
        let skills = request
            .skills
            .map(|descriptor| {
                let size = descriptor.size as usize;
                if size == 0 || size > MAX_SKILL_BYTES || descriptor.sha256.len() != 32 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Invalid worker helper skill upload",
                    ));
                }
                Ok(SkillUpload {
                    descriptor,
                    bytes: Vec::with_capacity(size),
                })
            })
            .transpose()?;
        // Its copy fetched from its code host, with nothing sent and no skills: nothing is to come, so it starts now.
        if skills.is_none()
            && checkout
                .as_ref()
                .is_some_and(|upload| upload.transfer.complete())
        {
            return self.launch(
                Some(managed),
                request.directory,
                program,
                HelperFiles {
                    checkout,
                    skills: None,
                },
            );
        }
        self.pending = Some(PendingHelper {
            managed,
            directory: request.directory,
            provider: program,
            checkout,
            skills,
        });
        Ok(())
    }

    pub(crate) async fn receive_upload(
        &mut self,
        frame: AgentManagedInput,
        skill: bool,
    ) -> io::Result<()> {
        let bad_frame = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid worker helper upload frame",
            )
        };
        let pending = self.pending.as_mut().ok_or_else(bad_frame)?;
        if frame.managed.as_ref() != Some(&pending.managed)
            || frame.data.is_empty()
            || frame.data.len() > CHUNK_BYTES
        {
            return Err(bad_frame());
        }
        if skill {
            if pending
                .checkout
                .as_ref()
                .is_some_and(|upload| !upload.transfer.complete())
            {
                return Err(bad_frame());
            }
            let upload = pending.skills.as_mut().ok_or_else(bad_frame)?;
            let size = upload.descriptor.size as usize;
            if upload.bytes.len() + frame.data.len() > size {
                return Err(bad_frame());
            }
            upload.bytes.extend_from_slice(&frame.data);
            if upload.bytes.len() != size {
                return Ok(());
            }
        } else {
            let upload = pending.checkout.as_mut().ok_or_else(bad_frame)?;
            upload.transfer.put(&frame.data)?;
            if !upload.transfer.complete() || pending.skills.is_some() {
                return Ok(());
            }
        }
        let pending = self
            .pending
            .take()
            .expect("the helper has a completed upload");
        let chosen = pending
            .skills
            .map(|upload| {
                let digest = ring::digest::digest(&ring::digest::SHA256, &upload.bytes);
                if digest.as_ref() != upload.descriptor.sha256 {
                    return Err(bad_frame());
                }
                AgentSkillFiles::decode(upload.bytes.as_slice()).map_err(io::Error::other)
            })
            .transpose();
        match chosen {
            Ok(skills) if self.can_launch(&pending.managed) => self.launch(
                Some(pending.managed),
                pending.directory,
                pending.provider,
                HelperFiles {
                    checkout: pending.checkout,
                    skills,
                },
            ),
            _ => {
                self.finish_pending(pending.managed, AgentRunOutcome::StartFailed)
                    .await
            }
        }
    }

    pub(crate) fn checkout(&self, id: &str) -> Option<&Path> {
        let command = self.active.get(id)?;
        if *command.stop.borrow() || command.group.borrow().is_none() {
            return None;
        }
        command.checkout.as_deref()
    }

    async fn finish_pending(
        &self,
        managed: AgentManagedRef,
        outcome: AgentRunOutcome,
    ) -> io::Result<()> {
        send(
            &self.outgoing,
            WorkerMessage::ManagedExit(AgentManagedExit {
                managed: Some(managed),
                outcome: outcome.into(),
                exit_code: None,
            }),
        )
        .await
    }

    pub(crate) fn input(&self, request: AgentManagedInput) -> io::Result<()> {
        let Some(managed) = request
            .managed
            .filter(|id| id.run_id == self.run_id && valid_id(&id.command_id, "proc_"))
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid worker helper identity",
            ));
        };
        if request.data.is_empty() || request.data.len() > CHUNK_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid worker helper input",
            ));
        }
        if let Some(command) = self.active.get(&managed.command_id)
            && let Some(input) = &command.input
        {
            let count = request.data.len();
            if input.try_send(request.data).is_err() {
                // More than it holds, unread: it can't take what comes next in order, so it stops, and the log says why.
                eprintln!(
                    "Stopped helper {}: it was sent more than it could hold before reading it",
                    managed.command_id
                );
                command.stop.send_replace(true);
            } else {
                command.link.took(count);
            }
        }
        Ok(())
    }

    /// As many as its computer has room for: each is a unit of its own, which systemd refuses where there is none.
    fn can_launch(&self, managed: &AgentManagedRef) -> bool {
        !self.active.contains_key(&managed.command_id)
            && self
                .pending
                .as_ref()
                .is_none_or(|pending| pending.managed.command_id != managed.command_id)
    }

    fn validate(&self, managed: Option<AgentManagedRef>) -> io::Result<AgentManagedRef> {
        let Some(managed) =
            managed.filter(|id| id.run_id == self.run_id && valid_id(&id.command_id, "proc_"))
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid managed command identity",
            ));
        };
        if !self.can_launch(&managed) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Duplicate managed command",
            ));
        }
        Ok(managed)
    }

    fn launch(
        &mut self,
        managed: Option<AgentManagedRef>,
        directory: String,
        program: Program,
        files: HelperFiles,
    ) -> io::Result<()> {
        let managed = self.validate(managed)?;
        let (stop, stopped) = watch::channel(false);
        let (process, group) = watch::channel(None);
        let (input, incoming) = match program {
            Program::Provider { .. } => {
                let (send, receive) = mpsc::channel(HELPER_INPUT);
                (Some(send), Some(receive))
            }
            Program::Terminal { .. } => {
                let (send, receive) = mpsc::channel(TERMINAL_INPUT);
                (Some(send), Some(receive))
            }
            Program::Shell(_) => (None, None),
        };
        let (terminal, shown) = match program {
            Program::Terminal { cols, rows } => {
                let (send, receive) = watch::channel(TerminalState {
                    cols,
                    rows,
                    held: false,
                });
                (Some(send), Some(receive))
            }
            _ => (None, None),
        };
        let link = HelperLink::new(self.outgoing.clone());
        self.active.insert(
            managed.command_id.clone(),
            ActiveCommand {
                stop,
                group,
                input,
                terminal,
                checkout: files
                    .checkout
                    .as_ref()
                    .map(|upload| upload.destination.clone()),
                link: link.clone(),
            },
        );
        let root = self.root.to_owned();
        let parent = self.parent.to_owned();
        let tools = self.tools.clone();
        self.tasks.spawn(async move {
            let requested = Command {
                managed,
                root,
                parent,
                tools,
                directory,
                program,
                link,
            };
            let asked = stopped.clone();
            let (outcome, exit_code) = requested
                .run(stopped, process, incoming, shown, files)
                .await;
            requested.finish(asked, outcome, exit_code).await;
            requested.link.end();
            requested.managed.command_id
        });
        Ok(())
    }

    /// Its home has a command's end: what it kept of it goes.
    pub(crate) fn ended(&self, request: &AgentManagedRef) -> io::Result<()> {
        if request.run_id != self.run_id || !valid_id(&request.command_id, "proc_") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid managed command end",
            ));
        }
        if let Some(command) = self.active.get(&request.command_id) {
            command.link.heard_end();
        }
        Ok(())
    }

    pub(crate) async fn stop(&mut self, request: AgentManagedRef) -> io::Result<()> {
        if request.run_id != self.run_id || !valid_id(&request.command_id, "proc_") {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid managed command stop",
            ));
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.managed == request)
        {
            self.pending = None;
            return self.finish_pending(request, AgentRunOutcome::Stopped).await;
        }
        if let Some(command) = self.active.get(&request.command_id) {
            command.stop.send_replace(true);
        }
        Ok(())
    }

    pub(crate) async fn finished(&mut self) -> Result<(), Failure> {
        tokio::select! {
            result = self.tasks.join_next(), if !self.tasks.is_empty() => {
                if let Some(result) = result { self.active.remove(&result?); }
            }
            _ = self.previews.join_next(), if !self.previews.is_empty() => {}
        }
        Ok(())
    }
}

struct Command {
    managed: AgentManagedRef,
    root: PathBuf,
    parent: String,
    tools: Vec<String>,
    directory: String,
    program: Program,
    link: Arc<HelperLink>,
}

/// What goes to its home next of what a command says: the name of what runs in front of a terminal, where its home
/// hasn't it, or a piece of what it printed.
enum Next {
    Front(String),
    Piece(Vec<u8>),
}

/// What its unit's output gave: a terminal's next frame's kind, or so many bytes of a command's or a helper's.
enum Heard {
    Kind(u8),
    Bytes(usize),
}

/// How a command's unit ended, by its guardian's exit.
fn ended_as(code: Option<i32>) -> (AgentRunOutcome, Option<u32>) {
    match code.and_then(|code| u8::try_from(code).ok()) {
        Some(code) if launch_failure(code).is_some() => (AgentRunOutcome::StartFailed, None),
        None | Some(ORPHANED) => (AgentRunOutcome::Unconfirmed, None),
        Some(code) => (AgentRunOutcome::Exited, Some(u32::from(code))),
    }
}

impl Command {
    async fn run(
        &self,
        mut stopped: watch::Receiver<bool>,
        process: watch::Sender<Option<PathBuf>>,
        incoming: Option<mpsc::Receiver<Vec<u8>>>,
        shown: Option<watch::Receiver<TerminalState>>,
        files: HelperFiles,
    ) -> (AgentRunOutcome, Option<u32>) {
        if *stopped.borrow() {
            return (AgentRunOutcome::Stopped, None);
        }
        let checkout = if let Some(upload) = files.checkout {
            tokio::select! {
                biased;
                _ = stopped.changed() => return (AgentRunOutcome::Stopped, None),
                installed = upload.transfer.install(&upload.source) => match installed {
                    Ok(checkout) => Some(checkout),
                    Err(error) => {
                        eprintln!("Could not install a helper checkout: {error}");
                        return (AgentRunOutcome::StartFailed, None);
                    }
                },
            }
        } else {
            None
        };
        let _skill_directory = if let Some(skills) = files.skills {
            let root = self.root.clone();
            let scope = format!("{}-{}", self.managed.run_id, self.managed.command_id);
            match tokio::task::spawn_blocking(move || SkillDirectory::write(&root, &scope, skills))
                .await
            {
                Ok(Ok(directory)) => Some(directory),
                _ => return (AgentRunOutcome::StartFailed, None),
            }
        } else {
            None
        };
        if *stopped.borrow() {
            return (AgentRunOutcome::Stopped, None);
        }
        let Ok(mut unit) = self.open(checkout.as_deref().unwrap_or(&self.root)).await else {
            return (AgentRunOutcome::StartFailed, None);
        };
        process.send_replace(Some(unit.group.clone()));
        let result = self.serve(&mut unit, stopped, incoming, shown).await;
        process.send_replace(None);
        if !stop_group(&unit.name, &unit.group).await {
            return (AgentRunOutcome::Unconfirmed, None);
        }
        result.unwrap_or((AgentRunOutcome::Unconfirmed, None))
    }

    async fn open(&self, root: &Path) -> Result<AgentUnit, Failure> {
        let cwd = workspace_folder(root, Path::new(&self.directory))?;
        let name = format!(
            "althar-managed-{}-{}.service",
            self.managed.run_id, self.managed.command_id
        );
        let mut args = vec!["--agent-unit".into()];
        match &self.program {
            Program::Terminal { cols, rows } => args = terminal_args(*cols, *rows, &login_shell()),
            Program::Shell(text) => {
                if text.len() > CHUNK_BYTES || text.contains('\0') || text.trim().is_empty() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Invalid managed command",
                    )
                    .into());
                }
                args.extend([
                    "/bin/sh".into(),
                    "-c".into(),
                    OsString::from(format!("exec 2>&1\n{text}")),
                ]);
            }
            Program::Provider {
                executable,
                args: fixed,
            } => {
                args.push(executable.clone().into_os_string());
                args.extend(fixed.iter().map(OsString::from));
            }
        }
        AgentUnit::open_with(name, &cwd, &args, Some(&self.parent), &self.tools).await
    }

    /// Serves its unit until it ends or is stopped: what it says goes to the stream its home has it on now, and is held
    /// while there is none, said again from where the home's copy stops once it is taken up again (agent_said.rs); it
    /// waits to say more while too much is held. A terminal's comes in frames, with what runs in front of it, said again
    /// to each stream that takes it up; its size and whether what it prints is held go to it as the home says them.
    async fn serve(
        &self,
        unit: &mut AgentUnit,
        mut stopped: watch::Receiver<bool>,
        mut incoming: Option<mpsc::Receiver<Vec<u8>>>,
        mut shown: Option<watch::Receiver<TerminalState>>,
    ) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
        if *stopped.borrow_and_update() {
            return Ok((AgentRunOutcome::Stopped, None));
        }
        unit_start(&mut unit.input).await?;
        let link = &self.link;
        let mut to = link.subscribe();
        let mut sender = to.borrow_and_update().clone();
        // Ready on the stream it started on. One that ended meanwhile: its home stops it, never having had it.
        if let Some(sender) = &sender {
            let _ = send(sender, WorkerMessage::ManagedReady(self.managed.clone())).await;
        }
        let mut said = shown.as_mut().map(|shown| *shown.borrow_and_update());
        let terminal = said.is_some();
        // What runs in front of a terminal, as it said last, and whether its home has that.
        let mut front: Option<String> = None;
        let mut front_went = true;
        // A stream its words couldn't go on: they wait for the next.
        let mut broken = false;
        let mut data = vec![0; CHUNK_BYTES];
        loop {
            let next = match (&sender, broken) {
                (Some(_), false) => front
                    .clone()
                    .filter(|_| !front_went)
                    .map(Next::Front)
                    .or_else(|| link.said().next(CHUNK_BYTES).map(Next::Piece)),
                _ => None,
            };
            let room = link.said().unsent() < HELD;
            let going = async {
                match (&sender, &next) {
                    (Some(sender), Some(Next::Front(name))) => {
                        send(
                            sender,
                            WorkerMessage::TerminalFront(AgentTerminalFront {
                                managed: Some(self.managed.clone()),
                                name: name.clone(),
                            }),
                        )
                        .await
                    }
                    (Some(sender), Some(Next::Piece(piece))) => {
                        send(
                            sender,
                            WorkerMessage::ManagedOutput(AgentManagedOutput {
                                managed: Some(self.managed.clone()),
                                data: piece.clone(),
                            }),
                        )
                        .await
                    }
                    _ => std::future::pending().await,
                }
            };
            let reshaped = async {
                match &mut shown {
                    Some(shown) => shown.changed().await,
                    None => std::future::pending().await,
                }
            };
            let typed = async {
                match &mut incoming {
                    Some(source) => source.recv().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                _ = stopped.changed() => return Ok((AgentRunOutcome::Stopped, None)),
                changed = to.changed() => {
                    changed?;
                    sender = to.borrow_and_update().clone();
                    broken = false;
                    front_went = front.is_none();
                }
                changed = reshaped => {
                    changed?;
                    let (Some(shown), Some(before)) = (&mut shown, &mut said) else { continue };
                    let now = *shown.borrow_and_update();
                    timeout(WRITE_WITHIN, async {
                        if (now.cols, now.rows) != (before.cols, before.rows) {
                            unit.input.write_u8(UNIT_SIZE).await?;
                            unit.input.write_u16_le(now.cols).await?;
                            unit.input.write_u16_le(now.rows).await?;
                        }
                        if now.held != before.held {
                            unit.input.write_u8(UNIT_FLOW).await?;
                            unit.input.write_u8(u8::from(now.held)).await?;
                        }
                        Ok::<_, io::Error>(())
                    }).await??;
                    *before = now;
                }
                input = typed => {
                    let Some(input) = input else { return Ok((AgentRunOutcome::Stopped, None)); };
                    timeout(WRITE_WITHIN, unit_write(&mut unit.input, &input)).await??;
                }
                went = going, if next.is_some() => match (went, &next) {
                    (Ok(()), Some(Next::Front(_))) => front_went = true,
                    (Ok(()), Some(Next::Piece(piece))) => link.said().went(piece.len()),
                    _ => broken = true,
                },
                heard = async {
                    if terminal {
                        unit.output.read_u8().await.map(Heard::Kind)
                    } else {
                        unit.output.read(&mut data).await.map(Heard::Bytes)
                    }
                }, if room => {
                    let kind = match heard {
                        Ok(Heard::Kind(kind)) => kind,
                        Ok(Heard::Bytes(size)) if size > 0 => {
                            link.said().take(&data[..size]);
                            continue;
                        }
                        Ok(Heard::Bytes(_)) => {
                            let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                            return Ok(ended_as(result.code()));
                        }
                        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                            let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                            return Ok(ended_as(result.code()));
                        }
                        Err(error) => return Err(error.into()),
                    };
                    let size = usize::from(unit.output.read_u16_le().await?);
                    if size == 0 || size > data.len() {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid terminal output frame").into());
                    }
                    unit.output.read_exact(&mut data[..size]).await?;
                    match kind {
                        PRINTED => link.said().take(&data[..size]),
                        FRONT => {
                            front = Some(String::from_utf8_lossy(&data[..size]).into_owned());
                            front_went = false;
                        }
                        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid terminal output frame").into()),
                    }
                }
            }
        }
    }

    /// A command that ended: the rest of what it said, then how it ended, to its home, once it has it on a stream; and
    /// both kept until its home says it has them (`managed_ended`), said again on the stream that takes the run up where
    /// this one drops first. One its home takes the run up without, having its end, or stopped while no stream has it, is
    /// no one's to hear of.
    async fn finish(
        &self,
        mut stopped: watch::Receiver<bool>,
        outcome: AgentRunOutcome,
        exit_code: Option<u32>,
    ) {
        let link = &self.link;
        let mut to = link.subscribe();
        loop {
            let sender = to.borrow_and_update().clone();
            match sender {
                Some(sender) => {
                    let told = async {
                        loop {
                            let piece = link.said().next(CHUNK_BYTES);
                            let Some(piece) = piece else { break };
                            let count = piece.len();
                            send(
                                &sender,
                                WorkerMessage::ManagedOutput(AgentManagedOutput {
                                    managed: Some(self.managed.clone()),
                                    data: piece,
                                }),
                            )
                            .await?;
                            link.said().went(count);
                        }
                        send(
                            &sender,
                            WorkerMessage::ManagedExit(AgentManagedExit {
                                managed: Some(self.managed.clone()),
                                outcome: outcome.into(),
                                exit_code,
                            }),
                        )
                        .await
                    };
                    let told = tokio::select! {
                        told = told => told.is_ok(),
                        changed = to.changed() => if changed.is_err() { return } else { continue },
                    };
                    if told {
                        tokio::select! {
                            () = link.end_heard() => return,
                            changed = to.changed() => if changed.is_err() { return } else { continue },
                        }
                    }
                }
                None if *stopped.borrow() => return,
                None => {}
            }
            tokio::select! {
                changed = to.changed() => if changed.is_err() { return },
                changed = stopped.changed() => if changed.is_err() { return },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "war_0123456789abcdef0123456789abcdef";
    const ENDED: &str = "proc_0123456789abcdef0123456789abcdef";

    fn named(run_id: &str, command_id: &str) -> Option<AgentManagedRef> {
        Some(AgentManagedRef {
            run_id: run_id.into(),
            command_id: command_id.into(),
        })
    }

    #[tokio::test]
    async fn refuses_what_names_no_command_of_its_run_and_lets_go_of_what_names_one_that_ended()
    -> io::Result<()> {
        let (outgoing, mut frames) = mpsc::channel(4);
        let mut commands =
            ManagedCommands::new(RUN, Path::new("/nonexistent"), "run.scope", &[], outgoing);
        assert!(!commands.has_commands());
        // None, another run's, or a command ID that isn't one.
        for refused in [
            None,
            named("war_ffffffffffffffffffffffffffffffff", ENDED),
            named(RUN, "proc_1"),
        ] {
            let start = AgentManagedStart {
                managed: refused.clone(),
                command: "true".into(),
                ..Default::default()
            };
            assert!(commands.start(start).is_err());
            let size = AgentTerminalSize {
                managed: refused.clone(),
                cols: 80,
                rows: 24,
            };
            assert!(commands.terminal_size(size).is_err());
            let flow = AgentTerminalFlow {
                managed: refused.clone(),
                paused: true,
            };
            assert!(commands.terminal_flow(flow).is_err());
            let input = AgentManagedInput {
                managed: refused.clone(),
                data: b"y\n".to_vec(),
            };
            assert!(commands.input(input).is_err());
            if let Some(refused) = refused {
                assert!(commands.stop(refused).await.is_err());
            }
        }
        // One that ended in between: what the home says of it goes nowhere, but more than a frame holds is its mistake.
        let size = AgentTerminalSize {
            managed: named(RUN, ENDED),
            cols: 120,
            rows: 40,
        };
        assert!(commands.terminal_size(size).is_ok());
        let flow = AgentTerminalFlow {
            managed: named(RUN, ENDED),
            paused: true,
        };
        assert!(commands.terminal_flow(flow).is_ok());
        let input = |data: Vec<u8>| AgentManagedInput {
            managed: named(RUN, ENDED),
            data,
        };
        assert!(commands.input(input(b"y\n".to_vec())).is_ok());
        assert!(commands.input(input(Vec::new())).is_err());
        assert!(commands.input(input(vec![b'y'; CHUNK_BYTES + 1])).is_err());
        if let Some(ended) = named(RUN, ENDED) {
            commands.stop(ended).await?;
        }
        assert!(commands.checkout(ENDED).is_none());
        // Its stream ends and is taken up again: it has nothing to go on with.
        commands.detach();
        let (again, _) = mpsc::channel(4);
        let wanted = AgentHelperResume {
            command_id: ENDED.into(),
            output_received: 0,
        };
        let resumed = commands.resume(again, &[wanted]);
        assert!(resumed.is_empty());
        commands.attach(&resumed);
        assert!(!commands.has_commands());
        assert!(frames.try_recv().is_err());
        Ok(())
    }

    /// A helper started for its lead, which reads nothing yet: what it is sent waits for it, as its agent starts.
    fn unread_helper(
        commands: &mut ManagedCommands,
    ) -> (watch::Receiver<bool>, mpsc::Receiver<Vec<u8>>) {
        let (stop, stopped) = watch::channel(false);
        let (_, group) = watch::channel(None);
        let (input, unread) = mpsc::channel(HELPER_INPUT);
        let (outgoing, _) = mpsc::channel(4);
        commands.active.insert(
            ENDED.into(),
            ActiveCommand {
                stop,
                group,
                input: Some(input),
                terminal: None,
                checkout: None,
                link: HelperLink::new(outgoing),
            },
        );
        (stopped, unread)
    }

    #[tokio::test]
    async fn a_helper_still_starting_takes_a_leads_first_prompt_whole() -> io::Result<()> {
        let (outgoing, _frames) = mpsc::channel(4);
        let mut commands =
            ManagedCommands::new(RUN, Path::new("/nonexistent"), "run.scope", &[], outgoing);
        let (stopped, mut unread) = unread_helper(&mut commands);
        // A lead's first prompt, its brief and all, as the home sends it, a frame at a time: far past what a helper once held.
        let prompt = vec![b'x'; 512 * 1024];
        for piece in prompt.chunks(CHUNK_BYTES) {
            commands.input(AgentManagedInput {
                managed: named(RUN, ENDED),
                data: piece.to_vec(),
            })?;
        }
        assert!(
            !*stopped.borrow(),
            "a helper that hasn't read yet was stopped"
        );
        // All of it waits for the agent, in order.
        let mut read = 0;
        while let Ok(piece) = unread.try_recv() {
            read += piece.len();
        }
        assert_eq!(read, prompt.len());
        Ok(())
    }

    #[tokio::test]
    async fn a_helper_sent_more_than_it_holds_unread_stops() -> io::Result<()> {
        let (outgoing, _frames) = mpsc::channel(4);
        let mut commands =
            ManagedCommands::new(RUN, Path::new("/nonexistent"), "run.scope", &[], outgoing);
        let (stopped, _unread) = unread_helper(&mut commands);
        for _ in 0..HELPER_INPUT {
            commands.input(AgentManagedInput {
                managed: named(RUN, ENDED),
                data: vec![b'x'; CHUNK_BYTES],
            })?;
        }
        assert!(!*stopped.borrow());
        // Past what its home keeps to send again: it couldn't take what comes next in order.
        commands.input(AgentManagedInput {
            managed: named(RUN, ENDED),
            data: b"y".to_vec(),
        })?;
        assert!(*stopped.borrow());
        Ok(())
    }
}
