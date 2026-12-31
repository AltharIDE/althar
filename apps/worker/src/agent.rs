use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::OsString,
    fs, io,
    os::{
        fd::AsFd,
        unix::fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use prost::Message;
use rustix::process::geteuid;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, duplex},
    net::TcpListener,
    net::unix::pipe::Receiver,
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Instant, MissedTickBehavior, interval, timeout},
};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Streaming, transport::Channel};

use crate::{
    MAX_HELLO_BYTES, PROTOCOL_VERSION,
    agent_capacity::worker_capacity,
    agent_checkpoint::{CheckpointLimits, Written},
    agent_files::{FilePut, finish_put, send_canvases, send_file, send_listing},
    agent_history,
    agent_managed::ManagedCommands,
    agent_readiness::{PROGRAMS, readiness_from, server_program},
    agent_refs::RefsTransfer,
    agent_reservation::{Reservation, agent_service, hold_folder, reserve},
    agent_setup::{
        DESCRIPTOR_BYTES, OUTPUT_BYTES, SetupPlan, TOOLS_VARIABLE, WorkspaceSetup, check_again,
        check_again_after, check_agents, check_programs, install_given_tools, not_set_up, opt_outs,
        passed, set_up_by, set_up_with, tools_of, worker_environment,
    },
    agent_skills::{MAX_BYTES as MAX_SKILL_BYTES, SkillDirectory},
    agent_slots::{AgentSlots, Connection, gone},
    agent_teardown::{COMPOSE, forget_teardown, keep_teardown, stack_of, tear_down},
    agent_tools::forward_tools,
    agent_workspace::{HomeHolds, WorkspaceTransfer, workspace_patch},
    agent_workspace_set::{AgentWorkspace, WorkspaceSet, valid_folder},
    althar_relay::{PreviewPace, RelayNames, relayed_channel},
    cleanup::{forget_run, holds_folder, let_go_task_folders, remove_task_folder, task_folder},
    diagnostic::{DiagnosticJournal, read_credentials},
    grpc::{WorkerEnrollment, control_client, endpoint},
    home_addresses::HomeAddresses,
    project::{cgroup_empty, cgroup_path},
    relay::{WorkerRelay, relay_channel},
    update, valid_id,
    wire::{
        AgentBranchPush, AgentBranchPushed, AgentHelperResume, AgentHelperResumed, AgentHomeFrame,
        AgentRefsResult, AgentRepositoryCheck, AgentRepositoryChecked, AgentRunAccepted,
        AgentRunBytes, AgentRunExit, AgentRunOutcome, AgentRunReady, AgentRunReconcile,
        AgentRunResume, AgentRunStart, AgentSetAside, AgentSkillFiles, AgentSnapshotIndex,
        AgentSnapshotRequest, AgentSnapshotResult, AgentTaskFolder, AgentTaskFolderTorn,
        AgentTaskFoldersKeep, AgentTaskFoldersKept, AgentWorkerCapability, AgentWorkerFrame,
        AgentWorkerHeartbeat, AgentWorkerHello, AgentWorkerMcpCommand, AgentWorkerReadiness,
        AgentWorkerUpdate, AgentWorkerUpdateOutcome, AgentWorkerUpdateState, AgentWorkspaceSetup,
        AgentWorkspaceSetupResult, AgentWorkspaceSetupSource,
        agent_home_frame::Payload as HomeMessage, agent_worker_frame::Payload as WorkerMessage,
    },
};

pub(crate) const CHUNK_BYTES: usize = 2048;
const MAX_CAPABILITIES: usize = 32;
const MAX_MCP_COMMANDS: usize = 16;
/// The most of a run's file work at once: its home has one of each kind going at a time (a file read, a folder listed,
/// a file put, refs brought; packages/worker-protocol's agentFiles.ts), each in its own way, side by side.
const MAX_FILE_WORK: usize = 4;
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the home has to land what a reconcile sent it before it records the run's end: its heartbeats go on meanwhile.
const LANDING_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// As many checkouts as a run has repositories, at most.
const MAX_RECONCILED_CHECKOUTS: usize = 8;
/// Through Althar's relay a stream's connection is a TCP and a TLS handshake to the home by way of its region's nodes,
/// and its hello the home's answer from there: twice the time.
const RELAYED_REPLY_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const STOP_TIMEOUT: Duration = Duration::from_secs(4);
/// How long a unit may leave what the worker writes to it unread before the worker gives it up.
pub(crate) const WRITE_WITHIN: Duration = Duration::from_secs(8);
/// How often the stream that waits for work says its connection is there.
const HEARTBEAT_EVERY: Duration = Duration::from_secs(1);
/// How long a heartbeat may go unanswered before the worker gives its connection up, every stream on it ending, their runs
/// kept for the next to take up again: as long as its home waits for one (packages/worker-protocol's CONNECTION_QUIET_MS).
const CONNECTION_QUIET: Duration = Duration::from_secs(15);
/// How long a unit's guardian waits for its worker's permit to start, which follows its group being recorded.
const PERMIT_WITHIN: Duration = Duration::from_secs(8);
/// In place of an agent's executable: a run's folder opened with no agent of its own, its guardian holding it for as long
/// as its worker does.
pub(crate) const NO_AGENT: &str = "--no-agent";
pub(crate) const READY_MARKER: u8 = 1;
/// How a unit's guardian ends once its worker let it go: the pipe from it closed, or said what it can't read.
pub(crate) const ORPHANED: u8 = 243;
pub(crate) const COULD_NOT_START: u8 = 244;
const NOT_PERMITTED_TO_START: u8 = 245;
const NOTHING_TO_START: u8 = 246;

/// Why a unit's launcher couldn't start its program, by the code it left with: its exit is all the worker hears of it.
pub(crate) fn launch_failure(code: u8) -> Option<&'static str> {
    match code {
        COULD_NOT_START => Some("Could not start the configured agent."),
        NOT_PERMITTED_TO_START => Some("Could not start the configured agent: permission denied."),
        NOTHING_TO_START => Some("Could not start the configured agent: no such program."),
        _ => None,
    }
}
/// The worker's permit to start, first on a unit's pipe, once it recorded the unit's group: then what goes to its program.
pub(crate) const UNIT_START: u8 = 0;
pub(crate) const UNIT_INPUT: u8 = 1;

pub(crate) type Failure = Box<dyn std::error::Error + Send + Sync>;
pub(crate) type Sender = mpsc::Sender<AgentWorkerFrame>;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn provider_id(id: &str) -> bool {
    id.len() <= 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

pub(crate) struct Provider {
    capability: AgentWorkerCapability,
    pub(crate) executable: PathBuf,
    pub(crate) args: Vec<String>,
}

/// Agent executables, arguments and allowed projects are configured on the
/// worker. The home can select one of these entries, and never supplies argv.
pub struct AgentConfig {
    root: PathBuf,
    providers: Vec<Provider>,
    mcp: HashMap<String, Vec<AgentWorkerMcpCommand>>,
    /// Where a worker its home set up keeps which of its agents are signed in, read again at each hello.
    signed_in: Option<PathBuf>,
    /// The Althar release it runs, where it was installed from one.
    release: String,
}

/// The agents of `providers` that the setup's file says are signed in, once each, in order; none where it can't be read.
fn signed_in_from(path: &Path, providers: &[String]) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut found: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|id| providers.iter().any(|provider| provider == id))
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

/// An agent entry for any project its home grants it: a worker its home set up offers its agents so.
pub const ANY_PROJECT: &str = "*";

fn project_or_any(id: &str) -> bool {
    id == ANY_PROJECT || valid_id(id, "proj_")
}

impl AgentConfig {
    pub fn read(path: &Path) -> io::Result<Self> {
        let bytes = read_credentials(path, true)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| invalid("The agent worker configuration must be UTF-8"))?;
        if text.contains('\0') {
            return Err(invalid(
                "The agent worker configuration contains a NUL byte",
            ));
        }
        let mut lines = text.lines();
        let root = Path::new(lines.next().unwrap_or_default());
        if !root.is_absolute() {
            return Err(invalid("Choose an absolute worker workspace root"));
        }
        let root = root.canonicalize()?;
        let metadata = fs::metadata(&root)?;
        if !metadata.is_dir()
            || metadata.uid() != geteuid().as_raw()
            || metadata.permissions().mode() & 0o077 != 0
            || path.canonicalize()?.starts_with(&root)
        {
            return Err(invalid(
                "Use a private workspace directory owned by the worker user and keep the configuration outside it",
            ));
        }
        let mut providers: Vec<Provider> = Vec::new();
        let mut mcp = HashMap::new();
        for line in lines {
            let mut fields = line.split('\t');
            let project_id = fields.next().unwrap_or_default();
            if project_id == "mcp" {
                Self::register_mcp(&root, &mut mcp, fields)?;
                continue;
            }
            let provider_id = fields.next().filter(|id| self::provider_id(id));
            let executable = Path::new(fields.next().unwrap_or_default());
            let Some(provider_id) = provider_id else {
                return Err(invalid("An agent entry needs a provider ID"));
            };
            if providers.len() == MAX_CAPABILITIES
                || !project_or_any(project_id)
                || !executable.is_absolute()
                || !executable.is_file()
                || providers.iter().any(|provider| {
                    provider.capability.project_id == project_id
                        && provider.capability.provider_id == provider_id
                })
            {
                return Err(invalid("Invalid or duplicate project and agent executable"));
            }
            let executable = executable.canonicalize()?;
            if executable.starts_with(&root) {
                return Err(invalid("Keep agent executables outside worker workspaces"));
            }
            providers.push(Provider {
                capability: AgentWorkerCapability {
                    project_id: project_id.into(),
                    provider_id: provider_id.into(),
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
                },
                executable,
                args: fields.map(str::to_owned).collect(),
            });
        }
        if providers.is_empty() {
            return Err(invalid(
                "Configure at least one project and agent executable",
            ));
        }
        if mcp.keys().any(|project| {
            !providers
                .iter()
                .any(|provider| &provider.capability.project_id == project)
        }) {
            return Err(invalid(
                "Register MCP commands only for projects with an agent executable",
            ));
        }
        Ok(Self {
            root,
            providers,
            mcp,
            signed_in: None,
            release: String::new(),
        })
    }

    /// Says, in each hello, which agents are signed in (one provider ID a line, in `signed_in`) and the release it runs.
    pub fn with_status(mut self, signed_in: PathBuf, release: String) -> Self {
        self.signed_in = Some(signed_in);
        self.release = release.chars().take(64).collect();
        self
    }

    fn any_project(&self) -> bool {
        self.providers
            .iter()
            .any(|provider| provider.capability.project_id == ANY_PROJECT)
    }

    /// What the worker's own check found, kept beside `signed-in`; none where it hasn't checked.
    fn readiness(&self) -> Option<AgentWorkerReadiness> {
        let path = self.signed_in.as_ref()?.with_file_name("readiness");
        let providers: Vec<String> = self
            .providers
            .iter()
            .map(|provider| provider.capability.provider_id.clone())
            .collect();
        readiness_from(&path, &providers)
    }

    /// The configured agents signed in now, as the file the setup keeps says; none where it can't be read.
    fn signed_in(&self) -> Vec<String> {
        let Some(path) = &self.signed_in else {
            return Vec::new();
        };
        let providers: Vec<String> = self
            .providers
            .iter()
            .map(|provider| provider.capability.provider_id.clone())
            .collect();
        signed_in_from(path, &providers)
    }

    fn mcp_for(&self, project: &str) -> Vec<AgentWorkerMcpCommand> {
        self.mcp
            .get(project)
            .or_else(|| self.mcp.get(ANY_PROJECT))
            .cloned()
            .unwrap_or_default()
    }

    fn register_mcp<'a>(
        root: &Path,
        mcp: &mut HashMap<String, Vec<AgentWorkerMcpCommand>>,
        mut fields: impl Iterator<Item = &'a str>,
    ) -> io::Result<()> {
        let project = fields.next().unwrap_or_default();
        let name = fields.next().unwrap_or_default();
        let executable = Path::new(fields.next().unwrap_or_default());
        if !project_or_any(project)
            || name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
            || !executable.is_absolute()
            || !executable.is_file()
            || executable.metadata()?.permissions().mode() & 0o111 == 0
            || fields.next().is_some()
        {
            return Err(invalid(
                "An MCP entry needs a project ID, a server name and an absolute executable",
            ));
        }
        let executable = executable.canonicalize()?;
        let path = executable
            .to_str()
            .ok_or_else(|| invalid("The MCP executable path must be UTF-8"))?;
        if executable.starts_with(root) || path.len() > 1024 || path.chars().any(char::is_control) {
            return Err(invalid("Keep MCP executables outside worker workspaces"));
        }
        let commands = mcp.entry(project.into()).or_default();
        if commands.len() >= MAX_MCP_COMMANDS || commands.iter().any(|one| one.name == name) {
            return Err(invalid(
                "Too many or duplicate MCP commands for this project",
            ));
        }
        commands.push(AgentWorkerMcpCommand {
            name: name.into(),
            executable: path.into(),
        });
        Ok(())
    }

    /// Where its runs' checkouts go, a folder for each project.
    pub fn workspaces(&self) -> &Path {
        &self.root
    }

    fn provider(&self, project: &str, provider: &str) -> io::Result<&Provider> {
        self.providers
            .iter()
            .find(|one| {
                one.capability.provider_id == provider
                    && (one.capability.project_id == project
                        || (one.capability.project_id == ANY_PROJECT && valid_id(project, "proj_")))
            })
            .ok_or_else(|| invalid("This agent was not configured for this project"))
    }

    /// Where a run's folder goes. A run is a task's folder, with no agent of its own: its agents run beside it, as helpers.
    fn resolve(&self, run: &AgentRunStart) -> io::Result<PathBuf> {
        if !valid_id(&run.run_id, "war_") || !valid_id(&run.workspace_id, "ws_") {
            return Err(invalid(
                "The home sent an invalid agent run or workspace ID",
            ));
        }
        if !run.provider_id.is_empty() {
            return Err(invalid(
                "A run here is a task's folder: its agents run beside it, as helpers",
            ));
        }
        // Any agent configured for the project lets its folder open here.
        if !self.providers.iter().any(|one| {
            one.capability.project_id == run.project_id
                || (one.capability.project_id == ANY_PROJECT && valid_id(&run.project_id, "proj_"))
        }) {
            return Err(invalid("No agent was configured for this project"));
        }
        let sent = run.source.is_some() || !run.repositories.is_empty();
        // The task's own, kept across its runs until its home lets it go (`forget_task_folders`): made from what its home
        // sends the first time, and brought to it in place after.
        if run.task_folder {
            if !sent {
                return Err(invalid("A task's folder is made from what its home sends"));
            }
            return Ok(self
                .root
                .join(&run.project_id)
                .join(task_folder(&run.workspace_id)));
        }
        // A new attempt never replaces a checkout that might contain
        // unsynchronized changes from an interrupted agent.
        let folder = if sent {
            format!("{}-{}", run.workspace_id, run.run_id)
        } else {
            run.workspace_id.clone()
        };
        Ok(self.root.join(&run.project_id).join(folder))
    }
}

