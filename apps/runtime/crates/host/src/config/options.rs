//! What the host is asked (`parseOptions`, apps/host/src/config/options.ts): a command and its options, read and checked before
//! anything is done. It reads what it is told alone; serving, above all, never makes a key that is missing.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use althar_git::resolve;
use althar_kit::js;
use serde::{Deserialize, Serialize};

use super::error::{HostError, Hosted};

pub const USAGE: &str = include_str!("usage.txt");

/// A command, by the word it is asked by.
macro_rules! commands {
    ($($name:ident = $word:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        pub enum Command {
            $(#[serde(rename = $word)] $name,)+
            /// Asked as an option, as the version is.
            #[serde(rename = "help")]
            Help,
            #[serde(rename = "version")]
            Version,
        }

        impl Command {
            fn read(word: &str) -> Option<Self> {
                match word {
                    $($word => Some(Self::$name),)+
                    _ => None,
                }
            }
        }
    };
}

commands! {
    ConfigureNetwork = "configure-network",
    DisableNetwork = "disable-network",
    Pair = "pair",
    Devices = "devices",
    RevokeDevice = "revoke-device",
    ClaimOwner = "claim-owner",
    ConfigureWorkers = "configure-workers",
    DisableWorkers = "disable-workers",
    EnrollWorker = "enroll-worker",
    RevokeWorker = "revoke-worker",
    WorkerRun = "worker-run",
    WorkerProjectRun = "worker-project-run",
    WorkerCancel = "worker-cancel",
    WorkerResult = "worker-result",
    WorkerLog = "worker-log",
    Init = "init",
    Serve = "serve",
    Status = "status",
    ConnectStdio = "connect-stdio",
    Setup = "setup",
    SetupStatus = "setup-status",
    InstallService = "install-service",
    ConfigureUpdates = "configure-updates",
    Update = "update",
    UpdateStatus = "update-status",
    ReleaseInfo = "release-info",
    VerifyRelease = "verify-release",
    PackageRelease = "package-release",
    UpdateWorker = "update-worker",
    RecoverUpdate = "recover-update",
    RecoverLocked = "recover-locked",
    PrepareUpdate = "prepare-update",
}

/// How a workspace is set up: from a verified release, taken up again, or run by what started it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupMode {
    Start,
    Resume,
    Run,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Setup {
    pub mode: SetupMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
}

/// The workspace's own listener, as it is configured.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub version: u8,
    pub origin: String,
    pub address: String,
    pub port: u16,
    pub certificate: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval_keys: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
}

/// The port its workers come in by, as it is configured.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Workers {
    pub version: u8,
    pub address: String,
    pub port: u16,
    pub ca: String,
    pub certificate: String,
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
}

/// A command of a project's, run on a worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerProject {
    pub project_id: String,
    pub command_name: String,
}

/// The window made the workspace's owner: its key and its computer's name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Owner {
    pub public_key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostOptions {
    pub command: Command,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<Setup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<Network>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_configuration: Option<Workers>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_certificate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_project: Option<WorkerProject>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_attempt_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_log_offset: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_after: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revoke_device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<Owner>,
    /// The owner's device, whose window signs its connection itself; a socket's authority without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge_device: Option<String>,
    pub profile: String,
    pub worktrees: String,
    pub worktrees_explicit: bool,
    pub key_file: String,
    pub projects: Vec<String>,
    pub json: bool,
    pub wait: bool,
    pub start: bool,
    pub service_name: String,
    pub unit_directory: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_credential: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installation: Option<String>,
    pub update_root: String,
    pub release_keys: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_feed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_updates: Option<bool>,
    pub apply_update: bool,
    pub allow_incompatible: bool,
    #[serde(rename = "releaseBaseURL", skip_serializing_if = "Option::is_none")]
    pub release_base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_sequence: Option<u64>,
    pub release_output: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller_pid: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_home: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_api_version: Option<u64>,
}

/// The options that take a value.
const VALUES: [&str; 34] = [
    "--origin",
    "--listen-address",
    "--listen-port",
    "--tls-certificate",
    "--tls-key",
    "--approval-keys",
    "--relay",
    "--device-id",
    "--owner-key",
    "--owner-name",
    "--worker-ca",
    "--worker-relay",
    "--worker-certificate",
    "--worker-id",
    "--project-id",
    "--command-name",
    "--attempt-id",
    "--offset",
    "--after",
    "--home-id",
    "--client-api-version",
    "--profile",
    "--worktrees",
    "--key-file",
    "--project",
    "--service-name",
    "--encrypted-credential",
    "--installation",
    "--release-key",
    "--manifest",
    "--update-feed",
    "--release-base-url",
    "--release-sequence",
    "--output",
];
const CONTROLLER: &str = "--controller-pid";

