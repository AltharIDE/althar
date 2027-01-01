//! What the runtime and the app say to each other on the control channel, and the runtime's life between its start and
//! its end (apps/desktop/src/runtime/runtime.ts): each message with the shape the TypeScript gives it, so the app can't
//! tell which of the two it started.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use althar_connectors::model::Product;
use althar_kit::background::{AfterOpen, Background, LagOptions, Opener, Scope, watch_lag};
use althar_kit::files::TaskRoot;
use althar_kit::js::slice_to;
use althar_protocol::pipe::{Client, Control, Pipe};
use althar_record::OpenError;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_place::projects::grants::GrantKind;
use althar_rt_place::secrets::Sealed;
use althar_rt_store::failures::Failure;
use althar_web::Proxies;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::agents::AppSealer;
use crate::asking::{ANSWERS, Asking};
use crate::environment::{Environment, last_opened_by};
use crate::ground::Ground;
use crate::host_answers::{ASKS, is_told_empty};
use crate::kept_failures;
use crate::runtime::{App, Runtime, StartError, UnderWay};
use crate::sealing::Sealing;
#[cfg(feature = "testing")]
use crate::testing::control::{self, TestControl};

/// How long the runtime has to stop once the app is gone: nothing else is there to end it.
pub const STOPS_WITHIN: Duration = Duration::from_secs(20);

/// How the runtime ended, for the program's exit code.
#[derive(Debug)]
pub enum Ending {
    /// Told to, or its app gone.
    Stopped,
    /// It couldn't start, for a reason the app has no screen for.
    Failed(StartError),
}

/// What the app told the runtime of itself and the person, as it last said it.
#[derive(Debug, Default)]
struct Told {
    /// The interface's language (`language`): what the runtime says itself is English until it has the words.
    locale: Option<String>,
    /// Whether the load meter is on (`load`): only then is the computer read on its own.
    load: bool,
    /// Whether the person's Althar account is on (`accounts`), where that is said before the runtime is open.
    accounts: Option<bool>,
    /// Whether the person lets the command line in (`command-line`), where that is said before the runtime is open.
    command_line: Option<bool>,
    /// The proxies its own requests go by (`proxy`), once the app has said others than it started with.
    proxies: Option<Proxies>,
}

