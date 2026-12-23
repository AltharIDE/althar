//! Workers added over SSH and asked over it from Settings › Computers, for every window (Electron's
//! `main/workspaces/workerMain.ts`): the window's ask of the app, on the shell's setups (`althar_shell::workspaces::
//! workers`). The window's own workspace signs a worker's key, through the window's own connection; the app never holds
//! the workspace's word for it, only what the workspace gave, to hand to the worker.
//!
//! What the shell does here blocks, for as long as a machine takes to answer: each ask runs on a thread of its own.

use std::cell::RefCell;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use althar_client::elsewhere::model::{
    CheckedAgent, SetupWorkspace, WorkerReachFound, WorkerReleaseState, WorkerSandbox, WorkerSetup,
    WorkerSetupAction, WorkerSignInEvent,
};
use althar_contract::transport::ssh::SshTarget;
use althar_shell::diagnostics::logs::Field;
use althar_shell::services::Services;
use althar_shell::system::open::open_external;
use althar_shell::workspaces::release::{
    Fetch, HOST_RELEASE_KEYS, ReleaseProblem, ReleaseSource, WorkerRelease, fetch, fetch_soon,
    find_worker_release, worker_release,
};
use althar_shell::workspaces::run::Cancel;
use althar_shell::workspaces::setup::NativeSetup;
use althar_shell::workspaces::workers::sign_in::SignInAction;
use althar_shell::workspaces::workers::system::NativeInteractive;
use althar_shell::workspaces::workers::{Fail, Level, SetupBacked, WorkerLog, Workers};
use althar_window::shared::computers::worker_host::{HearsSignIn, SignInAct, WorkersHost};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use gpui_kit::{App, Subscription, Task};
use serde_json::Value;

/// How long whether a release can add a worker is taken as said.
const KEPT: Duration = Duration::from_secs(10 * 60);

/// A value of its own to a build from source, never to a release.
fn own(name: &str) -> Option<String> {
    if cfg!(any(feature = "test-hooks", debug_assertions)) {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    } else {
        None
    }
}

/// Where a worker's release comes from: the pinned keys, and in a build from source, a release of your own to try
/// (`ALTHAR_HOST_RELEASE_KEY`, a public key's PEM file, and `ALTHAR_HOST_RELEASE_MANIFEST`, its manifest's address).
pub struct Source {
    keys: Vec<String>,
    manifest: Option<String>,
}

impl Source {
    pub fn here() -> Source {
        let mut keys: Vec<String> = HOST_RELEASE_KEYS.map(str::to_owned).to_vec();
        // Without it, the pinned keys alone.
        keys.extend(
            own("ALTHAR_HOST_RELEASE_KEY").and_then(|file| std::fs::read_to_string(file).ok()),
        );
        Source {
            keys,
            manifest: own("ALTHAR_HOST_RELEASE_MANIFEST"),
        }
    }

    /// For what the person waits on, for as long as it takes: they call it off themselves.
    pub fn with<T>(&self, asks: impl FnOnce(&ReleaseSource) -> T) -> T {
        self.fetching(&fetch, asks)
    }

    /// For what is only looked up, given up where it doesn't answer soon.
    pub fn soon<T>(&self, asks: impl FnOnce(&ReleaseSource) -> T) -> T {
        self.fetching(&fetch_soon, asks)
    }

    fn fetching<T>(&self, fetch: Fetch, asks: impl FnOnce(&ReleaseSource) -> T) -> T {
        asks(&ReleaseSource {
            keys: &self.keys,
            manifest: self.manifest.clone(),
            fetch,
            now: None,
        })
    }
}

/// Each step in main.log, with what SSH said where it failed; never a secret.
struct Log(Arc<Services>);

