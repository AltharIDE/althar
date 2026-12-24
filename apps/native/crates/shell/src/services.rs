//! The app's services around its runtime, started and fed as Electron's main starts and feeds them (main.ts,
//! runtimeProcess.ts): main.log and what it logs of the runtime, the app's panics and native crashes, usage data and
//! crash reports, this launch's steps, the runtime's secrets sealed with the keyring, whether the computer is online,
//! what needs the person (notifications, the launcher's count, the computer kept awake), Report a problem, and updates.
//!
//! The app starts them before its runtime ([`Services::start`]), hands them the runtime once it is up
//! ([`Services::serve`]), lets them hear each of its events on the thread that reads them, before the window does
//! ([`Services::heard`]), says when the first screen is drawn ([`Services::first_screen`]), and quits through them
//! ([`Services::quit`]). What the window shows of them (Settings' notifications, the update, Report a problem, Quit's
//! question) it reads from each service, here.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use althar_contract::HeardAttention;

use crate::attention::notify::{NotificationsState, platform};
use crate::attention::{Attention, AttentionHooks};
use crate::diagnostics::crash_reports::{CrashOptions, CrashReports};
use crate::diagnostics::crashes;
use crate::diagnostics::launch::Launch;
use crate::diagnostics::logs::{Field, MainLog, node_arch, os_release};
use crate::diagnostics::posthog::Target;
use crate::diagnostics::processes;
use crate::diagnostics::usage::{AppFacts, Usage};
use crate::preferences::login::start_at_login;
use crate::preferences::{AppPreferences, Preferences};
use crate::quit::{Work, work_in};
use crate::report::bundle::ReportApp;
use crate::report::facts::facts_in;
use crate::report::store::store_facts;
use crate::report::{Reports, ReportsOptions, WAIT_RUNTIME};
use crate::runtime::{
    AfterExit, FromRuntime, RESTARTS_PER_MINUTE, Runtime, RuntimeEvent, ToRuntime,
};
use crate::runtime_process::asks::{Asks, value_of};
use crate::runtime_process::online::{EVERY, is_online, watch};
use crate::runtime_process::store_failure::{Stopped, store_failure_of};
use crate::system::open;
use crate::system::sealing::{Sealing, system_keyring};
use crate::updates::{UpdateGlance, Updates};

/// How long a crash report waits for the runtime to say the names it hides.
const WAIT_NAMES: Duration = Duration::from_secs(2);

/// The most quitting waits for usage data and crash reports on their way.
const SENDERS_WAIT: Duration = Duration::from_secs(4);

/// Told what a window shows of the update, as it changes.
pub type UpdateChanged = Arc<dyn Fn(&UpdateGlance) + Send + Sync>;

/// What this computer's agents have of their own, which its runtime says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnTools {
    Servers,
    Skills,
}