const SWITCHES: [&str; 9] = [
    "--json",
    "--wait",
    "--start",
    "--automatic-updates",
    "--manual-updates",
    "--apply",
    "--allow-incompatible",
    "--resume",
    "--run-setup",
];

/// The largest whole number JavaScript holds exactly.
const MOST_WHOLE: f64 = 9_007_199_254_740_991.0;

/// Whether text has no control character in it.
pub(crate) fn is_plain(text: &str) -> bool {
    !text.chars().any(|one| one < ' ' || one == '\u{7f}')
}

fn is_clean(text: &str) -> bool {
    !text.is_empty() && is_plain(text)
}

/// Text as JavaScript's `Number` reads it, where that is a whole number it holds exactly.
fn whole(text: &str) -> Option<i64> {
    let text = js::trim(text);
    let by = |digits: &str, radix: u32| {
        let digits = digits.chars().map(|digit| digit.to_digit(radix));
        digits
            .collect::<Option<Vec<u32>>>()
            .filter(|all| !all.is_empty())
            .map(|all| {
                all.iter()
                    .fold(0.0, |sum, digit| sum * f64::from(radix) + f64::from(*digit))
            })
    };
    let (start, rest) = (
        text.get(..2).unwrap_or_default(),
        text.get(2..).unwrap_or_default(),
    );
    let number = match start {
        "" if text.is_empty() => Some(0.0),
        "0x" | "0X" => by(rest, 16),
        "0o" | "0O" => by(rest, 8),
        "0b" | "0B" => by(rest, 2),
        // What Rust reads beside JavaScript's numbers are words, as `nan` is.
        _ => (text
            .bytes()
            .all(|one| one.is_ascii_digit() || b"+-.eE".contains(&one)))
        .then(|| text.parse().ok())?,
    };
    let number =
        number.filter(|number: &f64| number.fract() == 0.0 && number.abs() <= MOST_WHOLE)?;
    Some(number as i64)
}

/// Whether text is an id of a kind: its prefix, and 32 digits of lower-case hexadecimal.
pub(crate) fn is_id(text: &str, prefix: &str) -> bool {
    let rest = text
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'));
    rest.is_some_and(|rest| is_hex(rest, 32))
}

pub(crate) fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length && (text.bytes()).all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// A name of letters, numbers, hyphens and underscores, which starts with neither of the last two.
pub(crate) fn is_name(text: &str, most: usize) -> bool {
    let is_in = |one: u8| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_');
    (1..=most).contains(&text.len())
        && text.bytes().all(is_in)
        && text.as_bytes()[0].is_ascii_alphanumeric()
}

fn invalid<T>(words: &'static str) -> Hosted<T> {
    Err(HostError::invalid(words))
}

/// What was said, sorted into what it is.
#[derive(Default)]
struct Said {
    command: Option<Command>,
    flags: HashMap<String, String>,
    switches: HashSet<String>,
    projects: Vec<String>,
    release_keys: Vec<String>,
}

fn resolved(path: &str) -> String {
    resolve(Path::new(""), path).to_string_lossy().into_owned()
}

fn joined(path: &str, parts: &[&str]) -> String {
    let path = parts
        .iter()
        .fold(Path::new(path).to_owned(), |path, part| path.join(part));
    resolve(Path::new("/"), path).to_string_lossy().into_owned()
}