impl WorkerLog for Log {
    fn log(&self, level: Level, message: &str, fields: Vec<(&'static str, Value)>) {
        let fields: Vec<(&str, Field)> = fields
            .into_iter()
            .map(|(name, value)| {
                let field = match value {
                    Value::Null => Field::Null,
                    Value::Bool(on) => Field::Bool(on),
                    Value::String(text) => Field::Text(text),
                    Value::Number(number) => Field::Number(number.as_f64().unwrap_or_default()),
                    other => Field::Text(other.to_string()),
                };
                (name, field)
            })
            .collect();
        let log = self.0.log();
        match level {
            Level::Info => log.info(message, &fields),
            Level::Warn => log.warn(message, &fields),
            Level::Error => log.error(message, &fields),
        }
    }
}

/// Whether a release can add a worker, asked of GitHub a few minutes apart at most, and afresh on Try again or Check
/// again; a failed look isn't kept.
struct Able {
    source: Arc<Source>,
    asked: Mutex<Option<(Instant, WorkerRelease)>>,
    services: Arc<Services>,
}

impl Able {
    fn ask(&self, fresh: bool, cancel: &Cancel) -> Result<WorkerRelease, ReleaseProblem> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, found)) = asked.as_ref()
            && !fresh
            && at.elapsed() < KEPT
        {
            return Ok(found.clone());
        }
        *asked = None;
        let found = (self.source)
            .soon(|source| worker_release(source, cancel))
            .inspect_err(|problem| {
                let why = [("error", Field::from(problem.message().as_str()))];
                let line = "Couldn’t find out whether a release can add a worker";
                self.services.log().warn(line, &why);
            })?;
        let said = |text: Option<&str>| text.map_or(Field::Null, Field::from);
        let what = match &found {
            WorkerRelease::Ready { version, .. } => {
                vec![
                    ("kind", "ready".into()),
                    ("version", version.as_str().into()),
                ]
            }
            WorkerRelease::None { newest, why } => vec![
                ("kind", "none".into()),
                ("version", said(newest.as_deref())),
                ("why", why.as_str().into()),
            ],
        };
        (self.services.log()).info("Whether a release can add a worker", &what);
        *asked = Some((Instant::now(), found.clone()));
        Ok(found)
    }
}

enum Said {
    Setup,
    SignIn(WorkerSignInEvent),
}

/// Who hears that a setup went on.
type Listeners = Rc<RefCell<Vec<Weak<dyn Fn()>>>>;

/// The workers' setups, one for the app.
pub struct AppWorkers {
    workers: Workers,
    able: Arc<Able>,
    setup_heard: Listeners,
    sign_in_heard: Rc<RefCell<Vec<Weak<HearsSignIn>>>>,
    _telling: Task<()>,
    /// The app quits: a setup under way and a sign-in going end.
    _quits: Subscription,
}

/// Those of `hearers` that still stand.
fn standing<T: ?Sized>(hearers: &RefCell<Vec<Weak<T>>>) -> Vec<Rc<T>> {
    let mut hearers = hearers.borrow_mut();
    hearers.retain(|one| one.strong_count() > 0);
    hearers.iter().filter_map(Weak::upgrade).collect()
}

/// `work` on a thread of its own, its answer awaited here.
pub fn apart<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> BoxedLocal<Result<T, String>> {
    let (answers, answer) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = answers.try_send(work());
    });
    async move { answer.recv().await.unwrap_or_else(|_| Err(String::new())) }.boxed_local()
}

/// What a machine that couldn't be asked said, where it said anything of its own.
fn why(fail: Fail) -> String {
    match fail {
        Fail::Stopped { said, code, .. } => said.unwrap_or(code),
        Fail::Other(said) => said,
        Fail::Unknown(_) | Fail::Aborted => String::new(),
    }
}

