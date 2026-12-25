//! Add a worker, from Settings › Computers (ADR-103, `useAddWorker.ts`): an SSH address, and the app installs the worker
//! there; once the worker has made its key, this window has its own workspace sign it (`AddWorker`) and hands what the
//! workspace gave back to the app, which starts the worker as a service. Or a one-time code, and the line that takes it
//! on a machine without SSH. Once the worker it added connects, the dialog closes onto its sheet, where its projects are
//! picked and its agents signed in. Its last step is that connection: where it hasn't come a while after the worker
//! started ([`CONNECT_GRACE`]), the app asks the worker over SSH whether it reaches its workspace, and the step fails
//! there with what it found and what to do, rather than the dialog waiting for ever. With a code, a worker that connects
//! opens its sheet the same way; where nothing has used the code in a while ([`CODE_GRACE`]), it says the ways a machine
//! reaches its workspace.
//!
//! Pressing Add shows its first step at once; the steps follow as the app says them.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};
use std::sync::LazyLock;

use althar_client::elsewhere::model::{
    CheckedAgent, SandboxAllowed, SetupWorkspace, WorkerCheck, WorkerPhase,
    WorkerProblem as Stopped, WorkerReachFound, WorkerReleaseState, WorkerSandbox, WorkerSetup,
    WorkerSetupAction,
};
use althar_client::{Workspace, command_id};
use althar_contract::transport::ssh::SshTarget;
use althar_contract::{
    AddWorkerPayload, CreateWorkerCodePayload, WorkspaceWorker, WorkspaceWorkers, calls,
};
use althar_kit_setup::computers::add_worker::{
    WorkerConnect, WorkerHostKey, WorkerPhase as Phase, WorkerProgress,
};
use althar_kit_setup::computers::{
    WorkerCodeView, WorkerProblem, WorkerReachView, WorkerSetupView, WorkerUnavailable, WorkerWay,
};
use althar_words::words;
use regex::Regex;

use crate::model::{Scope, State, Task};
use crate::shared::computers::worker_host::WorkersHost;
use crate::shared::computers::worker_reach::{
    AwayFacts, Between, away_view_of, code_waited_of, host_of, joined_view_of, reach_view_of,
    reaches, unconnected_view_of,
};

/// How long after its check a worker has to connect before it is asked why not: its first round of addresses, and some.
pub const CONNECT_GRACE: u64 = 10_000;
/// Asked and reaching its workspace, how long before it is asked again, where it still hasn't connected.
pub const REACH_AGAIN: u64 = 20_000;
/// Found reaching its workspace, how long it has to connect before the step fails saying it hasn't: its workspace takes
/// its certificate there, so only its own service keeps it from connecting.
pub const CONNECT_DEADLINE: u64 = 60_000;
/// How long a code waits unused before the dialog says the ways a machine reaches its workspace.
pub const CODE_GRACE: u64 = 60_000;
/// The steps of a setup, up to its check: one at the last of them passed it, and only its connection is left.
const CHECKED: usize = 6;
/// How often how long a code still works is looked at: a quarter-minute is close enough.
const CODE_TICK: u64 = 15_000;

/// Where no release can add a worker, in words: for both ways, before anything is pressed.
pub fn unavailable_of(release: Option<&WorkerReleaseState>) -> Option<WorkerUnavailable> {
    let t = words().app.settings.add_worker;
    match release {
        Some(WorkerReleaseState::None { newest }) => Some(WorkerUnavailable {
            title: t.no_release.to_owned(),
            body: Some(t.newest(newest.as_deref())),
        }),
        _ => None,
    }
}

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^((?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*@)?(?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*|\[[a-fA-F0-9:]+\]))(?::([0-9]{1,5}))?$",
    )
    .expect("the address's own pattern")
});

/// An address as the person types it: `user@host`, `host`, or with `:port`.
pub fn ssh_target_of(address: &str) -> Option<SshTarget> {
    let value = address.trim();
    let value = value
        .strip_prefix("ssh")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map_or(value, str::trim_start);
    let found = ADDRESS.captures(value)?;
    let port = match found.get(2) {
        None => None,
        Some(port) => Some(
            port.as_str()
                .parse::<u16>()
                .ok()
                .filter(|port| *port >= 1)?,
        ),
    };
    Some(SshTarget {
        target: found[1].to_owned(),
        port,
        ..SshTarget::default()
    })
}

fn address_of(target: &SshTarget) -> String {
    match target.port {
        None => target.target.clone(),
        Some(port) => format!("{}:{port}", target.target),
    }
}

fn problem(
    title: impl Into<String>,
    body: Option<String>,
    command: Option<String>,
    retry: bool,
) -> WorkerProblem {
    WorkerProblem {
        title: title.into(),
        body,
        command,
        retry,
    }
}

