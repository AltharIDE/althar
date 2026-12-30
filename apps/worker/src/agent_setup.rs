use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    os::unix::fs::OpenOptionsExt,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::OnceLock,
    time::Duration,
};

use tokio::{
    io::AsyncReadExt,
    process::Command,
    time::{Instant, timeout},
};

use crate::{
    agent_workspace_set::AgentWorkspace,
    valid_id,
    wire::{AgentRepositorySetupResult, AgentWorkspaceSetup, AgentWorkspaceSetupResult},
};

pub(crate) const LIMIT: Duration = Duration::from_secs(10 * 60);
pub(crate) const OUTPUT_BYTES: usize = 2_048;
pub(crate) const DESCRIPTOR_BYTES: usize = 128 * 1024;
const COMMANDS: usize = 20;
const COMMAND_BYTES: usize = 8_000;
pub(crate) const GROUP_OUTPUT_BYTES: usize = 192;
const TOOLS: usize = 8;
/// The tools a worker installs for a project itself, into its own folder, without root.
const KNOWN_TOOLS: [&str; 4] = ["bun", "node", "pnpm", "uv"];
/// How the home names the tools a run needs to its agent unit, which installs them before its setup.
pub(crate) const TOOLS_VARIABLE: &str = "ALTHAR_WORKER_TOOLS";

pub(crate) struct WorkspaceSetup {
    pub(crate) folder: PathBuf,
    pub(crate) commands: Vec<OsString>,
}

pub(crate) enum SetupPlan {
    Single(WorkspaceSetup),
    Set(Vec<(String, WorkspaceSetup)>),
}

impl SetupPlan {
    pub(crate) fn from_wire(
        workspaces: &AgentWorkspace,
        given: &AgentWorkspaceSetup,
    ) -> io::Result<Self> {
        tools_of(given)?;
        if given.repositories.is_empty() {
            return Ok(Self::Single(WorkspaceSetup::from_wire(
                &workspaces.root,
                given,
            )?));
        }
        if !given.directory.is_empty() || !given.commands.is_empty() || given.repositories.len() > 8
        {
            return Err(invalid("The worker setup has an invalid repository list"));
        }
        let mut repositories = Vec::new();
        for given in &given.repositories {
            let checkout = workspaces
                .checkout(&given.workspace_id)
                .ok_or_else(|| invalid("The setup repository is outside this worker workspace"))?;
            if repositories.iter().any(|(id, _)| *id == given.workspace_id) {
                return Err(invalid("The worker setup repeats a repository"));
            }
            let setup = WorkspaceSetup::new(
                checkout,
                Path::new(&given.directory),
                given.commands.iter().map(OsString::from).collect(),
            )?;
            repositories.push((given.workspace_id.clone(), setup));
        }
        Ok(Self::Set(repositories))
    }

    pub(crate) fn guardian_args(&self) -> Vec<OsString> {
        let arguments = |args: &mut Vec<OsString>, plan: &WorkspaceSetup| {
            args.push(plan.folder.clone().into_os_string());
            args.push(plan.commands.len().to_string().into());
            args.extend(plan.commands.iter().cloned());
        };
        match self {
            Self::Single(plan) => {
                let mut args = vec!["--agent-unit-with-setup".into()];
                arguments(&mut args, plan);
                args
            }
            Self::Set(repositories) => {
                let mut args = vec![
                    "--agent-unit-with-repository-setup".into(),
                    repositories.len().to_string().into(),
                ];
                for (id, plan) in repositories {
                    args.push(id.into());
                    arguments(&mut args, plan);
                }
                args
            }
        }
    }