/// What the services are started with.
pub struct ServicesOptions {
    /// The profile, read again each time it is wanted, as the runtime's options are.
    pub profile: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    /// The logs' folder, where main.log is kept beside runtime.log.
    pub logs: PathBuf,
    /// The window's own folder (Electron's user data): its crash dumps, and Windows' `Local State`.
    pub window: PathBuf,
    pub version: String,
    /// Whether this is a packaged app: only one updates itself, and tells the system to open it at login.
    pub packaged: bool,
    /// Whether the build honours the tests' hooks (the end-to-end tests' PostHog, their home folder).
    pub test_hooks: bool,
    /// When the process started.
    pub started: Instant,
    /// The app's arguments, for whether the system opened it at login.
    pub argv: Vec<String>,
    /// What attention needs of the window; none until the window gives it.
    pub hooks: Option<Arc<dyn AttentionHooks>>,
    /// Told what a window shows of the update, as it changes.
    pub update_changed: Option<UpdateChanged>,
    /// Told as the computer goes offline or comes back ([`Services::is_online`]).
    pub online_changed: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl ServicesOptions {
    /// This app's: its arguments, whether it is packaged ([`packaged`]), no window's hooks yet.
    pub fn here(
        started: Instant,
        version: &str,
        profile: Arc<dyn Fn() -> PathBuf + Send + Sync>,
        logs: PathBuf,
        window: PathBuf,
        test_hooks: bool,
    ) -> ServicesOptions {
        ServicesOptions {
            profile,
            logs,
            window,
            version: version.to_owned(),
            packaged: packaged(),
            test_hooks,
            started,
            argv: std::env::args().collect(),
            hooks: None,
            update_changed: None,
            online_changed: None,
        }
    }
}

/// Whether this is a packaged app: what a package carries is beside its program ([`resources`](crate::resources)).
pub fn packaged() -> bool {
    crate::resources::folder().is_some()
}

/// Attention's hooks with no window to ask: nothing is in front, no name is known, and a notification clicked brings
/// nothing forward.
struct NoWindow;

impl AttentionHooks for NoWindow {
    fn focused_workspace(&self) -> Option<String> {
        None
    }
    fn open_thread(&self, _workspace: &str, _thread_id: &str) {}
    fn bring_forward(&self) {}
    fn workspace_name(&self, _workspace_id: &str) -> Option<String> {
        None
    }
    fn working(&self, _now: bool) {}
    fn waiting(&self, _count: u64) {}
    fn badge(&self, _count: u64) {}
    fn notifications(&self, _state: &NotificationsState) {}
    fn awake_refused(&self, _refused: bool) {}
}

/// The window's hooks, with whether work runs told to updates too, as main tells it.
struct Told {
    window: Arc<dyn AttentionHooks>,
    updates: Updates,
}

impl AttentionHooks for Told {
    fn focused_workspace(&self) -> Option<String> {
        self.window.focused_workspace()
    }
    fn open_thread(&self, workspace: &str, thread_id: &str) {
        self.window.open_thread(workspace, thread_id);
    }
    fn bring_forward(&self) {
        self.window.bring_forward();
    }
    fn workspace_name(&self, workspace_id: &str) -> Option<String> {
        self.window.workspace_name(workspace_id)
    }
    fn working(&self, now: bool) {
        self.updates.working(now);
        self.window.working(now);
    }
    fn waiting(&self, count: u64) {
        self.window.waiting(count);
    }
    fn badge(&self, count: u64) {
        self.window.badge(count);
    }
    fn notifications(&self, state: &NotificationsState) {
        self.window.notifications(state);
    }
    fn awake_refused(&self, refused: bool) {
        self.window.awake_refused(refused);
    }
}

/// The system and its version, as a report names it: `Linux 6.8.0`.
pub fn system_name() -> String {
    match platform() {
        "darwin" => format!("macOS {}", mac_version().unwrap_or_else(os_release)),
        "win32" => format!("Windows {}", os_release()),
        "linux" => format!("Linux {}", os_release()),
        other => format!("{other} {}", os_release()),
    }
}

/// A Mac's version as people say it, `26.5`, from the system's own list; none elsewhere.
fn mac_version() -> Option<String> {
    let list = "/System/Library/CoreServices/SystemVersion.plist";
    let said = std::fs::read_to_string(list).ok()?;
    let after = said.split_once("<key>ProductVersion</key>")?.1;
    let version = after.split_once("<string>")?.1.split_once("</string>")?.0;
    Some(version.trim().to_owned())
}

/// Where a report goes, and its mail: the environment's, else the build's (`ALTHAR_REPORT_URL`, `ALTHAR_REPORT_EMAIL`),
/// as main reads them.
fn report_address() -> (Option<String>, String) {
    let (built, email) = ReportsOptions::built_address();
    let env = |name: &str| std::env::var(name).ok();
    (
        env("ALTHAR_REPORT_URL").or(built),
        env("ALTHAR_REPORT_EMAIL").unwrap_or(email),
    )
}

pub struct Services {
    log: MainLog,
    preferences: Arc<Preferences>,
    launch: Launch,
    usage: Arc<Usage>,
    crash_reports: CrashReports,
    attention: Attention,
    updates: Updates,
    reports: Reports,
    asks: Arc<Asks>,
    /// The runtime that runs now couldn't open the store.
    unopened: AtomicBool,
    /// The runtime, once it is up.
    runtime: Arc<OnceLock<Arc<Runtime>>>,
    sealing: OnceLock<Sealing>,
    window: PathBuf,
    online: Mutex<Option<crate::runtime_process::online::Watching>>,
    proxy: Mutex<Option<crate::runtime_process::online::Watching>>,
    /// Whether the computer is online, as last said.
    is_online: Arc<AtomicBool>,
    online_changed: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Hearing what the running runtime says needs the person: one for each runtime that starts.
    watching: Arc<Mutex<Option<crate::runtime_process::attention::Watching>>>,
    quitting: Arc<AtomicBool>,
}

impl Services {
    /// Starts what runs from the app's start, before its runtime: main.log, with the app's panics and native crashes
    /// watched; the preferences; usage data and crash reports; the launch's steps; attention; updates; and Report a
    /// problem.
    pub fn start(options: ServicesOptions) -> Arc<Services> {
        let log = MainLog::open(&options.logs);
        log.started(&options.version, options.packaged);
        let crash_dumps = options.window.join("Crashpad");
        crashes::watch_panics(log.clone(), &crash_dumps);
        crashes::watch_native_crashes(&crash_dumps);
        let profile = options.profile.clone();
        let preferences = Preferences::read(move || profile());
        let target = Target::of_build(options.test_hooks);
        let app = AppFacts {
            version: options.version.clone(),
            platform: platform().to_owned(),
            arch: node_arch().to_owned(),
        };
        let usage = Arc::new(Usage::start(target.clone(), preferences.clone(), &app));
        let install_id = usage.install().id.clone();
        let runtime: Arc<OnceLock<Arc<Runtime>>> = Arc::default();
        let asks = Arc::new(Asks::default());
        let ask = {
            let (runtime, asks) = (runtime.clone(), asks.clone());
            move |asked: &dyn Fn(String) -> ToRuntime, wait: Duration| {
                let runtime = runtime.get()?;
                asks.ask_value(asked, |message| runtime.post(message), wait)
            }
        };
        let ask = Arc::new(ask);
        let mask = crashes::mask_here(options.test_hooks);
        let crash_reports = CrashReports::start(CrashOptions {
            target: target.clone(),
            install_id: install_id.clone(),
            app: app.clone(),
            preferences: preferences.clone(),
            names: {
                let (runtime, asks) = (runtime.clone(), asks.clone());
                let preferences = preferences.clone();
                Arc::new(move || {
                    // The runtime holds the store while it runs, and one that can't say yet adds no name; the store
                    // itself is read only where none runs.
                    let said = match runtime.get() {
                        None => None,
                        Some(runtime) => {
                            let asked = asks.ask(
                                |request_id| ToRuntime::Names { request_id },
                                |message| runtime.post(message),
                            );
                            match asked.recv_timeout(WAIT_NAMES) {
                                Err(RecvTimeoutError::Timeout) => return None,
                                Err(RecvTimeoutError::Disconnected) => None,
                                Ok(said) => value_of(&said),
                            }
                        }
                    };
                    said.and_then(|said| facts_in(&said))
                        .or_else(|| store_facts(&preferences.profile()))
                        .map(|facts| facts.names())
                })
            },
            mask: mask.clone(),
            cwd: std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_default(),
        });
        crashes::start(crash_reports.clone(), crash_dumps, (options.profile)());
        let quitting: Arc<AtomicBool> = Arc::default();
        processes::watch(log.clone(), crash_reports.clone(), {
            let quitting = quitting.clone();
            move || quitting.load(Ordering::Relaxed)
        });
        let launch = {
            let runtime = runtime.clone();
            Launch::start(log.clone(), options.started, move || {
                if let Some(runtime) = runtime.get() {
                    runtime.post(ToRuntime::FirstScreen);
                }
            })
        };
        let updates = {
            let changed = options.update_changed.clone();
            let (launch, timed) = (launch.clone(), launch.clone());
            let log = log.clone();
            let ready = AtomicBool::new(false);
            let (brought, looked) = (log.clone(), log.clone());
            Updates::start(
                options.packaged,
                &options.version,
                move |glance| {
                    if let Some(version) = &glance.ready
                        && !ready.swap(true, Ordering::Relaxed)
                    {
                        log.info("Update ready", &[("version", version.as_str().into())]);
                    }
                    if let Some(changed) = &changed {
                        changed(glance);
                    }
                },
                move || launch.wait_drawn(),
                move |stage, took, failed: Option<&str>| {
                    timed.mark(stage, took, None);
                    if let Some(why) = failed {
                        looked.warn("Update check failed", &[("error", why.into())]);
                    }
                },
                move |came: &crate::updates::updater::Came| {
                    let mut said = vec![("fetched_bytes", came.fetched.into())];
                    if let Some(why) = &came.whole {
                        said.push(("whole_because", why.as_str().into()));
                    }
                    brought.info("Update downloaded", &said);
                },
            )
        };
        let hooks = Arc::new(Told {
            window: options.hooks.clone().unwrap_or_else(|| Arc::new(NoWindow)),
            updates: updates.clone(),
        });
        let flatpak = cfg!(target_os = "linux") && std::env::var_os("FLATPAK_ID").is_some();
        let attention = Attention::start(preferences.clone(), hooks, flatpak, log.clone());
        // Plugged in or on battery changes whether the computer is held awake.
        attention.follow_power();
        let (address, email) = report_address();
        let reports = Reports::start(ReportsOptions {
            preferences: preferences.clone(),
            install_id: Arc::new(move || install_id.clone()),
            logs: options.logs.clone(),
            agents: Some(crate::resources::or_built("runtime/agents.js")),
            ask_runtime: {
                let ask = ask.clone();
                Arc::new(move |thread_id| {
                    ask(
                        &|request_id| ToRuntime::Facts {
                            request_id,
                            thread_id: thread_id.clone(),
                        },
                        WAIT_RUNTIME,
                    )
                })
            },
            address,
            email,
            app: ReportApp {
                version: options.version.clone(),
                electron: "native".into(),
                os: system_name(),
                arch: node_arch().into(),
            },
            mask,
            downloads: Arc::new(open::downloads),
            sent: {
                let usage = usage.clone();
                Arc::new(move || {
                    usage.record(&json!({ "name": "problem_reported" }), SystemTime::now())
                })
            },
        });
        Arc::new(Services {
            log,
            preferences,
            launch,
            usage,
            crash_reports,
            attention,
            updates,
            reports,
            asks,
            unopened: AtomicBool::new(false),
            runtime,
            sealing: OnceLock::new(),
            window: options.window,
            online: Mutex::new(None),
            proxy: Mutex::new(None),
            is_online: Arc::new(AtomicBool::new(true)),
            online_changed: options.online_changed.clone(),
            watching: Arc::default(),
            quitting,
        })
    }