/// What the worker sends its unit's program, until the pipe from it closes or says what isn't that.
async fn control_input(
    permit: &mut Receiver,
    stdin: &mut (impl AsyncWrite + Unpin),
) -> io::Result<()> {
    let mut buffer = [0; CHUNK_BYTES];
    loop {
        if permit.read_u8().await? != UNIT_INPUT {
            return Err(invalid("Invalid agent unit control frame"));
        }
        let size = usize::from(permit.read_u16_le().await?);
        if size == 0 || size > buffer.len() {
            return Err(invalid("Invalid agent input frame"));
        }
        permit.read_exact(&mut buffer[..size]).await?;
        stdin.write_all(&buffer[..size]).await?;
    }
}

/// Waits for its worker's permit to start: none in time, or none at all, and its unit ends having started nothing.
pub(crate) async fn permitted(permit: &mut Receiver) -> bool {
    matches!(
        timeout(PERMIT_WITHIN, permit.read_u8()).await,
        Ok(Ok(UNIT_START))
    )
}

/// systemd supervises this guardian and the entire agent process tree. The agent receives only its ACP input and cannot
/// inherit the pipe from its worker, which holds the unit for as long as it keeps it open.
pub async fn run_agent_unit(executable: &Path, args: &[OsString]) -> io::Result<ExitCode> {
    run_guardian(executable, args, None).await
}

pub async fn run_agent_unit_with_setup(
    executable: &Path,
    args: &[OsString],
    folder: &Path,
    commands: &[OsString],
) -> io::Result<ExitCode> {
    let root = std::env::current_dir()?.canonicalize()?;
    let relative = folder.strip_prefix(&root).map_err(io::Error::other)?;
    let setup = WorkspaceSetup::new(&root, relative, commands.to_vec())?;
    run_guardian(executable, args, Some(SetupPlan::Single(setup))).await
}

pub async fn run_agent_unit_with_repository_setup(args: &[OsString]) -> io::Result<ExitCode> {
    let root = std::env::current_dir()?.canonicalize()?;
    let (plan, executable, args) = SetupPlan::repository_args(&root, args)?;
    run_guardian(Path::new(executable), args, Some(plan)).await
}

async fn run_guardian(
    executable: &Path,
    args: &[OsString],
    setup: Option<SetupPlan>,
) -> io::Result<ExitCode> {
    let mut permit = Receiver::from_owned_fd(std::io::stdin().as_fd().try_clone_to_owned()?)?;
    {
        use std::io::Write as _;
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(&[READY_MARKER])?;
        stdout.flush()?;
    }
    if !permitted(&mut permit).await {
        return Ok(ExitCode::from(ORPHANED));
    }
    let (mut from_home, mut to_agent) = duplex(CHUNK_BYTES * 4);
    tokio::select! {
        biased;
        _ = control_input(&mut permit, &mut from_home) => Ok(ExitCode::from(ORPHANED)),
        exit = prepared_provider(executable, args, setup, &mut to_agent) => exit,
    }
}

async fn prepared_provider(
    executable: &Path,
    args: &[OsString],
    setup: Option<SetupPlan>,
    input: &mut (impl AsyncRead + Unpin),
) -> io::Result<ExitCode> {
    if setup.is_none() {
        // A command or helper beside a run's agent: the tools its run's setup installed, found as its agent finds them.
        install_given_tools().await;
    }
    if let Some(setup) = setup {
        use std::io::Write as _;
        let result = setup.run().await.encode_to_vec();
        let size = u16::try_from(result.len()).map_err(io::Error::other)?;
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(&size.to_le_bytes())?;
        stdout.write_all(&result)?;
        stdout.flush()?;
    }
    if executable.as_os_str() == NO_AGENT {
        // The folder alone: what it is sent has nowhere to go, and it lasts as long as its worker holds it.
        tokio::io::copy(input, &mut tokio::io::sink()).await?;
        std::future::pending::<()>().await;
    }
    let mut command = Command::new(executable);
    worker_environment(&mut command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("Could not start the configured agent ({})", error.kind());
            return Ok(ExitCode::from(match error.kind() {
                io::ErrorKind::PermissionDenied => NOT_PERMITTED_TO_START,
                io::ErrorKind::NotFound => NOTHING_TO_START,
                _ => COULD_NOT_START,
            }));
        }
    };
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| invalid("No agent input pipe"))?;
    let copy = async {
        tokio::io::copy(input, &mut stdin).await?;
        stdin.shutdown().await
    };
    tokio::select! {
        exit = child.wait() => {
            let code = exit?.code().filter(|code| {
                *code != i32::from(ORPHANED) && u8::try_from(*code).ok().and_then(launch_failure).is_none()
            });
            Ok(ExitCode::from(code.and_then(|code| u8::try_from(code).ok()).unwrap_or(1)))
        },
        copied = copy => {
            copied?;
            Ok(ExitCode::from(ORPHANED))
        },
    }
}

pub(crate) async fn send(sender: &Sender, payload: WorkerMessage) -> io::Result<()> {
    sender
        .send(AgentWorkerFrame {
            payload: Some(payload),
        })
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
}

/// All the worker's streams share one check, even when a task opens another stream.
#[derive(Clone, Default)]
pub(crate) struct Provisioning(Arc<Mutex<ProvisioningState>>);

#[derive(Default)]
struct ProvisioningState {
    checking: bool,
    /// The agents last checked, when, and how many checks of them have failed in a row since.
    last: Option<(Vec<String>, Instant, u32)>,
    /// When a run's failed start last asked for the worker's own check.
    rechecked: Option<Instant>,
    /// Whether the programs its home's MCP servers start are being looked for.
    finding: bool,
    /// The programs last looked for, when, and how many looks at them have missed one in a row since.
    found: Option<(Vec<String>, Instant, u32)>,
}

impl Provisioning {
    fn request(&self, mut agents: Vec<String>) {
        if agents.is_empty()
            || agents.len() > MAX_CAPABILITIES
            || !agents.iter().all(|id| provider_id(id))
        {
            return;
        }
        agents.sort_unstable();
        agents.dedup();
        {
            let mut state = self.0.lock().expect("provisioning state");
            if state.checking
                || state.last.as_ref().is_some_and(|(previous, at, failures)| {
                    previous == &agents && at.elapsed() < check_again_after(*failures)
                })
            {
                return;
            }
            state.checking = true;
        }
        let state = Arc::clone(&self.0);
        tokio::spawn(async move {
            let success = match check_agents(&agents).await {
                Ok(ok) => ok,
                Err(error) => {
                    eprintln!("Could not check the home's agents: {error}");
                    false
                }
            };
            let mut state = state.lock().expect("provisioning state");
            state.checking = false;
            let failures = match &state.last {
                _ if success => 0,
                Some((previous, _, failures)) if previous == &agents => failures.saturating_add(1),
                _ => 1,
            };
            state.last = Some((agents, Instant::now(), failures));
        });
    }

    /// The programs its home's MCP servers start, as its heartbeats' replies ask for them: looked for, a package runner
    /// installed where it lacks one (`check_programs`), when they change, and again as `check_again_after` says, so one
    /// its lead installed since is seen within minutes.
    fn find_programs(&self, mut programs: Vec<String>) {
        if programs.is_empty()
            || programs.len() > PROGRAMS
            || !programs.iter().all(|program| server_program(program))
        {
            return;
        }
        programs.sort_unstable();
        programs.dedup();
        {
            let mut state = self.0.lock().expect("provisioning state");
            if state.finding
                || state.found.as_ref().is_some_and(|(previous, at, misses)| {
                    previous == &programs && at.elapsed() < check_again_after(*misses)
                })
            {
                return;
            }
            state.finding = true;
        }
        let state = Arc::clone(&self.0);
        tokio::spawn(async move {
            let all = match check_programs(&programs).await {
                Ok(all) => all,
                Err(error) => {
                    eprintln!("Could not look for the programs of the home's MCP servers: {error}");
                    false
                }
            };
            let mut state = state.lock().expect("provisioning state");
            state.finding = false;
            let misses = match &state.found {
                _ if all => 0,
                Some((previous, _, misses)) if previous == &programs => misses.saturating_add(1),
                _ => 1,
            };
            state.found = Some((programs, Instant::now(), misses));
        });
    }

    /// A run's start failed here: its own check runs again, at most once a minute, for whatever changed under it.
    fn start_failed(&self) {
        {
            let mut state = self.0.lock().expect("provisioning state");
            if state
                .rechecked
                .is_some_and(|at| at.elapsed() < Duration::from_secs(60))
            {
                return;
            }
            state.rechecked = Some(Instant::now());
        }
        tokio::spawn(check_again());
    }
}

/// The connection a stream is on lost, by its own heartbeat going unanswered or another stream's: it ends, its run kept.
fn connection_lost() -> Failure {
    invalid("The worker's connection to its home was lost: its runs are kept for the next").into()
}

/// Settles at `at`, or never where it is none.
async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

struct Slot {
    channel: Channel,
    /// The connection it is on, which all the worker's streams share.
    connection: Rc<Connection>,
    /// Says once its connection is lost: then this stream ends, its run kept.
    lost: watch::Receiver<bool>,
    incoming: Streaming<AgentHomeFrame>,
    outgoing: Sender,
    send_heartbeat: tokio::time::Interval,
    sequence: u32,
    /// When its heartbeat unanswered was sent.
    awaiting: Option<Instant>,
    /// Whether it says its connection is there: the stream that waits for work does, until it takes some. A stream that
    /// serves a run says nothing of it.
    beating: bool,
    workspace_root: PathBuf,
    reserve_before_transfer: bool,
    /// How much of a checkpoint its home takes at once, as its hello said.
    checkpoint_limits: CheckpointLimits,
    /// Why its last start failed, in words for the home, where it knows them.
    problem: Option<String>,
    /// Where it keeps which agents are signed in, and the agents it has: said again with its capacity.
    sign_ins: Option<(PathBuf, Vec<String>)>,
    provisioning: Option<Provisioning>,
    /// Where the worker keeps the home's names at Althar's relay, which each heartbeat's reply says again.
    relays: Option<RelayNames>,
    /// Where it keeps the home's addresses, which each heartbeat's reply says again.
    addresses: Option<HomeAddresses>,
    /// Through Althar's relay: what its previews take of the stream, shared by all the worker's previews there.
    previews: Option<Arc<PreviewPace>>,
}

impl Slot {
    /// Says what it says once its connection carries it, unless the connection is lost first.
    async fn say(&mut self, message: WorkerMessage) -> Result<(), Failure> {
        tokio::select! {
            biased;
            () = gone(&mut self.lost) => Err(connection_lost()),
            sent = send(&self.outgoing, message) => Ok(sent?),
        }
    }

    /// When its connection is quiet, its heartbeat unanswered: none while it has none waiting, or says none.
    fn quiet_at(&self) -> Option<Instant> {
        self.awaiting
            .filter(|_| self.beating)
            .map(|sent| sent + CONNECTION_QUIET)
    }