/// Where it stopped, in words: what happened, what to do, and whether trying again can help.
pub fn problem_of(code: &str, setup: &WorkerSetup, said: Option<&str>) -> WorkerProblem {
    let t = words().app.settings.add_worker;
    let name = setup.name.as_str();
    let says = |body: &'static str| Some(body.to_owned());
    match code {
        "AuthFailed" => problem(
            t.auth_failed.title(name),
            says(t.auth_failed.body),
            Some(format!("ssh {}", setup.target.target)),
            true,
        ),
        "Unreachable" => problem(
            t.unreachable.title(name),
            says(t.unreachable.body),
            None,
            true,
        ),
        "HostKeyChanged" => problem(
            t.host_key_changed.title(name),
            says(t.host_key_changed.body),
            Some(format!("ssh-keygen -R {name}")),
            true,
        ),
        "UnsupportedOS" | "UnsupportedArchitecture" => problem(t.unsupported, None, None, false),
        "NoSystemd" | "NoUserManager" => problem(t.no_systemd, None, None, false),
        "NotEnoughDisk" => problem(
            t.not_enough_disk.title(name),
            says(t.not_enough_disk.body),
            None,
            true,
        ),
        // Found out as it starts, with the newest release's version; or the release it was given has no worker in it.
        "NoWorkerRelease" => problem(t.no_release, Some(t.newest(said)), None, true),
        "NoWorker" => problem(
            t.no_release,
            (setup.version.as_deref()).map(|version| t.newest(Some(version))),
            None,
            true,
        ),
        "NoRelease" => problem(
            t.no_release_to_install.title,
            says(t.no_release_to_install.body),
            None,
            false,
        ),
        "ReleaseRejected" => problem(t.rejected.title, says(t.rejected.body), None, true),
        "CannotDownload" | "UploadFailed" => problem(t.not_downloaded(name), None, None, true),
        "AccountConflict" => problem(
            t.account_conflict.title(name),
            says(t.account_conflict.body),
            None,
            false,
        ),
        "LingerOff" => problem(
            t.linger_off.title(name),
            says(t.linger_off.body),
            said.map(str::to_owned),
            true,
        ),
        "NoPublicKey" => problem(
            t.no_public_key.title,
            says(t.no_public_key.body),
            None,
            true,
        ),
        "WorkerNotAdded" => problem(said.unwrap_or(t.not_signed), None, None, true),
        "Stopped" => problem(t.stopped, None, None, true),
        // What it said goes to Althar's log (main.log), not here: a short line only.
        _ => problem(t.stopped_adding, None, None, true),
    }
}

/// What a worker's check found, in a line, where nothing stops a task there.
pub fn checked_line(check: &WorkerCheck) -> String {
    let t = words().app.settings.add_worker;
    let started: Vec<&str> = (check.agents.iter())
        .filter(|agent| agent.started == Some(true))
        .map(|agent| agent.name.as_str())
        .collect();
    if started.is_empty() {
        t.sandbox_starts.to_owned()
    } else {
        t.sandbox_starts_and(&started)
    }
}

/// What a worker's check found that stops a task there, in words: its sandbox, which a task's agent can't run without,
/// and what lets it; or an agent that couldn't start, with its words. None where nothing does.
pub fn check_problem(check: &WorkerCheck, name: &str) -> Option<WorkerProblem> {
    let t = words().app.settings.add_worker;
    if let WorkerSandbox::Fails {
        problem: found,
        fix,
        ..
    } = &check.sandbox
    {
        let body = |body: &str| Some(body.to_owned());
        return Some(match found.as_str() {
            "NoUserNamespaces" => problem(
                t.sandbox_cant_start(name),
                body(match (check.allowed, fix) {
                    (Some(SandboxAllowed::NeedsAdministrator), _) => t.needs_administrator,
                    (Some(SandboxAllowed::SandboxStillFails), _) => t.still_fails,
                    (_, None) => t.namespaces_off,
                    (_, Some(_)) => t.allow_namespaces,
                }),
                fix.clone(),
                true,
            ),
            "NoBubblewrap" | "NoSocat" => problem(
                t.sandbox_missing.title(name),
                body(t.sandbox_missing.body),
                None,
                true,
            ),
            _ => problem(t.sandbox_cant_start(name), body(t.log_says), None, true),
        });
    }
    let failed: &CheckedAgent = check
        .agents
        .iter()
        .find(|agent| agent.started == Some(false))?;
    Some(problem(
        t.agent_couldnt_start(&failed.name, name),
        failed.message.clone(),
        None,
        true,
    ))
}

/// Whether the worker a setup added passed its check, or comes from a release that doesn't check itself.
pub fn check_passed(setup: &WorkerSetup) -> bool {
    setup.phase == WorkerPhase::Done && setup.at >= CHECKED
}