    /// The runtime is up: its secrets are sealed with the keyring as it asks, and it is told whether the computer is
    /// online now and as that changes (what it is told is kept, and told again to each runtime that starts).
    pub fn serve(&self, runtime: Arc<Runtime>) {
        if self.runtime.set(runtime.clone()).is_err() {
            return;
        }
        let answering = runtime.clone();
        match Sealing::start(system_keyring(&self.window), move |request_id, sealed| {
            answering.post(ToRuntime::Sealed { request_id, sealed });
        }) {
            Ok(sealing) => {
                let _ = self.sealing.set(sealing);
            }
            Err(error) => self.log.error(
                "The keyring's thread didn't start",
                &[("error", error.to_string().into())],
            ),
        }
        // And the proxy the desktop's settings say, as that changes.
        if let Some(mut changing) = crate::runtime::proxy::Changing::here() {
            let telling = runtime.clone();
            let watching = watch(
                "althar-proxy",
                move || changing.now(),
                move |said| {
                    telling.post(said);
                },
                EVERY,
            );
            match watching {
                Ok(watching) => {
                    *self.proxy.lock().unwrap_or_else(|held| held.into_inner()) = Some(watching)
                }
                Err(error) => self.log.error(
                    "The system's proxy isn't watched",
                    &[("error", error.to_string().into())],
                ),
            }
        }
        let log = self.log.clone();
        let (now, changed) = (self.is_online.clone(), self.online_changed.clone());
        let watching = watch(
            "althar-online",
            is_online,
            move |online| {
                if now.swap(online, Ordering::Relaxed) != online
                    && let Some(changed) = &changed
                {
                    changed();
                }
                log.info(if online { "Online" } else { "Offline" }, &[]);
                runtime.post(ToRuntime::Online { online });
            },
            EVERY,
        );
        match watching {
            Ok(watching) => {
                *self.online.lock().unwrap_or_else(|held| held.into_inner()) = Some(watching)
            }
            Err(error) => self.log.error(
                "Whether the computer is online isn't watched",
                &[("error", error.to_string().into())],
            ),
        }
    }