    /// Takes work: its heartbeat is the next waiting stream's to say.
    fn take(&mut self, slots: &AgentSlots, took: &Cell<bool>) {
        self.beating = false;
        slots.took(took);
    }

    async fn heartbeat(&mut self) -> Result<(), Failure> {
        if !self.beating || self.awaiting.is_some() {
            return Ok(());
        }
        self.awaiting = Some(Instant::now());
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or_else(|| invalid("Agent heartbeat overflow"))?;
        let heartbeat = WorkerMessage::Heartbeat(AgentWorkerHeartbeat {
            sequence: self.sequence,
            capacity: (self.sequence.is_multiple_of(4))
                .then(|| worker_capacity(&self.workspace_root))
                .flatten(),
            reports_sign_in: self.sign_ins.is_some() && self.sequence.is_multiple_of(4),
            signed_in: match &self.sign_ins {
                Some((path, providers)) if self.sequence.is_multiple_of(4) => {
                    signed_in_from(path, providers)
                }
                _ => Vec::new(),
            },
            wanted_agents: Vec::new(),
            wanted_server_programs: Vec::new(),
            relay_names: Vec::new(),
            home_addresses: Vec::new(),
            readiness: match &self.sign_ins {
                Some((path, providers)) if self.sequence.is_multiple_of(4) => {
                    readiness_from(&path.with_file_name("readiness"), providers)
                }
                _ => None,
            },
        });
        self.say(heartbeat).await
    }

    /// Its home's answer to its heartbeat, which may come after it took work.
    fn acknowledge(&mut self, heartbeat: AgentWorkerHeartbeat) -> io::Result<()> {
        if self.awaiting.take().is_none() {
            return Err(invalid("The home sent an unsolicited agent heartbeat"));
        }
        if heartbeat.sequence != self.sequence {
            return Err(invalid("The home sent an invalid agent heartbeat"));
        }
        if let Some(relays) = &self.relays {
            relays.hear(&heartbeat.relay_names);
        }
        if let Some(addresses) = &self.addresses {
            addresses.hear(&heartbeat.home_addresses);
        }
        if let Some(provisioning) = &self.provisioning {
            provisioning.request(heartbeat.wanted_agents);
            provisioning.find_programs(heartbeat.wanted_server_programs);
        }
        Ok(())
    }

    /// Waits for `work`, its heartbeats going meanwhile: the home sends nothing else while it waits for the worker.
    async fn alongside<T>(&mut self, work: impl Future<Output = T>) -> Result<T, Failure> {
        tokio::pin!(work);
        loop {
            let quiet = self.quiet_at();
            tokio::select! {
                biased;
                () = gone(&mut self.lost) => return Err(connection_lost()),
                () = until(quiet) => return Err(quiet_connection(&self.connection)),
                _ = self.send_heartbeat.tick(), if self.beating => self.heartbeat().await?,
                incoming = self.incoming.message() => match incoming?.and_then(|message| message.payload) {
                    Some(HomeMessage::Heartbeat(heartbeat)) => self.acknowledge(heartbeat)?,
                    Some(_) => return Err(invalid("The home sent work while the worker updates").into()),
                    None => return Err(invalid("The home closed the agent worker stream").into()),
                },
                value = &mut work => return Ok(value),
            }
        }
    }

    async fn message(&mut self) -> Result<HomeMessage, Failure> {
        loop {
            let quiet = self.quiet_at();
            tokio::select! {
                biased;
                () = gone(&mut self.lost) => return Err(connection_lost()),
                () = until(quiet) => return Err(quiet_connection(&self.connection)),
                _ = self.send_heartbeat.tick(), if self.beating => self.heartbeat().await?,
                incoming = self.incoming.message() => match incoming?.and_then(|message| message.payload) {
                    Some(HomeMessage::Heartbeat(heartbeat)) => self.acknowledge(heartbeat)?,
                    // Answered beside whatever the stream is at: a check reads the code host and writes nothing here.
                    Some(HomeMessage::RepositoryCheck(check)) => self.check_repository(check)?,
                    // As is a keep: it lets go only folders no run has open.
                    Some(HomeMessage::FoldersKeep(keep)) => self.keep_folders(keep)?,
                    Some(other) => return Ok(other),
                    None => return Err(invalid("The home closed the agent worker stream").into()),
                }
            }
        }
    }
}

impl Slot {
    /// Whether this worker can fetch a repository from its code host with its own sign-in (agent_remote.rs), answered on
    /// this stream once git says.
    fn check_repository(&self, check: AgentRepositoryCheck) -> Result<(), Failure> {
        if !valid_id(&check.check_id, "wrc_") || !crate::agent_remote::valid_url(&check.url) {
            return Err(invalid("The home sent an invalid repository check").into());
        }
        let outgoing = self.outgoing.clone();
        tokio::spawn(async move {
            let found = crate::agent_remote::check(&check.url, &check.header).await;
            let answer = WorkerMessage::RepositoryChecked(AgentRepositoryChecked {
                check_id: check.check_id,
                fetches: found.is_ok(),
                problem: found.err().unwrap_or_default(),
            });
            // Gone meanwhile, the stream takes no answer: the home asks again.
            let _ = send(&outgoing, answer).await;
        });
        Ok(())
    }
}

impl Slot {
    /// Lets go the task folders its home no longer names to keep (cleanup.rs), answered on this stream once they went.
    fn keep_folders(&self, keep: AgentTaskFoldersKeep) -> Result<(), Failure> {
        if !valid_id(&keep.keep_id, "wfk_")
            || keep
                .project_ids
                .iter()
                .any(|project| !valid_id(project, "proj_"))
            || keep.folders.iter().any(|folder| {
                !valid_id(&folder.project_id, "proj_") || !valid_id(&folder.workspace_id, "ws_")
            })
        {
            return Err(invalid("The home sent an invalid list of task folders to keep").into());
        }
        let outgoing = self.outgoing.clone();
        let root = self.workspace_root.clone();
        tokio::spawn(async move {
            let kept: Vec<(String, String)> = keep
                .folders
                .into_iter()
                .map(|folder| (folder.project_id, folder.workspace_id))
                .collect();
            let projects = keep.project_ids;
            let found = root.clone();
            let letting =
                tokio::task::spawn_blocking(move || let_go_task_folders(&found, &projects, &kept))
                    .await
                    .unwrap_or_default();
            // Each torn down first, side by side, held as it is: its teardown has two minutes, well within the time
            // its home waits for this answer.
            let torn = futures_util::future::join_all(letting.iter().map(|going| {
                let project = root.join(&going.project_id);
                let workspace = going.workspace_id.clone();
                async move { tear_down(&project, &workspace).await }
            }))
            .await;
            let mut dropped = Vec::new();
            let mut said = Vec::new();
            for (going, torn) in letting.into_iter().zip(torn) {
                let folder = AgentTaskFolder {
                    project_id: going.project_id.clone(),
                    workspace_id: going.workspace_id.clone(),
                };
                let removed = tokio::task::spawn_blocking(move || remove_task_folder(going))
                    .await
                    .unwrap_or(false);
                if let Some(result) = torn {
                    said.push(AgentTaskFolderTorn {
                        folder: Some(folder.clone()),
                        result: Some(result),
                    });
                }
                // Run once: the folder goes with it, or one left as it couldn't go isn't torn down again.
                forget_teardown(&root.join(&folder.project_id), &folder.workspace_id);
                if removed {
                    dropped.push(folder);
                }
            }
            let answer = WorkerMessage::FoldersKept(AgentTaskFoldersKept {
                keep_id: keep.keep_id,
                dropped,
                torn: said,
            });
            // Gone meanwhile, the stream takes no answer: what went went, and the home says what to keep again.
            let _ = send(&outgoing, answer).await;
        });
        Ok(())
    }
}

/// Pushes a commit of a repository of the run's task folder to its code host, as its home asked (agent_remote.rs), and
/// says how it went.
async fn push_branch(
    outgoing: Sender,
    folder: Option<PathBuf>,
    scratch: PathBuf,
    push: AgentBranchPush,
) -> io::Result<()> {
    let pushed = match &folder {
        None => {
            Err("This run's folder on the worker isn't its task's own, to push from.".to_owned())
        }
        Some(folder) => {
            crate::agent_remote::push(
                &scratch,
                folder,
                &push.url,
                &push.header,
                &push.commit,
                &push.branch,
                push.leased.then_some(push.lease.as_str()),
            )
            .await
        }
    };
    send(
        &outgoing,
        WorkerMessage::BranchPushed(AgentBranchPushed {
            run_id: push.run_id,
            push_id: push.push_id,
            pushed: pushed.is_ok(),
            problem: pushed.err().unwrap_or_default(),
        }),
    )
    .await
}

/// Its heartbeat unanswered too long: the connection is given up, and the stream that found it so ends in error.
fn quiet_connection(connection: &Connection) -> Failure {
    eprintln!(
        "The home didn't answer its worker's heartbeat on connection {} in {} seconds: it connects again.",
        connection.id,
        CONNECTION_QUIET.as_secs()
    );
    invalid("The home stopped answering the worker's heartbeats").into()
}

pub(crate) struct AgentUnit {
    pub(crate) name: String,
    pub(crate) child: Child,
    pub(crate) input: ChildStdin,
    pub(crate) output: ChildStdout,
    pub(crate) group: PathBuf,
}

impl AgentUnit {
    /// A run's unit: its folder, held with no agent of its own, its setup run first where it has one.
    async fn start(
        run: &AgentRunStart,
        cwd: &Path,
        journal: &DiagnosticJournal,
        setup: Option<&SetupPlan>,
        tools: &[String],
    ) -> Result<Self, Failure> {
        let mut args = setup.map_or_else(|| vec!["--agent-unit".into()], SetupPlan::guardian_args);
        args.push(NO_AGENT.into());
        let unit = Self::open_with(agent_service(&run.run_id), cwd, &args, None, tools).await?;
        let recorded = unit
            .group
            .strip_prefix("/sys/fs/cgroup")
            .map_err(io::Error::other)?;
        let mut group = vec![b'/'];
        group.extend(recorded.as_os_str().as_encoded_bytes());
        journal.record_agent_group(&run.run_id, &group)?;
        Ok(unit)
    }

    /// A unit whose guardian installs `tools` (`name@version`) before its setup runs, or before its program where it has none.
    pub(crate) async fn open_with(
        name: String,
        cwd: &Path,
        args: &[OsString],
        parent: Option<&str>,
        tools: &[String],
    ) -> Result<Self, Failure> {
        let mut command = Command::new("/usr/bin/systemd-run");
        command.args([
            "--user",
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--expand-environment=no",
            "--unit",
            &name,
            "--property=Type=exec",
            "--property=KillMode=control-group",
            "--property=TimeoutStopSec=2s",
            "--property=Delegate=no",
            "--property=NoNewPrivileges=yes",
            "--property=UMask=0077",
        ]);
        if !tools.is_empty() {
            command.arg(format!("--setenv={TOOLS_VARIABLE}={}", tools.join(" ")));
        }
        for (name, value) in opt_outs() {
            command.arg(format!("--setenv={name}={value}"));
        }
        // In a task's folder, its setup, agent, commands and terminals share its own Compose stack, as its teardown does.
        if let Some(stack) = stack_of(cwd) {
            command.arg(format!("--setenv={COMPOSE}={stack}"));
        }
        if let Some(parent) = parent {
            command.arg(format!("--property=Requisite={parent}"));
            command.arg(format!("--property=PartOf={parent}"));
            command.arg(format!("--property=After={parent}"));
        }
        let mut child = command
            .arg("--working-directory")
            .arg(cwd)
            .arg("--")
            .arg(std::env::current_exe()?)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| invalid("No agent unit input pipe"))?;
        let mut output = child
            .stdout
            .take()
            .ok_or_else(|| invalid("No agent unit output pipe"))?;
        if timeout(REPLY_TIMEOUT, output.read_u8()).await?? != READY_MARKER {
            return Err(invalid("The agent unit did not become ready").into());
        }
        let result = timeout(
            REPLY_TIMEOUT,
            Command::new("/usr/bin/systemctl")
                .args([
                    "--user",
                    "show",
                    "--property=ControlGroup",
                    "--value",
                    &name,
                ])
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await??;
        let group = cgroup_path(&name, &result.stdout)?;
        if !result.status.success() || !group.join("cgroup.events").is_file() {
            return Err(invalid("The agent worker needs systemd and cgroup v2").into());
        }
        Ok(Self {
            name,
            child,
            input,
            output,
            group,
        })
    }
}