/// The workspace a worker joins, as the words for its last step need it.
#[derive(Clone, Copy, Debug)]
pub struct Joins<'a> {
    pub workspace: &'a str,
    pub addresses: Option<&'a [String]>,
}

impl<'a> Joins<'a> {
    fn named(self, name: &'a str) -> Between<'a> {
        Between {
            name,
            workspace: self.workspace,
            addresses: self.addresses,
        }
    }
}

/// Its last step, once checked: waiting for it to connect, finding out why not, or what it found. One that can't reach
/// its workspace fails the step; one that reaches it connects in a moment, or, `overdue`, never did.
pub fn connect_of(setup: &WorkerSetup, joins: Joins, overdue: bool) -> Option<WorkerConnect> {
    if !check_passed(setup) {
        return None;
    }
    let t = words().app.settings.add_worker;
    let named = joins.named(&setup.name);
    let reaching = setup.reaching == Some(true);
    let says = |reach: Option<WorkerReachView>, failed: Option<String>| {
        Some(WorkerConnect {
            reaching,
            reach,
            failed,
        })
    };
    let Some(found) = &setup.reach else {
        return says(None, None);
    };
    if let WorkerReachFound::Reach { reach } = found {
        return match (reaches(reach), overdue) {
            (true, true) => says(
                Some(unconnected_view_of(named)),
                Some(t.reaches_not_connected(joins.workspace)),
            ),
            (true, false) => says(Some(reach_view_of(reach, named, false)), None),
            (false, _) => says(
                Some(reach_view_of(reach, named, false)),
                Some(t.cant_reach(joins.workspace)),
            ),
        };
    }
    let facts = AwayFacts {
        never: true,
        found: Some(found.clone()),
        ..AwayFacts::default()
    };
    says(
        Some(away_view_of(named, &facts, althar_words::clock::now())),
        Some(match found {
            WorkerReachFound::Off => t.no_ssh.to_owned(),
            WorkerReachFound::Elsewhere => t.elsewhere.to_owned(),
            _ => t.not_connected(joins.workspace),
        }),
    )
}

/// A setup as the kit's dialog draws it. `overdue`: found reaching its workspace, it hasn't connected by its deadline.
pub fn setup_view(setup: &WorkerSetup, joins: Joins, overdue: bool) -> WorkerSetupView {
    let check = setup.check.as_ref();
    WorkerSetupView {
        name: setup.name.clone(),
        address: Some(address_of(&setup.target)),
        phase: match setup.phase {
            WorkerPhase::Running => Phase::Running,
            WorkerPhase::Trust => Phase::Trust,
            WorkerPhase::Enroll => Phase::Enroll,
            WorkerPhase::Failed => Phase::Failed,
            WorkerPhase::Done => Phase::Done,
        },
        at: setup.at,
        facts: setup.facts.clone(),
        progress: setup.progress.as_ref().map(|progress| {
            let (bytes, total) = (progress.bytes as f64, progress.total as f64);
            WorkerProgress {
                fraction: if total == 0. { 0. } else { bytes / total },
                megabytes: (total / 1_048_576.).round(),
                sending: setup.sending == Some(true),
            }
        }),
        version: setup.version.clone(),
        host_key: setup.host_key.as_ref().map(|key| WorkerHostKey {
            fingerprint: key.fingerprint.clone(),
            kind: Some(key.kind.clone()),
        }),
        problem: match check.filter(|_| setup.phase == WorkerPhase::Done) {
            Some(check) => check_problem(check, &setup.name),
            None => (setup.problem.as_ref())
                .map(|stopped| problem_of(&stopped.code, setup, stopped.said.as_deref())),
        },
        checked: check.filter(|_| check_passed(setup)).map(checked_line),
        checking: setup.checking == Some(true),
        // One press over SSH: sudo, where the login may; once it couldn't, the command stays to copy.
        can_allow: check.is_some_and(|check| {
            matches!(&check.sandbox, WorkerSandbox::Fails { fix: Some(_), .. })
                && check.allowed.is_none()
        }),
        connect: connect_of(setup, joins, overdue),
    }
}

/// A one-time code the workspace made.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub code: String,
    /// When it runs out, in milliseconds since the epoch, by the workspace.
    pub expires_at: f64,
}