/// Serves the app until it says to stop, or is gone, on `ground`. `began` is when the program started, for its log.
pub async fn run(environment: Environment, ground: Ground, pipe: Pipe, began: Instant) -> Ending {
    #[cfg(feature = "testing")]
    let mut ground = ground;
    let Pipe {
        mut said,
        mut clients,
        control,
    } = pipe;
    tracing::info!(
        stage = "runtime-entry",
        elapsed_ms = began.elapsed().as_millis() as u64,
        pid = std::process::id(),
        "Startup"
    );
    let without: Vec<&str> = (environment.connections.without_apps())
        .map(Product::as_str)
        .chain((environment.agents.copilot_client_id.is_none()).then_some("copilot"))
        .collect();
    if !without.is_empty() {
        let services = without.join(", ");
        tracing::info!(
            services,
            "This build has no app of Althar's at these services"
        );
    }
    // The app shows how far a slow start has come: a Flatpak's device is asked as the agents begin.
    control.post(&json!({ "type": "startup-stage", "stage": "device" }));
    control.post(&json!({ "type": "startup-stage", "stage": "data" }));
    let background = Background::new(ground.clock.clone());
    let scope = Scope::new();
    let (after_open, opener) = AfterOpen::gate();
    let sealing = Arc::<Sealing>::default();
    let asking = Asking::new(control.clone(), ground.clock.clone());
    let sealer = Arc::new(AppSealer {
        sealing: sealing.clone(),
        control: control.clone(),
    });
    let secrets = environment.profile.join("secrets");
    let app = App {
        secrets: Arc::new(Sealed::new(secrets, sealer, ground.clock.clone())),
        stderr: None,
        permit: None,
        draws: Some(Arc::new(asking.clone())),
        agents: Some(Arc::new(asking.clone())),
    };
    let mut host = Host {
        asking: asking.clone(),
        control: control.clone(),
        opener,
        sealing,
        told: Told::default(),
        worktrees: environment.worktrees.clone(),
        connectivity: ground.connectivity.clone(),
        runtime: None,
        chosen: Vec::new(),
        background: background.clone(),
        clients: scope.child(),
        #[cfg(feature = "testing")]
        testing: (ground.stand.take())
            .map(|stand| TestControl::new(stand, control.clone(), background.clone())),
        #[cfg(feature = "testing")]
        refuses: environment.specs.refuses.clone(),
    };

    let under_way = UnderWay::default();
    let ending = {
        let asks = (app, &under_way);
        let starting = Runtime::start(&environment, ground, asks, after_open, &background, &scope);
        tokio::pin!(starting);
        let mut started = false;
        loop {
            tokio::select! {
                // What the app says first, so a stop said while the store opens is heard before what came of it.
                biased;
                message = said.recv() => match message {
                    Some(message) => if host.hear(&message, &scope) == Heard::Stop { break Ending::Stopped },
                    // The pipe has ended: the app is gone.
                    None => break Ending::Stopped,
                },
                outcome = &mut starting, if !started => {
                    started = true;
                    match outcome {
                        Ok(runtime) => host.ready(runtime, &environment, &background, &scope),
                        Err(error) => match not_started(&error, &environment) {
                            // The app shows what stopped it, and says when to end: until then nothing is served.
                            Some(message) => control.post(&message),
                            None => break Ending::Failed(error),
                        },
                    }
                }
                // A connection opened before the runtime is ready waits here, its frames held by the pipe.
                Some(client) = clients.recv(), if host.runtime.is_some() => {
                    host.serve(client, &background);
                }
            }
        }
    };
    tracing::info!("Runtime stopping");
    // Nobody asks anything more of it first, then its agents stop and are recorded, then what they stood on ends; and every
    // connection ends before the store is let go of, as its last handle goes with the runtime.
    let stopping = async {
        host.clients.close().await;
        match &host.runtime {
            Some(runtime) => runtime.quit().await,
            None => under_way.quit().await,
        }
        scope.close().await;
    };
    heard_to(stopping, &mut said, (&host.sealing, &host.asking)).await;
    if let Some(runtime) = host.runtime.take() {
        #[cfg(feature = "testing")]
        if let Some(testing) = &host.testing {
            testing.down();
        }
        runtime.stop().await;
    } else if matches!(ending, Ending::Stopped) {
        // Stopped before it was ready. One that failed says no end: the next launch follows a failure.
        under_way.stop().await;
    }
    ending
}

/// Goes on to the end of `closing`, hearing what the app goes on answering meanwhile: what finishes before the runtime goes,
/// as a sign-in renewed and not kept yet, has its secret sealed by the app.
async fn heard_to(
    closing: impl Future<Output = ()>,
    said: &mut mpsc::UnboundedReceiver<Value>,
    (sealing, asking): (&Sealing, &Asking),
) {
    tokio::pin!(closing);
    let mut there = true;
    loop {
        tokio::select! {
            biased;
            () = &mut closing => return,
            message = said.recv(), if there => match message {
                Some(message) if message["type"] == "sealed" => sealing.answer(&message),
                Some(message) if is_answer(&message) => asking.answer(&message),
                Some(_) => {}
                None => {
                    there = false;
                    sealing.gone();
                }
            },
        }
    }
}

/// Whether the app answers what an agent asked of it.
fn is_answer(message: &Value) -> bool {
    let kind = message["type"].as_str();
    kind.is_some_and(|kind| ANSWERS.contains(&kind))
}

#[derive(Debug, PartialEq, Eq)]
enum Heard {
    GoesOn,
    Stop,
}

struct Host {
    control: Control,
    opener: Opener,
    /// Secrets the app is asked to seal or open, by the layers that keep them.
    sealing: Arc<Sealing>,
    /// What agents ask of it.
    asking: Asking,
    told: Told,
    /// Where new tasks' folders go, as the app says the person chose another place, or the default again (`task-root`).
    worktrees: TaskRoot,
    /// Whether the computer is online, as the app says (`online`, ADR-060).
    connectivity: Connectivity,
    runtime: Option<Arc<Runtime>>,
    /// Folders the person chose before the store was open, each by its request: allowed once it is.
    chosen: Vec<(String, String)>,
    background: Background,
    /// Where its clients are served, closed before anything else is.
    clients: Scope,
    /// The conformance harness's hold on it, where one started it.
    #[cfg(feature = "testing")]
    testing: Option<TestControl>,
    /// The file that names the calls an end-to-end spec has refused.
    #[cfg(feature = "testing")]
    refuses: Option<std::path::PathBuf>,
}