pub(crate) async fn stop_group(name: &str, group: &Path) -> bool {
    if !cgroup_empty(group) {
        let _ = timeout(
            STOP_TIMEOUT,
            Command::new("/usr/bin/systemctl")
                .args(["--user", "stop", name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .status(),
        )
        .await;
    }
    cgroup_empty(group)
}

/// Lets a unit's guardian start, once its group is recorded.
pub(crate) async fn unit_start(input: &mut ChildStdin) -> Result<(), Failure> {
    timeout(WRITE_WITHIN, input.write_u8(UNIT_START)).await??;
    Ok(())
}

pub(crate) async fn unit_write(
    input: &mut (impl AsyncWrite + Unpin),
    data: &[u8],
) -> io::Result<()> {
    let size = u16::try_from(data.len()).map_err(io::Error::other)?;
    input.write_u8(UNIT_INPUT).await?;
    input.write_u16_le(size).await?;
    input.write_all(data).await
}

async fn setup_result(output: &mut ChildStdout) -> Result<AgentWorkspaceSetupResult, Failure> {
    let size = usize::from(output.read_u16_le().await?);
    if size > OUTPUT_BYTES + 32 {
        return Err(invalid("The setup output exceeded its limit").into());
    }
    let mut result = vec![0; size];
    output.read_exact(&mut result).await?;
    Ok(AgentWorkspaceSetupResult::decode(result.as_slice())?)
}

async fn wait_for_setup(
    slot: &mut Slot,
    unit: &mut AgentUnit,
    run_id: &str,
) -> Result<Option<AgentWorkspaceSetupResult>, Failure> {
    let output = setup_result(&mut unit.output);
    tokio::pin!(output);
    loop {
        tokio::select! {
            biased;
            () = gone(&mut slot.lost) => return Err(connection_lost()),
            message = slot.incoming.message() => match message?.and_then(|frame| frame.payload) {
                Some(HomeMessage::Heartbeat(heartbeat)) => slot.acknowledge(heartbeat)?,
                Some(HomeMessage::Stop(stop)) if stop.run_id == run_id => return Ok(None),
                _ => return Err(invalid("The home sent an unexpected message during setup").into()),
            },
            result = &mut output => return Ok(Some(result?)),
        }
    }
}

/// How a run is being served: started on this stream, its setup to run first unless its task's folder was kept here
/// and set up by the same setup (`kept`), with what that folder had that its home didn't set aside in it; or a kept run
/// taken up on it again, with the helpers its home takes up with it.
enum Serving {
    Started {
        kept: bool,
        set_aside: Vec<AgentSetAside>,
    },
    Resumed(Vec<AgentHelperResume>),
}

#[allow(clippy::too_many_arguments)]
async fn serve_agent(
    slot: &mut Slot,
    unit: &mut AgentUnit,
    run: &AgentRunStart,
    config: &AgentConfig,
    workspace: &AgentWorkspace,
    tools_port: u16,
    skills_path: &str,
    managed: &mut ManagedCommands,
    serving: &Serving,
) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
    let workspace_path = workspace
        .root
        .to_str()
        .ok_or_else(|| invalid("The workspace path must be UTF-8"))?;
    let setup = if let Serving::Started { kept, .. } = serving {
        unit_start(&mut unit.input).await?;
        if let Some(given) = run.setup.as_ref().filter(|_| !*kept) {
            match wait_for_setup(slot, unit, &run.run_id).await? {
                Some(result) => {
                    // A task's folder says it is set up by it once it passed, so its next run doesn't set it up again.
                    if run.task_folder
                        && passed(&result)
                        && let Err(error) = set_up_with(&workspace.root, &given.sha256)
                    {
                        eprintln!(
                            "Could not record that the task's folder is set up ({})",
                            error.kind()
                        );
                    }
                    Some(result)
                }
                None => return Ok((AgentRunOutcome::Stopped, None)),
            }
        } else {
            None
        }
    } else {
        None
    };
    // Taken up again: the helpers its home names go on here, from what it has of each; any other stops.
    let helpers = match serving {
        Serving::Resumed(wanted) => managed.resume(slot.outgoing.clone(), wanted),
        Serving::Started { .. } => Vec::new(),
    };
    // Those it took up, as many as a frame holds each, and then the rest of what it says, alone, as its first ready said it.
    for page in resumed_pages(&run.run_id, &helpers) {
        slot.say(WorkerMessage::Resumed(page)).await?;
    }
    let ready = AgentRunReady {
        run_id: run.run_id.clone(),
        workspace_path: workspace_path.into(),
        tools_port: u32::from(tools_port),
        setup,
        skills_path: skills_path.into(),
        mcp_commands: config.mcp_for(&run.project_id),
        helpers: Vec::new(),
        more_helpers: false,
        kept: matches!(serving, Serving::Started { kept: true, .. }),
        set_aside: match serving {
            Serving::Started { set_aside, .. } => set_aside.clone(),
            Serving::Resumed(_) => Vec::new(),
        },
    };
    slot.say(match serving {
        Serving::Started { .. } => WorkerMessage::Ready(ready),
        Serving::Resumed(_) => WorkerMessage::Resumed(ready),
    })
    .await?;
    // What each said meanwhile follows its taking up.
    managed.attach(&helpers);
    let mut buffer = [0; CHUNK_BYTES];
    let mut checkpoints = JoinSet::new();
    let mut files = JoinSet::new();
    // A file the home is putting in the checkout, as its bytes arrive: one at a time.
    let mut putting: Option<FilePut> = None;
    // Refs the home is bringing into the checkout, as their bundle arrives: one bring at a time.
    let mut bringing: Option<RefsTransfer> = None;
    loop {
        tokio::select! {
            biased;
            () = gone(&mut slot.lost) => return Err(connection_lost()),
            result = checkpoints.join_next(), if !checkpoints.is_empty() => {
                if let Some(result) = result {
                    result??;
                }
            }
            result = files.join_next(), if !files.is_empty() => {
                if let Some(result) = result {
                    result??;
                }
            }
            result = managed.finished(), if managed.has_commands() => result?,
            message = slot.incoming.message() => match message?.and_then(|frame| frame.payload) {
                Some(HomeMessage::Heartbeat(heartbeat)) => slot.acknowledge(heartbeat)?,
                Some(HomeMessage::Input(input)) if input.run_id == run.run_id && !input.data.is_empty() && input.data.len() <= CHUNK_BYTES => {
                    timeout(WRITE_WITHIN, unit_write(&mut unit.input, &input.data)).await??;
                }
                Some(HomeMessage::Stop(stop)) if stop.run_id == run.run_id => return Ok((AgentRunOutcome::Stopped, None)),
                Some(HomeMessage::Snapshot(request)) if request.run_id == run.run_id && checkpoints.is_empty() => {
                    let path = workspace.checkout(&request.workspace_id)
                        .or_else(|| managed.checkout(&request.workspace_id)).map(Path::to_owned);
                    checkpoints.spawn(send_snapshot(slot.outgoing.clone(), path, request, slot.checkpoint_limits));
                }
                Some(HomeMessage::FileRequest(request)) if files.len() < MAX_FILE_WORK => {
                    let file = request.file.as_ref().ok_or_else(|| invalid("No worker file identity"))?;
                    if file.run_id != run.run_id || !valid_id(&file.file_id, "wfl_") {
                        return Err(invalid("This run does not own the requested file").into());
                    }
                    let root = workspace.folder(&request.workspace_id).map(Path::to_owned);
                    files.spawn(send_file(slot.outgoing.clone(), root, request));
                }
                Some(HomeMessage::FileList(request)) if files.len() < MAX_FILE_WORK => {
                    let file = request.file.as_ref().ok_or_else(|| invalid("No worker file identity"))?;
                    if file.run_id != run.run_id || !valid_id(&file.file_id, "wfl_") {
                        return Err(invalid("This run does not own the requested folder").into());
                    }
                    let root = workspace.folder(&request.workspace_id).map(Path::to_owned);
                    files.spawn(send_listing(slot.outgoing.clone(), root, request));
                }
                Some(HomeMessage::FilePut(request)) if putting.is_none() => {
                    let file = request.file.as_ref().ok_or_else(|| invalid("No worker file identity"))?;
                    if file.run_id != run.run_id || !valid_id(&file.file_id, "wfl_") {
                        return Err(invalid("This run does not own the file it was given").into());
                    }
                    let root = workspace.folder(&request.workspace_id).map(Path::to_owned);
                    let put = FilePut::new(root, request)?;
                    if put.complete() {
                        files.spawn(finish_put(slot.outgoing.clone(), put));
                    } else {
                        putting = Some(put);
                    }
                }
                Some(HomeMessage::FilePutChunk(chunk)) if putting.as_ref().is_some_and(|put| put.is(chunk.file.as_ref())) => {
                    let put = putting.as_mut().ok_or_else(|| invalid("No file is being put"))?;
                    if put.take(&chunk.data)? {
                        let done = putting.take().ok_or_else(|| invalid("No file is being put"))?;
                        files.spawn(finish_put(slot.outgoing.clone(), done));
                    }
                }
                Some(HomeMessage::RefsPut(request)) if bringing.is_none() => {
                    let file = request.file.as_ref().ok_or_else(|| invalid("No worker file identity"))?;
                    if file.run_id != run.run_id || !valid_id(&file.file_id, "wfl_") {
                        return Err(invalid("This run does not own the refs it was given").into());
                    }
                    let checkout = workspace.checkout(&request.workspace_id).map(Path::to_owned);
                    let transfer = RefsTransfer::new(checkout, request);
                    if transfer.complete() {
                        files.spawn(finish_refs(slot.outgoing.clone(), transfer));
                    } else {
                        bringing = Some(transfer);
                    }
                }
                Some(HomeMessage::RefsChunk(chunk)) if bringing.as_ref().is_some_and(|refs| refs.is(chunk.file.as_ref())) => {
                    let transfer = bringing.as_mut().ok_or_else(|| invalid("No refs are being brought"))?;
                    if transfer.take(&chunk.data)? {
                        let done = bringing.take().ok_or_else(|| invalid("No refs are being brought"))?;
                        files.spawn(finish_refs(slot.outgoing.clone(), done));
                    }
                }
                Some(HomeMessage::BranchPush(push)) if files.len() < MAX_FILE_WORK => {
                    if push.run_id != run.run_id || !valid_id(&push.push_id, "wbp_") {
                        return Err(invalid("This run can't push the branch it was asked to").into());
                    }
                    // A run's own folder, as an older home opened it, isn't the task's to push from: said so.
                    let folder = workspace
                        .checkout(&push.workspace_id)
                        .filter(|_| run.task_folder)
                        .map(Path::to_owned);
                    let scratch = workspace
                        .root
                        .with_file_name(format!(".{}.push-{}", run.run_id, &push.push_id[4..]));
                    files.spawn(push_branch(slot.outgoing.clone(), folder, scratch, push));
                }
                // Asked of the worker, not the run, on whichever of its streams: answered beside the run.
                Some(HomeMessage::RepositoryCheck(check)) => slot.check_repository(check)?,
                Some(HomeMessage::FoldersKeep(keep)) => slot.keep_folders(keep)?,
                Some(HomeMessage::ManagedStart(request)) => managed.start(request)?,
                Some(HomeMessage::TerminalStart(request)) => managed.terminal(request)?,
                Some(HomeMessage::TerminalSize(request)) => managed.terminal_size(request)?,
                Some(HomeMessage::TerminalFlow(request)) => managed.terminal_flow(request)?,
                Some(HomeMessage::HelperStart(request)) => {
                    let provider = config.provider(&run.project_id, &request.provider_id)?;
                    managed.helper(request, provider)?;
                }
                Some(HomeMessage::HelperInput(request)) => managed.input(request)?,
                Some(HomeMessage::HelperSkillsChunk(frame)) => managed.receive_upload(frame, true).await?,
                Some(HomeMessage::HelperCheckoutChunk(frame)) => managed.receive_upload(frame, false).await?,
                Some(HomeMessage::ManagedStop(request)) => managed.stop(request).await?,
                Some(HomeMessage::ManagedEnded(request)) => managed.ended(&request)?,
                Some(HomeMessage::PreviewOpen(request)) => managed.preview(request, slot.channel.clone(), slot.previews.clone()),
                _ => return Err(invalid("The home sent an invalid agent run message").into()),
            },
            count = unit.output.read(&mut buffer) => {
                let count = count?;
                if count == 0 {
                    let result = timeout(STOP_TIMEOUT, unit.child.wait()).await??;
                    return Ok(match result.code().and_then(|code| u32::try_from(code).ok()).filter(|code| *code <= 255) {
                        Some(code) if u8::try_from(code).ok().and_then(launch_failure).is_some() => {
                            slot.problem = u8::try_from(code).ok().and_then(launch_failure).map(String::from);
                            (AgentRunOutcome::StartFailed, None)
                        }
                        Some(code) if code != u32::from(ORPHANED) => (AgentRunOutcome::Exited, Some(code)),
                        _ => (AgentRunOutcome::Unconfirmed, None),
                    });
                }
                slot.say(WorkerMessage::Output(AgentRunBytes {
                    run_id: run.run_id.clone(),
                    data: buffer[..count].to_vec(),
                })).await?;
            }
        }
    }
}

/// Sets the refs the home brought, once their bundle has all come, and tells it whether they are there.
async fn finish_refs(outgoing: Sender, transfer: RefsTransfer) -> io::Result<()> {
    let file = transfer.file();
    let set = transfer.finish().await;
    if let Err(problem) = &set {
        eprintln!("Could not set the refs the home brought: {problem}");
    }
    send(
        &outgoing,
        WorkerMessage::RefsResult(AgentRefsResult {
            file,
            unavailable: set.is_err(),
            problem: set.err().unwrap_or_default(),
        }),
    )
    .await
}

/// How a checkpoint part's bytes go to the home: as a patch, a staged patch or commits.
type PartFrame = fn(AgentRunBytes) -> WorkerMessage;

async fn send_snapshot(
    outgoing: Sender,
    cwd: Option<PathBuf>,
    request: AgentSnapshotRequest,
    limits: CheckpointLimits,
) -> io::Result<()> {
    let run_id = request.run_id;
    let workspace_id = request.workspace_id;
    let made = async {
        let checkpoint = match cwd {
            Some(cwd) => {
                workspace_patch(
                    &cwd,
                    &run_id,
                    &request.base_tree,
                    &request.base_head,
                    request.capture_index,
                    limits,
                    HomeHolds {
                        commits: &request.holds,
                        patch_from_head: request.patch_from_head,
                    },
                )
                .await?
            }
            None => {
                return Err(invalid(
                    "The requested repository is outside this worker workspace",
                ));
            }
        };
        let described = |part: &Written| -> io::Result<(u32, Vec<u8>)> {
            let mut context = ring::digest::Context::new(&ring::digest::SHA256);
            part.digest(&mut |bytes| context.update(bytes))?;
            let size = u32::try_from(part.size)
                .map_err(|_| invalid("A checkpoint part is larger than the protocol carries"))?;
            Ok((size, context.finish().as_ref().to_vec()))
        };
        let (size, sha256) = described(&checkpoint.patch)?;
        let (commits_size, commits_sha256) = described(&checkpoint.commits)?;
        let index = match &checkpoint.index {
            Some((tree, part)) => {
                let (size, sha256) = described(part)?;
                Some(AgentSnapshotIndex {
                    tree: tree.clone(),
                    size,
                    sha256,
                })
            }
            None => None,
        };
        Ok::<_, io::Error>((
            checkpoint,
            size,
            sha256,
            commits_size,
            commits_sha256,
            index,
        ))
    };
    let (checkpoint, size, sha256, commits_size, commits_sha256, index) = match made.await {
        Ok(made) => made,
        Err(error) => {
            eprintln!("Could not checkpoint agent files: {error}");
            // What is too large, and what to do, the home shows; anything else it says in its own words.
            let problem = if error.kind() == io::ErrorKind::FileTooLarge {
                error.to_string()
            } else {
                String::new()
            };
            return send(
                &outgoing,
                WorkerMessage::Snapshot(AgentSnapshotResult {
                    run_id,
                    workspace_id,
                    unavailable: true,
                    problem,
                    ..Default::default()
                }),
            )
            .await;
        }
    };
    send(
        &outgoing,
        WorkerMessage::Snapshot(AgentSnapshotResult {
            run_id: run_id.clone(),
            workspace_id,
            tree: checkpoint.tree.clone(),
            size,
            sha256,
            head: checkpoint.head.clone(),
            commits_size,
            commits_sha256,
            index,
            unavailable: false,
            problem: String::new(),
            patch_from_head: checkpoint.from_head,
        }),
    )
    .await?;
    // Each part from its file, a frame at a time: none is read whole into memory.
    let mut parts: Vec<(&Written, PartFrame)> = vec![(&checkpoint.patch, WorkerMessage::Patch)];
    if let Some((_, staged)) = &checkpoint.index {
        parts.push((staged, WorkerMessage::IndexPatch));
    }
    parts.push((&checkpoint.commits, WorkerMessage::Commits));
    for (part, frame) in parts {
        let mut chunks = part.chunks(CHUNK_BYTES)?;
        while let Some(data) = chunks.next_chunk()? {
            send(
                &outgoing,
                frame(AgentRunBytes {
                    run_id: run_id.clone(),
                    data,
                }),
            )
            .await?;
        }
    }
    Ok(())
}

/// Asked by its home: the release it names, kept where its updater reads it (`update::ask`), and its updater run, its
/// heartbeats going meanwhile; then how it went. On success the updater restarts it into that release, and this never
/// returns.
async fn update_now(
    slot: &mut Slot,
    config: &AgentConfig,
    asked: AgentWorkerUpdate,
) -> Result<(), Failure> {
    let said = |outcome: AgentWorkerUpdateOutcome, version: String, message: String| {
        WorkerMessage::UpdateState(AgentWorkerUpdateState {
            outcome: outcome.into(),
            version: version.chars().take(64).collect(),
            message,
        })
    };
    timeout(
        REPLY_TIMEOUT,
        send(
            &slot.outgoing,
            said(
                AgentWorkerUpdateOutcome::Started,
                String::new(),
                String::new(),
            ),
        ),
    )
    .await??;
    if let Err(error) = config.signed_in.as_ref().map_or(Ok(()), |signed_in| {
        update::ask(
            &signed_in.with_file_name(update::ASKED),
            &asked.release,
            asked.anyway,
        )
    }) {
        let message = format!("It couldn't keep the release its home named: {error}");
        timeout(
            REPLY_TIMEOUT,
            send(
                &slot.outgoing,
                said(AgentWorkerUpdateOutcome::Failed, String::new(), message),
            ),
        )
        .await??;
        return Ok(());
    }
    let tools = update::Tools::default();
    let reply = match slot.alongside(update::run(&tools)).await? {
        update::Outcome::Current { version } => {
            said(AgentWorkerUpdateOutcome::Current, version, String::new())
        }
        update::Outcome::Waiting { version } => {
            said(AgentWorkerUpdateOutcome::Waiting, version, String::new())
        }
        update::Outcome::Failed { message } => {
            said(AgentWorkerUpdateOutcome::Failed, String::new(), message)
        }
    };
    timeout(REPLY_TIMEOUT, send(&slot.outgoing, reply)).await??;
    Ok(())
}

/// How an exchange with the home ended.
#[derive(Debug, Eq, PartialEq)]
pub enum SlotEnd {
    /// It ran or reconciled what the home sent, or the home had nothing for it.
    Served,
    /// The person removed this worker from its home: it should take itself off this computer.
    Removed,
}

/// How a stream reaches its home.
#[derive(Clone, Copy)]
pub enum Route<'a> {
    /// At one of its addresses (`https://host:port`): straight there, or through its operator's own worker relay
    /// (relay.rs).
    Address(&'a str, Option<&'a WorkerRelay<'a>>),
    /// Through Althar's relay, by one of the home's names for its workers there (`w-…`, althar_relay.rs).
    Relayed(&'a str),
}

/// Whether the home answers at `address` now, in the time a stream has to: a TLS handshake, both sides' certificates, and
/// HTTP/2's, with no call made, so the home sees no stream come and go.
pub async fn answers_at(address: &str, enrollment: &WorkerEnrollment<'_>) -> bool {
    matches!(
        timeout(REPLY_TIMEOUT, async {
            Ok::<_, Failure>(endpoint(address, enrollment)?.connect().await?)
        })
        .await,
        Ok(Ok(_))
    )
}

/// One stream to the home, on the connection the worker's streams share, `route` saying where it dials one where it has
/// none: it waits for work, its heartbeat keeping the connection, says so once it takes some (`took`, for another to open
/// beside it), and serves it.
pub async fn watch_agent_slot(
    route: Route<'_>,
    enrollment: &WorkerEnrollment<'_>,
    config: &AgentConfig,
    journal: &DiagnosticJournal,
    slots: &AgentSlots,
    took: &Cell<bool>,
) -> Result<SlotEnd, Failure> {
    let on = RefCell::new(None);
    let result = watch_slot(route, enrollment, config, journal, slots, took, &on).await;
    // The stream that waits for work ended in error, its connection's heartbeat with it, or the connection stalled or
    // gone: every stream on it ends, their runs kept, and the next stream dials a new one and names them all. A run's
    // stream ending ends only its own, its run kept, for the stream that waits to name.
    if let Some(connection) = on.take() {
        if result.is_err() && !took.get() {
            slots.lose(&connection);
        }
        drop(connection);
        slots.stream_ended();
    }
    result
}

/// A stream as `watch_agent_slot` says, on the connection `on` holds once it has it.
async fn watch_slot(
    route: Route<'_>,
    enrollment: &WorkerEnrollment<'_>,
    config: &AgentConfig,
    journal: &DiagnosticJournal,
    slots: &AgentSlots,
    took: &Cell<bool>,
    on: &RefCell<Option<Rc<Connection>>>,
) -> Result<SlotEnd, Failure> {
    let journal_id = journal.agent_identity()?;
    let within = if matches!(route, Route::Relayed(_)) {
        RELAYED_REPLY_TIMEOUT
    } else {
        REPLY_TIMEOUT
    };
    let connection = slots
        .connection(matches!(route, Route::Relayed(_)), || async {
            timeout(within, async {
                Ok::<_, Failure>(match route {
                    Route::Address(address, None) => {
                        endpoint(address, enrollment)?.connect().await?
                    }
                    Route::Address(address, Some(relay)) => {
                        relay_channel(endpoint(address, enrollment)?, relay).await?
                    }
                    Route::Relayed(name) => relayed_channel(name, enrollment).await?,
                })
            })
            .await?
        })
        .await?;
    *on.borrow_mut() = Some(connection.clone());
    // What its hello names of the runs kept: one kept after it, it says again. Asked once the connection is, which
    // waited for the streams on the one lost before it to keep theirs.
    let named = slots.kept_so_far();
    let relayed = connection.relayed;
    // Through the relay, until its home answers at one of its addresses again.
    let direct = slots.direct_so_far();
    let Some(mut slot) = timeout(within, async {
        let channel = connection.channel.clone();
        let (outgoing, receiver) = mpsc::channel(4);
        let mut hello = AgentWorkerHello {
            worker_id: enrollment.worker_id.into(),
            version: PROTOCOL_VERSION,
            connection_id: connection.id.clone(),
            // It fetches a task's repository from its code host itself, with the sign-in its home lends, and answers
            // its home's repository checks (agent_remote.rs).
            fetches_from_code_host: true,
            // It keeps each task's folder for the task, not a run, until its home says to let it go, and pushes the task's
            // branch from there (cleanup.rs, agent_remote.rs).
            keeps_task_folders: true,
            journal_id,
            capacity: worker_capacity(&config.root),
            reserve_before_transfer: true,
            capabilities: config
                .providers
                .iter()
                .map(|provider| provider.capability.clone())
                .collect(),
            any_project: config.any_project(),
            reports_sign_in: config.signed_in.is_some(),
            signed_in: config.signed_in(),
            release: config.release.clone(),
            readiness: config.readiness(),
            updates_on_request: update::available(),
            // Its updater takes the release its home names, and moves anyway where asked (update.rs).
            takes_named_release: update::available(),
            // It keeps each project's history, so the home sends only what that copy lacks.
            keeps_history: true,
            histories: Vec::new(),
            side_by_side: true,
            detached_runs: slots.detached_runs(),
            more_detached: slots.more_detached(),
            // What a reconcile asks of a run's folder comes home before the folder goes (send_home).
            brings_home: true,
            tears_down: true,
            // Its agents start the person's MCP servers as they start on the home (agents' own input carries them); one set
            // up by its home looks for their programs as it asks (`Provisioning::find_programs`).
            runs_mcp_servers: true,
        };
        // What it holds, as much as its hello has room for once framed.
        agent_history::tell(
            &mut hello,
            &agent_history::known(&config.root).await,
            MAX_HELLO_BYTES - 256,
        );
        send(&outgoing, WorkerMessage::Hello(hello)).await?;
        let mut incoming = control_client(channel.clone())
            .run_agent(ReceiverStream::new(receiver))
            .await?
            .into_inner();
        let hello = match incoming.message().await?.and_then(|frame| frame.payload) {
            Some(HomeMessage::Hello(hello)) => hello,
            // Removed while it was away: the home says so in place of its hello.
            Some(HomeMessage::Removed(_)) => return Ok(None),
            _ => return Err(invalid("The home did not accept the agent worker").into()),
        };
        if hello.home_id != enrollment.home_id
            || hello.worker_id != enrollment.worker_id
            || hello.version != PROTOCOL_VERSION
        {
            return Err(invalid("The home did not accept the agent worker").into());
        }
        let mut send_heartbeat = interval(HEARTBEAT_EVERY);
        send_heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Ok::<_, Failure>(Some(Slot {
            channel,
            lost: connection.lost(),
            connection: connection.clone(),
            incoming,
            outgoing,
            send_heartbeat,
            sequence: 0,
            awaiting: None,
            beating: true,
            workspace_root: config.root.clone(),
            sign_ins: config.signed_in.as_ref().map(|path| {
                (
                    path.clone(),
                    config
                        .providers
                        .iter()
                        .map(|provider| provider.capability.provider_id.clone())
                        .collect(),
                )
            }),
            provisioning: config
                .signed_in
                .as_ref()
                .map(|_| slots.provisioning.clone()),
            relays: slots.relays.clone(),
            addresses: slots.addresses.clone(),
            previews: relayed.then(|| slots.relayed_previews.clone()),
            reserve_before_transfer: hello.reserve_before_transfer,
            checkpoint_limits: CheckpointLimits::of(hello.takes_large_checkpoints),
            problem: None,
        }))
    })
    .await??
    else {
        return Ok(SlotEnd::Removed);
    };

    // What a reconcile sent home of its run's folder, which lands there before its end is recorded.
    let mut brought = false;
    let reply = loop {
        let message = tokio::select! {
            biased;
            // Waiting through the relay, its home answers at one of its addresses again: the connection is given up, and
            // the next opens there.
            () = slots.direct_since(direct), if relayed => return Ok(SlotEnd::Served),
            // A run kept since its hello, as when another stream of it ended: it says its hello again, naming that one.
            () = slots.kept_since(named) => return Ok(SlotEnd::Served),
            message = slot.message() => message?,
        };
        break match message {
            // Only ever sent between runs, to a worker whose hello says it can: then the next instruction, on this stream.
            HomeMessage::Update(asked) => {
                update_now(&mut slot, config, asked).await?;
                continue;
            }
            HomeMessage::Start(run) => {
                slot.take(slots, took);
                let (outcome, exit_code, worker_busy) =
                    match execute(&mut slot, config, journal, slots, &run).await {
                        Ok((outcome, exit_code)) => (outcome, exit_code, false),
                        Err(error) if error.downcast_ref::<WorkerBusy>().is_some() => {
                            (AgentRunOutcome::StartFailed, None, true)
                        }
                        Err(error) => return Err(error),
                    };
                AgentRunExit {
                    run_id: run.run_id,
                    outcome: outcome.into(),
                    exit_code,
                    worker_busy,
                    problem: slot.problem.take().unwrap_or_default(),
                }
            }
            HomeMessage::Resume(resume) => {
                slot.take(slots, took);
                let run_id = resume.run_id.clone();
                let helpers = resume_pages(&mut slot, resume).await?;
                let (outcome, exit_code) =
                    resume_run(&mut slot, config, journal, slots, &run_id, helpers).await?;
                AgentRunExit {
                    run_id,
                    outcome: outcome.into(),
                    exit_code,
                    worker_busy: false,
                    problem: String::new(),
                }
            }
            HomeMessage::Reconcile(run) => {
                slot.take(slots, took);
                if !valid_id(&run.workspace_id, "ws_") {
                    return Err(invalid("The home sent an invalid workspace to reconcile").into());
                }
                // Once a stream that still serves it lets go of it, as its home heard that stream end first.
                let kept = slots.take_when_let_go(&run.run_id).await?;
                let Some(_serving) = slots.serve(&run.run_id) else {
                    return Err(invalid("Another stream serves the run to reconcile").into());
                };
                // A run kept going here that its home doesn't take up: it stops.
                if let Some(kept) = kept {
                    let (unit, _) = kept.reclaim().await;
                    if let Some(unit) = unit {
                        stop_group(&unit.name, &unit.group).await;
                    }
                }
                let stopped = stopped_by_journal(journal, &run.run_id).await?;
                // Stopped, what its lead did there since the home's last checkpoint goes home before its folder goes, as
                // after this worker restarted without it.
                // Its canvases alone too, as where its checkouts already came home on an earlier try: the home has said
                // nothing of them yet, and a bare answer would leave it nothing to take.
                if stopped && (!run.checkouts.is_empty() || run.canvases.is_some()) {
                    send_home(&mut slot, config, &run).await?;
                    brought = true;
                }
                AgentRunExit {
                    run_id: run.run_id,
                    outcome: if stopped {
                        AgentRunOutcome::Stopped
                    } else {
                        AgentRunOutcome::Unconfirmed
                    }
                    .into(),
                    exit_code: None,
                    worker_busy: false,
                    problem: String::new(),
                }
            }
            // Only ever sent between runs: the home refuses to remove a worker at work.
            HomeMessage::Removed(_) => return Ok(SlotEnd::Removed),
            _ => {
                return Err(
                    invalid("Expected an agent run or reconciliation from the home").into(),
                );
            }
        };
    };
    let run_id = reply.run_id.clone();
    let start_failed = reply.outcome() == AgentRunOutcome::StartFailed;
    // Failed here, not held by an older worker's run: a worker its home set up checks itself again.
    if start_failed
        && !reply.worker_busy
        && let Some(provisioning) = &slot.provisioning
    {
        provisioning.start_failed();
    }
    let confirmed = reply.outcome() != AgentRunOutcome::Unconfirmed;
    let said = async {
        timeout(
            REPLY_TIMEOUT,
            send(&slot.outgoing, WorkerMessage::Exit(reply)),
        )
        .await??;
        if brought {
            // What it sent lands at home first, while its connection holds; then the home records the end, and closes.
            timeout(LANDING_TIMEOUT, async {
                loop {
                    let quiet = slot.quiet_at();
                    tokio::select! {
                        biased;
                        () = gone(&mut slot.lost) => return Err(connection_lost()),
                        () = until(quiet) => return Err(quiet_connection(&slot.connection)),
                        _ = slot.send_heartbeat.tick(), if slot.beating => slot.heartbeat().await?,
                        frame = slot.incoming.message() => match frame?.map(|frame| frame.payload) {
                            None => return Ok::<(), Failure>(()),
                            Some(Some(HomeMessage::Heartbeat(heartbeat))) => slot.acknowledge(heartbeat)?,
                            Some(Some(HomeMessage::Stop(stop))) if stop.run_id == run_id => {}
                            _ => return Err(invalid("The home sent an unexpected frame after the agent outcome").into()),
                        },
                    }
                }
            })
            .await??;
        }
        // A successful end follows the home recording the outcome.
        timeout(REPLY_TIMEOUT, async {
            while let Some(frame) = slot.incoming.message().await? {
                match frame.payload {
                    Some(HomeMessage::Heartbeat(_)) => {}
                    Some(HomeMessage::Stop(stop)) if stop.run_id == run_id => {}
                    // Older homes can have already sent workspace bytes when a start fails.
                    Some(
                        HomeMessage::Checkout(data)
                        | HomeMessage::SetupChunk(data)
                        | HomeMessage::SkillsChunk(data),
                    ) if start_failed
                        && data.run_id == run_id
                        && data.data.len() <= CHUNK_BYTES => {}
                    _ => {
                        return Err(invalid(
                            "The home sent an unexpected frame after the agent outcome",
                        )
                        .into());
                    }
                }
            }
            Ok::<(), Failure>(())
        })
        .await??;
        Ok::<(), Failure>(())
    }
    .await;
    // Seen to end here, it ended, whether or not its home heard that before the stream broke: what it made goes
    // (cleanup.rs). Nothing reads it once it ended, and a home that didn't hear reconciles it, which reads the journal
    // alone and, with no group there, says it stopped, as it would of the group. Kept, an error just after its end would
    // leave it here for good, its group keeping the sweep at start from it. Reconciled with its changes sent home, it
    // stays until its home says all of them landed: else they would go with it, and the home asks for them again.
    if confirmed && (!brought || said.is_ok()) {
        journal.forget_agent_group(&run_id)?;
        if let Err(error) = forget_run(&config.root, &run_id) {
            eprintln!("Couldn't clean up after agent run {run_id}: {error}");
        }
    }
    said?;
    Ok(SlotEnd::Served)
}

/// Sends home, as it reconciles a run, what its home asks of the run's folder: each checkout's changes since what the home
/// last took of it, in order, as a snapshot answers, its heartbeats going meanwhile. One it can't find there goes as
/// unavailable, and the home keeps its own copy as it was.
async fn send_home(
    slot: &mut Slot,
    config: &AgentConfig,
    run: &AgentRunReconcile,
) -> Result<(), Failure> {
    if run.checkouts.len() > MAX_RECONCILED_CHECKOUTS {
        return Err(invalid("The home asked for more checkouts than a run has").into());
    }
    // Where it opened the run's folder (AgentConfig::resolve): a checkout sent to it, or a repository set's.
    let folder = valid_id(&run.project_id, "proj_").then(|| {
        config
            .root
            .join(&run.project_id)
            .join(format!("{}-{}", run.workspace_id, run.run_id))
    });
    for asked in &run.checkouts {
        let path = folder
            .as_ref()
            .and_then(|folder| {
                if asked.directory.is_empty() && asked.workspace_id.is_empty() {
                    Some(folder.clone())
                } else if valid_folder(&asked.directory) && valid_id(&asked.workspace_id, "ws_") {
                    Some(folder.join(&asked.directory))
                } else {
                    None
                }
            })
            .filter(|path| fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()));
        let request = AgentSnapshotRequest {
            run_id: run.run_id.clone(),
            base_tree: asked.base_tree.clone(),
            base_head: asked.base_head.clone(),
            workspace_id: asked.workspace_id.clone(),
            capture_index: false,
            holds: asked.holds.clone(),
            patch_from_head: asked.patch_from_head,
        };
        let sent = send_snapshot(slot.outgoing.clone(), path, request, slot.checkpoint_limits);
        slot.alongside(sent).await??;
    }
    // A repository set's canvases, above its repositories, which no checkout carries.
    if let Some(file) = &run.canvases {
        if file.run_id != run.run_id || !valid_id(&file.file_id, "wfl_") {
            return Err(invalid("The home asked for the canvases of another run").into());
        }
        let root =
            folder.filter(|path| fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()));
        let sent = send_canvases(slot.outgoing.clone(), root, file.clone());
        slot.alongside(sent).await??;
    }
    Ok(())
}