    /// Whether the computer is online, as the runtime was last told: so before it is.
    pub fn is_online(&self) -> bool {
        self.is_online.load(Ordering::Relaxed)
    }

    fn runtime(&self) -> Option<&Arc<Runtime>> {
        self.runtime.get()
    }

    /// Hears what happens to the runtime, on the thread that reads its events, before the window does: what it asks
    /// the app (seals and opens, the answers to the app's asks), what it records (usage, crashes), and how it stands.
    pub fn heard(&self, event: &RuntimeEvent) {
        match event {
            RuntimeEvent::Started { pid, .. } => {
                self.unopened.store(false, Ordering::SeqCst);
                self.launch.mark("runtime-start", None, None);
                self.log.info("Runtime started", &[("pid", (*pid).into())]);
                self.watch_attention();
            }
            RuntimeEvent::Said(said) => self.said(said),
            RuntimeEvent::Exited { code, next, .. } => {
                self.watching
                    .lock()
                    .unwrap_or_else(|held| held.into_inner())
                    .take();
                // Nothing it was doing goes on without it; a new one says again.
                self.attention.stopped();
                let said = code.map_or(Field::from("none"), Field::from);
                if self.quitting.load(Ordering::Relaxed) {
                    self.log.info("Runtime exited", &[("code", said)]);
                } else {
                    self.log.error("Runtime exited", &[("code", said)]);
                }
                if *next == AfterExit::GiveUp {
                    // The exit it gives up at is counted too.
                    let restarts = RESTARTS_PER_MINUTE + 1;
                    self.log.error(
                        "Runtime keeps stopping; quitting",
                        &[("restarts", restarts.into())],
                    );
                    self.crash_reports.keeps_stopping(restarts, *code);
                }
            }
        }
    }