/// The code's way as the dialog draws it: its line, being made, or why the workspace made none. `base` is where the
/// release's files are: the line takes the script and the release from there; none while it's found out.
pub fn code_view(
    code: Option<&Code>,
    failed: Option<&str>,
    now: f64,
    base: Option<&str>,
) -> WorkerCodeView {
    if let Some(failed) = failed {
        return WorkerCodeView {
            failed: Some(failed.to_owned()),
            ..WorkerCodeView::default()
        };
    }
    WorkerCodeView {
        command: code
            .filter(|code| code.expires_at > now)
            .zip(base)
            .map(|(code, base)| {
                format!(
                    "curl -fsSL {base}/althar-worker.sh | ALTHAR_RELEASE_BASE={base} sh -s -- join '{}'",
                    code.code
                )
            }),
        ..WorkerCodeView::default()
    }
}

#[derive(Default)]
struct Inner {
    open: bool,
    way: WorkerWay,
    address: String,
    address_error: Option<String>,
    setup: Option<WorkerSetup>,
    /// The key this window's workspace was asked to sign, so each is asked once.
    enrolled: Option<String>,
    /// Found reaching its workspace, and past its deadline to connect.
    overdue: bool,
    /// The worker the dialog gave way to, so it does once.
    shown: Option<String>,
    release: Option<WorkerReleaseState>,
    release_failed: bool,
    /// Check again pressed and not yet answered: what it said before stays meanwhile.
    checking: bool,
    /// Asks for a release begun, in order: only the latest one's answer counts.
    looks: u64,
    code: Option<Code>,
    code_failed: Option<String>,
    /// A code asked again by Check again: its error stays shown until this one is answered.
    code_asking: bool,
    /// Asks for a code begun, in order: only the latest one's answer counts.
    code_asked: u64,
    /// The setup asked for last, by a number of its own: one before it that didn't start says nothing of it.
    set_up: u64,
    /// A code is being made.
    making: bool,
    /// The codes this dialog made, by their ids: the worker that joins with one of them is the one it added.
    code_ids: BTreeSet<String>,
    code_made_at: Option<u64>,
    /// The workspace's hosts as the code was made: one made before they changed sends a worker to where it isn't.
    code_hosts: Option<String>,
}

/// What the waits of an added worker's connection are for, so each starts once and ends as what it waits on moves.
#[derive(Clone, Debug, PartialEq)]
struct Waits {
    /// Asks the worker whether it reaches its workspace, after so long.
    ask: Option<u64>,
    /// Fails the step at its deadline.
    deadline: bool,
}

/// What the dialog hears of outside it, as it adds one.
pub struct Outside {
    /// The window's workspace is on this computer, so the address SSH came from reaches it.
    pub here: bool,
    /// The workspace it joins, as the window names it.
    pub workspace: String,
    /// Once the worker it added has connected.
    pub added: Box<dyn Fn(&str)>,
}

/// Adding a worker, while its dialog is open and, over SSH, after it closed.
pub struct AddWorker {
    workspace: Rc<Workspace>,
    host: Option<Rc<dyn WorkersHost>>,
    outside: Outside,
    state: State<Inner>,
    /// The workspace's workers, as last read.
    workers: RefCell<Option<Rc<WorkspaceWorkers>>>,
    waits: RefCell<Option<(Waits, Vec<Task>)>>,
    ticking: RefCell<Option<Task>>,
    scope: Scope,
    me: Weak<AddWorker>,
    _hears: Rc<dyn Fn()>,
}

fn said_or(said: String, else_: &str) -> String {
    if said.is_empty() {
        else_.to_owned()
    } else {
        said
    }
}

/// Now, in milliseconds since the epoch, as a workspace says when a code runs out.
fn epoch() -> f64 {
    althar_words::clock::now().as_millisecond() as f64
}

impl AddWorker {
    pub fn new(
        workspace: Rc<Workspace>,
        host: Option<Rc<dyn WorkersHost>>,
        outside: Outside,
        scope: &Scope,
    ) -> Rc<AddWorker> {
        let made = Rc::new_cyclic(|me: &Weak<AddWorker>| {
            let hearing = me.clone();
            let hears: Rc<dyn Fn()> = Rc::new(move || {
                if let Some(adder) = hearing.upgrade() {
                    adder.moved();
                }
            });
            AddWorker {
                state: State::new(
                    Inner {
                        way: if host.is_some() {
                            WorkerWay::Ssh
                        } else {
                            WorkerWay::Code
                        },
                        setup: host.as_ref().and_then(|host| host.setup()),
                        ..Inner::default()
                    },
                    scope,
                ),
                workspace,
                host,
                outside,
                workers: RefCell::default(),
                waits: RefCell::default(),
                ticking: RefCell::default(),
                scope: scope.clone(),
                me: me.clone(),
                _hears: hears,
            }
        });
        if let Some(host) = &made.host {
            host.hear_setup(Rc::downgrade(&made._hears));
        }
        made.follow();
        made
    }

    /// The app says the setup moved.
    fn moved(&self) {
        let setup = self.host.as_ref().and_then(|host| host.setup());
        self.state.update(|state| state.setup = setup);
        self.follow();
    }