impl Host {
    fn ready(
        &mut self,
        runtime: Runtime,
        environment: &Environment,
        background: &Background,
        scope: &Scope,
    ) {
        let runtime = Arc::new(runtime);
        self.runtime = Some(runtime.clone());
        if let Some(on) = self.told.accounts.take() {
            runtime.cloud().turn(on);
        }
        if let Some(on) = self.told.command_line.take() {
            self.let_command_line_in(&runtime, on);
        }
        // As the app said while it started.
        runtime.load().meter(self.told.load);
        if let Some(proxies) = &self.told.proxies {
            runtime.follow(proxies.clone());
        }
        self.control.post(&json!({ "type": "runtime-ready" }));
        self.control
            .post(&json!({ "type": "listening", "ports": runtime.ports() }));
        for (request, path) in std::mem::take(&mut self.chosen) {
            self.allow_folder(request, path);
        }
        runtime.tells_settled(self.control.clone(), background, scope);
        runtime.tells_usage(self.control.clone(), background, scope);
        runtime.tells_workers(self.control.clone(), background, scope);
        let (failures, control) = (runtime.failures().clone(), self.control.clone());
        kept_failures::tells(failures.clone());
        background.run("Host.failures", scope, |looping| async move {
            while let Ok(failure) = looping.take(failures.told()).await {
                looping
                    .round(async { control.post(&crash(&failure)) })
                    .await;
            }
        });
        if environment.says_late {
            watch_lag(background, scope, LagOptions::default());
        }
        // What the harness asked while it started is answered from here on, after the app has heard it is ready.
        #[cfg(feature = "testing")]
        if let Some(testing) = &self.testing {
            testing.up(runtime);
        }
        tracing::info!(
            version = environment.app_version,
            pid = std::process::id(),
            "Runtime ready"
        );
    }

    fn serve(&self, client: Client, background: &Background) {
        let Some(runtime) = self.runtime.clone() else {
            return;
        };
        let Client {
            role,
            incoming,
            outgoing,
            #[cfg(feature = "testing")]
            opened_as,
        } = client;
        #[cfg(feature = "testing")]
        let (incoming, outgoing) =
            crate::testing::refusals::refusing((incoming, outgoing), self.refuses.clone());
        // Until its connection closes, as when a window reloads. Its way out goes with it, which closes the app's end.
        background.run("Host.window", &self.clients, move |_| async move {
            let identity = runtime.person(role);
            #[cfg(feature = "testing")]
            let identity = match opened_as {
                Some(opened) => match control::identity(&runtime, opened).await {
                    Ok(identity) => identity,
                    Err(why) => return tracing::warn!(why = %why, "A harness's client couldn't be registered"),
                },
                None => identity,
            };
            let ended = runtime.serve(identity, incoming, outgoing).await;
            if let althar_protocol::Ended::Broken(why) = ended {
                tracing::warn!(why, "A window's connection broke the protocol");
            }
        });
    }