impl AppWorkers {
    pub fn new(profile: &Path, services: Arc<Services>, cx: &App) -> Rc<AppWorkers> {
        let source = Arc::new(Source::here());
        let able = Arc::new(Able {
            source: source.clone(),
            asked: Mutex::new(None),
            services: services.clone(),
        });
        let tools = own("ALTHAR_SSH_TOOLS").map(std::path::PathBuf::from);
        let ssh = tools.as_ref().map(|tools| tools.join("ssh"));
        let system = NativeSetup::new(
            profile.to_owned(),
            Box::new(move |arch, cancel| {
                source.with(|source| find_worker_release(arch, source, cancel))
            }),
            tools,
            None,
            None,
        );
        let (say, says) = async_channel::unbounded();
        let (moved, stepped, asks) = (say.clone(), say, able.clone());
        let workers = Workers::new(
            Arc::new(SetupBacked(Arc::new(system))),
            Arc::new(NativeInteractive::new(ssh.as_deref())),
            Arc::new(move |_| {
                let _ = moved.try_send(Said::Setup);
            }),
            Arc::new(move |event| {
                let _ = stepped.try_send(Said::SignIn(event));
            }),
            Arc::new(Log(services)),
            Arc::new(move |fresh, cancel| asks.ask(fresh, cancel)),
        );
        let setup_heard: Listeners = Rc::default();
        let sign_in_heard: Rc<RefCell<Vec<Weak<HearsSignIn>>>> = Rc::default();
        let (setups, sign_ins) = (setup_heard.clone(), sign_in_heard.clone());
        let _telling = cx.spawn(async move |_| {
            while let Ok(said) = says.recv().await {
                match said {
                    Said::Setup => {
                        for told in standing(&setups) {
                            told();
                        }
                    }
                    Said::SignIn(event) => {
                        // The worker has no browser: the page its agent would have opened opens here.
                        if let WorkerSignInEvent::Open { url } = &event
                            && url.starts_with("https://")
                        {
                            let _ = open_external(url);
                        }
                        for told in standing(&sign_ins) {
                            told(&event);
                        }
                    }
                }
            }
        });
        let ends = workers.clone();
        let _quits = cx.on_app_quit(move |_| {
            ends.stop();
            // A program called off is stopped by a thread of its own, which the app doesn't outlast.
            althar_shell::workspaces::run::stop_all();
            async {}
        });
        Rc::new(AppWorkers {
            _quits,
            workers,
            able,
            setup_heard,
            sign_in_heard,
            _telling,
        })
    }
}

/// Where the workspace asks workers to reach it, as a window passes them on: `host:port` each, a few, nothing else (the
/// worker's script refuses them all over one it can't read).
fn workspace_addresses(given: &[String]) -> Vec<String> {
    let reads = |address: &&String| {
        (1..=270).contains(&address.len())
            && (address.bytes())
                .all(|byte| byte.is_ascii_alphanumeric() || b".:[]_-".contains(&byte))
    };
    given.iter().filter(reads).take(16).cloned().collect()
}

/// Workers as a window on a workspace paired over the network, or in a WSL distro, has them: what is added is told, but none
/// is added, checked or signed in over SSH, as this computer's SSH isn't that workspace's.
pub struct OutOfReach(pub Rc<dyn WorkersHost>);

impl OutOfReach {
    fn refused<A: 'static>() -> BoxedLocal<Result<A, String>> {
        async { Err(words().main.app.workers.paired_workspace.to_owned()) }.boxed_local()
    }
}

impl WorkersHost for OutOfReach {
    fn release(&self, fresh: bool) -> BoxedLocal<Result<WorkerReleaseState, String>> {
        self.0.release(fresh)
    }

    fn setup(&self) -> Option<WorkerSetup> {
        self.0.setup()
    }

    fn hear_setup(&self, told: Weak<dyn Fn()>) {
        self.0.hear_setup(told);
    }

    fn set_up(
        &self,
        _target: SshTarget,
        _here: bool,
        _workspace: SetupWorkspace,
    ) -> BoxedLocal<Result<(), String>> {
        Self::refused()
    }

    fn act(&self, action: WorkerSetupAction) {
        self.0.act(action);
    }

    fn agents(&self, _ssh: &str) -> BoxedLocal<Result<Vec<CheckedAgent>, String>> {
        Self::refused()
    }