    pub(crate) fn repository_args<'a>(
        root: &Path,
        args: &'a [OsString],
    ) -> io::Result<(Self, &'a OsString, &'a [OsString])> {
        let parse = |count: &OsString| count.to_str().and_then(|count| count.parse::<usize>().ok());
        let Some((count, mut tail)) = args.split_first() else {
            return Err(invalid("Missing repository setup"));
        };
        let count = parse(count)
            .filter(|count| (1..=8).contains(count))
            .ok_or_else(|| invalid("Invalid repository setup count"))?;
        let mut repositories = Vec::with_capacity(count);
        for _ in 0..count {
            let [id, folder, count, rest @ ..] = tail else {
                return Err(invalid("Incomplete repository setup"));
            };
            let id = id
                .to_str()
                .filter(|id| valid_id(id, "ws_"))
                .ok_or_else(|| invalid("Invalid repository setup ID"))?;
            let count = parse(count)
                .filter(|count| *count < rest.len())
                .ok_or_else(|| invalid("Invalid setup command count"))?;
            let (commands, remaining) = rest.split_at(count);
            let directory = Path::new(folder)
                .strip_prefix(root)
                .map_err(io::Error::other)?;
            repositories.push((
                id.into(),
                WorkspaceSetup::new(root, directory, commands.to_vec())?,
            ));
            tail = remaining;
        }
        let (executable, args) = tail
            .split_first()
            .ok_or_else(|| invalid("Missing agent executable"))?;
        Ok((Self::Set(repositories), executable, args))
    }

    pub(crate) async fn run(&self) -> AgentWorkspaceSetupResult {
        let until = Instant::now() + LIMIT;
        let tools = env::var(TOOLS_VARIABLE).unwrap_or_default();
        let tools: Vec<&str> = tools.split_whitespace().collect();
        if !tools.is_empty() {
            let installed = install_tools(&tools, LIMIT).await;
            if installed.exit_code != 0 {
                return installed;
            }
            if let Self::Single(setup) = self
                && setup.commands.is_empty()
            {
                return installed;
            }
        }
        self.run_commands(until).await
    }

    async fn run_commands(&self, until: Instant) -> AgentWorkspaceSetupResult {
        match self {
            Self::Single(setup) => {
                run_workspace_setup(setup, until.saturating_duration_since(Instant::now())).await
            }
            Self::Set(repositories) => {
                let mut result = AgentWorkspaceSetupResult::default();
                for (id, setup) in repositories {
                    let outcome =
                        run_workspace_setup(setup, until.saturating_duration_since(Instant::now()))
                            .await;
                    let output_tail = outcome.output_tail
                        [outcome.output_tail.len().saturating_sub(GROUP_OUTPUT_BYTES)..]
                        .to_vec();
                    result.repositories.push(AgentRepositorySetupResult {
                        workspace_id: id.clone(),
                        exit_code: outcome.exit_code,
                        timed_out: outcome.timed_out,
                        output_tail,
                    });
                }
                result
            }
        }
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// The tools a setup asks for, as `name@version` (a version, or `latest`): only those a worker installs itself.
pub(crate) fn tools_of(given: &AgentWorkspaceSetup) -> io::Result<Vec<String>> {
    let version = |text: &str| {
        !text.is_empty()
            && text.len() <= 32
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    };
    if given.tools.len() > TOOLS
        || given
            .tools
            .iter()
            .any(|tool| !KNOWN_TOOLS.contains(&tool.name.as_str()) || !version(&tool.version))
    {
        return Err(invalid(
            "The worker setup asks for a tool it doesn't install",
        ));
    }
    Ok(given
        .tools
        .iter()
        .map(|tool| format!("{}@{}", tool.name, tool.version))
        .collect())
}

impl WorkspaceSetup {
    pub(crate) fn from_wire(root: &Path, given: &AgentWorkspaceSetup) -> io::Result<Self> {
        let commands: Vec<OsString> = given.commands.iter().map(OsString::from).collect();
        // A setup of tools alone runs no command of its own.
        if commands.is_empty() && !given.tools.is_empty() && given.directory.is_empty() {
            return Ok(Self {
                folder: workspace_folder(root, Path::new(""))?,
                commands,
            });
        }
        Self::new(root, Path::new(&given.directory), commands)
    }

    pub(crate) fn new(root: &Path, directory: &Path, commands: Vec<OsString>) -> io::Result<Self> {
        if commands.is_empty()
            || commands.len() > COMMANDS
            || commands.iter().any(|command| {
                let bytes = command.as_encoded_bytes();
                bytes.len() > COMMAND_BYTES
                    || bytes.contains(&0)
                    || command.to_str().is_none_or(|text| text.trim().is_empty())
            })
        {
            return Err(invalid("The worker setup contains unsupported commands"));
        }
        Ok(Self {
            folder: workspace_folder(root, directory)?,
            commands,
        })
    }
}

pub(crate) fn workspace_folder(root: &Path, directory: &Path) -> io::Result<PathBuf> {
    let supported = |path: &Path| {
        path.components().all(
            |component| matches!(component, Component::Normal(part) if part != OsStr::new(".git")),
        )
    };
    if !supported(directory) {
        return Err(invalid("Choose a folder inside the worker checkout"));
    }
    let root = root.canonicalize()?;
    let folder = root.join(directory).canonicalize()?;
    if !folder.is_dir() || !folder.strip_prefix(&root).is_ok_and(supported) {
        return Err(invalid("The folder leaves its worker checkout"));
    }
    Ok(folder)
}

/// The folders of the tools installed for this run, once its unit has installed them.
static TOOL_FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();

fn data_home() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")))
}

/// Where a run's commands and its agent find programs, as the release's own check finds them (apps/host's
/// `workerPath`): the tools installed for the run first, then what the worker ships for its agents' sandbox (its `bin`
/// holds only bubblewrap, socat and ripgrep, under the one AppArmor rule that lets them), the person's own folders
/// (`~/.local/bin`, `~/.bun/bin`, `~/.cargo/bin`, where a lead's fix installs), the system's, and last its own Node.
pub(crate) fn worker_path() -> OsString {
    let mut folders: Vec<PathBuf> = TOOL_FOLDERS.get().cloned().unwrap_or_default();
    if let Some(data) = data_home() {
        folders.push(data.join("althar-worker/bin"));
    }
    if let Some(home) = env::var_os("HOME") {
        let home = Path::new(&home);
        folders.extend([".local/bin", ".bun/bin", ".cargo/bin"].map(|folder| home.join(folder)));
    }
    folders.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    if let Some(program) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        folders.push(program.join("node/bin"));
    }
    env::join_paths(folders.iter().filter(|folder| folder.is_absolute()))
        .unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into())
}