    /// Takes one message of the app's. One it doesn't know, or that doesn't read, is passed over.
    #[cfg_attr(not(feature = "testing"), allow(unused_variables))]
    fn hear(&mut self, message: &Value, scope: &Scope) -> Heard {
        #[cfg(feature = "testing")]
        if (self.testing.as_ref()).is_some_and(|testing| testing.heard(message, scope)) {
            return Heard::GoesOn;
        }
        let request = message["requestId"].as_str();
        // A test has it panic, where it hosts the runtime or in background work.
        #[cfg(feature = "testing")]
        if message["type"] == "test-panic" {
            if message["in"] == "host" {
                panic!("a made-up panic");
            }
            self.background
                .fork("Test.panics", scope, async { panic!("a made-up panic") });
            return Heard::GoesOn;
        }
        let on = |key: &str| message[key].as_bool();
        match message["type"].as_str() {
            Some("shutdown") => return Heard::Stop,
            Some("first-screen") => self.opener.open(),
            Some("language") => {
                if let Some(locale) = message["locale"].as_str() {
                    self.told.locale = Some(locale.to_owned());
                }
            }
            Some("online") => {
                if let Some(online) = on("online") {
                    self.connectivity.set(online);
                }
            }
            Some("load") => {
                if let Some(on) = on("on") {
                    self.told.load = on;
                    if let Some(runtime) = &self.runtime {
                        runtime.load().meter(on);
                    }
                }
            }
            Some("accounts") => {
                if let Some(on) = on("on") {
                    match &self.runtime {
                        Some(runtime) => runtime.cloud().turn(on),
                        None => self.told.accounts = Some(on),
                    }
                }
            }
            Some("command-line") => {
                if let Some(on) = on("on") {
                    match self.runtime.clone() {
                        Some(runtime) => self.let_command_line_in(&runtime, on),
                        None => self.told.command_line = Some(on),
                    }
                }
            }
            // The computer's settings changed, as a laptop's do between the office and home.
            Some("proxy") => {
                let proxies = said_proxies(message);
                if let Some(runtime) = &self.runtime {
                    runtime.follow(proxies.clone());
                }
                self.told.proxies = Some(proxies);
            }
            // Only an absolute path, as the app checked it.
            Some("task-root") => match &message["chosen"] {
                Value::Null => self.worktrees.choose(None),
                Value::String(path) if Path::new(path).is_absolute() => {
                    self.worktrees.choose(Some(path.into()));
                }
                _ => {}
            },
            Some("sealed") => self.sealing.answer(message),
            _ if is_answer(message) => self.asking.answer(message),
            Some("allow-folder") => {
                if let (Some(request), Some(path)) = (request, message["path"].as_str()) {
                    self.allow_folder(request.to_owned(), path.to_owned());
                }
            }
            Some(kind) if ASKS.contains(&kind) => {
                if let Some(request) = request {
                    self.answer(kind, request, message);
                }
            }
            _ => {}
        }
        Heard::GoesOn
    }

    /// Opens the command line's socket, or shuts it, as the person's switch says.
    fn let_command_line_in(&self, runtime: &Arc<Runtime>, on: bool) {
        let turning = runtime.command_line().turn(on);
        // Its own opening and shutting wait for each other, the runtime's stop among them, which it isn't cut short by.
        self.background
            .finish("Host.commandLine", &self.clients, turning);
    }

    /// A folder the person chose in the app's picker, or dropped on it: its grant goes back, for the window to open it by.
    fn allow_folder(&mut self, request: String, path: String) {
        let Some(runtime) = self.runtime.clone() else {
            return self.chosen.push((request, path));
        };
        let control = self.control.clone();
        self.background
            .fork("Host.allowFolder", &self.clients, async move {
                let grants = &runtime.services().folders.grants;
                let grant = grants.allow(&path, GrantKind::Chosen).await;
                if let Err(error) = &grant {
                    tracing::warn!(%error, "A folder the person chose couldn't be allowed");
                }
                control.post(&json!({
                    "type": "folder-allowed",
                    "requestId": request,
                    "grant": grant.ok(),
                }));
            });
    }

    /// What the app asks for a report, or before it quits. Where it can't be told, the app goes on without, and says what it can
    /// itself.
    fn answer(&self, kind: &str, request: &str, asked: &Value) {
        let (kind, request) = (kind.to_owned(), request.to_owned());
        let (control, is_open) = (self.control.clone(), self.runtime.is_some());
        let told = move |answered: Result<Value, String>| {
            let mut message = json!({ "type": kind, "requestId": request });
            match answered {
                Ok(value) => message["value"] = value,
                Err(_) if is_told_empty(&kind, is_open) => message["value"] = json!([]),
                Err(error) => message["error"] = error.into(),
            }
            control.post(&message);
        };
        let Some(runtime) = self.runtime.clone() else {
            return told(Err("The store isn’t open.".to_owned()));
        };
        let asked = asked.clone();
        self.background
            .fork("Host.answer", &self.clients, async move {
                let kind = asked["type"].as_str().unwrap_or_default();
                let answered = runtime.answer(kind, &asked).await;
                told(answered.map_err(|error| error.to_string()));
            });
    }
}