impl Said {
    fn read(args: &[String]) -> Hosted<Self> {
        let mut said = Self::default();
        let mut args = args.iter().map(String::as_str).peekable();
        while let Some(arg) = args.next() {
            if matches!(arg, "--help" | "-h") {
                said.command = Some(Command::Help);
            } else if arg == "--version" {
                said.command = Some(Command::Version);
            } else if VALUES.contains(&arg) || arg == CONTROLLER {
                let value = args
                    .next()
                    .filter(|value| !value.starts_with("--") && is_clean(value));
                let Some(value) = value else {
                    return invalid("This host option needs a value without control characters.");
                };
                match arg {
                    "--project" => said.projects.push(resolved(value)),
                    "--release-key" => said.release_keys.push(resolved(value)),
                    _ => {
                        if said
                            .flags
                            .insert(arg.to_owned(), value.to_owned())
                            .is_some()
                        {
                            return invalid("A host option was provided more than once.");
                        }
                    }
                }
            } else if SWITCHES.contains(&arg) {
                if !said.switches.insert(arg.to_owned()) {
                    return invalid("A host switch was provided more than once.");
                }
            } else {
                match Command::read(arg).filter(|_| said.command.is_none()) {
                    Some(command) => said.command = Some(command),
                    None => {
                        return invalid("Unknown host command or option. Run althar-host --help.");
                    }
                }
            }
        }
        Ok(said)
    }

    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.get(name).map(String::as_str)
    }

    fn has(&self, name: &str) -> bool {
        self.flags.contains_key(name)
    }

    fn on(&self, name: &str) -> bool {
        self.switches.contains(name)
    }

    fn path(&self, name: &str) -> Option<String> {
        self.flag(name).map(resolved)
    }
}

/// Where a folder of the person's is, by the variable that says so.
fn directory(said: Option<String>, otherwise: String) -> Hosted<String> {
    match said.filter(|said| !said.is_empty()) {
        None => Ok(otherwise),
        Some(said) if Path::new(&said).is_absolute() && is_clean(&said) => Ok(said),
        Some(_) => invalid(
            "XDG directories and delivered credential directories must be absolute paths without control characters.",
        ),
    }
}

/// Reads what the host is asked, with what its environment says and its person's folder.
pub fn parse_options(
    args: &[String],
    variable: impl Fn(&str) -> Option<String>,
    home: &str,
) -> Hosted<HostOptions> {
    let status = ["setup", "status"];
    let args = if args.len() >= 2 && args[..2] == status {
        let word = std::iter::once("setup-status".to_owned());
        &word.chain(args[2..].iter().cloned()).collect::<Vec<_>>()
    } else {
        args
    };
    let said = Said::read(args)?;
    let command = said.command.unwrap_or(Command::Help);
    let setup = said.setup(command)?;
    said.connection(command)?;
    said.only_where_they_belong(command)?;
    said.listeners(command)?;
    let workers = said.workers(command)?;
    said.devices(command)?;
    let owner = said.owner(command)?;
    let network = said.network(command)?;
    let worker_configuration = said.worker_configuration(command)?;

    let service_name = said
        .flag("--service-name")
        .unwrap_or("althar-host")
        .to_owned();
    if !is_name(&service_name, 60) {
        return invalid("Use 1–60 letters, numbers, hyphens or underscores for the service name.");
    }
    let data = directory(
        variable("XDG_DATA_HOME"),
        joined(home, &[".local", "share"]),
    )?;
    let config = directory(variable("XDG_CONFIG_HOME"), joined(home, &[".config"]))?;
    let profile = (said.flag("--profile").map(str::to_owned))
        .or_else(|| variable("ALTHAR_HOST_PROFILE"))
        .unwrap_or_else(|| joined(&data, &["althar-host"]));
    if !is_clean(&profile) {
        return invalid("The profile path must not be empty or contain control characters.");
    }
    let profile = resolved(&profile);
    let counted = |name: &str, words: &'static str| match said.flag(name) {
        None => Ok(None),
        Some(said) => match whole(said).and_then(|number| u64::try_from(number).ok()) {
            Some(number) if number >= 1 => Ok(Some(number)),
            _ => invalid(words),
        },
    };
    let release_sequence = counted(
        "--release-sequence",
        "The release sequence must be a positive safe integer.",
    )?;
    let controller_pid = counted(CONTROLLER, "The update controller process is invalid.")?;
    let delivered = variable("CREDENTIALS_DIRECTORY").filter(|said| !said.is_empty());
    let delivered = match delivered.filter(|_| command == Command::Serve) {
        None => None,
        Some(folder) => Some(joined(
            &directory(Some(folder), String::new())?,
            &["master-key"],
        )),
    };
    let key_file = (said.flag("--key-file").map(str::to_owned))
        .or(delivered)
        .unwrap_or_else(|| joined(&config, &["althar-host", "master-key"]));
    Ok(HostOptions {
        command,
        setup,
        network,
        worker_configuration,
        worker_certificate: said.path("--worker-certificate"),
        worker_project_id: workers
            .project_id
            .clone()
            .filter(|_| matches!(command, Command::EnrollWorker | Command::RevokeWorker)),
        worker_id: workers.worker_id,
        worker_project: (workers.project_id.zip(workers.command_name)).map(
            |(project_id, command_name)| WorkerProject {
                project_id,
                command_name,
            },
        ),
        worker_attempt_id: workers.attempt_id,
        worker_log_offset: workers.log_offset,
        device_after: said.flag("--after").map(str::to_owned),
        revoke_device_id: (command == Command::RevokeDevice)
            .then(|| said.flag("--device-id").unwrap_or_default().to_owned()),
        owner,
        bridge_device: (said.flag("--device-id"))
            .filter(|_| command == Command::ConnectStdio)
            .map(str::to_owned),
        worktrees: said
            .path("--worktrees")
            .unwrap_or_else(|| joined(&profile, &["worktrees"])),
        worktrees_explicit: said.has("--worktrees"),
        profile,
        key_file: resolved(&key_file),
        json: said.on("--json"),
        wait: said.on("--wait"),
        start: said.on("--start"),
        service_name,
        unit_directory: joined(&config, &["systemd", "user"]),
        encrypted_credential: said.path("--encrypted-credential"),
        installation: said.path("--installation"),
        update_root: said
            .path("--installation")
            .unwrap_or_else(|| resolved(&joined(&data, &["althar-host-program"]))),
        update_feed: said.flag("--update-feed").map(str::to_owned),
        automatic_updates: match (said.on("--automatic-updates"), said.on("--manual-updates")) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        },
        apply_update: said.on("--apply"),
        allow_incompatible: said.on("--allow-incompatible"),
        release_base_url: said.flag("--release-base-url").map(str::to_owned),
        release_sequence,
        release_output: resolved(said.flag("--output").unwrap_or("out/host")),
        controller_pid,
        expected_home: said.flag("--home-id").map(str::to_owned),
        client_api_version: said
            .flag("--client-api-version")
            .and_then(whole)
            .and_then(|version| u64::try_from(version).ok()),
        projects: said.projects,
        release_keys: said.release_keys,
    })
}