/// The variables whoever runs the worker opts its agents out of telemetry by: `DO_NOT_TRACK`, and each agent's own, as
/// their registry names them (`TELEMETRY_VARIABLES`, which `apps/host`'s tests hold this to). Set for the worker, they
/// reach all it runs. A launch turns telemetry off over them, so one set to no turns nothing on.
pub(crate) const OPT_OUTS: &[&str] = &[
    "DO_NOT_TRACK",
    "DISABLE_TELEMETRY",
    "DISABLE_ERROR_REPORTING",
    "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "DISABLE_FEEDBACK_COMMAND",
    "DISABLE_BUG_COMMAND",
    "COPILOT_TELEMETRY_DISABLED",
    "JUNIE_SHARE_ANONYMOUS_STATISTICS",
    "GROK_TELEMETRY_ENABLED",
    "GROK_TELEMETRY_TRACE_UPLOAD",
    "GROK_ERROR_REPORTING",
    "KIMI_DISABLE_TELEMETRY",
    "VIBE_ENABLE_TELEMETRY",
    "QWEN_USAGE_STATISTICS_ENABLED",
    "QWEN_TELEMETRY_ENABLED",
];

/// Those of them set here, for a unit, which systemd starts with none of its starter's environment.
pub(crate) fn opt_outs() -> impl Iterator<Item = (&'static str, String)> {
    OPT_OUTS
        .iter()
        .filter_map(|name| Some((*name, env::var(name).ok()?)))
}