/// Whether a run the journal recorded has stopped, stopping it where it hasn't.
async fn stopped_by_journal(journal: &DiagnosticJournal, run_id: &str) -> Result<bool, Failure> {
    Ok(match journal.agent_group(run_id)? {
        Some(group) => {
            let name = agent_service(run_id);
            stop_group(&name, &cgroup_path(&name, &group)?).await
        }
        // The guardian only grants a launch after its group was recorded.
        None => true,
    })
}

#[derive(Debug)]
struct WorkerBusy;

impl std::fmt::Display for WorkerBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("An older Althar worker on this account holds it for its own run")
    }
}

impl std::error::Error for WorkerBusy {}

/// Why a start failed: in the worker's log, and in one bounded line for its home's, as `problem` takes it.
fn failure(what: &str, error: &dyn std::fmt::Display) -> String {
    let said = format!("{what}: {error}");
    eprintln!("{said}");
    said.chars()
        .map(|one| if one.is_control() { ' ' } else { one })
        .take(300)
        .collect()
}

async fn execute(
    slot: &mut Slot,
    config: &AgentConfig,
    journal: &DiagnosticJournal,
    slots: &AgentSlots,
    run: &AgentRunStart,
) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
    let path = match config.resolve(run) {
        Ok(placement) => placement,
        Err(error) => {
            slot.problem = Some(failure("Could not prepare the worker workspace", &error));
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    let mut reservation = match reserve(&run.run_id) {
        Ok(reserved) => reserved,
        Err(error) => {
            slot.problem = Some(failure("Could not reserve this worker", &error));
            if error.kind() == io::ErrorKind::ResourceBusy {
                return Err(Box::new(WorkerBusy));
            }
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    if slot.reserve_before_transfer {
        timeout(
            REPLY_TIMEOUT,
            send(
                &slot.outgoing,
                WorkerMessage::Accepted(AgentRunAccepted {
                    run_id: run.run_id.clone(),
                }),
            ),
        )
        .await??;
    }
    // A task's own folder is this run's alone while it is open: no other run opens it, nor does its home let it go.
    if run.task_folder {
        match hold_folder(&path) {
            Ok(Some(held)) => reservation.hold(held),
            Ok(None) => {
                slot.problem = Some(
                    "This task's folder is open in another of its runs on this worker.".into(),
                );
                return Ok((AgentRunOutcome::StartFailed, None));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                slot.problem = Some(failure("Could not open the task's folder", &error));
                return Ok((AgentRunOutcome::StartFailed, None));
            }
        }
    }
    let descriptor: Option<AgentWorkspaceSetup> = if let Some(source) = &run.setup {
        match receive_descriptor(slot, &run.run_id, source, DESCRIPTOR_BYTES, |message| {
            match message {
                HomeMessage::SetupChunk(frame) => Some(frame),
                _ => None,
            }
        })
        .await
        {
            Ok(Some(setup)) => Some(setup),
            Ok(None) => return Ok((AgentRunOutcome::Stopped, None)),
            Err(error) => {
                slot.problem = Some(failure("Could not receive the worker setup", &error));
                return Ok((AgentRunOutcome::StartFailed, None));
            }
        }
    } else {
        None
    };
    let skills: Option<AgentSkillFiles> =
        if let Some(source) = &run.skills {
            match receive_descriptor(slot, &run.run_id, source, MAX_SKILL_BYTES, |message| {
                match message {
                    HomeMessage::SkillsChunk(frame) => Some(frame),
                    _ => None,
                }
            })
            .await
            {
                Ok(Some(files)) => Some(files),
                Ok(None) => return Ok((AgentRunOutcome::Stopped, None)),
                Err(error) => {
                    slot.problem = Some(failure(
                        "Could not receive the selected worker skills",
                        &error,
                    ));
                    return Ok((AgentRunOutcome::StartFailed, None));
                }
            }
        } else {
            None
        };
    let (workspace, kept) = match stage_workspace(slot, run, path).await {
        Ok(Some(staged)) => staged,
        Ok(None) => return Ok((AgentRunOutcome::Stopped, None)),
        Err(error) => {
            let said = failure("Could not stage the agent checkout", &error);
            // What the home shows: a disk without room, or a send too large, in words that say what to do.
            slot.problem = error
                .downcast_ref::<io::Error>()
                .filter(|error| {
                    matches!(
                        error.kind(),
                        io::ErrorKind::StorageFull | io::ErrorKind::FileTooLarge
                    )
                })
                .map(ToString::to_string)
                .or(Some(said));
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    // Made now, a task's folder is held as one kept is.
    if run.task_folder && !kept {
        match hold_folder(&workspace.root) {
            Ok(Some(held)) => reservation.hold(held),
            Ok(None) => {
                slot.problem = Some(
                    "This task's folder is open in another of its runs on this worker.".into(),
                );
                return Ok((AgentRunOutcome::StartFailed, None));
            }
            Err(error) => {
                slot.problem = Some(failure("Could not open the task's folder", &error));
                return Ok((AgentRunOutcome::StartFailed, None));
            }
        }
    }
    // Its teardown, as this start sends it: kept beside the folder for when it goes, in place of an earlier start's.
    if run.task_folder
        && let Err(error) = workspace
            .root
            .parent()
            .ok_or_else(|| io::Error::other("A task's folder is in its project's"))
            .and_then(|project| {
                keep_teardown(
                    project,
                    &run.workspace_id,
                    &workspace,
                    run.teardown.as_ref(),
                )
            })
    {
        slot.problem = Some(failure("Could not keep the task's teardown", &error));
        return Ok((AgentRunOutcome::StartFailed, None));
    }
    // Kept, its setup isn't run again where this same setup ran there to its end and passed: what it made is there still.
    // Else it runs, its record of having passed gone first, so a setup stopped halfway is run again by the next.
    let set_up = kept
        && set_up_by(
            &workspace.root,
            run.setup.as_ref().map(|setup| setup.sha256.as_slice()),
        );
    if run.task_folder
        && !set_up
        && let Err(error) = not_set_up(&workspace.root)
    {
        slot.problem = Some(failure("Could not prepare the task's folder", &error));
        return Ok((AgentRunOutcome::StartFailed, None));
    }
    // What a kept folder had that its home didn't, set aside in it as it was brought to the send: its ready says it.
    let set_aside = if kept {
        workspace.set_aside().await
    } else {
        Vec::new()
    };
    let setup = match descriptor
        .as_ref()
        .filter(|_| !set_up)
        .map(|given| SetupPlan::from_wire(&workspace, given))
        .transpose()
    {
        Ok(setup) => setup,
        Err(error) => {
            slot.problem = Some(failure("Could not prepare the worker setup", &error));
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    let skill_directory = match skills
        .map(|files| SkillDirectory::write(&workspace.root, &run.run_id, files))
        .transpose()
    {
        Ok(directory) => directory,
        Err(error) => {
            slot.problem = Some(failure(
                "Could not prepare the selected worker skills",
                &error,
            ));
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    // Checked with the plan above: a setup asking for a tool it doesn't install never got here.
    let tools = descriptor
        .as_ref()
        .map(tools_of)
        .transpose()
        .unwrap_or_default()
        .unwrap_or_default();
    let unit = match AgentUnit::start(run, &workspace.root, journal, setup.as_ref(), &tools).await {
        Ok(unit) => unit,
        Err(error) => {
            slot.problem = Some(failure("Could not prepare the agent unit", &error));
            return Ok((AgentRunOutcome::StartFailed, None));
        }
    };
    serve_run(
        slot,
        config,
        slots,
        Running {
            run: run.clone(),
            unit,
            workspace,
            skills: skill_directory,
            tools,
            reservation,
            managed: None,
            listener: None,
        },
        Serving::Started {
            kept: set_up,
            set_aside,
        },
    )
    .await
}

/// A run with its unit started: what serving it needs, and what is kept with it where its home's stream ends.
struct Running {
    run: AgentRunStart,
    unit: AgentUnit,
    workspace: AgentWorkspace,
    skills: Option<SkillDirectory>,
    tools: Vec<String>,
    reservation: Reservation,
    /// Its commands and helpers, where a kept run brings them back with it.
    managed: Option<ManagedCommands>,
    /// Where its agents reach the home's tools: the same port through its stream ending, as they were told it.
    listener: Option<TcpListener>,
}

/// Serves a run on this stream until it ends: stopped, its folder's unit gone, or its home's stream lost. A run whose
/// home's stream is lost goes on, the worker's, for its home to take up again on a later stream: this stream ends in
/// error, saying no end of it.
async fn serve_run(
    slot: &mut Slot,
    config: &AgentConfig,
    slots: &AgentSlots,
    mut running: Running,
    serving: Serving,
) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
    // Served here until this returns: no other stream takes it up, reconciles it or stops it meanwhile.
    let Some(_serving) = slots.serve(&running.run.run_id) else {
        return Err(invalid("Another stream serves this run").into());
    };
    let skills_path = running
        .skills
        .as_ref()
        .map(SkillDirectory::as_str)
        .transpose()?
        .unwrap_or_default()
        .to_owned();
    // The listener stays on worker loopback. The home checks both the current run and the MCP session token.
    if running.run.tools && running.listener.is_none() {
        running.listener = Some(TcpListener::bind(("127.0.0.1", 0)).await?);
    }
    let mut managed = match running.managed.take() {
        Some(managed) => managed,
        None => ManagedCommands::new(
            &running.run.run_id,
            &running.workspace.root,
            &running.unit.name,
            &running.tools,
            slot.outgoing.clone(),
        ),
    };
    let run = &running.run;
    let result = match &running.listener {
        Some(listener) => {
            let tools_port = listener.local_addr()?.port();
            let channel = slot.channel.clone();
            tokio::select! {
                result = serve_agent(slot, &mut running.unit, run, config, &running.workspace, tools_port, &skills_path, &mut managed, &serving) => result,
                bridge = forward_tools(listener, channel, &run.run_id) => {
                    bridge?;
                    Err(invalid("The worker tool bridge stopped").into())
                }
            }
        }
        None => {
            serve_agent(
                slot,
                &mut running.unit,
                run,
                config,
                &running.workspace,
                0,
                &skills_path,
                &mut managed,
                &serving,
            )
            .await
        }
    };
    let lost = matches!(result, Err(_) | Ok((AgentRunOutcome::Unconfirmed, _)));
    if lost && !cgroup_empty(&running.unit.group) {
        // Its commands, helpers and terminals go on, for its home to take up again with it.
        managed.detach();
        let Running {
            run,
            unit,
            workspace,
            skills,
            tools,
            reservation,
            listener,
            ..
        } = running;
        slots.detach(
            run,
            unit,
            workspace,
            skills,
            tools,
            reservation,
            managed,
            listener,
        );
        // Kept going, it has no end to say: its stream ends with none, and its home holds it for the next stream, whose
        // hello names it kept. An end said here would wait in the connection for a home asleep, which would read it as
        // the run's as it woke, and close the lead still at work in it.
        return Err(result.err().unwrap_or_else(|| {
            invalid("The run's stream was lost: the run is kept going").into()
        }));
    }
    drop(managed);
    if !stop_group(&running.unit.name, &running.unit.group).await {
        return Ok((AgentRunOutcome::Unconfirmed, None));
    }
    result
}

/// The most helpers a frame of a resume names, either way: its home's ask, and the worker's answer, whose frames of them
/// say nothing else, the rest of the run following alone, as its first ready said it.
const RESUME_PAGE: usize = 64;
const RESUMED_PAGE: usize = 32;

/// The helpers a run was taken up again with, a frame of them at a time, each saying more of the run follows: none
/// where it has none.
fn resumed_pages(run_id: &str, helpers: &[AgentHelperResumed]) -> Vec<AgentRunReady> {
    helpers
        .chunks(RESUMED_PAGE)
        .map(|page| AgentRunReady {
            run_id: run_id.to_owned(),
            helpers: page.to_vec(),
            more_helpers: true,
            ..AgentRunReady::default()
        })
        .collect()
}

/// The helpers its home takes up with a run, from the resume and those after it of the same run, as many as one frame
/// holds each, until one says no more follow.
async fn resume_pages(
    slot: &mut Slot,
    mut page: AgentRunResume,
) -> Result<Vec<AgentHelperResume>, Failure> {
    let run_id = page.run_id.clone();
    let mut helpers = Vec::new();
    loop {
        if page.run_id != run_id
            || !valid_id(&page.run_id, "war_")
            || page.helpers.len() > RESUME_PAGE
            || page
                .helpers
                .iter()
                .any(|helper| !valid_id(&helper.command_id, "proc_"))
        {
            return Err(invalid("The home sent an invalid run to take up").into());
        }
        helpers.append(&mut page.helpers);
        if !page.more {
            return Ok(helpers);
        }
        page = match slot.message().await? {
            HomeMessage::Resume(next) => next,
            _ => return Err(invalid("The home sent an invalid run to take up").into()),
        };
    }
}

/// Takes up on this stream a run kept going since its home's last stream for it ended. One that ended meanwhile, or that
/// isn't kept here, says how it ended, as a reconciliation does.
/// What a run this worker no longer holds, as after it restarted, says as its home asks to take it up: stopped, unless
/// its checkout is still here. Then its end isn't confirmed, so the checkout stays, and its home reconciles the run on
/// the next stream, what it holds coming home before it goes (`AgentRunReconcile.checkouts`).
async fn not_held(
    config: &AgentConfig,
    journal: &DiagnosticJournal,
    run_id: &str,
) -> Result<AgentRunOutcome, Failure> {
    Ok(
        if stopped_by_journal(journal, run_id).await? && !holds_folder(&config.root, run_id) {
            AgentRunOutcome::Stopped
        } else {
            AgentRunOutcome::Unconfirmed
        },
    )
}

async fn resume_run(
    slot: &mut Slot,
    config: &AgentConfig,
    journal: &DiagnosticJournal,
    slots: &AgentSlots,
    run_id: &str,
    helpers: Vec<AgentHelperResume>,
) -> Result<(AgentRunOutcome, Option<u32>), Failure> {
    let Some(kept) = slots.take_when_let_go(run_id).await? else {
        let Some(_serving) = slots.serve(run_id) else {
            return Err(invalid("Another stream serves this run").into());
        };
        return Ok((not_held(config, journal, run_id).await?, None));
    };
    let (unit, kept) = kept.reclaim().await;
    let Some(unit) = unit else {
        return Ok((not_held(config, journal, run_id).await?, None));
    };
    serve_run(
        slot,
        config,
        slots,
        Running {
            run: kept.run,
            unit,
            workspace: kept.workspace,
            skills: kept.skills,
            tools: kept.tools,
            reservation: kept.reservation,
            managed: kept.managed,
            listener: kept.listener,
        },
        Serving::Resumed(helpers),
    )
    .await
}

async fn receive_descriptor<T: Message + Default>(
    slot: &mut Slot,
    run_id: &str,
    source: &AgentWorkspaceSetupSource,
    maximum: usize,
    select: impl Fn(HomeMessage) -> Option<AgentRunBytes>,
) -> Result<Option<T>, Failure> {
    let size = source.size as usize;
    if size == 0 || size > maximum || source.sha256.len() != 32 {
        return Err(invalid("The worker data exceeded its bounds").into());
    }
    let mut bytes = Vec::with_capacity(size);
    while bytes.len() < size {
        let message = slot.message().await?;
        if matches!(&message, HomeMessage::Stop(stop) if stop.run_id == run_id) {
            return Ok(None);
        }
        let chunk = select(message)
            .filter(|chunk| {
                chunk.run_id == run_id
                    && !chunk.data.is_empty()
                    && chunk.data.len() <= CHUNK_BYTES
                    && bytes.len() + chunk.data.len() <= size
            })
            .ok_or_else(|| invalid("The home sent an invalid worker data frame"))?;
        bytes.extend_from_slice(&chunk.data);
    }
    if ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref() != source.sha256.as_slice() {
        return Err(invalid("The worker data digest changed").into());
    }
    Ok(Some(T::decode(bytes.as_slice())?))
}

/// The run's folder, made from what its home sends, or, for its task's own folder kept here, brought to that in place:
/// and whether it was kept.
async fn stage_workspace(
    slot: &mut Slot,
    run: &AgentRunStart,
    path: PathBuf,
) -> Result<Option<(AgentWorkspace, bool)>, Failure> {
    if !run.repositories.is_empty() {
        if run.source.is_some() {
            return Err(invalid("Choose a single source or a repository set").into());
        }
        return stage_workspace_set(slot, run, path).await;
    }
    let Some(source) = &run.source else {
        if path.canonicalize()? != path || !path.is_dir() {
            return Err(invalid("The assigned worker workspace is unavailable").into());
        }
        return Ok(Some((AgentWorkspace::single(path), false)));
    };
    let project = path
        .parent()
        .ok_or_else(|| invalid("The assigned worker workspace is unavailable"))?
        .to_owned();
    let mut transfer = if run.task_folder {
        let staging = project.join(format!(".{}.import", run.run_id));
        WorkspaceTransfer::for_task(path, staging, &run.run_id, source, &project)?
    } else {
        WorkspaceTransfer::create(path, &run.run_id, source, &project)?
    };
    let kept = transfer.kept();
    while !transfer.complete() {
        match slot.message().await? {
            HomeMessage::Checkout(frame)
                if frame.run_id == run.run_id && frame.data.len() <= CHUNK_BYTES =>
            {
                transfer.put(&frame.data)?;
            }
            HomeMessage::Stop(stop) if stop.run_id == run.run_id => return Ok(None),
            _ => return Err(invalid("The home sent an invalid workspace transfer frame").into()),
        }
    }
    tokio::select! {
        result = transfer.install(source) => Ok(Some((AgentWorkspace::single(result?), kept))),
        message = slot.message() => match message? {
            HomeMessage::Stop(stop) if stop.run_id == run.run_id => Ok(None),
            _ => Err(invalid("The home sent an unexpected frame during checkout").into()),
        }
    }
}

async fn stage_workspace_set(
    slot: &mut Slot,
    run: &AgentRunStart,
    path: PathBuf,
) -> Result<Option<(AgentWorkspace, bool)>, Failure> {
    let group = if run.task_folder {
        WorkspaceSet::for_task(path, &run.run_id, &run.workspace_id, &run.repositories)?
    } else {
        WorkspaceSet::new(path, &run.run_id, &run.workspace_id, &run.repositories)?
    };
    let kept = group.kept();
    let mut uploads = group.uploads(&run.repositories)?;
    for (transfer, _) in &mut uploads {
        while !transfer.complete() {
            match slot.message().await? {
                HomeMessage::Checkout(frame)
                    if frame.run_id == run.run_id && frame.data.len() <= CHUNK_BYTES =>
                {
                    transfer.put(&frame.data)?
                }
                HomeMessage::Stop(stop) if stop.run_id == run.run_id => return Ok(None),
                _ => return Err(invalid("The home sent an invalid repository bundle frame").into()),
            }
        }
    }
    let install = async {
        for (transfer, source) in uploads {
            transfer.install(source).await?;
        }
        group.publish()
    };
    tokio::select! {
        result = install => Ok(Some((result?, kept))),
        message = slot.message() => match message? {
            HomeMessage::Stop(stop) if stop.run_id == run.run_id => Ok(None),
            _ => Err(invalid("The home sent a frame while installing a repository set").into()),
        }
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn local_mcp_registration_is_project_scoped_and_never_uses_checkout_files() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspaces");
        crate::agent_workspace::private_directory(&root)?;
        let local = temp.path().join("server");
        let project = format!("proj_{}", "1".repeat(32));
        let unknown = format!("proj_{}", "2".repeat(32));
        let binary = std::env::current_exe()?.canonicalize()?;
        std::os::unix::fs::symlink(&binary, &local)?;
        let config = temp.path().join("agents.conf");
        let base = format!(
            "{}\n{project}\tcodex\t{}\n",
            root.display(),
            binary.display()
        );
        let set_config = |extra| -> io::Result<()> {
            fs::write(&config, format!("{base}{extra}"))?;
            fs::set_permissions(&config, fs::Permissions::from_mode(0o600))
        };
        let entry = format!("mcp\t{project}\tprojectTools\t{}\n", local.display());
        set_config(entry.clone())?;
        let loaded = AgentConfig::read(&config)?;
        let tools = loaded.mcp.get(&project).expect("registered project");
        assert_eq!(tools[0].executable, binary.to_str().unwrap());
        assert!(!loaded.mcp.contains_key(&unknown));
        set_config(entry.repeat(2))?;
        assert!(AgentConfig::read(&config).is_err());
        set_config(entry.replace(&project, &unknown))?;
        assert!(AgentConfig::read(&config).is_err());
        let checked_out = root.join("tool");
        fs::write(&checked_out, b"script")?;
        fs::set_permissions(&checked_out, fs::Permissions::from_mode(0o700))?;
        fs::remove_file(&local)?;
        std::os::unix::fs::symlink(&checked_out, &local)?;
        set_config(entry)?;
        assert!(AgentConfig::read(&config).is_err());
        Ok(())
    }

    #[test]
    fn a_run_is_a_folder_of_its_project_a_new_attempt_never_shares() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspaces");
        crate::agent_workspace::private_directory(&root)?;
        let binary = std::env::current_exe()?.canonicalize()?;
        let project = format!("proj_{}", "1".repeat(32));
        let config = temp.path().join("agents.conf");
        let agent = |provider: &str| format!("{project}\t{provider}\t{}\n", binary.display());
        fs::write(&config, format!("{}\n{}", root.display(), agent("codex")))?;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600))?;
        let loaded = AgentConfig::read(&config)?;
        let root = root.canonicalize()?;
        assert_eq!(loaded.workspaces(), root);
        let run = AgentRunStart {
            run_id: format!("war_{}", "a".repeat(32)),
            workspace_id: format!("ws_{}", "b".repeat(32)),
            project_id: project.clone(),
            ..Default::default()
        };
        // Any agent of its project opens its folder, kept or not: its agents run beside it, as helpers.
        assert_eq!(
            loaded.resolve(&run)?,
            root.join(&project).join(&run.workspace_id)
        );
        let kept = AgentRunStart {
            keep: true,
            ..run.clone()
        };
        assert_eq!(loaded.resolve(&kept)?, loaded.resolve(&run)?);
        // A run that brings its checkout has a folder of its own, beside any an interrupted agent left.
        let sent = AgentRunStart {
            source: Some(crate::wire::AgentWorkspaceSource::default()),
            ..run.clone()
        };
        assert_eq!(
            loaded.resolve(&sent)?,
            root.join(&project)
                .join(format!("{}-{}", run.workspace_id, run.run_id))
        );
        for refused in [
            AgentRunStart {
                run_id: "war_1".into(),
                ..run.clone()
            },
            AgentRunStart {
                workspace_id: "ws_1".into(),
                ..run.clone()
            },
            // A run of an agent of its own, as a worker of version 1 ran one.
            AgentRunStart {
                provider_id: "codex".into(),
                ..run.clone()
            },
            AgentRunStart {
                project_id: format!("proj_{}", "2".repeat(32)),
                ..run.clone()
            },
        ] {
            assert!(loaded.resolve(&refused).is_err(), "{refused:?}");
        }
        // Not set up by its home: nothing is said of who is signed in or ready, and it has no MCP servers.
        assert!(loaded.signed_in().is_empty());
        assert!(loaded.readiness().is_none());
        assert!(loaded.mcp_for(&project).is_empty());
        // No agent, a root that isn't a path, an agent twice or with no name, or one inside the workspaces.
        let inside = root.join("agent");
        fs::copy(&binary, &inside)?;
        for text in [
            format!("{}\n", root.display()),
            format!("workspaces\n{}", agent("codex")),
            format!("{}\n{}{}", root.display(), agent("codex"), agent("codex")),
            format!("{}\n{}", root.display(), agent("")),
            format!(
                "{}\n{project}\tcodex\t{}\n",
                root.display(),
                inside.display()
            ),
            format!("{}\n{}\0", root.display(), agent("codex")),
        ] {
            fs::write(&config, &text)?;
            assert!(AgentConfig::read(&config).is_err(), "{text}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_unit_starts_on_its_permit_and_passes_its_agent_input_on_until_its_worker_lets_go()
    -> io::Result<()> {
        let (mut control, mut permit) = tokio::net::unix::pipe::pipe()?;
        let (mut stdin, mut agent) = duplex(64);
        control.write_u8(UNIT_START).await?;
        unit_write(&mut control, b"hello, ").await?;
        unit_write(&mut control, b"again").await?;
        control.write_u8(9).await?;
        assert!(permitted(&mut permit).await);
        let ended = control_input(&mut permit, &mut stdin).await;
        assert!(ended.is_err_and(|error| error.to_string() == "Invalid agent unit control frame"));
        drop(stdin);
        let mut written = String::new();
        agent.read_to_string(&mut written).await?;
        assert_eq!(written, "hello, again");
        // Its worker gone, or input of nothing, ends it.
        for (sent, closed) in [(vec![UNIT_INPUT, 0, 0], false), (Vec::new(), true)] {
            let (mut control, mut permit) = tokio::net::unix::pipe::pipe()?;
            control.write_all(&sent).await?;
            if closed {
                drop(control);
            }
            let (mut stdin, _agent) = duplex(64);
            assert!(control_input(&mut permit, &mut stdin).await.is_err());
        }
        // No permit, or its worker gone before it gave one: it starts nothing.
        for sent in [vec![UNIT_INPUT], Vec::new()] {
            let (mut control, mut permit) = tokio::net::unix::pipe::pipe()?;
            control.write_all(&sent).await?;
            drop(control);
            assert!(!permitted(&mut permit).await);
        }
        Ok(())
    }

    #[test]
    fn an_agent_for_any_project_runs_for_each_the_home_sends_and_says_who_is_signed_in()
    -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspaces");
        crate::agent_workspace::private_directory(&root)?;
        let binary = std::env::current_exe()?.canonicalize()?;
        let config = temp.path().join("agents.conf");
        fs::write(
            &config,
            format!(
                "{}\n*\tcodex\t{}\n*\tclaude\t{}\n",
                root.display(),
                binary.display(),
                binary.display()
            ),
        )?;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600))?;
        let signed_in = temp.path().join("signed-in");
        let loaded = AgentConfig::read(&config)?.with_status(signed_in.clone(), "0.11.0".into());
        assert!(loaded.any_project());
        let project = format!("proj_{}", "1".repeat(32));
        assert!(loaded.provider(&project, "codex").is_ok());
        assert!(loaded.provider(&project, "opencode").is_err());
        assert!(loaded.provider("not-a-project", "codex").is_err());
        // Nothing said yet: none signed in. Then only the agents it has, once each.
        assert!(loaded.signed_in().is_empty());
        fs::write(&signed_in, "codex\nunknown\ncodex\n")?;
        assert_eq!(loaded.signed_in(), vec!["codex".to_owned()]);
        assert_eq!(loaded.release, "0.11.0");
        Ok(())
    }
}

#[cfg(test)]
mod resumed_tests {
    use prost::Message;

    use super::{AgentHelperResumed, MAX_HELLO_BYTES, resumed_pages};

    #[test]
    fn a_run_taken_up_says_its_helpers_a_frame_at_a_time_with_nothing_else_of_it() {
        let run_id = format!("war_{}", "1".repeat(32));
        let helpers: Vec<_> = (0..96)
            .map(|at| AgentHelperResumed {
                command_id: format!("proc_{at:032x}"),
                input_received: u64::MAX,
            })
            .collect();
        let pages = resumed_pages(&run_id, &helpers);
        assert_eq!(
            pages
                .iter()
                .map(|page| page.helpers.len())
                .collect::<Vec<_>>(),
            [32, 32, 32]
        );
        // Each says more follows, and nothing of the run but its id: what else it says comes alone, as its first ready
        // said it, so no frame of its taking up is larger than that was. A full one, at its largest, leaves most of a frame.
        for page in &pages {
            assert!(page.more_helpers && page.run_id == run_id);
            assert!(page.workspace_path.is_empty() && page.skills_path.is_empty());
            assert!(page.mcp_commands.is_empty() && page.setup.is_none() && page.tools_port == 0);
            assert!(page.encoded_len() < MAX_HELLO_BYTES / 2);
        }
        let said: Vec<_> = pages.into_iter().flat_map(|page| page.helpers).collect();
        assert_eq!(said, helpers);
        assert!(resumed_pages(&run_id, &[]).is_empty());
    }
}

#[cfg(test)]
mod start_failure_tests {
    #[test]
    fn keeps_why_the_launcher_failed_in_its_exit() {
        let said = super::launch_failure(super::NOT_PERMITTED_TO_START);
        assert!(said.is_some_and(|why| why.ends_with("permission denied.")));
        assert_eq!(super::launch_failure(1), None);
    }

    #[test]
    fn says_why_in_one_bounded_line() {
        let said = super::failure("Could not prepare the agent unit", &"no\nbus");
        assert_eq!(said, "Could not prepare the agent unit: no bus");
        let long = super::failure("Could not reserve this worker", &"x".repeat(900));
        assert_eq!(long.chars().count(), 300);
    }
}