    fn said(&self, said: &FromRuntime) {
        match said {
            FromRuntime::Seal { request_id, value } | FromRuntime::Open { request_id, value } => {
                match self.sealing.get() {
                    Some(sealing) => sealing.ask(
                        request_id.clone(),
                        matches!(said, FromRuntime::Seal { .. }),
                        value.clone(),
                    ),
                    // No keyring's thread: answered as a seal main couldn't make, in the runtime's own words.
                    None => {
                        if let Some(runtime) = self.runtime() {
                            runtime.post(ToRuntime::Sealed {
                                request_id: request_id.clone(),
                                sealed: Default::default(),
                            });
                        }
                    }
                }
            }
            FromRuntime::RuntimeReady => self.launch.mark("runtime-ready", None, None),
            FromRuntime::Usage { usage, usage_at } => {
                let now = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map_or(0, |since| since.as_millis() as i64);
                if *usage_at > 0 && *usage_at <= now {
                    self.usage.record(
                        usage,
                        SystemTime::UNIX_EPOCH + Duration::from_millis(*usage_at as u64),
                    );
                }
            }
            FromRuntime::Crash { crash } => self.crash_reports.from_runtime(crash),
            FromRuntime::StoreFailed { .. } | FromRuntime::ProfileInUse { .. } => {
                self.unopened.store(true, Ordering::SeqCst);
                // What stopped it goes in main's log too, so a report of it carries it. A profile in use is the
                // person's to put right, not an error.
                if let Some(failure) = store_failure_of(said) {
                    if failure.stopped == Stopped::Held {
                        self.log.info(
                            "Profile is open in another Althar or the command line",
                            &[("reason", failure.reason.into())],
                        );
                    } else if failure.stopped == Stopped::Newer {
                        self.log.info(
                            "The store is a newer Althar’s",
                            &[
                                ("reason", failure.reason.into()),
                                (
                                    "version",
                                    failure.version.unwrap_or_else(|| "unknown".into()).into(),
                                ),
                            ],
                        );
                    } else {
                        let stopped = if failure.stopped == Stopped::Moving {
                            "moving"
                        } else {
                            "copying"
                        };
                        self.log.error(
                            "Update couldn’t move the store",
                            &[
                                ("stopped", stopped.into()),
                                ("reason", failure.reason.into()),
                            ],
                        );
                    }
                }
            }
            _ => {
                self.asks.answered(said);
            }
        }
    }