/// The proxies the app found in the computer's settings, each an address or none, and the hosts that go direct (`saidIn`,
/// apps/desktop/src/runtime/parent/followProxy.ts).
fn said_proxies(message: &Value) -> Proxies {
    Proxies::of(|name| {
        let said = match name {
            "http_proxy" => "http",
            "https_proxy" => "https",
            "no_proxy" => "bypass",
            _ => return None,
        };
        message[said].as_str().map(str::to_owned)
    })
}

/// What Althar didn't expect, for the app's crash report (`handledOf`, apps/desktop/src/runtime/crashes.ts).
fn crash(failure: &Failure) -> Value {
    let mut crash = json!({
        "how": "handled",
        "name": &*failure.name,
        "message": slice_to(&failure.message, 4_000),
        "stack": "",
        "where": &*failure.place,
    });
    if let Some(agent) = &failure.agent {
        crash["agent"] = agent.as_str().into();
    }
    json!({ "type": "crash", "crash": crash })
}

/// What the app is told of a start its screens have words for; none for any other, which ends the program.
fn not_started(error: &StartError, environment: &Environment) -> Option<Value> {
    let StartError::Store(error) = error else {
        return None;
    };
    tracing::warn!(tag = error.tag(), error = %error, "The store didn't open");
    let failed = |stopped: &str, backup: Option<&std::path::Path>, reason: &str| {
        json!({
            "type": "store-failed",
            "stopped": stopped,
            "backup": backup.map(|path| path.to_string_lossy()),
            "reason": reason,
        })
    };
    match error {
        OpenError::MigrationFailed { backup, reason, .. } => {
            Some(failed("moving", backup.as_deref(), reason))
        }
        OpenError::ForeignKeyViolations { tables, backup } => {
            let reason = format!(
                "Rows in {} point at rows that aren’t there.",
                tables.join(", ")
            );
            Some(failed("moving", backup.as_deref(), &reason))
        }
        OpenError::BackupFailed { reason, .. } => Some(failed("copying", None, reason)),
        OpenError::DatabaseSchemaTooNew {
            applied, supported, ..
        } => {
            let reason =
                format!("The store is at migration {applied}, and this Althar knows {supported}");
            let mut newer = failed("newer", None, &reason);
            newer["version"] = last_opened_by(&environment.profile).into();
            Some(newer)
        }
        OpenError::DatabaseInUse { .. } => Some(json!({
            "type": "profile-in-use",
            "reason": "Another copy of Althar is using this profile.",
        })),
        OpenError::DatabaseInMaintenance { .. } | OpenError::CouldNotOpen { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use althar_protocol::pipe::pipe;

    use super::*;
    use crate::sealing::Seal;

    fn told(error: OpenError) -> Option<Value> {
        let profile = tempfile::tempdir().unwrap();
        std::fs::write(
            profile.path().join("opened-by.json"),
            r#"{"version":"2.0.1"}"#,
        )
        .unwrap();
        let environment = Environment {
            run_for: Default::default(),
            profile: profile.path().to_owned(),
            worktrees: "/w".into(),
            app_version: "0.0.0".into(),
            language: None,
            agents: Default::default(),
            connections: Default::default(),
            proxies: Default::default(),
            phones: Default::default(),
            accounts: Default::default(),
            cloud_origin: None,
            development: Default::default(),
            says_late: Default::default(),
            #[cfg(feature = "testing")]
            specs: Default::default(),
        };
        not_started(&StartError::Store(error), &environment)
    }

    #[test]
    fn says_each_failed_start_as_the_typescript_does() {
        let filename = || "/p/althar.sqlite".into();
        assert_eq!(
            told(OpenError::MigrationFailed {
                filename: filename(),
                backup: Some("/p/backups/one.sqlite".into()),
                reason: "no such table".into(),
            }),
            Some(
                json!({ "type": "store-failed", "stopped": "moving", "backup": "/p/backups/one.sqlite", "reason": "no such table" })
            )
        );
        assert_eq!(
            told(OpenError::ForeignKeyViolations {
                tables: vec!["runs".into(), "tasks".into()],
                backup: None,
            }),
            Some(
                json!({ "type": "store-failed", "stopped": "moving", "backup": null, "reason": "Rows in runs, tasks point at rows that aren’t there." })
            )
        );
        assert_eq!(
            told(OpenError::BackupFailed {
                folder: "/p/backups".into(),
                reason: "disk full".into(),
            }),
            Some(
                json!({ "type": "store-failed", "stopped": "copying", "backup": null, "reason": "disk full" })
            )
        );
        assert_eq!(
            told(OpenError::DatabaseSchemaTooNew {
                filename: filename(),
                applied: 9,
                supported: 7,
            }),
            Some(
                json!({ "type": "store-failed", "stopped": "newer", "backup": null, "reason": "The store is at migration 9, and this Althar knows 7", "version": "2.0.1" })
            )
        );
        assert_eq!(
            told(OpenError::DatabaseInUse {
                filename: filename()
            }),
            Some(
                json!({ "type": "profile-in-use", "reason": "Another copy of Althar is using this profile." })
            )
        );
        assert_eq!(
            told(OpenError::DatabaseInMaintenance {
                filename: filename()
            }),
            None
        );
    }

    #[test]
    fn reads_the_proxy_said_and_that_there_is_none() {
        let office = "http://office.test:3128";
        let said = json!({ "type": "proxy", "http": null, "https": office, "bypass": "localhost" });
        let by = |name: &str| match name {
            "https_proxy" => Some(office.to_owned()),
            "no_proxy" => Some("localhost".to_owned()),
            _ => None,
        };
        assert_eq!(said_proxies(&said), Proxies::of(by));
        let none = json!({ "type": "proxy", "http": null, "https": null, "bypass": "" });
        assert_eq!(said_proxies(&none), Proxies::none());
    }

    /// What seals a secret as the scope closes, what it said once it had its answer, and the app's ear.
    async fn finishing() -> (Scope, Arc<Sealing>, tokio::sync::oneshot::Receiver<bool>) {
        let (scope, sealing) = (Scope::new(), Arc::<Sealing>::default());
        let (reader, writer) = tokio::io::split(tokio::io::duplex(4096).0);
        let (pipe, _) = pipe(reader, writer);
        let (tell, told) = tokio::sync::oneshot::channel();
        let ask = sealing.clone();
        let background = Background::new(althar_kit::clock::SystemClock::shared());
        background.finish("seals", &scope, async move {
            let sealed = ask.ask(&pipe.control, Seal::Seal, "secret").await;
            let _ = tell.send(sealed.is_ok());
        });
        // Asked before anything closes.
        tokio::time::sleep(Duration::from_millis(50)).await;
        (scope, sealing, told)
    }

    /// An app nobody asks anything of.
    fn unasked() -> Asking {
        let (reader, writer) = tokio::io::split(tokio::io::duplex(64).0);
        let clock = althar_kit::clock::SystemClock::shared();
        Asking::new(pipe(reader, writer).0.control, clock)
    }

    #[tokio::test]
    async fn hears_what_the_app_sealed_while_it_closes() {
        let (scope, sealing, told) = finishing().await;
        let (say, mut said) = mpsc::unbounded_channel();
        let answers = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            say.send(json!({ "type": "online", "online": false }))
                .unwrap();
            say.send(json!({ "type": "sealed", "requestId": "seal-0", "value": "sealed!" }))
                .unwrap();
        };
        let asking = unasked();
        let closing = heard_to(scope.close(), &mut said, (&sealing, &asking));
        tokio::join!(closing, answers);
        assert_eq!(told.await, Ok(true));
    }

    #[tokio::test]
    async fn waits_for_no_answer_once_the_app_is_gone() {
        let (scope, sealing, told) = finishing().await;
        let (say, mut said) = mpsc::unbounded_channel::<Value>();
        drop(say);
        let asking = unasked();
        let closing = heard_to(scope.close(), &mut said, (&sealing, &asking));
        assert!(
            tokio::time::timeout(Duration::from_secs(5), closing)
                .await
                .is_ok()
        );
        assert_eq!(told.await, Ok(false));
    }
}