    /// The workspace's workers were read again.
    pub fn set_workers(&self, workers: Option<Rc<WorkspaceWorkers>>) {
        *self.workers.borrow_mut() = workers;
        self.follow();
    }

    fn addresses(&self) -> Option<Vec<String>> {
        self.workers.borrow().as_ref()?.addresses.clone()
    }

    fn find(&self, which: impl Fn(&WorkspaceWorker) -> bool) -> Option<(String, bool)> {
        let workers = self.workers.borrow();
        let found = workers.as_ref()?.workers.iter().find(|one| which(one))?;
        Some((found.worker_id.clone(), found.connected))
    }

    /// The worker that joined with a code this dialog made, by the code's id as its workspace says it: never another
    /// worker added meanwhile from elsewhere.
    fn joiner(&self) -> Option<(String, bool)> {
        let ids = self.state.read(|state| {
            (state.way == WorkerWay::Code && !state.code_ids.is_empty())
                .then(|| state.code_ids.clone())
        })?;
        self.find(|one| (one.joined_with.iter().flatten()).any(|joined| ids.contains(joined)))
    }

    /// Whether the setup is of a worker this workspace adds. The app has one setup for all its workspaces, and each one's
    /// screen hears it: only the one that started it signs its key, waits for it and says where it is reached.
    fn is_own(&self, setup: &WorkerSetup) -> bool {
        setup.workspace.id == self.workspace.id
    }

    /// What follows from where it stands: its key signed, its dialog giving way to the worker's sheet, the waits for it
    /// to connect, and a code made where one is wanted.
    fn follow(&self) {
        self.enroll();
        self.give_way();
        self.wait();
        self.make_code();
    }

    /// Its key made: this window's own workspace signs it, and the app hands that to the worker. Once a key.
    fn enroll(&self) {
        let Some(host) = &self.host else {
            return;
        };
        let asked = self.state.quietly(|state| {
            let setup = state.setup.as_ref().filter(|setup| self.is_own(setup))?;
            let key = (setup.public_key.clone()).filter(|_| setup.phase == WorkerPhase::Enroll)?;
            if state.enrolled.as_ref() == Some(&key) {
                return None;
            }
            state.enrolled = Some(key.clone());
            Some((key, setup.name.clone(), address_of(&setup.target)))
        });
        let Some((public_key, name, ssh)) = asked else {
            return;
        };
        let signing = self
            .workspace
            .calls()
            .call::<calls::AddWorker>(AddWorkerPayload {
                command_id: command_id(),
                name,
                public_key,
                ssh: Some(ssh),
                extra: Default::default(),
            });
        let (host, state) = (host.clone(), self.state.clone());
        self.scope.detach(async move {
            match signing.await {
                Ok(grant) => host.act(WorkerSetupAction::Enroll {
                    grant: serde_json::to_value(grant).unwrap_or_default(),
                }),
                Err(failed) => {
                    let said = Some(failed.words()).filter(|said| !said.is_empty());
                    state.update(|state| {
                        state.enrolled = None;
                        if let Some(setup) = &mut state.setup {
                            setup.phase = WorkerPhase::Failed;
                            setup.problem = Some(Stopped {
                                code: "WorkerNotAdded".into(),
                                said: said.clone(),
                            });
                        }
                    });
                    // The app keeps it in the log and tells every window.
                    host.act(WorkerSetupAction::Unsigned { said });
                }
            }
        });
    }

    /// Started, checked and connected: the dialog gives way to its sheet. One its check stopped stays, with what to do.
    fn give_way(&self) {
        let added = self.state.read(|state| {
            let setup =
                (state.setup.as_ref()).filter(|setup| self.is_own(setup) && check_passed(setup))?;
            setup.worker_id.clone()
        });
        let connected = |id: &String| {
            self.find(|one| one.worker_id == *id)
                .is_some_and(|(_, connected)| connected)
        };
        let first = |id: &str| {
            self.state.quietly(|state| {
                let first = state.shown.as_deref() != Some(id);
                state.shown = Some(id.to_owned());
                first
            })
        };
        if let (Some(host), Some(id)) = (&self.host, added.filter(connected))
            && first(&id)
        {
            // The app says it is put away; the dialog is closed meanwhile.
            host.act(WorkerSetupAction::Dismiss);
            self.closed();
            (self.outside.added)(&id);
        }
        let open = self.state.read(|state| state.open);
        if let Some((id, true)) = self.joiner().filter(|_| open)
            && first(&id)
        {
            // Its code is used: the next dialog makes a new one.
            self.closed();
            (self.outside.added)(&id);
        }
    }

