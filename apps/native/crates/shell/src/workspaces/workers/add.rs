//! A worker being added over SSH, one at a time for the whole app, as `workerSetup.ts`'s `workerSetups` runs it: it looks
//! the machine over, makes a user of its own where it logged in as root, and gets the signed release there (downloaded
//! there, or sent from here); then the release makes the worker's key, the window has its workspace sign it (`enroll`), and
//! the worker starts as its own service and is checked. Every step can run again: Try again starts over, and finds the
//! release and the key already there. Every call answers at once; the work goes on behind, on a thread of its own, and each
//! change is told to the window through `changed`.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use althar_client::elsewhere::model::{
    HostKey, Progress, SandboxAllowed, SetupWorkspace, WorkerAgent, WorkerCheck, WorkerPhase,
    WorkerProblem, WorkerReachFound, WorkerSandbox, WorkerSetup, WorkerSetupAction,
};
use althar_contract::transport::ssh::{SshTarget, ssh_arguments};
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Map, Value, json};

use super::events::agents_of;
use super::lines::{for_the_log, ssh_address_of, transfer_time};
use super::over::{CHECK, Call, ENROLL, Fail, GET, LOOK, Over, REACH, START, STEP_NAMES};
use super::sign_in::{Said, SignInAction, SignIns};
use super::system::{Interactive, WorkerLog, WorkerSystem};
use crate::workspaces::release::{HostRelease, ReleaseProblem, WorkerRelease};
use crate::workspaces::run::{Cancel, RunOptions};
use crate::workspaces::setup::steps::{Event, UnknownKey, host_of, last_words};

/// Whether the newest host release can add a worker; `fresh` asks again rather than taking the last answer.
pub type Release =
    Arc<dyn Fn(bool, &Cancel) -> Result<WorkerRelease, ReleaseProblem> + Send + Sync>;
/// What each change of the setup is told to the window by; none once it is dismissed. Called with a lock held, so it must
/// only hand the change on.
pub type Changed = Arc<dyn Fn(Option<&WorkerSetup>) + Send + Sync>;

/// The codes the sandbox's allowing can end with, which keep the check and say why.
const ALLOWED: [(&str, SandboxAllowed); 3] = [
    ("NeedsAdministrator", SandboxAllowed::NeedsAdministrator),
    ("SandboxStillFails", SandboxAllowed::SandboxStillFails),
    ("SandboxUnfixable", SandboxAllowed::SandboxUnfixable),
];

#[derive(Default)]
struct State {
    setup: Option<WorkerSetup>,
    running: Option<Cancel>,
    /// Whether the worker is added from the workspace that is here.
    here: bool,
    pending_key: Option<(String, String)>,
    found: Option<HostRelease>,
    /// Try again asks afresh whether a release can add a worker.
    again: bool,
}

struct Shared {
    over: Over,
    changed: Changed,
    release: Release,
    state: Mutex<State>,
}