/// What is asked of a worker, or of one of its runs.
struct OfWorkers {
    worker_id: Option<String>,
    attempt_id: Option<String>,
    project_id: Option<String>,
    command_name: Option<String>,
    log_offset: Option<u64>,
}

impl Said {
    fn setup(&self, command: Command) -> Hosted<Option<Setup>> {
        let manifest = self.path("--manifest");
        let (resume, run) = (self.on("--resume"), self.on("--run-setup"));
        if command != Command::Setup {
            if manifest.is_some() || resume || run {
                return invalid("These options require setup.");
            }
            return Ok(None);
        }
        let keys = self.release_keys.len();
        let is_wrong = match manifest {
            None => keys != 0 || !resume,
            Some(_) => keys != 1,
        };
        if (resume && run) || is_wrong {
            return invalid(
                "Supply a verified --manifest and --release-key, or run setup --resume.",
            );
        }
        let mode = match (run, resume) {
            (true, _) => SetupMode::Run,
            (_, true) => SetupMode::Resume,
            _ => SetupMode::Start,
        };
        Ok(Some(Setup { mode, manifest }))
    }

    fn connection(&self, command: Command) -> Hosted<()> {
        if command != Command::ConnectStdio {
            if self.has("--home-id") || self.has("--client-api-version") {
                return invalid("Connection identity options require connect-stdio.");
            }
            return Ok(());
        }
        let version = self.flag("--client-api-version").and_then(whole);
        if !is_id(self.flag("--home-id").unwrap_or_default(), "home")
            || version.is_none_or(|version| version < 1)
        {
            return invalid(
                "connect-stdio requires --home-id and a positive --client-api-version.",
            );
        }
        if self.on("--json") {
            return invalid("connect-stdio uses framed binary output, not JSON lines.");
        }
        Ok(())
    }