    /// Checked and not connected a while after: the worker is asked why, over SSH. Asked and reaching its workspace, it is
    /// asked again a while later where it still hasn't, and the step fails at its deadline; one found unable waits for
    /// Check again, or connects by itself.
    fn wait(&self) {
        let wanted = self.state.read(|state| {
            let setup =
                (state.setup.as_ref()).filter(|setup| self.is_own(setup) && check_passed(setup))?;
            let id = setup.worker_id.clone()?;
            let connected = self
                .find(|one| one.worker_id == id)
                .is_some_and(|(_, connected)| connected);
            if connected || self.host.is_none() || state.overdue {
                return None;
            }
            let reaching_it = matches!(
                &setup.reach,
                Some(WorkerReachFound::Reach { reach }) if reaches(reach)
            );
            let ask = match &setup.reach {
                _ if setup.reaching == Some(true) => None,
                None => Some(CONNECT_GRACE),
                Some(_) if reaching_it => Some(REACH_AGAIN),
                Some(_) => None,
            };
            Some(Waits {
                ask,
                deadline: reaching_it,
            })
        });
        let mut waits = self.waits.borrow_mut();
        let Some(wanted) = wanted else {
            *waits = None;
            return;
        };
        if waits.as_ref().is_some_and(|(on, _)| *on == wanted) {
            return;
        }
        // The deadline goes on through each time it is asked again.
        let kept = waits
            .take()
            .filter(|(on, _)| on.deadline && wanted.deadline)
            .and_then(|(_, mut tasks)| (!tasks.is_empty()).then(|| tasks.remove(0)));
        let after = |ms: u64, does: fn(&AddWorker)| {
            let (me, scope) = (self.me.clone(), self.scope.clone());
            self.scope.spawn(async move {
                scope.sleep(ms).await;
                if let Some(adder) = me.upgrade() {
                    does(&adder);
                }
            })
        };
        let mut tasks = Vec::new();
        if wanted.deadline {
            tasks.push(kept.unwrap_or_else(|| {
                after(CONNECT_DEADLINE, |adder| {
                    adder.state.update(|state| state.overdue = true);
                })
            }));
        }
        if let Some(ms) = wanted.ask {
            tasks.push(after(ms, AddWorker::reach));
        }
        *waits = Some((wanted, tasks));
    }

    fn hosts_now(&self) -> Option<String> {
        let addresses = self.addresses()?;
        let hosts: Vec<&str> = addresses.iter().map(|address| host_of(address)).collect();
        Some(hosts.join(" "))
    }

    /// The workspace's addresses changed since the code was made (another network, Tailscale): a new code gives the new
    /// ones. Joined and not connected too: run again on the machine, the new code joins it as the same worker.
    fn stale(&self) -> bool {
        let joined = self.joiner().is_some_and(|(_, connected)| connected);
        let now = self.hosts_now();
        self.state.read(|state| {
            !joined
                && state.code.is_some()
                && state.code_hosts.is_some()
                && now.is_some()
                && state.code_hosts != now
        })
    }

    /// A code, once that way is chosen, and a new one once it has expired or its addresses are the old ones.
    fn make_code(&self) {
        let stale = self.stale();
        let at = self.state.quietly(|state| {
            let over = (state.code.as_ref()).is_none_or(|code| code.expires_at <= epoch() || stale);
            let wanted = state.open
                && state.way == WorkerWay::Code
                && over
                && !state.making
                && state.code_failed.is_none();
            wanted.then(|| {
                state.making = true;
                state.code_asked += 1;
                state.code_asked
            })
        });
        if let Some(at) = at {
            self.ask_code(at);
        }
    }

    fn ask_code(&self, at: u64) {
        let making =
            self.workspace
                .calls()
                .call::<calls::CreateWorkerCode>(CreateWorkerCodePayload {
                    name: "Worker".into(),
                    extra: Default::default(),
                });
        let (me, hosts, scope) = (self.me.clone(), self.hosts_now(), self.scope.clone());
        self.scope.detach(async move {
            let made = making.await;
            let Some(adder) = me.upgrade() else {
                return;
            };
            adder.state.update(|state| {
                // Dropped with the dialog, or as the person left the code's way.
                if state.code_asked != at {
                    return;
                }
                state.making = false;
                state.code_asking = false;
                match made {
                    Ok(made) => {
                        state.code = Some(Code {
                            code: made.code,
                            expires_at: made.expires_at.get(),
                        });
                        state.code_failed = None;
                        state.code_ids.extend(made.id);
                        state.code_hosts = hosts;
                        // A code made again as one expires keeps the wait the first one started.
                        state.code_made_at.get_or_insert(scope.now());
                    }
                    Err(failed) => {
                        let t = words().app.settings.add_worker;
                        state.code_failed = Some(said_or(failed.words(), t.code_failed));
                    }
                }
            });
        });
    }