/// Workers being added: at most one, for the whole app, and the sign-in of an agent on one.
#[derive(Clone)]
pub struct Workers {
    shared: Arc<Shared>,
    sign_ins: SignIns,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn base64_of(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

fn step_name(at: usize) -> String {
    STEP_NAMES
        .get(at)
        .map_or_else(|| at.to_string(), |name| (*name).to_owned())
}

/// What a run of the setup holds: the shared state, and the cancel that calls it off.
#[derive(Clone)]
struct Run {
    shared: Arc<Shared>,
    cancel: Cancel,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Changes the setup, logs a step reached, and tells the window; nothing where there is no setup.
    fn set(&self, change: impl FnOnce(&mut WorkerSetup)) {
        self.set_in(&mut self.state(), change);
    }

    fn set_in(&self, state: &mut State, change: impl FnOnce(&mut WorkerSetup)) {
        let Some(setup) = state.setup.as_mut() else {
            return;
        };
        let before = setup.at;
        change(setup);
        if setup.at != before {
            self.over.log.info(
                "Adding a worker: step",
                vec![
                    ("worker", json!(setup.name)),
                    ("step", json!(step_name(setup.at))),
                ],
            );
        }
        (self.changed)(Some(setup));
    }

    fn say(&self, line: String) {
        let mut state = self.state();
        let Some(setup) = state.setup.as_mut() else {
            return;
        };
        self.over.log.info(
            "Adding a worker",
            vec![
                ("worker", json!(setup.name)),
                ("said", json!(for_the_log(&line, 1))),
            ],
        );
        setup.log.push(line);
        let kept = setup.log.len().saturating_sub(200);
        setup.log.drain(..kept);
        (self.changed)(Some(setup));
    }

    fn setup(&self) -> Option<WorkerSetup> {
        self.state().setup.clone()
    }
}

impl Run {
    /// A change from a run that was called off is dropped: whatever replaced it speaks for the setup now.
    fn set(&self, change: impl FnOnce(&mut WorkerSetup)) {
        self.changes(|state| self.shared.set_in(state, change));
    }

    /// Does `change` where this run speaks for the setup still, which nothing takes from it meanwhile.
    fn changes(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.shared.state();
        if !self.cancel.is_cancelled() {
            change(&mut state);
        }
    }

    fn say(&self, line: String) {
        if !self.cancel.is_cancelled() {
            self.shared.say(line);
        }
    }

    fn setup(&self) -> WorkerSetup {
        self.shared.setup().unwrap_or_else(|| WorkerSetup {
            target: SshTarget::default(),
            workspace: SetupWorkspace::default(),
            name: String::new(),
            phase: WorkerPhase::Failed,
            at: 0,
            progress: None,
            host_key: None,
            problem: None,
            public_key: None,
            facts: None,
            sending: None,
            version: None,
            worker_id: None,
            agents: None,
            check: None,
            checking: None,
            reach: None,
            reaching: None,
            log: Vec::new(),
        })
    }

    fn aborted(&self) -> Result<(), Fail> {
        if self.cancel.is_cancelled() {
            Err(Fail::Aborted)
        } else {
            Ok(())
        }
    }

    fn bootstrap(
        &self,
        target: &SshTarget,
        operation: &str,
        args: &[String],
        call: Call<'_>,
    ) -> Result<super::over::Done, Fail> {
        self.shared
            .over
            .bootstrap(target, operation, args, &self.cancel, call)
    }
}

impl Workers {
    /// `changed` is told each change of the setup; `said`, each step of an agent's sign-in; `release` says whether the newest
    /// host release can add a worker.
    pub fn new(
        system: Arc<dyn WorkerSystem>,
        interactive: Arc<dyn Interactive>,
        changed: Changed,
        said: Said,
        log: Arc<dyn WorkerLog>,
        release: Release,
    ) -> Workers {
        let over = Over { system, log };
        Workers {
            sign_ins: SignIns::new(over.clone(), interactive, said),
            shared: Arc::new(Shared {
                over,
                changed,
                release,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// The setup there is.
    pub fn current(&self) -> Option<WorkerSetup> {
        self.shared.setup()
    }

    /// Starts adding a worker at this target, from the workspace that is here where `here` is true; `workspace` is the
    /// one it is added to. It refuses a target OpenSSH won't be given.
    pub fn start(
        &self,
        target: SshTarget,
        here: bool,
        workspace: SetupWorkspace,
    ) -> Result<(), String> {
        ssh_arguments(&target, None, None).map_err(|error| error.message)?;
        {
            let mut state = self.shared.state();
            if let Some(before) = state.running.take() {
                before.cancel("replaced");
            }
            state.here = here;
            state.found = None;
            let setup = WorkerSetup {
                name: host_of(&target.target).to_owned(),
                target,
                workspace,
                phase: WorkerPhase::Running,
                at: REACH,
                progress: None,
                host_key: None,
                problem: None,
                public_key: None,
                facts: None,
                sending: None,
                version: None,
                worker_id: None,
                agents: None,
                check: None,
                checking: None,
                reach: None,
                reaching: None,
                log: Vec::new(),
            };
            (self.shared.changed)(Some(&setup));
            state.setup = Some(setup);
        }
        self.begin();
        Ok(())
    }

    /// Runs work on a thread of its own, called off by whatever replaces it.
    fn go(&self, work: impl FnOnce(&Run) -> Result<(), Fail> + Send + 'static) {
        let cancel = Cancel::new();
        if let Some(before) = self.shared.state().running.replace(cancel.clone()) {
            before.cancel("replaced");
        }
        let run = Run {
            shared: self.shared.clone(),
            cancel,
        };
        std::thread::spawn(move || {
            if let Err(error) = work(&run) {
                run.stopped(error);
            }
        });
    }

    /// Begins, or begins again: the reach, the look, the release and its install, up to the worker's key.
    fn begin(&self) {
        {
            let mut state = self.shared.state();
            let Some(setup) = state.setup.as_mut() else {
                return;
            };
            setup.problem = None;
            setup.host_key = None;
            setup.phase = WorkerPhase::Running;
            setup.at = REACH;
            (self.shared.changed)(Some(setup));
        }
        self.go(|run| {
            let setup = run.setup();
            let here = run.shared.state().here;
            run.shared.over.log.info(
                "Adding a worker",
                vec![
                    ("worker", json!(setup.name)),
                    ("target", json!(ssh_address_of(&setup.target))),
                    ("here", json!(here)),
                ],
            );
            // Whether there's a release that can be a worker at all, before anything is done on the machine. Where it can't
            // be found out (GitHub unreachable), the setup goes on, and stops at the release where it must.
            let fresh = std::mem::take(&mut run.shared.state().again);
            let able = match (run.shared.release)(fresh, &run.cancel) {
                Ok(able) => Some(able),
                Err(error) => {
                    run.aborted()?;
                    run.shared.over.log.warn(
                        "Adding a worker: couldn’t find out the newest host release",
                        vec![("error", json!(error.message()))],
                    );
                    None
                }
            };
            run.aborted()?;
            if let Some(WorkerRelease::None { newest, why }) = able {
                run.shared.over.log.error(
                    "Adding a worker: no release can add one",
                    vec![("newest", json!(newest)), ("why", json!(why))],
                );
                return Err(Fail::said("NoWorkerRelease", REACH, newest));
            }
            let public_key = run.prepare()?;
            run.set(|setup| {
                setup.phase = WorkerPhase::Enroll;
                setup.at = ENROLL;
                setup.public_key = Some(public_key);
            });
            Ok(())
        });
    }

    /// What the person, or the window's workspace, does to the setup.
    pub fn act(&self, action: WorkerSetupAction) -> Result<(), String> {
        let Some(setup) = self.shared.setup() else {
            return Ok(());
        };
        let shared = &self.shared;
        match action {
            WorkerSetupAction::Trust => {
                let pending = shared.state().pending_key.clone();
                let (WorkerPhase::Trust, Some((file, line))) = (setup.phase, pending) else {
                    return Ok(());
                };
                let system = &shared.over.system;
                let kept = system.read_file(Path::new(&file)).unwrap_or_default();
                let separator = if kept.is_empty() || kept.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                // Added to its end, never written anew: one that can't be read keeps every host trusted before.
                let added = system.append_file(Path::new(&file), &format!("{separator}{line}\n"));
                if let Err(why) = added {
                    let said = words().main.app.setup.key_not_kept(&file, Some(&why));
                    self.go(move |_| Err(Fail::said("KnownHostsUnwritable", REACH, Some(said))));
                    return Ok(());
                }
                shared.say(words().main.app.worker_setup.trusted(
                    setup.host_key.as_ref().map(|key| key.fingerprint.as_str()),
                    &file,
                ));
                shared.state().pending_key = None;
                self.begin();
            }
            WorkerSetupAction::Enroll { grant } => {
                if setup.phase != WorkerPhase::Enroll {
                    return Ok(());
                }
                shared.set(|setup| {
                    setup.phase = WorkerPhase::Running;
                    setup.at = START;
                });
                self.go(move |run| run.enroll(&grant));
            }
            WorkerSetupAction::Check | WorkerSetupAction::Sandbox => {
                if setup.phase != WorkerPhase::Done || setup.checking == Some(true) {
                    return Ok(());
                }
                let sandbox = matches!(action, WorkerSetupAction::Sandbox);
                shared.set(|setup| setup.checking = Some(true));
                self.go(move |run| run.recheck(sandbox));
            }
            WorkerSetupAction::Reach { addresses } => {
                if setup.phase != WorkerPhase::Done || setup.reaching == Some(true) {
                    return Ok(());
                }
                shared.set(|setup| setup.reaching = Some(true));
                self.go(move |run| run.reach(addresses.unwrap_or_default()));
            }
            WorkerSetupAction::Again => {
                if setup.phase != WorkerPhase::Failed {
                    return Ok(());
                }
                shared.state().again = true;
                self.begin();
            }
            WorkerSetupAction::Unsigned { said } => {
                // The window's workspace refused the worker's key: its words, as the workspace said them, for the log.
                shared.over.log.error(
                    "Adding a worker: the workspace didn’t sign its key",
                    vec![
                        ("worker", json!(setup.name)),
                        ("said", json!(for_the_log(said.as_deref().unwrap_or(""), 5))),
                    ],
                );
                shared.set(|setup| {
                    setup.phase = WorkerPhase::Failed;
                    setup.problem = Some(WorkerProblem {
                        code: "WorkerNotAdded".to_owned(),
                        said,
                    });
                });
            }
            WorkerSetupAction::Stop => {
                shared.over.log.info(
                    "Adding a worker: stopped by the person",
                    vec![
                        ("worker", json!(setup.name)),
                        ("step", json!(step_name(setup.at))),
                    ],
                );
                if let Some(running) = shared.state().running.as_ref() {
                    running.cancel("stopped");
                }
                shared.set(|setup| {
                    setup.phase = WorkerPhase::Failed;
                    setup.problem = Some(WorkerProblem {
                        code: "Stopped".to_owned(),
                        said: None,
                    });
                });
            }
            WorkerSetupAction::Dismiss => {
                let mut state = shared.state();
                if let Some(running) = state.running.as_ref() {
                    running.cancel("dismissed");
                }
                state.setup = None;
                (shared.changed)(None);
            }
        }
        Ok(())
    }

    /// The worker's agents and their sign-ins, by its whole check over SSH.
    pub fn agents(
        &self,
        ssh: &str,
    ) -> Result<Vec<althar_client::elsewhere::model::CheckedAgent>, Fail> {
        self.shared.over.agents(ssh)
    }

    /// The worker's sandbox, by its check run now over SSH, as Check again runs it.
    pub fn check(&self, ssh: &str) -> Result<Option<WorkerSandbox>, Fail> {
        self.shared.over.check(ssh)
    }

    /// Whether the worker at its SSH address reaches its workspace.
    pub fn reach(
        &self,
        ssh: &str,
        worker_id: &str,
        addresses: &[String],
    ) -> Result<WorkerReachFound, Fail> {
        self.shared.over.reach_over(
            &super::lines::ssh_target_of(ssh),
            &Cancel::new(),
            worker_id,
            addresses,
        )
    }

    /// Starts an agent's sign-in on the worker at its SSH address, by `browser` or `device`.
    pub fn sign_in(&self, ssh: &str, agent: &str, way: &str) -> Result<(), String> {
        self.sign_ins.start(ssh, agent, way)
    }

    /// What the person does to the sign-in going.
    pub fn sign_in_act(&self, action: SignInAction) {
        self.sign_ins.act(action);
    }

    /// Ends the setup's work and the sign-in going.
    pub fn stop(&self) {
        if let Some(running) = self.shared.state().running.as_ref() {
            running.cancel("stopped");
        }
        self.sign_ins.stop();
    }
}

impl Run {
    /// What a run that failed comes to: a host key to trust, or the step that stopped.
    fn stopped(&self, error: Fail) {
        let shared = &self.shared;
        let Some(setup) = shared.setup() else { return };
        if self.cancel.is_cancelled() {
            return;
        }
        let (code, step, said) = match error {
            Fail::Aborted => return,
            Fail::Unknown(key) => return self.unknown(&setup, key),
            Fail::Stopped { code, step, said } => (code, step, said),
            Fail::Other(message) => ("Failed".to_owned(), setup.at, Some(message)),
        };
        shared.over.log.error(
            "Adding a worker stopped",
            vec![
                ("worker", json!(setup.name)),
                ("target", json!(ssh_address_of(&setup.target))),
                ("step", json!(step_name(step))),
                ("code", json!(code)),
                (
                    "said",
                    said.as_deref()
                        .map_or(Value::Null, |said| json!(for_the_log(said, 5))),
                ),
            ],
        );
        // NoWorkerRelease's is the newest release's version, for the window's words: no line of What it ran.
        if let Some(said) = &said
            && code != "NoWorkerRelease"
        {
            self.say(said.clone());
        }
        self.set(|setup| {
            setup.phase = WorkerPhase::Failed;
            setup.at = step;
            setup.problem = Some(WorkerProblem { code, said });
        });
    }

    fn unknown(&self, setup: &WorkerSetup, key: UnknownKey) {
        self.shared.over.log.info(
            "Adding a worker: its host key is new here",
            vec![
                ("worker", json!(setup.name)),
                ("type", json!(key.kind)),
                ("fingerprint", json!(key.fingerprint)),
            ],
        );
        self.changes(|state| {
            state.pending_key = Some((key.file, key.line));
            self.shared.set_in(state, |setup| {
                setup.phase = WorkerPhase::Trust;
                setup.host_key = Some(HostKey {
                    host: key.host,
                    kind: key.kind,
                    fingerprint: key.fingerprint,
                });
            });
        });
    }

    /// Looks the machine over and gets it the release: up to its key, ready for the workspace to sign.
    fn prepare(&self) -> Result<String, Fail> {
        let over = &self.shared.over;
        let said = &words().main.app.worker_setup;
        let mut target = self.setup().target;
        self.say(format!("$ ssh {}", target.target));
        let mut reached = |one: &Event| {
            if one.is("reach", "done") {
                self.set(|setup| setup.at = LOOK);
            }
        };
        let probed = self.bootstrap(
            &target,
            "probe",
            &["1".to_owned()],
            Call {
                verbose: true,
                event: Some(&mut reached),
                ..Call::default()
            },
        )?;
        let look = probed
            .events
            .iter()
            .find(|one| one.is("look", "done"))
            .ok_or_else(|| Fail::stopped("Unreachable", REACH))?;
        let arch = look.str("arch").unwrap_or("x64").to_owned();
        self.set(|setup| setup.at = LOOK);
        let free = look.0.get("freeKiB").and_then(Value::as_f64).unwrap_or(0.0);
        let facts = said.facts(&arch, (free / 1_048_576.0).round());
        self.set(|setup| setup.facts = Some(facts.clone()));
        self.say(facts);
        // A regular login without lingering would stop the worker as this login ends: turned on here where it may be, else
        // the line for the machine's administrator, before anything is installed. A root login makes a user that lingers.
        if !look.flag("root") && !look.flag("linger") {
            let lingers = self.bootstrap(&target, "worker-linger", &[], Call::default())?;
            if !lingers.events.iter().any(|one| {
                one.is("look", "done") && one.0.get("linger") == Some(&Value::Bool(true))
            }) {
                return Err(Fail::stopped("LingerOff", LOOK));
            }
            self.say("loginctl enable-linger: on".to_owned());
        }
        if look.flag("root") {
            // As a workspace is, a worker runs as a user of its own, reached with the key that logged in.
            let key = over.accepted_key(&target, &probed.ran.stderr, &self.cancel)?;
            self.say(said.make_user.to_owned());
            let made = self.bootstrap(&target, "root-login", &[key], Call::default())?;
            if made
                .events
                .iter()
                .any(|one| one.is("setup", "done") && one.flag("sandboxRule"))
            {
                self.say(said.sandbox_rule.to_owned());
            }
            target = SshTarget {
                target: format!("althar@{}", host_of(&target.target)),
                ..target
            };
            let own = target.clone();
            self.set(|setup| setup.target = own);
            self.say(format!("$ ssh {}", target.target));
        }
        self.set(|setup| setup.at = GET);
        let found = self.shared.state().found.clone();
        let release = match found {
            Some(found) => found,
            None => match over.system.release(&arch, &self.cancel) {
                Ok(found) => {
                    self.shared.state().found = Some(found.clone());
                    found
                }
                Err(error) => {
                    self.aborted()?;
                    over.log.warn(
                        "Adding a worker: no release to install",
                        vec![("arch", json!(arch)), ("error", json!(error.message()))],
                    );
                    return Err(Fail::stopped(
                        match error {
                            ReleaseProblem::NoRelease => "NoRelease",
                            ReleaseProblem::NeedsNewerApp => "NeedsNewerApp",
                            ReleaseProblem::ReleaseRejected | ReleaseProblem::Unreachable(_) => {
                                "ReleaseRejected"
                            }
                        },
                        GET,
                    ));
                }
            },
        };
        // Downloaded on the machine, a release comes as its base where it has one: each agent's program follows with its
        // sign-in. Sent from here, it goes whole.
        let base = release.base.clone();
        self.set(|setup| {
            setup.version = Some(release.version.clone());
            setup.progress = Some(Progress {
                bytes: 0,
                total: base.as_ref().map_or(release.bytes, |base| base.bytes),
            });
        });
        let signed = [
            release.sha256.clone(),
            release.bytes.to_string(),
            release.unpacked_bytes.to_string(),
        ];
        let trust = [
            base64_of(&release.envelope),
            base64_of(release.key.as_bytes()),
        ];
        let install = |method: &str, source: &str| -> Result<String, Fail> {
            let download = method == "download";
            let asked = match (&base, download) {
                (Some(base), true) => [
                    base.sha256.clone(),
                    base.bytes.to_string(),
                    base.unpacked_bytes.to_string(),
                ],
                _ => signed.clone(),
            };
            let total = match (&base, download) {
                (Some(base), true) => base.bytes,
                _ => release.bytes,
            };
            let mut progress = |one: &Event| {
                if one.step() == "get" {
                    let numbers = (
                        one.0.get("bytes").and_then(Value::as_f64),
                        one.0.get("totalBytes").and_then(Value::as_f64),
                    );
                    if let (Some(bytes), Some(total)) = numbers {
                        self.set(|setup| {
                            setup.progress = Some(Progress {
                                bytes: bytes as u64,
                                total: total as u64,
                            });
                        });
                    }
                }
            };
            let stopped = || Fail::stopped("CannotDownload", GET);
            let args: Vec<String> = [method.to_owned()]
                .into_iter()
                .chain(asked)
                .chain([source.to_owned()])
                .chain(trust.clone())
                .collect();
            let ran = self.bootstrap(
                &target,
                "worker-install",
                &args,
                Call {
                    timeout: transfer_time(total),
                    // Still downloading at its deadline: sent from here instead.
                    late: download.then_some(&stopped as &dyn Fn() -> Fail),
                    event: Some(&mut progress),
                    ..Call::default()
                },
            )?;
            let key = ran.events.iter().find(|one| one.is("key", "done"));
            let Some(public_key) = key.and_then(|key| key.str("publicKey")) else {
                return Err(Fail::stopped("NoWorker", GET));
            };
            self.say(said.checked(&release.version));
            Ok(public_key.to_owned())
        };
        self.say(said.downloading(&release.version));
        match install(
            "download",
            base.as_ref()
                .map_or(release.url.as_str(), |base| base.url.as_str()),
        ) {
            Err(error) if error.is_code("CannotDownload") => {}
            other => return other,
        }
        // It can't download it: sent from here instead, into a folder the machine made for it.
        self.say(said.sending(&release.version));
        self.set(|setup| setup.sending = Some(true));
        let prepared = self.bootstrap(
            &target,
            "worker-prepare-upload",
            &signed[1..],
            Call::default(),
        )?;
        let started = prepared.events.iter().find(|one| one.is("get", "started"));
        let (Some(id), Some(path)) = (
            started.and_then(|one| one.str("uploadId")),
            started.and_then(|one| one.str("uploadPath")),
        ) else {
            return Err(Fail::stopped("CannotDownload", GET));
        };
        if path.contains(['"', '\n']) {
            return Err(Fail::stopped("CannotDownload", GET));
        }
        self.send(&target, &release, path)?;
        install("upload", id)
    }

    /// The whole release, fetched here and put by sftp where the machine made room for it.
    fn send(&self, target: &SshTarget, release: &HostRelease, to: &str) -> Result<(), Fail> {
        let over = &self.shared.over;
        let scratch = over.system.scratch().map_err(Fail::Other)?;
        let sent = (|| {
            let file = scratch.join("althar.tar.gz");
            let mut progress = |bytes: u64| {
                self.set(|setup| {
                    setup.progress = Some(Progress {
                        bytes: (bytes as f64 / 2.0).round() as u64,
                        total: release.bytes,
                    });
                });
            };
            over.system
                .fetch_archive(release, &file, &mut progress, &self.cancel)
                .map_err(Fail::Other)?;
            let mut args: Vec<String> = [
                "-b",
                "-",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oConnectTimeout=20",
            ]
            .map(str::to_owned)
            .into();
            if let Some(config) = &target.config_file {
                args.extend(["-F".to_owned(), config.clone()]);
            }
            if let Some(port) = target.port {
                args.extend(["-P".to_owned(), port.to_string()]);
            }
            args.push(target.target.clone());
            let mut options = RunOptions::new(self.cancel.clone(), transfer_time(release.bytes));
            options.input = Some(format!("put \"{}\" \"{to}\"\n", file.display()));
            let ran = over
                .system
                .run(crate::workspaces::setup::Program::Sftp, &args, options);
            self.aborted()?;
            if ran.code != Some(0) {
                over.log.warn(
                    "Worker sftp upload failed",
                    vec![
                        ("target", json!(ssh_address_of(target))),
                        ("exit", json!(ran.code)),
                        ("stderr", json!(for_the_log(&ran.stderr, 20))),
                    ],
                );
                return Err(Fail::said("UploadFailed", GET, last_words(&ran.stderr)));
            }
            Ok(())
        })();
        over.system.remove_scratch(&scratch);
        sent
    }

    /// The check that ends adding it, or ran again: done, and at its step where it found the worker can't run a task yet.
    fn checked(&self, events: &[Event]) {
        let check =
            super::events::check_of(events.iter().rev().find(|one| one.is("check", "done")));
        let ready = check.as_ref().is_none_or(|check| {
            matches!(check.sandbox, WorkerSandbox::Starts { .. })
                && check
                    .agents
                    .iter()
                    .all(|agent| agent.started != Some(false))
        });
        let name = self.setup().name;
        if let Some(check) = &check {
            let sandbox = match &check.sandbox {
                WorkerSandbox::Starts { .. } => "starts".to_owned(),
                WorkerSandbox::Fails { problem, .. } => problem.clone(),
            };
            self.shared.over.log.info(
                "Adding a worker: checked",
                vec![
                    ("worker", json!(name)),
                    ("sandbox", json!(sandbox)),
                    (
                        "agents",
                        json!(
                            check
                                .agents
                                .iter()
                                .map(|agent| format!(
                                    "{}:{}",
                                    agent.id,
                                    match agent.started {
                                        None => "signed out",
                                        Some(true) => "started",
                                        Some(false) => "failed",
                                    }
                                ))
                                .collect::<Vec<_>>()
                                .join(" ")
                        ),
                    ),
                ],
            );
            if let WorkerSandbox::Fails { problem, .. } = &check.sandbox {
                self.say(words().main.app.worker_setup.sandbox(problem));
            }
        }
        self.set(|setup| {
            setup.phase = WorkerPhase::Done;
            setup.at = if ready { CHECK + 1 } else { CHECK };
            setup.checking = Some(false);
            if let Some(check) = check {
                setup.check = Some(check);
            }
        });
    }

    /// The worker enrolled with what its workspace signed, and started, and checked.
    fn enroll(&self, grant: &Value) -> Result<(), Fail> {
        // A host of any release reads the grant by the key its workspace's id had before, `homeId`.
        let mut granted = grant.as_object().cloned().unwrap_or_default();
        let workspace_id = granted.remove("workspaceId");
        let mut sent = Map::new();
        if let Some(id) = workspace_id {
            sent.insert("homeId".to_owned(), id);
        }
        sent.extend(granted);
        let grant_text = URL_SAFE_NO_PAD.encode(Value::Object(sent).to_string());
        let worker_id = grant
            .get("workerId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        self.say(words().main.app.worker_setup.signed(&worker_id));
        let setup = self.setup();
        let here = self.shared.state().here;
        let mut started_event = |one: &Event| {
            if one.is("start", "done") {
                self.set(|setup| setup.at = CHECK);
            }
        };
        let ran = self.bootstrap(
            &setup.target,
            "worker-enroll",
            &[grant_text, if here { "1" } else { "0" }.to_owned()],
            Call {
                timeout: std::time::Duration::from_secs(5 * 60),
                event: Some(&mut started_event),
                ..Call::default()
            },
        )?;
        let Some(started) = ran.events.iter().find(|one| one.is("start", "done")) else {
            return Err(Fail::stopped("NotStarted", START));
        };
        self.shared.over.log.info(
            "Adding a worker: started",
            vec![
                ("worker", json!(setup.name)),
                ("workerId", json!(worker_id)),
            ],
        );
        let agents: Vec<WorkerAgent> = agents_of(started.0.get("agents"));
        self.set(|setup| {
            setup.worker_id = Some(worker_id);
            setup.agents = Some(agents);
        });
        self.checked(&ran.events);
        Ok(())
    }

    /// The check run again, or the sandbox allowed with sudo first.
    fn recheck(&self, sandbox: bool) -> Result<(), Fail> {
        let setup = self.setup();
        let mut last: Option<Event> = None;
        self.say(if sandbox {
            words().main.app.worker_setup.sandbox_command(&setup.name)
        } else {
            words().main.app.worker_setup.checking_again(&setup.name)
        });
        let ran = {
            let mut keep = |one: &Event| {
                if one.is("check", "done") {
                    last = Some(one.clone());
                }
            };
            self.bootstrap(
                &setup.target,
                if sandbox {
                    "worker-sandbox"
                } else {
                    "worker-check"
                },
                &[],
                Call {
                    timeout: std::time::Duration::from_secs(5 * 60),
                    event: Some(&mut keep),
                    ..Call::default()
                },
            )
        };
        match ran {
            Ok(ran) => {
                self.checked(&ran.events);
                Ok(())
            }
            Err(error) => {
                // Allowing it couldn't: its check stands, with why, and the command stays for an administrator.
                let allowed = error
                    .code()
                    .and_then(|code| ALLOWED.iter().find(|(name, _)| *name == code))
                    .map(|(_, allowed)| *allowed);
                let Some(allowed) = allowed else {
                    self.set(|setup| setup.checking = Some(false));
                    return Err(error);
                };
                let found: Option<WorkerCheck> =
                    super::events::check_of(last.as_ref()).or(setup.check);
                self.set(|setup| {
                    setup.checking = Some(false);
                    if let Some(found) = found {
                        setup.check = Some(WorkerCheck {
                            allowed: Some(allowed),
                            ..found
                        });
                    }
                });
                Ok(())
            }
        }
    }

    /// Whether the worker reaches its workspace, asked now that it is added.
    fn reach(&self, addresses: Vec<String>) -> Result<(), Fail> {
        let setup = self.setup();
        self.say(words().main.app.worker_setup.checking_reach(&setup.name));
        let Some(worker_id) = setup.worker_id.clone() else {
            self.set(|setup| setup.reaching = Some(false));
            return Ok(());
        };
        match self
            .shared
            .over
            .reach_over(&setup.target, &self.cancel, &worker_id, &addresses)
        {
            Ok(found) => {
                self.set(|setup| {
                    setup.reach = Some(found);
                    setup.reaching = Some(false);
                });
                Ok(())
            }
            Err(error) => {
                self.set(|setup| setup.reaching = Some(false));
                Err(error)
            }
        }
    }
}