    /// Each option with the commands it is for.
    fn only_where_they_belong(&self, command: Command) -> Hosted<()> {
        use Command as C;
        if !self.projects.is_empty() && command != C::Init {
            return invalid("--project is available only during init.");
        }
        if self.on("--wait") && !matches!(command, C::Status | C::Update) {
            return invalid("--wait is available only for status or update.");
        }
        let is_of_service =
            self.on("--start") || self.has("--service-name") || self.has("--encrypted-credential");
        if is_of_service && !matches!(command, C::InstallService | C::ConfigureUpdates) {
            return invalid("Service options are available only for install-service.");
        }
        let is_of_updates = (!self.release_keys.is_empty() && command != C::Setup)
            || self.has("--update-feed")
            || self.on("--automatic-updates")
            || self.on("--manual-updates");
        if is_of_updates && command != C::ConfigureUpdates {
            return invalid("Update configuration options require configure-updates.");
        }
        if self.on("--automatic-updates") && self.on("--manual-updates") {
            return invalid("Choose one update application policy.");
        }
        if (self.on("--apply") || self.on("--allow-incompatible")) && command != C::Update {
            return invalid("Update application options require update.");
        }
        if self.on("--allow-incompatible") && !self.on("--apply") {
            return invalid("--allow-incompatible requires --apply.");
        }
        let is_of_packaging = ["--release-base-url", "--release-sequence", "--output"];
        if is_of_packaging.iter().any(|name| self.has(name)) && command != C::PackageRelease {
            return invalid("Release packaging options require package-release.");
        }
        if self.has(CONTROLLER) && !matches!(command, C::RecoverUpdate | C::RecoverLocked) {
            return invalid(
                "The controller process option is internal to managed service startup.",
            );
        }
        Ok(())
    }

    fn listeners(&self, command: Command) -> Hosted<()> {
        use Command as C;
        let of_listeners = [
            "--listen-address",
            "--listen-port",
            "--tls-certificate",
            "--tls-key",
        ];
        let is_listener = matches!(command, C::ConfigureNetwork | C::ConfigureWorkers);
        if of_listeners.iter().any(|name| self.has(name)) && !is_listener {
            return invalid("Listener settings require configure-network or configure-workers.");
        }
        let is_network = command == C::ConfigureNetwork;
        if self.has("--origin") && !is_network {
            return invalid("--origin requires configure-network.");
        }
        if self.has("--approval-keys") && !is_network {
            return invalid("--approval-keys requires configure-network.");
        }
        if self.has("--relay") && !is_network {
            return invalid("--relay requires configure-network.");
        }
        Ok(())
    }

    fn workers(&self, command: Command) -> Hosted<OfWorkers> {
        use Command as C;
        let is_configured = command == C::ConfigureWorkers;
        if self.has("--worker-ca") != is_configured {
            return invalid(
                "configure-workers requires --worker-ca, --tls-certificate and --tls-key.",
            );
        }
        if self.has("--worker-relay") && !is_configured {
            return invalid("--worker-relay requires configure-workers.");
        }
        if self.has("--worker-certificate") != (command == C::EnrollWorker) {
            return invalid("enroll-worker requires --worker-certificate.");
        }
        let worker_id = self.flag("--worker-id");
        if matches!(
            command,
            C::WorkerRun | C::WorkerProjectRun | C::RevokeWorker
        ) {
            if !is_id(worker_id.unwrap_or_default(), "wrk") {
                return invalid("Choose the --worker-id printed by enroll-worker.");
            }
        } else if worker_id.is_some() {
            return invalid(
                "--worker-id requires worker-run, worker-project-run or revoke-worker.",
            );
        }
        let attempt = self.flag("--attempt-id");
        if matches!(command, C::WorkerResult | C::WorkerLog | C::WorkerCancel) {
            let attempt = attempt.unwrap_or_default();
            if !is_id(attempt, "wpr") && (command == C::WorkerCancel || !is_id(attempt, "watt")) {
                return invalid("Choose a valid --attempt-id for this command.");
            }
        } else if attempt.is_some() {
            return invalid("--attempt-id requires worker-result, worker-log or worker-cancel.");
        }
        let (project_id, name) = (self.flag("--project-id"), self.flag("--command-name"));
        let is_project = project_id.is_some_and(|id| is_id(id, "proj"));
        if command == C::WorkerProjectRun {
            if !is_project || !name.is_some_and(|name| is_name(name, 64)) {
                return invalid(
                    "worker-project-run requires a valid --project-id and --command-name.",
                );
            }
        } else {
            let takes_one = matches!(command, C::EnrollWorker | C::RevokeWorker);
            if name.is_some() || (project_id.is_some() && !(takes_one && is_project)) {
                return invalid(
                    "Use --project-id on enroll-worker, revoke-worker or worker-project-run and --command-name on worker-project-run.",
                );
            }
        }
        let log_offset = match self.flag("--offset") {
            None => None,
            Some(said) => {
                let digits = said.bytes().all(|one| one.is_ascii_digit());
                let offset = (digits && (said == "0" || !said.starts_with('0')))
                    .then(|| whole(said).and_then(|offset| u64::try_from(offset).ok()))
                    .flatten();
                if command != C::WorkerLog || offset.is_none() {
                    return invalid(
                        "--offset requires worker-log and a nonnegative integer cursor.",
                    );
                }
                offset
            }
        };
        let owned = |said: Option<&str>| said.map(str::to_owned);
        Ok(OfWorkers {
            worker_id: owned(worker_id),
            attempt_id: owned(attempt),
            project_id: owned(project_id),
            command_name: owned(name),
            log_offset,
        })
    }