    fn check(&self, _ssh: &str) -> BoxedLocal<Result<Option<WorkerSandbox>, String>> {
        Self::refused()
    }

    fn reach(
        &self,
        _ssh: &str,
        _worker_id: &str,
        _addresses: &[String],
    ) -> BoxedLocal<Result<WorkerReachFound, String>> {
        Self::refused()
    }

    fn sign_in(&self, _ssh: &str, _agent: &str, _device: bool) -> BoxedLocal<Result<(), String>> {
        Self::refused()
    }

    fn sign_in_act(&self, act: SignInAct) {
        self.0.sign_in_act(act);
    }

    fn hear_sign_in(&self, told: Weak<HearsSignIn>) {
        self.0.hear_sign_in(told);
    }
}

impl WorkersHost for AppWorkers {
    fn release(&self, fresh: bool) -> BoxedLocal<Result<WorkerReleaseState, String>> {
        let able = self.able.clone();
        apart(move || match able.ask(fresh, &Cancel::new()) {
            Ok(WorkerRelease::Ready { version, base }) => {
                Ok(WorkerReleaseState::Ready { version, base })
            }
            Ok(WorkerRelease::None { newest, .. }) => Ok(WorkerReleaseState::None { newest }),
            Err(_) => Err(words().main.app.workers.release_unknown.to_owned()),
        })
    }

    fn setup(&self) -> Option<WorkerSetup> {
        self.workers.current()
    }

    fn hear_setup(&self, told: Weak<dyn Fn()>) {
        self.setup_heard.borrow_mut().push(told);
    }

    fn set_up(
        &self,
        target: SshTarget,
        here: bool,
        workspace: SetupWorkspace,
    ) -> BoxedLocal<Result<(), String>> {
        // A Flatpak can't reach the person's SSH keys.
        if std::env::var_os("FLATPAK_ID").is_some() {
            let why = words().main.app.workers.no_ssh_keys.to_owned();
            return async { Err(why) }.boxed_local();
        }
        let started = self.workers.start(target, here, workspace);
        async { started }.boxed_local()
    }

    fn act(&self, action: WorkerSetupAction) {
        let workers = self.workers.clone();
        std::thread::spawn(move || {
            // What it couldn't do is in the setup it tells of.
            let _ = workers.act(action);
        });
    }

    fn agents(&self, ssh: &str) -> BoxedLocal<Result<Vec<CheckedAgent>, String>> {
        let (workers, ssh) = (self.workers.clone(), ssh.to_owned());
        apart(move || workers.agents(&ssh).map_err(why))
    }

    fn check(&self, ssh: &str) -> BoxedLocal<Result<Option<WorkerSandbox>, String>> {
        let (workers, ssh) = (self.workers.clone(), ssh.to_owned());
        apart(move || workers.check(&ssh).map_err(why))
    }

    fn reach(
        &self,
        ssh: &str,
        worker_id: &str,
        addresses: &[String],
    ) -> BoxedLocal<Result<WorkerReachFound, String>> {
        let (workers, ssh) = (self.workers.clone(), ssh.to_owned());
        let (id, addresses) = (worker_id.to_owned(), workspace_addresses(addresses));
        apart(move || workers.reach(&ssh, &id, &addresses).map_err(why))
    }

    fn sign_in(&self, ssh: &str, agent: &str, device: bool) -> BoxedLocal<Result<(), String>> {
        let (workers, ssh, agent) = (self.workers.clone(), ssh.to_owned(), agent.to_owned());
        let way = if device { "device" } else { "browser" };
        apart(move || workers.sign_in(&ssh, &agent, way))
    }

    fn sign_in_act(&self, act: SignInAct) {
        self.workers.sign_in_act(match act {
            SignInAct::Paste(code) => SignInAction::Paste(code),
            SignInAct::Cancel => SignInAction::Cancel,
        });
    }

    fn hear_sign_in(&self, told: Weak<HearsSignIn>) {
        self.sign_in_heard.borrow_mut().push(told);
    }
}
