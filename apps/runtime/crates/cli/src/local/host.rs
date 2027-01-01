//! The runtime a task of the command line's own runs on, in this process, and the program around it: its options, its log,
//! Ctrl-C, and what it ends with (apps/cli/src/main.ts).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use althar_agents::registry::{Adapters, Registry};
use althar_agents::sign_in::{SignInStatus, sign_in_check};
use althar_agents::system::{Computer, Variables};
use althar_contract::{Client, Connection, Handshake};
use althar_kit::clock::{Clock as _, SystemClock, iso_of_millis};
use althar_kit::machine::spawner::Lanes;
use althar_runtime::agents::AgentsGiven;
use althar_runtime::connections::ConnectionsGiven;
use althar_runtime::environment::Environment;
use althar_runtime::ground::Ground;
use althar_runtime::log::{Said, warnings_to};
use althar_runtime::log_file::LogFile;
use althar_runtime::runtime::StartError;
use althar_runtime::within::Within;
use tokio::sync::watch;
use tokio_util::compat::{TokioAsyncReadCompatExt as _, TokioAsyncWriteCompatExt as _};

use super::options::{Options, Places, USAGE, parse};
use super::{Opens, session};
use crate::failure::Failure;
use crate::terminal::Output;

/// What the stream between this client and its runtime holds before whoever writes waits.
const HELD: usize = 256 * 1024;

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// What to say on stderr and what to end with, where it isn't all well.
type Ended = Result<(), (String, u8)>;

pub async fn run(args: &[String]) -> Ended {
    let places = Places {
        home: std::env::home_dir().unwrap_or_default(),
        is_mac: cfg!(target_os = "macos"),
        variable,
    };
    let profile = || places.profile().to_string_lossy().into_owned();
    let options = parse(args, profile).map_err(|said| (format!("{said}\n\n{USAGE}"), 2))?;
    let profile = whole(&options.profile);
    let made = std::fs::create_dir_all(&profile);
    made.map_err(|error| (format!("{}: {error}", profile.display()), 1))?;
    logs(&profile);
    let worktrees =
        (options.worktrees.as_deref()).map_or_else(|| places.worktrees(&profile), whole);

    let (stop, stopped) = watch::channel(false);
    let out = Output::default();
    let told = async {
        let _ = tokio::signal::ctrl_c().await;
        let _ = out.write("\nStopping the session…\n").await;
        let _ = stop.send(true);
        // Told again, it waits for nothing more.
        let _ = tokio::signal::ctrl_c().await;
        130
    };
    let ran = tokio::select! {
        ran = Box::pin(task(&options, (&profile, worktrees), &out, stopped)) => ran,
        code = told => std::process::exit(code),
    };
    ran.map_err(|failure| (failure.words(), 1))
}

/// A path as the person gave it, from here.
fn whole(path: &str) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// Over once the person asked it to stop.
async fn over(mut stopped: watch::Receiver<bool>) {
    if stopped.wait_for(|stopped| *stopped).await.is_err() {
        std::future::pending().await
    }
}

/// The task on its runtime, which is stopped whatever came of it.
async fn task(
    options: &Options,
    (profile, worktrees): (&Path, PathBuf),
    out: &Output,
    stopped: watch::Receiver<bool>,
) -> Result<(), Failure> {
    let agents = AgentsGiven::read(|name| std::env::var_os(name));
    let signing = Signing::with(&agents)?;
    tokio::select! {
        biased;
        () = over(stopped.clone()) => return Ok(()),
        checked = signing.signed_in(&options.agent) => checked?,
    }
    let environment = Environment {
        profile: profile.to_owned(),
        worktrees: worktrees.into(),
        app_version: "0.0.0".to_owned(),
        language: None,
        agents,
        connections: ConnectionsGiven::read(|name| std::env::var_os(name)),
        proxies: althar_web::Proxies::of(variable),
        phones: Default::default(),
        accounts: false,
        cloud_origin: None,
        development: false,
        says_late: false,
        #[cfg(feature = "testing")]
        specs: Default::default(),
    };
    let ground = Ground::read(|name| std::env::var_os(name));
    let ground = ground.map_err(|error| Failure::said(error.to_string()))?;
    let until = over(stopped.clone());
    let started = Box::pin(Within::start(&environment, ground, until)).await;
    let Some(within) = started.map_err(|error| start_failure(&error, &options.profile))? else {
        return Ok(());
    };
    let ran = Box::pin(talks(&within, options, out, &signing, stopped)).await;
    within.stop().await;
    ran
}