    /// Asks whether a release can add a worker: as the dialog opens, no press waiting on it, and afresh by Check again.
    fn look(&self, fresh: bool) {
        let Some(host) = &self.host else {
            self.state.update(|state| state.checking = false);
            return;
        };
        let at = self.state.quietly(|state| {
            state.looks += 1;
            state.looks
        });
        let (asked, state) = (host.release(fresh), self.state.clone());
        self.scope.detach(async move {
            let found = asked.await;
            state.update(|state| {
                if state.looks != at {
                    return;
                }
                state.checking = false;
                state.release_failed = found.is_err();
                state.release = found.ok();
            });
        });
    }

    /* ---- what the dialog does ---- */

    pub fn open(&self) {
        if self.state.read(|state| state.open) {
            return;
        }
        self.state.update(|state| state.open = true);
        self.look(false);
        self.tick();
        self.follow();
    }

    pub fn is_open(&self) -> bool {
        self.state.read(|state| state.open)
    }

    /// While the code's way shows, how long its code still works is looked at again.
    fn tick(&self) {
        let ticks = self
            .state
            .read(|state| state.open && state.way == WorkerWay::Code);
        let ticking = ticks.then(|| {
            let (me, scope) = (self.me.clone(), self.scope.clone());
            self.scope.spawn(async move {
                loop {
                    scope.sleep(CODE_TICK).await;
                    let Some(adder) = me.upgrade() else {
                        return;
                    };
                    adder.make_code();
                    scope.changed();
                }
            })
        });
        *self.ticking.borrow_mut() = ticking;
    }

    pub fn set_way(&self, way: WorkerWay) {
        self.state.update(|state| {
            state.way = way;
            state.code_failed = None;
            // A code asked and not yet answered is dropped: back on the code's way, the one asked then is the only one
            // shown.
            state.code_asked += 1;
            (state.code_asking, state.making) = (false, false);
        });
        self.tick();
        self.follow();
    }

    pub fn set_address(&self, address: &str) {
        self.state.update(|state| {
            state.address = address.to_owned();
            state.address_error = None;
        });
    }

    /// Adds a worker at the address typed: its first step shows at once, and the app's word follows.
    pub fn add(&self) {
        let Some(host) = &self.host else {
            return;
        };
        let t = words().app.settings.add_worker;
        let address = self.state.read(|state| state.address.clone());
        let wrong = |error: &str| {
            self.state
                .update(|state| state.address_error = Some(error.to_owned()));
        };
        if address.trim().is_empty() {
            return wrong(t.empty_address);
        }
        let Some(target) = ssh_target_of(&address) else {
            return wrong(t.bad_address);
        };
        let name = (target.target.rsplit('@').next())
            .unwrap_or(&target.target)
            .to_owned();
        let workspace = SetupWorkspace {
            id: self.workspace.id.clone(),
            name: self.outside.workspace.clone(),
        };
        let this = self.state.update(|state| {
            state.set_up += 1;
            state.address_error = None;
            state.enrolled = None;
            state.overdue = false;
            state.setup = Some(WorkerSetup {
                target: target.clone(),
                workspace: workspace.clone(),
                name,
                phase: WorkerPhase::Running,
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
            });
            state.set_up
        });
        let started = host.set_up(target, self.outside.here, workspace);
        let state = self.state.clone();
        self.scope.detach(async move {
            if let Err(why) = started.await {
                state.update_if(|state| {
                    let still = state.set_up == this;
                    if still {
                        state.setup = None;
                        state.address_error = Some(said_or(why, t.bad_address));
                    }
                    still
                });
            }
        });
    }

    /// Shows a press on the setup at once, then tells the app.
    fn act(&self, action: WorkerSetupAction, shows: impl FnOnce(&mut WorkerSetup)) {
        let Some(host) = &self.host else {
            return;
        };
        self.state.update(|state| {
            if let Some(setup) = &mut state.setup {
                shows(setup);
            }
        });
        host.act(action);
        self.wait();
    }

    pub fn trust(&self) {
        self.act(WorkerSetupAction::Trust, |setup| {
            setup.phase = WorkerPhase::Running;
        });
    }

    pub fn again(&self) {
        self.state.quietly(|state| state.enrolled = None);
        self.act(WorkerSetupAction::Again, |setup| {
            (setup.phase, setup.at) = (WorkerPhase::Running, 0);
        });
    }

    pub fn stop(&self) {
        self.act(WorkerSetupAction::Stop, |_| {});
    }

    /// Its check again, once added.
    pub fn check_worker(&self) {
        self.act(WorkerSetupAction::Check, |setup| {
            setup.checking = Some(true);
        });
    }