    /// Hears what the runtime just started says needs the person, over a connection of the app's own, made on a
    /// thread of its own as it waits for the runtime.
    fn watch_attention(&self) {
        let Some(runtime) = self.runtime().cloned() else {
            return;
        };
        let (attention, log, quitting, watching) = (
            self.attention.clone(),
            self.log.clone(),
            self.quitting.clone(),
            self.watching.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("althar-attention-connect".into())
            .spawn(move || {
                let heard = {
                    let attention = attention.clone();
                    move |event: HeardAttention| attention.heard(&event)
                };
                let failed = {
                    let (log, quitting) = (log.clone(), quitting.clone());
                    move |reason: String| {
                        if !quitting.load(Ordering::Relaxed) {
                            log.error(
                                "Runtime attention connection failed",
                                &[("reason", reason.into())],
                            );
                        }
                    }
                };
                match crate::runtime_process::attention::watch_runtime_attention(
                    &runtime, heard, failed,
                ) {
                    Ok(watched) => {
                        *watching.lock().unwrap_or_else(|held| held.into_inner()) = Some(watched)
                    }
                    Err(error) if !quitting.load(Ordering::Relaxed) => {
                        log.error(
                            "Runtime attention connection failed",
                            &[("reason", error.to_string().into())],
                        );
                    }
                    Err(_) => {}
                }
            });
    }

    /// The first screen is drawn, or none will be: the runtime's background work and the first look for updates
    /// start.
    pub fn first_screen(&self) {
        self.launch.stage("first-screen-drawn", None, None);
    }

    /// Asks the runtime for this computer's own MCP servers or skills, waiting at most `wait`; none where it isn't
    /// there or didn't say. Blocking.
    pub fn own_tools(&self, which: OwnTools, wait: Duration) -> Option<Value> {
        let runtime = self.runtime()?;
        self.asks.ask_value(
            |request_id| match which {
                OwnTools::Servers => ToRuntime::OwnServers { request_id },
                OwnTools::Skills => ToRuntime::OwnSkills { request_id },
            },
            |message| runtime.post(message),
            wait,
        )
    }

    /// Whether the runtime that runs now said it can't serve the profile: nothing of the person's runs in it, nor will.
    pub fn unopened(&self) -> bool {
        self.unopened.load(Ordering::SeqCst)
    }

    /// Asks the runtime what Quit would stop, waiting at most `wait`; none where it isn't there or didn't say.
    pub fn ask_work(&self, wait: Duration) -> Option<Work> {
        let runtime = self.runtime()?;
        let said = self.asks.ask(
            |request_id| ToRuntime::Work { request_id },
            |message| runtime.post(message),
        );
        said.recv_timeout(wait)
            .ok()
            .and_then(|said| value_of(&said))
            .and_then(|value| work_in(&value))
    }

    /// Asks the runtime which of these owners' tasks are over, waiting at most `wait`; none where it isn't there or
    /// didn't say. Blocking.
    pub fn settled_among(&self, owners: Vec<String>, wait: Duration) -> Vec<String> {
        self.runtime()
            .and_then(|runtime| {
                self.asks.ask_value(
                    |request_id| ToRuntime::SettledAmong { request_id, owners },
                    |message| runtime.post(message),
                    wait,
                )
            })
            .and_then(|settled| serde_json::from_value(settled).ok())
            .unwrap_or_default()
    }

    /// Tells the runtime a folder the person chose, and gives the grant the window opens it by (Electron's
    /// `runtime.allowFolder`), waiting at most `wait`; none where the runtime isn't there or refused it. Blocking.
    pub fn allow_folder(&self, path: &Path, wait: Duration) -> Option<String> {
        let runtime = self.runtime()?;
        let path = path.to_str()?.to_owned();
        self.asks
            .ask_value(
                |request_id| ToRuntime::AllowFolder { request_id, path },
                |message| runtime.post(message),
                wait,
            )?
            .as_str()
            .map(str::to_owned)
    }

    /// The person changed a preference (Settings' `set`): the system, attention and the runtime follow, as main's
    /// `changed` has them.
    pub fn preference_changed(&self, key: &str, now: &AppPreferences, packaged: bool) {
        if key == "openAtLogin"
            && let Err(error) = start_at_login(now.open_at_login, packaged)
        {
            self.log.warn(
                "Opening at login wasn't told to the system",
                &[("error", error.to_string().into())],
            );
        }
        self.attention.wants(now);
        if let Some(runtime) = self.runtime() {
            if key == "showLoad" {
                runtime.post(ToRuntime::Load { on: now.show_load });
            }
            if key == "commandLine" {
                runtime.post(ToRuntime::CommandLine {
                    on: now.command_line,
                });
            }
        }
        self.attention.recount(now);
    }

    /// Quits: `stop_runtime` stops the runtime (every session stopped and recorded) while what it says as it goes is
    /// heard as quitting; then usage data and crash reports on their way get a few seconds, an update in place is
    /// installed, and main.log is written out. Blocking: called on a thread of the quit's own.
    pub fn quit(&self, stop_runtime: impl FnOnce()) {
        self.quitting.store(true, Ordering::Relaxed);
        self.online
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .take();
        self.proxy
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .take();
        stop_runtime();
        let (usage, crash_reports) = (self.usage.clone(), self.crash_reports.clone());
        let (stopped, waited) = std::sync::mpsc::channel();
        let stopping = std::thread::Builder::new()
            .name("althar-senders-stop".into())
            .spawn(move || {
                std::thread::scope(|both| {
                    both.spawn(|| usage.stop());
                    both.spawn(|| crash_reports.stop());
                });
                let _ = stopped.send(());
            });
        if stopping.is_ok() {
            let _ = waited.recv_timeout(SENDERS_WAIT);
        }
        if let Err(why) = self.updates.quitting() {
            self.log
                .error("Update not installed", &[("error", why.into())]);
        }
        self.log.info("Althar quit", &[]);
        self.log.file.flush(Duration::from_secs(1));
    }

    pub fn log(&self) -> &MainLog {
        &self.log
    }

    pub fn preferences(&self) -> &Arc<Preferences> {
        &self.preferences
    }

    pub fn launch(&self) -> &Launch {
        &self.launch
    }

    pub fn usage(&self) -> &Arc<Usage> {
        &self.usage
    }

    pub fn attention(&self) -> &Attention {
        &self.attention
    }

    pub fn updates(&self) -> &Updates {
        &self.updates
    }

    pub fn reports(&self) -> &Reports {
        &self.reports
    }

    /// Where the window's own data is: its crash dumps, Windows' `Local State`.
    pub fn window_folder(&self) -> &Path {
        &self.window
    }

    /// Whether the app is quitting.
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_what_happens_to_the_runtime_and_the_app_s_panics_and_quits_writing_it_out() {
        let dir = tempfile::tempdir().unwrap();
        // In a process of its own: the services watch the whole process's panics and crashes.
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "services::tests::runs_the_services_when_told",
                "--nocapture",
            ])
            .env("ALTHAR_TEST_SERVICES_IN", dir.path())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        let log = std::fs::read_to_string(dir.path().join("logs").join("main.log")).unwrap();
        let said = |line: &str| assert!(log.contains(line), "{line} isn't in:\n{log}");
        said("level=INFO message=\"Althar started\" version=1.2.3 native=true");
        said("level=INFO message=Startup stage=first-screen-drawn");
        said("level=ERROR message=\"Runtime exited\" code=1");
        said("level=ERROR message=\"Runtime keeps stopping; quitting\" restarts=4");
        said("level=ERROR message=\"Uncaught in the main process\" error=\"the window went (at ");
        said("level=INFO message=\"Althar quit\"");
        // The install's one id, kept for the next launch.
        let kept: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("profile").join("desktop.json")).unwrap(),
        )
        .unwrap();
        assert!(kept["usage"]["id"].is_string());
    }

    /// Runs the services, where the test above runs it.
    #[test]
    fn runs_the_services_when_told() {
        let Some(dir) = std::env::var_os("ALTHAR_TEST_SERVICES_IN").map(PathBuf::from) else {
            return;
        };
        let profile = dir.join("profile");
        let services = Services::start(ServicesOptions {
            profile: Arc::new(move || profile.clone()),
            logs: dir.join("logs"),
            window: dir.join("window"),
            version: "1.2.3".into(),
            packaged: false,
            test_hooks: false,
            started: Instant::now(),
            argv: Vec::new(),
            hooks: None,
            update_changed: None,
            online_changed: None,
        });
        // Without a runtime yet: a seal waits for none, and what it records goes nowhere.
        services.heard(&RuntimeEvent::Said(FromRuntime::Usage {
            usage: json!({ "name": "task_created" }),
            usage_at: 1,
        }));
        services.first_screen();
        // One that can't open the store says so, until another starts.
        services.heard(&RuntimeEvent::Said(FromRuntime::StoreFailed {
            stopped: "newer".into(),
            backup: None,
            reason: "newer".into(),
            version: None,
        }));
        assert!(services.unopened());
        services.heard(&RuntimeEvent::Started { launch: 2, pid: 2 });
        assert!(!services.unopened());
        services.heard(&RuntimeEvent::Exited {
            launch: 1,
            code: Some(1),
            next: AfterExit::GiveUp,
        });
        let _ = std::thread::spawn(|| panic!("the window went")).join();
        let opened = services
            .reports()
            .open(1, &json!({ "screen": "board" }), None);
        assert!(services.reports().preview(&opened.report_id).is_ok());
        services.reports().close(&opened.report_id);
        services.quit(|| {});
    }
}