async fn talks(
    within: &Within,
    options: &Options,
    out: &Output,
    signing: &Signing,
    stopped: watch::Receiver<bool>,
) -> Result<(), Failure> {
    let (here, there) = tokio::io::duplex(HELD);
    within.serve(there);
    let (reads, writes) = tokio::io::split(here);
    let (reads, writes) = (reads.compat(), writes.compat_write());
    let opened = Connection::open(reads, writes, Handshake::Trusted).await;
    let (connection, driver, _) = opened.map_err(Failure::connecting)?;
    let driving = driver.run_on_thread("althar-connection");
    driving.map_err(|error| Failure::said(error.to_string()))?;
    let client = Client::unchecked(connection);
    let folder = whole(&options.folder);
    let grant = within.allow_folder(&folder.to_string_lossy()).await;
    let opens = Opens {
        grant: grant.map_err(|error| Failure::said(error.to_string()))?,
        task: &options.task,
        agent: &options.agent,
        model: options.model.as_deref(),
    };
    let signed_in = async |agent: &str| signing.signed_in(agent).await;
    session(
        &client,
        opens,
        tokio::io::stdin(),
        out,
        signed_in,
        over(stopped),
    )
    .await
}

/// Why the runtime didn't start. Where Althar already has the profile open, its store is held, so it says how to join its work
/// over the socket instead (`inspect`, `attach`), or to use a profile of its own.
fn start_failure(error: &StartError, profile: &str) -> Failure {
    Failure::said(match error {
        StartError::Store(store) if store.tag() == "DatabaseInUse" => format!(
            "Althar is open on this profile. Join its work instead: althar inspect --profile \"{profile}\" lists its projects, and althar attach --profile \"{profile}\" joins one. Or use another --profile for a session of its own."
        ),
        error => error.to_string(),
    })
}

/// The agents' own sign-ins, checked before a task is handed to one.
struct Signing {
    registry: Registry,
    spawner: Lanes,
}

impl Signing {
    fn with(given: &AgentsGiven) -> Result<Self, Failure> {
        let adapters = Adapters::new(given.node.as_str(), given.packages.clone());
        let registry = Registry::new(Computer::here(), adapters);
        Ok(Self {
            registry: registry.map_err(|error| Failure::said(error.to_string()))?,
            spawner: Lanes::new(),
        })
    }

    async fn signed_in(&self, id: &str) -> Result<(), Failure> {
        let Some(agent) = self.registry.agents().iter().find(|agent| agent.id == id) else {
            let known: Vec<&str> = self
                .registry
                .agents()
                .iter()
                .map(|agent| agent.id.as_str())
                .collect();
            let known = known.join(", ");
            return Err(Failure::said(format!(
                "There is no agent {id}. The agents are {known}."
            )));
        };
        let check = sign_in_check(agent, &Variables::none(), &self.spawner).await;
        match check.status {
            SignInStatus::SignedOut => Err(Failure::said(format!(
                "{} is not signed in. Run: {}",
                agent.name, agent.sign_in.login
            ))),
            _ => Ok(()),
        }
    }
}

/// The runtime's warnings and errors, on the terminal beside the thread and in the CLI's own log, cli.log in the profile's logs
/// (apps/cli/src/terminal/logs.ts). A call of the CLI's that failed is said as its answer, so its line is the log's alone.
/// Where the log can't be opened, as where a file is in the way of its folder, the lines go nowhere.
fn logs(profile: &Path) {
    let log = LogFile::open(&profile.join("logs"), "cli", SystemTime::now());
    let log = Mutex::new(log.ok());
    warnings_to(move |said| {
        let now = SystemClock.now_millis();
        if let Ok(mut log) = log.lock()
            && let Some(log) = log.as_mut()
        {
            log.raw(&said.logfmt(), None, now);
        }
        if let Some(line) = on_terminal(said, now) {
            let _ = writeln!(std::io::stdout(), "{line}");
        }
    });
}

fn on_terminal(said: &Said, now: i64) -> Option<String> {
    let stamp = iso_of_millis(now);
    let time = stamp.get(11..23)?;
    (!said.is_of_a_call).then(|| format!("[{time}] {}", said.plain()))
}