    fn devices(&self, command: Command) -> Hosted<()> {
        let is_device = |name: &str| is_id(self.flag(name).unwrap_or_default(), "dev");
        if self.has("--after") && (command != Command::Devices || !is_device("--after")) {
            return invalid("--after requires devices and a device id from the previous page.");
        }
        let revokes = command == Command::RevokeDevice;
        if self.has("--device-id") && !revokes && command != Command::ConnectStdio {
            return invalid("--device-id requires revoke-device or connect-stdio.");
        }
        if (revokes || self.has("--device-id")) && !is_device("--device-id") {
            return invalid("Choose a device id from althar-host devices.");
        }
        Ok(())
    }

    fn owner(&self, command: Command) -> Hosted<Option<Owner>> {
        let (key, name) = (
            self.flag("--owner-key"),
            self.flag("--owner-name").map(js::trim),
        );
        if command != Command::ClaimOwner {
            if key.is_some() || name.is_some() {
                return invalid("--owner-key and --owner-name require claim-owner.");
            }
            return Ok(None);
        }
        // An Ed25519 public key, raw, as base64url: whether it is one is looked at before it is enrolled.
        let is_in = |one: u8| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_');
        let key = key.filter(|key| key.len() == 43 && key.bytes().all(is_in));
        let name = name.filter(|name| !name.is_empty() && js::length(name) <= 120);
        let Some((key, name)) = key.zip(name) else {
            return invalid("claim-owner requires --owner-key and --owner-name.");
        };
        Ok(Some(Owner {
            public_key: key.to_owned(),
            name: name.to_owned(),
        }))
    }

    /// A port said, or the usual one, no lower than `least`.
    fn port(&self, usual: u16, least: u16, words: &'static str) -> Hosted<u16> {
        let port = match self.flag("--listen-port") {
            None => Some(usual),
            Some(said) => whole(said).and_then(|port| u16::try_from(port).ok()),
        };
        match port.filter(|port| *port >= least) {
            Some(port) => Ok(port),
            None => invalid(words),
        }
    }

    fn address(&self) -> String {
        self.flag("--listen-address")
            .unwrap_or("127.0.0.1")
            .to_owned()
    }

    fn network(&self, command: Command) -> Hosted<Option<Network>> {
        if command != Command::ConfigureNetwork {
            return Ok(None);
        }
        let files = (self.path("--tls-certificate")).zip(self.path("--tls-key"));
        let Some((origin, (certificate, key))) = self.flag("--origin").zip(files) else {
            return invalid(
                "configure-network requires --origin, --tls-certificate and --tls-key.",
            );
        };
        Ok(Some(Network {
            version: 1,
            origin: origin.to_owned(),
            address: self.address(),
            port: self.port(6769, 1, "Use a listen port from 1 to 65535.")?,
            certificate,
            key,
            approval_keys: self.path("--approval-keys"),
            relay: self.path("--relay"),
        }))
    }

    fn worker_configuration(&self, command: Command) -> Hosted<Option<Workers>> {
        if command != Command::ConfigureWorkers {
            return Ok(None);
        }
        let files = (self.path("--tls-certificate")).zip(self.path("--tls-key"));
        let Some((ca, (certificate, key))) = self.path("--worker-ca").zip(files) else {
            return invalid(
                "configure-workers requires --worker-ca, --tls-certificate and --tls-key.",
            );
        };
        Ok(Some(Workers {
            version: 1,
            address: self.address(),
            port: self.port(6770, 0, "Use a worker listen port from 0 to 65535.")?,
            ca,
            certificate,
            key,
            relay: self.path("--worker-relay"),
        }))
    }
}
