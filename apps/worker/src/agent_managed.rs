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
    time::{Instant, timeout, timeout_at},
};
use tonic::transport::Channel;

use crate::{
    agent::{
        AgentUnit, CHUNK_BYTES, Failure, LOST_LEASE, Provider, STOP_TIMEOUT, Sender,
        launch_failure, local_deadline, send, stop_group, unit_write, update_unit_lease,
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

/// What a helper may be sent before it reads it, in pieces; a terminal, which a paste can fill, more.
const HELPER_INPUT: usize = 48;
const TERMINAL_INPUT: usize = 1024;

pub(crate) struct ManagedCommands {
    run_id: String,
    root: PathBuf,
    parent: String,
    /// The tools the run's setup installs (`name@version`): each command and helper finds them first, as its agent does.
    tools: Vec<String>,
    outgoing: Sender,
    /// Its helpers go on through the stream ending, for its home to take up again with its run (agent_said.rs).
    keeps_helpers: bool,
    lease: watch::Sender<Instant>,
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
    /// A helper kept through its stream ending: where what it says goes, and what of it the home has.
    link: Option<Arc<HelperLink>>,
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
        until: Instant,
        keeps_helpers: bool,
    ) -> Self {
        let (lease, _) = watch::channel(until);
        Self {
            run_id: run_id.to_owned(),
            root: root.to_owned(),
            parent: parent.to_owned(),
            tools: tools.to_vec(),
            outgoing,
            keeps_helpers,
            lease,
            active: HashMap::new(),
            pending: None,
            tasks: JoinSet::new(),
            previews: JoinSet::new(),
        }
    }

    pub(crate) fn has_commands(&self) -> bool {
        !self.tasks.is_empty() || !self.previews.is_empty()
    }

    pub(crate) fn renew(&self, until: Instant) {
        self.lease.send_replace(until);
    }

    /// Its stream ended, its run kept: its helpers go on, what they say held for its home to take up again (`resume`);
    /// its commands, terminals and previews stop, and a helper still uploading isn't started.
    pub(crate) fn detach(&mut self) {
        let (gone, _) = mpsc::channel(1);
        self.outgoing = gone;
        self.pending = None;
        self.previews.abort_all();
        for command in self.active.values() {
            match &command.link {
                Some(link) => link.detach(),
                None => {
                    command.stop.send_replace(true);
                }
            }
        }
    }

    /// Taken up on a stream again: each helper its home names goes on there, from what the home has of what it said; any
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
            match (&command.link, named) {
                (Some(link), Some(named))
                    if !link.ended() && link.said().again_from(named.output_received) =>
                {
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

    /// The helpers taken up go on to its stream, once it has said so: what each held first.
    pub(crate) fn attach(&self, resumed: &[AgentHelperResumed]) {
        for one in resumed {
            if let Some(link) = self
                .active
                .get(&one.command_id)
                .and_then(|command| command.link.as_ref())
            {
                link.attach(self.outgoing.clone());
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
                command.stop.send_replace(true);
            } else if let Some(link) = &command.link {
                link.took(count);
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
        let link = (self.keeps_helpers && matches!(program, Program::Provider { .. }))
            .then(|| HelperLink::new(self.outgoing.clone()));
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
        let outgoing = self.outgoing.clone();
        let lease = self.lease.subscribe();
        self.tasks.spawn(async move {
            let requested = Command {
                managed,
                root,
                parent,
                tools,
                outgoing,
                directory,
                program,
                link,
            };
            let asked = stopped.clone();
            let (outcome, exit_code) = requested
                .run(lease, stopped, process, incoming, shown, files)
                .await;
            let id = requested.managed.command_id.clone();
            if let Some(link) = &requested.link {
                requested.finish_kept(link, asked, outcome, exit_code).await;
                link.end();
                return id;
            }
            let _ = send(
                &requested.outgoing,
                WorkerMessage::ManagedExit(AgentManagedExit {
                    managed: Some(requested.managed),
                    outcome: outcome.into(),
                    exit_code,
                }),
            )
            .await;
            id
        });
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
    outgoing: Sender,
    directory: String,
    program: Program,
    link: Option<Arc<HelperLink>>,
}

impl Command {
    async fn run(
        &self,
        mut lease: watch::Receiver<Instant>,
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
            let installation = upload.transfer.install(&upload.source);
            tokio::pin!(installation);
            loop {
                let until = *lease.borrow_and_update();
                tokio::select! {
                    biased;
                    _ = stopped.changed() => return (AgentRunOutcome::Stopped, None),
                    _ = tokio::time::sleep_until(until) => return (AgentRunOutcome::Unconfirmed, None),
                    Ok(()) = lease.changed() => {},
                    installed = &mut installation => match installed {
                        Ok(checkout) => break Some(checkout),
                        Err(error) => {
                            eprintln!("Could not install a helper checkout: {error}");
                            return (AgentRunOutcome::StartFailed, None);
                        }
                    },
                }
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
        let initial = *lease.borrow_and_update();
        let Ok(Ok(mut unit)) = timeout_at(
            initial,
            self.open(checkout.as_deref().unwrap_or(&self.root)),
        )
        .await
        else {
            return (AgentRunOutcome::StartFailed, None);
        };
        process.send_replace(Some(unit.group.clone()));
        let result = match (shown, &self.link) {
            (Some(shown), _) => {
                self.serve_terminal(&mut unit, &mut lease, stopped, incoming, shown)
                    .await
            }
            (None, Some(link)) => {
                self.serve_kept(&mut unit, &mut lease, stopped, incoming, link)
                    .await
            }
            (None, None) => self.serve(&mut unit, &mut lease, stopped, incoming).await,
        };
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

    /// A terminal's unit: what its shell prints comes in frames, with what runs in front of it; its size and whether what
    /// it prints is held go to it as the home says them.
    async fn serve_terminal(
        &self,
        unit: &mut AgentUnit,
        lease: &mut watch::Receiver<Instant>,
        mut stopped: watch::Receiver<bool>,
        mut incoming: Option<mpsc::Receiver<Vec<u8>>>,
        mut shown: watch::Receiver<TerminalState>,
    ) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
        if *stopped.borrow_and_update() {
            return Ok((AgentRunOutcome::Stopped, None));
        }
        let mut until = *lease.borrow_and_update();
        timeout_at(until, unit.input.write_u64_le(local_deadline(until))).await??;
        timeout_at(
            until,
            send(
                &self.outgoing,
                WorkerMessage::ManagedReady(self.managed.clone()),
            ),
        )
        .await??;
        let mut said = *shown.borrow_and_update();
        let mut data = vec![0; CHUNK_BYTES];
        loop {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(until) => return Ok((AgentRunOutcome::Unconfirmed, None)),
                _ = stopped.changed() => return Ok((AgentRunOutcome::Stopped, None)),
                changed = lease.changed() => {
                    changed?;
                    until = *lease.borrow_and_update();
                    update_unit_lease(&mut unit.input, until).await?;
                }
                changed = shown.changed() => {
                    changed?;
                    let now = *shown.borrow_and_update();
                    timeout_at(until, async {
                        if (now.cols, now.rows) != (said.cols, said.rows) {
                            unit.input.write_u8(UNIT_SIZE).await?;
                            unit.input.write_u16_le(now.cols).await?;
                            unit.input.write_u16_le(now.rows).await?;
                        }
                        if now.held != said.held {
                            unit.input.write_u8(UNIT_FLOW).await?;
                            unit.input.write_u8(u8::from(now.held)).await?;
                        }
                        Ok::<_, io::Error>(())
                    }).await??;
                    said = now;
                }
                input = async { match &mut incoming { Some(source) => source.recv().await, None => std::future::pending().await } } => {
                    let Some(input) = input else { return Ok((AgentRunOutcome::Stopped, None)); };
                    timeout_at(until, unit_write(&mut unit.input, &input)).await??;
                }
                kind = unit.output.read_u8() => {
                    let kind = match kind {
                        Ok(kind) => kind,
                        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                            let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                            return Ok(match result.code().and_then(|code| u8::try_from(code).ok()) {
                                Some(code) if launch_failure(code).is_some() => (AgentRunOutcome::StartFailed, None),
                                None | Some(LOST_LEASE) => (AgentRunOutcome::Unconfirmed, None),
                                Some(code) => (AgentRunOutcome::Exited, Some(u32::from(code))),
                            });
                        }
                        Err(error) => return Err(error.into()),
                    };
                    let size = usize::from(unit.output.read_u16_le().await?);
                    if size == 0 || size > data.len() {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid terminal output frame").into());
                    }
                    unit.output.read_exact(&mut data[..size]).await?;
                    let message = match kind {
                        PRINTED => WorkerMessage::ManagedOutput(AgentManagedOutput { managed: Some(self.managed.clone()), data: data[..size].to_vec() }),
                        FRONT => WorkerMessage::TerminalFront(AgentTerminalFront {
                            managed: Some(self.managed.clone()),
                            name: String::from_utf8_lossy(&data[..size]).into_owned(),
                        }),
                        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid terminal output frame").into()),
                    };
                    timeout_at(until, send(&self.outgoing, message)).await??;
                }
            }
        }
    }

    async fn serve(
        &self,
        unit: &mut AgentUnit,
        lease: &mut watch::Receiver<Instant>,
        mut stopped: watch::Receiver<bool>,
        mut incoming: Option<mpsc::Receiver<Vec<u8>>>,
    ) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
        if *stopped.borrow_and_update() {
            return Ok((AgentRunOutcome::Stopped, None));
        }
        let mut until = *lease.borrow_and_update();
        timeout_at(until, unit.input.write_u64_le(local_deadline(until))).await??;
        timeout_at(
            until,
            send(
                &self.outgoing,
                WorkerMessage::ManagedReady(self.managed.clone()),
            ),
        )
        .await??;
        let mut data = [0; CHUNK_BYTES];
        loop {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(until) => return Ok((AgentRunOutcome::Unconfirmed, None)),
                _ = stopped.changed() => return Ok((AgentRunOutcome::Stopped, None)),
                changed = lease.changed() => {
                    changed?;
                    until = *lease.borrow_and_update();
                    update_unit_lease(&mut unit.input, until).await?;
                }
                input = async { match &mut incoming { Some(source) => source.recv().await, None => std::future::pending().await } } => {
                    let Some(input) = input else { return Ok((AgentRunOutcome::Stopped, None)); };
                    timeout_at(until, unit_write(&mut unit.input, &input)).await??;
                }
                read = unit.output.read(&mut data) => {
                    let size = read?;
                    if size == 0 {
                        let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                        return Ok(match result.code().and_then(|code| u8::try_from(code).ok()) {
                            Some(code) if launch_failure(code).is_some() => (AgentRunOutcome::StartFailed, None),
                            None | Some(LOST_LEASE) => (AgentRunOutcome::Unconfirmed, None),
                            Some(code) => (AgentRunOutcome::Exited, Some(u32::from(code))),
                        });
                    }
                    timeout_at(until, send(&self.outgoing, WorkerMessage::ManagedOutput(AgentManagedOutput { managed: Some(self.managed.clone()), data: data[..size].to_vec() }))).await??;
                }
            }
        }
    }

    /// A helper kept through its stream ending: what it says goes to the stream its home has it on now, and is held while
    /// there is none, said again from where the home's copy stops once it is taken up again (agent_said.rs). It waits to
    /// say more while too much is held.
    async fn serve_kept(
        &self,
        unit: &mut AgentUnit,
        lease: &mut watch::Receiver<Instant>,
        mut stopped: watch::Receiver<bool>,
        mut incoming: Option<mpsc::Receiver<Vec<u8>>>,
        link: &HelperLink,
    ) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
        if *stopped.borrow_and_update() {
            return Ok((AgentRunOutcome::Stopped, None));
        }
        let mut until = *lease.borrow_and_update();
        timeout_at(until, unit.input.write_u64_le(local_deadline(until))).await??;
        let mut to = link.subscribe();
        let mut sender = to.borrow_and_update().clone();
        // Ready on the stream it started on. One that ended meanwhile: its home stops it, never having had it.
        if let Some(sender) = &sender {
            let _ = send(sender, WorkerMessage::ManagedReady(self.managed.clone())).await;
        }
        // A stream its words couldn't go on: they wait for the next.
        let mut broken = false;
        let mut data = [0; CHUNK_BYTES];
        loop {
            let piece = match (&sender, broken) {
                (Some(_), false) => link.said().next(CHUNK_BYTES),
                _ => None,
            };
            let room = link.said().unsent() < HELD;
            let going = async {
                match (&sender, &piece) {
                    (Some(sender), Some(piece)) => {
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
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(until) => return Ok((AgentRunOutcome::Unconfirmed, None)),
                _ = stopped.changed() => return Ok((AgentRunOutcome::Stopped, None)),
                changed = lease.changed() => {
                    changed?;
                    until = *lease.borrow_and_update();
                    update_unit_lease(&mut unit.input, until).await?;
                }
                changed = to.changed() => {
                    changed?;
                    sender = to.borrow_and_update().clone();
                    broken = false;
                }
                input = async { match &mut incoming { Some(source) => source.recv().await, None => std::future::pending().await } } => {
                    let Some(input) = input else { return Ok((AgentRunOutcome::Stopped, None)); };
                    timeout_at(until, unit_write(&mut unit.input, &input)).await??;
                }
                went = going, if piece.is_some() => match went {
                    Ok(()) => link.said().went(piece.as_ref().map_or(0, Vec::len)),
                    Err(_) => broken = true,
                },
                read = unit.output.read(&mut data), if room => {
                    let size = read?;
                    if size == 0 {
                        let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                        return Ok(match result.code().and_then(|code| u8::try_from(code).ok()) {
                            Some(code) if launch_failure(code).is_some() => (AgentRunOutcome::StartFailed, None),
                            None | Some(LOST_LEASE) => (AgentRunOutcome::Unconfirmed, None),
                            Some(code) => (AgentRunOutcome::Exited, Some(u32::from(code))),
                        });
                    }
                    link.said().take(&data[..size]);
                }
            }
        }
    }

    /// A kept helper that ended: the rest of what it said, then how it ended, to its home, once it has it on a stream.
    /// One stopped while no stream has it is no one's to hear of.
    async fn finish_kept(
        &self,
        link: &HelperLink,
        stopped: watch::Receiver<bool>,
        outcome: AgentRunOutcome,
        exit_code: Option<u32>,
    ) {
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
                    tokio::select! {
                        told = told => if told.is_ok() { return },
                        changed = to.changed() => if changed.is_err() { return } else { continue },
                    }
                }
                None if *stopped.borrow() => return,
                None => {}
            }
            if to.changed().await.is_err() {
                return;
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
        let mut commands = ManagedCommands::new(
            RUN,
            Path::new("/nonexistent"),
            "run.scope",
            &[],
            outgoing,
            Instant::now(),
            true,
        );
        assert!(!commands.has_commands());
        commands.renew(Instant::now());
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
}