    /// Allows its sandbox, with sudo over SSH.
    pub fn allow(&self) {
        self.act(WorkerSetupAction::Sandbox, |setup| {
            setup.checking = Some(true);
        });
    }

    /// Asks the worker again whether it reaches its workspace, where it hasn't connected.
    pub fn reach(&self) {
        let own =
            (self.state).read(|state| state.setup.as_ref().is_some_and(|one| self.is_own(one)));
        let addresses = self.addresses().filter(|_| own);
        self.act(WorkerSetupAction::Reach { addresses }, |setup| {
            setup.reaching = Some(true);
        });
    }

    /// Asks afresh whether a release can, and the workspace for a code where it made none: its error and Checking…
    /// stay until it answers.
    pub fn check(&self) {
        let code = self.state.update(|state| {
            state.checking = true;
            state.code_failed.is_some().then(|| {
                state.code_asked += 1;
                state.code_asking = true;
                state.code_asked
            })
        });
        self.look(true);
        if let Some(at) = code {
            self.ask_code(at);
        }
    }

    /// The dialog is closed: a code asked and not yet answered is dropped with it.
    fn closed(&self) {
        self.state.update(|state| {
            state.open = false;
            state.code = None;
            state.code_failed = None;
            state.code_made_at = None;
            state.code_ids.clear();
            state.code_hosts = None;
            state.code_asked += 1;
            (state.code_asking, state.making) = (false, false);
        });
        self.tick();
    }

    /// Closes it; a setup that went on stays as it is, and one that ended is put away.
    pub fn close(&self) {
        let ended = self.state.quietly(|state| {
            let ended = (state.setup.as_ref()).is_some_and(|setup| {
                matches!(setup.phase, WorkerPhase::Failed | WorkerPhase::Done)
            });
            if ended {
                state.setup = None;
            }
            ended
        });
        self.closed();
        if let Some(host) = self.host.as_ref().filter(|_| ended) {
            host.act(WorkerSetupAction::Dismiss);
        }
        self.wait();
    }

    /* ---- what it shows ---- */

    pub fn way(&self) -> WorkerWay {
        self.state.read(|state| state.way)
    }

    pub fn address(&self) -> String {
        self.state.read(|state| state.address.clone())
    }

    pub fn address_error(&self) -> Option<String> {
        self.state.read(|state| state.address_error.clone())
    }

    /// This build can add one over SSH.
    pub fn ssh(&self) -> bool {
        self.host.is_some()
    }

    pub fn setup(&self) -> Option<WorkerSetupView> {
        let addresses = self.addresses();
        self.state.read(|state| {
            let setup = state.setup.as_ref()?;
            let joins = Joins {
                workspace: &setup.workspace.name,
                addresses: addresses.as_deref().filter(|_| self.is_own(setup)),
            };
            Some(setup_view(setup, joins, state.overdue))
        })
    }

    pub fn code(&self) -> Option<WorkerCodeView> {
        let (stale, joiner, addresses) = (self.stale(), self.joiner(), self.addresses());
        let t = words().app.settings.add_worker;
        self.state.read(|state| {
            if state.way != WorkerWay::Code {
                return None;
            }
            let unknown = (state.release_failed && state.release.is_none())
                .then(|| t.release_unknown.to_owned());
            let failed = state.code_failed.clone().or(unknown);
            // Outside Althar's own window, no release is asked: the line can't be given.
            let base = match &state.release {
                Some(WorkerReleaseState::Ready { base, .. }) => Some(base.as_str()),
                _ => None,
            };
            let code = state.code.as_ref().filter(|_| !stale);
            let mut view = code_view(code, failed.as_deref(), epoch(), base);
            if view.command.is_none() {
                return Some(view);
            }
            let workspace = self.outside.workspace.as_str();
            // Joined and not connected: its worker port is what's blocked. Else, a while unused: the ways back.
            view.waited = match joiner {
                Some((id, false)) => {
                    let workers = self.workers.borrow();
                    let name = (workers.iter())
                        .flat_map(|workers| &workers.workers)
                        .find(|one| one.worker_id == id)
                        .and_then(|one| one.name.as_deref())
                        .unwrap_or(t.the_machine);
                    Some(joined_view_of(Between {
                        name,
                        workspace,
                        addresses: addresses.as_deref(),
                    }))
                }
                _ => (state.code_made_at)
                    .filter(|made| self.scope.now().saturating_sub(*made) >= CODE_GRACE)
                    .map(|_| code_waited_of(workspace, addresses.as_deref().unwrap_or_default())),
            };
            Some(view)
        })
    }

    pub fn unavailable(&self) -> Option<WorkerUnavailable> {
        self.state
            .read(|state| unavailable_of(state.release.as_ref()))
    }

    pub fn checking(&self) -> bool {
        self.state.read(|state| state.checking || state.code_asking)
    }
}