pub(crate) fn worker_environment(command: &mut Command) -> &mut Command {
    command
        .env_clear()
        .env("PATH", worker_path())
        .envs(opt_outs());
    // A unit in a task's folder is given the folder's Compose stack (`AgentUnit::open_with`), for all it runs.
    for name in [
        "HOME",
        "LANG",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        crate::agent_teardown::COMPOSE,
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

pub(crate) fn append_tail(tail: &mut Vec<u8>, data: &[u8]) {
    let data = &data[data.len().saturating_sub(OUTPUT_BYTES)..];
    let remove = tail
        .len()
        .saturating_add(data.len())
        .saturating_sub(OUTPUT_BYTES);
    if remove > 0 {
        tail.drain(..remove);
    }
    tail.extend_from_slice(data);
}

/// The tools a unit is given (`TOOLS_VARIABLE`), where it runs no setup: installed already by its run's setup, they are only
/// found, quickly, and put first on its PATH; one that can't be is said on its output, and it runs without it.
pub(crate) async fn install_given_tools() {
    let given = env::var(TOOLS_VARIABLE).unwrap_or_default();
    let tools: Vec<&str> = given.split_whitespace().collect();
    if tools.is_empty() {
        return;
    }
    let installed = install_tools(&tools, LIMIT).await;
    if installed.exit_code != 0 {
        eprintln!(
            "Couldn't find the tools its setup installed: {}",
            String::from_utf8_lossy(&installed.output_tail).trim()
        );
    }
}

/// How long the home's agents go before they are checked again: an hour after a check that passed. After one that
/// failed (an agent signed in here that couldn't start, a program still missing, its sandbox), a minute, doubling with
/// each that fails in a row up to fifteen: a sign-in or a fix made on the worker is seen within minutes, while an agent
/// that stays broken isn't started every minute for as long as it does.
pub(crate) fn check_again_after(failures: u32) -> Duration {
    if failures == 0 {
        return Duration::from_secs(60 * 60);
    }
    Duration::from_secs(60 << (failures - 1).min(4)).min(Duration::from_secs(15 * 60))
}

/// Its own check, run again now as its service's start runs it (`althar-worker-check.service`, which the release's
/// setup writes): whatever made a run's start fail here reaches the home with the worker's next heartbeats.
pub(crate) async fn check_again() {
    let started = timeout(
        Duration::from_secs(5),
        Command::new("/usr/bin/systemctl")
            .args([
                "--user",
                "--no-block",
                "start",
                "althar-worker-check.service",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await;
    if !matches!(started, Ok(Ok(status)) if status.success()) {
        eprintln!("Couldn't ask the worker's check to run again");
    }
}

/// The release's own setup commands (`althar-worker.js`, or an older release's `althar-host.js worker`), with the
/// worker's environment.
fn setup_command() -> io::Result<Command> {
    let program = env::current_exe()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other("Althar could not find its own release"))?;
    Ok(setup_command_of(&program))
}

/// [`setup_command`], from the release in `program`.
fn setup_command_of(program: &Path) -> Command {
    let worker = program.join("dist/althar-worker.js");
    let mut command = Command::new(program.join("node/bin/node"));
    worker_environment(&mut command);
    if worker.is_file() {
        command.arg(worker);
    } else {
        command
            .arg(program.join("dist/althar-host.js"))
            .arg("worker");
    }
    command
}

/// Install the home's known agent programs and run the same readiness check as Settings.
pub(crate) async fn check_agents(agents: &[String]) -> io::Result<bool> {
    let mut command = setup_command()?;
    // The check launches its sandbox probe through this user's systemd.
    for name in ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"] {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }
    let status = timeout(
        Duration::from_secs(30 * 60),
        command
            .args(["check", "--agents"])
            .args(agents)
            .current_dir(env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await??;
    Ok(status.success())
}

/// Looks for the programs its home's MCP servers start, by name or path, a package runner it lacks installed into the
/// worker's own folder, without root (`althar-worker.js programs`), and keeps where each is beside its check, which its
/// heartbeats carry home: whether it has them all. It never runs anything with sudo: a program that needs root to install
/// is said as missing, in the task's thread, for its lead to ask the person.
pub(crate) async fn check_programs(programs: &[String]) -> io::Result<bool> {
    let mut command = setup_command()?;
    let status = timeout(
        Duration::from_secs(15 * 60),
        command
            .arg("programs")
            .args(programs)
            .current_dir(env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await??;
    Ok(status.success())
}

/// Installs the tools a run needs with the release's own installer (`althar-worker.js tools`, see [`setup_command`]),
/// into the worker's folder, without root: each folder it says (`path\t<folder>`) goes first on the run's PATH; what else
/// it says is kept as the setup's output, so a failure reaches the home with its words.
async fn install_tools(tools: &[&str], duration: Duration) -> AgentWorkspaceSetupResult {
    let Some(program) = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    else {
        let mut output_tail = Vec::with_capacity(OUTPUT_BYTES);
        append_tail(
            &mut output_tail,
            b"Althar could not find its own release.\n",
        );
        return AgentWorkspaceSetupResult {
            exit_code: 1,
            output_tail,
            ..Default::default()
        };
    };
    install_tools_of(&program, tools, duration).await
}

/// [`install_tools`], from the release in `program`.
async fn install_tools_of(
    program: &Path,
    tools: &[&str],
    duration: Duration,
) -> AgentWorkspaceSetupResult {
    let mut output_tail = Vec::with_capacity(OUTPUT_BYTES);
    let mut installer = setup_command_of(program);
    let command = installer.as_std();
    let script = command.get_args().next();
    if !Path::new(command.get_program()).is_file()
        || !script.is_some_and(|script| Path::new(script).is_file())
    {
        append_tail(
            &mut output_tail,
            b"This worker wasn't installed from a release, so it can't install tools.\n",
        );
        return AgentWorkspaceSetupResult {
            exit_code: 1,
            output_tail,
            ..Default::default()
        };
    }
    let mut folders = Vec::new();
    let finished = timeout(duration, async {
        let output = installer
            .arg("tools")
            .args(tools)
            .current_dir(env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from))
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await?;
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            match line.split_once('\t') {
                Some(("path", folder)) if Path::new(folder).is_absolute() => {
                    folders.push(PathBuf::from(folder));
                }
                _ => {
                    append_tail(&mut output_tail, line.as_bytes());
                    append_tail(&mut output_tail, b"\n");
                }
            }
        }
        append_tail(&mut output_tail, &output.stderr);
        Ok::<_, io::Error>(
            output
                .status
                .code()
                .and_then(|code| u32::try_from(code).ok())
                .unwrap_or(1),
        )
    })
    .await;
    let (exit_code, timed_out) = match finished {
        Ok(Ok(code)) => (code, false),
        Ok(Err(_)) => {
            append_tail(
                &mut output_tail,
                b"Althar could not start the tool installer.\n",
            );
            (1, false)
        }
        Err(_) => (1, true),
    };
    if exit_code == 0 {
        let _ = TOOL_FOLDERS.set(folders);
    }
    AgentWorkspaceSetupResult {
        exit_code,
        timed_out,
        output_tail,
        ..Default::default()
    }
}

async fn run_workspace_setup(
    setup: &WorkspaceSetup,
    duration: Duration,
) -> AgentWorkspaceSetupResult {
    if duration.is_zero() {
        return AgentWorkspaceSetupResult {
            exit_code: 1,
            timed_out: true,
            ..Default::default()
        };
    }
    let mut output_tail = Vec::with_capacity(OUTPUT_BYTES);
    let finished = timeout(duration, async {
        for line in &setup.commands {
            // Each command is a separate shell, as for a recorded setup on the home.
            let mut script = OsString::from("exec 2>&1\n");
            script.push(line);
            let mut shell = Command::new("/bin/sh");
            let mut child = worker_environment(&mut shell)
                .args([OsStr::new("-c"), script.as_os_str()])
                .current_dir(&setup.folder)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .kill_on_drop(true)
                .spawn()?;
            let mut output = child
                .stdout
                .take()
                .ok_or_else(|| invalid("No setup output pipe"))?;
            let drain = async {
                let mut buffer = [0; 512];
                loop {
                    let size = output.read(&mut buffer).await?;
                    if size == 0 {
                        return Ok::<(), io::Error>(());
                    }
                    append_tail(&mut output_tail, &buffer[..size]);
                }
            };
            let (status, ()) = tokio::try_join!(child.wait(), drain)?;
            if !status.success() {
                return Ok::<u32, io::Error>(
                    status
                        .code()
                        .and_then(|code| u32::try_from(code).ok())
                        .unwrap_or(1),
                );
            }
        }
        Ok(0)
    })
    .await;
    let (exit_code, timed_out) = match finished {
        Ok(Ok(code)) => (code, false),
        Ok(Err(_)) => {
            append_tail(
                &mut output_tail,
                b"Althar could not start the worker setup.\n",
            );
            (1, false)
        }
        Err(_) => (1, true),
    };
    AgentWorkspaceSetupResult {
        exit_code,
        timed_out,
        output_tail,
        ..Default::default()
    }
}

/// Where a task's folder kept on the worker says which setup last ran in it to its end and passed: in its git folder,
/// which no checkout of it shows, or, for a set, the folder above its repositories.
fn set_up_record(root: &Path) -> PathBuf {
    let git = root.join(".git");
    if std::fs::symlink_metadata(&git).is_ok_and(|found| found.is_dir()) {
        git.join("althar-set-up")
    } else {
        root.join(".althar-set-up")
    }
}

/// The digest a task's folder is said to be set up by.
fn record_of(setup: &[u8]) -> String {
    setup.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether a task's folder kept here was set up by `setup`, the digest of the setup its home sends (none: nothing to set
/// up): only once that setup ran in it to its end and passed. A folder whose first setup failed, or stopped halfway as the
/// worker did, isn't, and its next run sets it up.
pub(crate) fn set_up_by(root: &Path, setup: Option<&[u8]>) -> bool {
    let Some(setup) = setup else {
        return true;
    };
    let mut said = String::new();
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(set_up_record(root))
        .and_then(|file| {
            std::io::Read::read_to_string(&mut std::io::Read::take(file, 256), &mut said)
        })
        .is_ok_and(|_| said.trim() == record_of(setup))
}

/// Says a task's folder isn't set up, before its setup runs in it: stopped halfway, it stays not set up.
pub(crate) fn not_set_up(root: &Path) -> io::Result<()> {
    match std::fs::remove_file(set_up_record(root)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Says a task's folder is set up by `setup`, once it ran there to its end and passed.
pub(crate) fn set_up_with(root: &Path, setup: &[u8]) -> io::Result<()> {
    use std::io::Write;
    not_set_up(root)?;
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .mode(0o600)
        .write(true)
        .open(set_up_record(root))?;
    file.write_all(record_of(setup).as_bytes())?;
    file.sync_all()
}

/// Whether a setup ran to its end and passed: its commands, and each repository's of a set.
pub(crate) fn passed(result: &AgentWorkspaceSetupResult) -> bool {
    result.exit_code == 0
        && !result.timed_out
        && result
            .repositories
            .iter()
            .all(|one| one.exit_code == 0 && !one.timed_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[tokio::test]
    async fn what_opts_the_worker_out_of_telemetry_reaches_all_it_runs() -> io::Result<()> {
        // The variables are a process's own, so this runs in one that has them.
        const ALONE: &str = "ALTHAR_TEST_OPT_OUTS_ALONE";
        if env::var_os(ALONE).is_none() {
            let name =
                "agent_setup::tests::what_opts_the_worker_out_of_telemetry_reaches_all_it_runs";
            let run = Command::new(env::current_exe()?)
                .args([name, "--exact"])
                .env(ALONE, "1")
                .env("DO_NOT_TRACK", "1")
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                .output()
                .await?;
            let output = String::from_utf8_lossy(&run.stdout);
            assert!(
                run.status.success() && output.contains("1 passed"),
                "{output}{}",
                String::from_utf8_lossy(&run.stderr)
            );
            return Ok(());
        }
        // Said to a unit it starts, which has none of its environment, and to all that unit runs.
        let set: Vec<_> = opt_outs().map(|(name, _)| name).collect();
        assert!(set.contains(&"DO_NOT_TRACK"));
        assert!(set.contains(&"CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"));
        let run = worker_environment(&mut Command::new("/usr/bin/env"))
            .output()
            .await?;
        let given = String::from_utf8_lossy(&run.stdout);
        assert!(given.contains("DO_NOT_TRACK=1\n"));
        assert!(given.contains("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1\n"));
        // Nothing else of its own goes along.
        assert!(!given.contains(ALONE));
        Ok(())
    }

    #[test]
    fn a_task_s_folder_is_set_up_only_by_a_setup_that_ran_there_to_its_end_and_passed()
    -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        fs::create_dir(root.join(".git"))?;
        let setup = [7u8; 32];
        // Nothing to set up: set up as it is.
        assert!(set_up_by(root, None));
        // Its first setup failed, or the worker stopped halfway through it: not set up, so the next run sets it up.
        assert!(!set_up_by(root, Some(&setup)));
        not_set_up(root)?;
        assert!(!set_up_by(root, Some(&setup)));
        // It passed: set up by that setup, and by no other the home sends since.
        set_up_with(root, &setup)?;
        assert!(set_up_by(root, Some(&setup)));
        assert!(!set_up_by(root, Some(&[8u8; 32])));
        // Run again, its record goes first: stopped halfway, it isn't set up.
        not_set_up(root)?;
        assert!(!set_up_by(root, Some(&setup)));
        // A record an agent there made a link of is read through no link, nor written through one.
        let elsewhere = folder.path().join("elsewhere");
        fs::write(&elsewhere, record_of(&setup))?;
        symlink(&elsewhere, root.join(".git/althar-set-up"))?;
        assert!(!set_up_by(root, Some(&setup)));
        set_up_with(root, &[9u8; 32])?;
        assert_eq!(fs::read_to_string(&elsewhere)?, record_of(&setup));
        // A set's, above its repositories, where it has no git of its own.
        let set = tempfile::tempdir()?;
        set_up_with(set.path(), &setup)?;
        assert!(set.path().join(".althar-set-up").is_file());
        assert!(set_up_by(set.path(), Some(&setup)));
        Ok(())
    }

    #[test]
    fn a_setup_passed_only_where_it_and_each_repository_s_ended_well_in_time() {
        let mut result = AgentWorkspaceSetupResult::default();
        assert!(passed(&result));
        result.repositories.push(AgentRepositorySetupResult {
            exit_code: 1,
            ..AgentRepositorySetupResult::default()
        });
        assert!(!passed(&result));
        result.repositories.clear();
        result.timed_out = true;
        assert!(!passed(&result));
    }

    #[tokio::test]
    async fn workspace_setup_runs_in_its_checked_folder_and_keeps_the_output_tail() -> io::Result<()>
    {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let project = root.join("project folder");
        fs::create_dir(&project)?;
        let setup = WorkspaceSetup::new(
            root,
            Path::new("project folder"),
            vec![
                "printf staged > marker; head -c 4600 /dev/zero | tr '\\000' 'x'".into(),
                "printf 'failed here' >&2; exit 7".into(),
                "touch unexpected".into(),
            ],
        )?;
        let result = run_workspace_setup(&setup, LIMIT).await;
        assert_eq!(result.exit_code, 7);
        assert!(!result.timed_out);
        assert_eq!(result.output_tail.len(), OUTPUT_BYTES);
        assert!(result.output_tail.ends_with(b"failed here"));
        assert_eq!(fs::read_to_string(project.join("marker"))?, "staged");
        assert!(!root.join("marker").exists());
        assert!(!project.join("unexpected").exists());
        Ok(())
    }

    /// A release folder with these scripts, its Node a shell, which says what it was run with.
    fn release(node: bool, scripts: &[&str]) -> io::Result<tempfile::TempDir> {
        let release = tempfile::tempdir()?;
        fs::create_dir_all(release.path().join("node/bin"))?;
        fs::create_dir(release.path().join("dist"))?;
        if node {
            symlink("/bin/sh", release.path().join("node/bin/node"))?;
        }
        for script in scripts {
            fs::write(
                release.path().join("dist").join(script),
                "echo \"${0##*/} $*\"",
            )?;
        }
        Ok(release)
    }

    #[tokio::test]
    async fn tools_are_installed_by_the_release_s_own_setup_commands() -> io::Result<()> {
        // Installing sets `TOOL_FOLDERS` once for the whole process, so this runs in a process of its own: no other test
        // is left with its folders on the PATH, and none has set them before it.
        const ALONE: &str = "ALTHAR_TEST_TOOLS_ALONE";
        if env::var_os(ALONE).is_none() {
            let name =
                "agent_setup::tests::tools_are_installed_by_the_release_s_own_setup_commands";
            // Its folders go on a PATH, which holds none with a colon in it, whatever the caller's settings say.
            let given = env::temp_dir();
            let root =
                tempfile::tempdir_in(if given.as_os_str().as_encoded_bytes().contains(&b':') {
                    Path::new("/tmp")
                } else {
                    &given
                })?;
            let run = Command::new(env::current_exe()?)
                .args([name, "--exact"])
                .env(ALONE, "1")
                .env("HOME", root.path())
                .env("XDG_DATA_HOME", root.path().join("data"))
                .env("TMPDIR", root.path())
                .output()
                .await?;
            let output = String::from_utf8_lossy(&run.stdout);
            assert!(
                run.status.success() && output.contains("1 passed"),
                "{output}{}",
                String::from_utf8_lossy(&run.stderr)
            );
            return Ok(());
        }

        // The first installer puts a Bun in a new folder and says so, as the real one does.
        let installed = tempfile::tempdir()?;
        let release_of_worker = release(true, &[])?;
        // The folder reaches both scripts in a file, never in their source: its path may hold any character.
        fs::write(
            release_of_worker.path().join("dist/folder"),
            installed.path().as_os_str().as_encoded_bytes(),
        )?;
        fs::write(
            release_of_worker.path().join("dist/althar-worker.js"),
            r#"folder=$(/bin/cat "${0%/*}/folder")
/bin/ln -s /bin/sh "$folder/bun"
printf 'path\t%s\n' "$folder"
echo "${0##*/} $*"
"#,
        )?;
        let result = install_tools_of(release_of_worker.path(), &["bun@latest"], LIMIT).await;
        assert_eq!(
            String::from_utf8_lossy(&result.output_tail),
            "althar-worker.js tools bun@latest\n"
        );
        assert_eq!(result.exit_code, 0);

        // The project's setup then finds that Bun, ahead of any the person has.
        let project = tempfile::tempdir()?;
        // The fixture's Bun is a shell, which reads this as `bun install`: nothing on the temp disk is executed, which it
        // may not allow.
        fs::write(project.path().join("install"), "echo installed-bun\n")?;
        fs::write(
            project.path().join("folder"),
            installed.path().as_os_str().as_encoded_bytes(),
        )?;
        let setup = WorkspaceSetup::new(
            project.path(),
            Path::new(""),
            // Only the fixture's Bun is run: a broken handoff must not reach the machine's own.
            vec![
                r#"found=$(command -v bun); echo "$found"; [ "$found" = "$(/bin/cat folder)/bun" ] && bun install"#
                    .into(),
            ],
        )?;
        let result = run_workspace_setup(&setup, LIMIT).await;
        assert_eq!(
            String::from_utf8_lossy(&result.output_tail),
            format!("{}/bun\ninstalled-bun\n", installed.path().display())
        );
        assert_eq!(result.exit_code, 0);

        let older = release(true, &["althar-host.js"])?;
        let result = install_tools_of(older.path(), &["bun@latest"], LIMIT).await;
        assert_eq!(
            String::from_utf8_lossy(&result.output_tail),
            "althar-host.js worker tools bun@latest\n"
        );
        assert_eq!(result.exit_code, 0);
        Ok(())
    }

    #[tokio::test]
    async fn tools_aren_t_installed_without_a_release_s_setup_commands_and_node() -> io::Result<()>
    {
        for (node, scripts) in [(true, &[][..]), (false, &["althar-worker.js"])] {
            let release = release(node, scripts)?;
            let result = install_tools_of(release.path(), &["bun@latest"], LIMIT).await;
            assert_eq!(result.exit_code, 1);
            assert!(
                String::from_utf8_lossy(&result.output_tail).contains("installed from a release")
            );
        }
        Ok(())
    }

    #[test]
    fn a_setup_asks_only_for_tools_a_worker_installs_itself() -> io::Result<()> {
        use crate::wire::AgentWorkerTool;
        let tool = |name: &str, version: &str| AgentWorkerTool {
            name: name.into(),
            version: version.into(),
        };
        let given = AgentWorkspaceSetup {
            tools: vec![
                tool("bun", "1.3.5"),
                tool("node", "24"),
                tool("uv", "latest"),
            ],
            ..Default::default()
        };
        assert_eq!(tools_of(&given)?, vec!["bun@1.3.5", "node@24", "uv@latest"]);
        for (name, version) in [
            ("cargo", "1"),
            ("bun", ""),
            ("bun", "1;touch x"),
            ("node", "../x"),
        ] {
            let asked = AgentWorkspaceSetup {
                tools: vec![tool(name, version)],
                ..Default::default()
            };
            assert!(tools_of(&asked).is_err(), "{name}@{version}");
        }
        let fixture = tempfile::tempdir()?;
        let alone = AgentWorkspaceSetup {
            tools: vec![tool("bun", "latest")],
            ..Default::default()
        };
        assert!(
            WorkspaceSetup::from_wire(fixture.path(), &alone)?
                .commands
                .is_empty()
        );
        assert!(
            WorkspaceSetup::from_wire(fixture.path(), &AgentWorkspaceSetup::default()).is_err(),
            "no tools and no commands is no setup"
        );
        Ok(())
    }

    #[test]
    fn a_sets_setup_goes_to_its_agent_unit_as_arguments_and_is_read_back_the_same() -> io::Result<()>
    {
        use crate::{
            agent_workspace_set::WorkspaceSet,
            wire::{AgentRepositorySetup, AgentWorkspaceRepository, AgentWorkspaceSource},
        };
        let fixture = tempfile::tempdir()?;
        let project = fixture.path().canonicalize()?.join("project");
        let app = "ws_0123456789abcdef0123456789abcdef";
        let lib = "ws_fedcba9876543210fedcba9876543210";
        let repository = |workspace_id: &str, directory: &str| AgentWorkspaceRepository {
            workspace_id: workspace_id.into(),
            directory: directory.into(),
            source: Some(AgentWorkspaceSource::default()),
        };
        let workspaces = WorkspaceSet::new(
            project.join("run"),
            "run",
            app,
            &[repository(app, "app"), repository(lib, "lib")],
        )?
        .publish()?;
        fs::create_dir_all(workspaces.root.join("app/web"))?;
        fs::create_dir(workspaces.root.join("lib"))?;
        let setup = |workspace_id: &str, directory: &str, commands: &[&str]| AgentRepositorySetup {
            workspace_id: workspace_id.into(),
            directory: directory.into(),
            commands: commands.iter().map(|command| (*command).into()).collect(),
        };
        let given = AgentWorkspaceSetup {
            repositories: vec![
                setup(app, "web", &["bun install", "bun run build"]),
                setup(lib, "", &["uv sync"]),
            ],
            ..Default::default()
        };
        let plan = SetupPlan::from_wire(&workspaces, &given)?;
        let mut args = plan.guardian_args();
        let root = workspaces.root.as_os_str();
        let folder = |path: &str| Path::new(root).join(path).into_os_string();
        assert_eq!(
            args,
            [
                "--agent-unit-with-repository-setup".into(),
                "2".into(),
                app.into(),
                folder("app/web"),
                "2".into(),
                "bun install".into(),
                "bun run build".into(),
                lib.into(),
                folder("lib"),
                "1".into(),
                "uv sync".into(),
            ]
        );
        args.extend(["claude".into(), "--print".into()]);
        let (read, executable, rest) = SetupPlan::repository_args(&workspaces.root, &args[1..])?;
        assert_eq!(read.guardian_args(), plan.guardian_args());
        assert_eq!(executable, "claude");
        assert_eq!(rest, ["--print"]);
        // Arguments cut short or miscounted, as nothing the worker writes is.
        for cut in [1, 2, 3, 4, 5, args.len() - 2] {
            assert!(
                SetupPlan::repository_args(&workspaces.root, &args[1..cut]).is_err(),
                "{cut}"
            );
        }
        let mut miscounted = args.clone();
        miscounted[1] = "9".into();
        assert!(SetupPlan::repository_args(&workspaces.root, &miscounted[1..]).is_err());
        miscounted[1] = "2".into();
        miscounted[2] = "ws_x".into();
        assert!(SetupPlan::repository_args(&workspaces.root, &miscounted[1..]).is_err());
        // A repository the run hasn't, one twice, or a project's own setup beside the repositories', is refused.
        for repositories in [
            vec![setup("ws_ffffffffffffffffffffffffffffffff", "", &["true"])],
            vec![setup(app, "", &["true"]), setup(app, "web", &["true"])],
        ] {
            let given = AgentWorkspaceSetup {
                repositories,
                ..Default::default()
            };
            assert!(SetupPlan::from_wire(&workspaces, &given).is_err());
        }
        let beside = AgentWorkspaceSetup {
            commands: vec!["true".into()],
            ..given
        };
        assert!(SetupPlan::from_wire(&workspaces, &beside).is_err());
        Ok(())
    }

    #[test]
    fn a_run_finds_the_sandbox_the_worker_ships_then_the_persons_programs_then_the_systems() {
        let path = worker_path();
        let folders: Vec<_> = env::split_paths(&path).collect();
        let at = |end: &str| folders.iter().position(|folder| folder.ends_with(end));
        let system = at("usr/bin").expect("the system's");
        assert!(at(".local/bin").is_none_or(|own| own < system));
        assert!(at("althar-worker/bin").is_none_or(|shipped| shipped < system));
        assert!(at("node/bin").is_none_or(|node| node > system));
    }

    #[test]
    fn a_failing_check_comes_again_sooner_and_waits_longer_each_time_up_to_fifteen_minutes() {
        let minutes = |failures| check_again_after(failures).as_secs() / 60;
        assert_eq!(minutes(0), 60);
        assert_eq!(
            [1, 2, 3, 4, 5, 6, u32::MAX].map(minutes),
            [1, 2, 4, 8, 15, 15, 15]
        );
    }

    #[test]
    fn workspace_setup_rejects_paths_outside_the_checkout_and_git_metadata() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path().join("checkout");
        fs::create_dir(&root)?;
        fs::create_dir(root.join(".git"))?;
        symlink(fixture.path(), root.join("outside"))?;
        symlink(root.join(".git"), root.join("metadata"))?;
        for folder in ["../", "/", ".git", "outside", "metadata"] {
            assert!(WorkspaceSetup::new(&root, Path::new(folder), vec!["true".into()]).is_err());
        }
        assert!(WorkspaceSetup::new(&root, Path::new(""), vec!["   ".into()]).is_err());
        assert!(WorkspaceSetup::new(&root, Path::new(""), vec!["true".into()]).is_ok());
        Ok(())
    }
}
