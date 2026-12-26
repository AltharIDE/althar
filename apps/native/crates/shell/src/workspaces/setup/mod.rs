//! A workspace set up over SSH, or in a WSL distro, as Electron's `apps/desktop/src/main/workspaces/setup.ts` does it:
//! the person's own OpenSSH reaches the server and pipes it `ssh.sh`, which looks the server over, takes the verified
//! release and hands it to a setup that runs there on its own, under systemd, writing where it got to. This follows that
//! setup, by asking its status, until the workspace is running. So a dropped connection, a sleeping computer or a quit
//! Althar leaves it going or resumable: each step is safe to run again, and Try again starts again from where it stopped.
//! In a WSL distro the same protocol runs through wsl.exe, as the distro's user, after `wsl.sh` has made it ready as root
//! (`wsl::wsl_setup`): there's no key to trust, Althar keeps the distro running while it works, and what a server's
//! administrator does by hand (systemd, lingering) it does itself, saying so.
//!
//! One setup at a time, for the whole app; where it got to is kept in the profile ([`kept`]), so a restart of Althar opens
//! on it. Every call answers at once; the work goes on behind, on a thread of its own, and each change is told to
//! `changed`.
//!
//! - [`steps`]: the protocol's events, how a step stops, the codes no Try again helps, what OpenSSH's words say.
//! - [`system`]: what a setup asks of the computer (programs, files, the network), as a trait a test fakes, and the computer.
//! - [`ssh`]: reaching a server with OpenSSH: its arguments, the key a first connection sees, the key a login used.
//! - [`wsl`]: the distro's own steps: its user, systemd, the manager that lingers.
//! - [`drive`]: one run of the steps, from reach to identity, with its reconnects.
//! - [`kept`]: what is saved across a restart.
//! - [`testing`]: a fake computer for the tests of a setup, shared by the two test files that run it.
//!
//! Not as in the TS: a call that waited on a promise (`state`, `act`, `stop`) blocks, and the shell calls it on a thread of
//! its own, never the window's; `changed` is called with the setup's lock held, so it must only hand the change on, never
//! call back in. An `AbortController` is a [`Cancel`]. Where the TS has a step's thrown error this has [`steps::Fail`].
//! The Electron parts around it (the IPC channels that carry its calls to the window) aren't here: the shell's own
//! window calls this directly. The last three tests of `workspaceSetup.test.ts` test the release (`workspaces::release`).

pub mod drive;
pub mod kept;
pub mod ssh;
pub mod steps;
pub mod system;
pub mod testing;
pub mod wsl;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use althar_client::elsewhere::model::{SetupAction, SetupPhase, SetupTarget, WorkspaceSetup};
use althar_contract::transport::ssh::{SshTarget, ssh_arguments};
use althar_contract::transport::wsl::{WslTarget, is_wsl_target};
use althar_words::words;

pub use steps::{is_final, logged_in_with};
pub use system::{NativeSetup, Program, SetupSystem};

use super::run::Cancel;

/// The key a run stopped on, for the person to trust: theirs to answer for that run only.
struct PendingKey {
    file: String,
    line: String,
    run: u64,
    cancel: Cancel,
}

#[derive(Default)]
struct State {
    setup: Option<WorkspaceSetup>,
    /// The run going, by its number, and how to call it off.
    running: Option<(u64, Cancel)>,
    runs: u64,
    /// The person asked for systemd in the distro: the next run turns it on and starts the distro again first.
    systemd_wanted: bool,
    pending_key: Option<PendingKey>,
    /// What the file holds, or will once its writes are done.
    saved: String,
}

type Changed = Box<dyn Fn(Option<&WorkspaceSetup>) + Send + Sync>;

/// What the runs and the calls share.
pub struct Shared {
    system: Arc<dyn SetupSystem>,
    changed: Changed,
    state: Mutex<State>,
    writes: kept::Writes,
    /// Whether what was kept has been read.
    loaded: (Mutex<bool>, Condvar),
    saved_at: PathBuf,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        locked(&self.state)
    }

    /// Told to `changed`, and kept.
    fn changed(&self, state: &mut State) {
        (self.changed)(state.setup.as_ref());
        self.persist(state);
    }

    fn persist(&self, state: &mut State) {
        let next = kept::text_of(state.setup.as_ref());
        if next == state.saved {
            return;
        }
        state.saved.clone_from(&next);
        self.writes.write(next);
    }

    fn wait_loaded(&self) {
        let (loaded, woken) = &self.loaded;
        let mut loaded = locked(loaded);
        while !*loaded {
            loaded = woken
                .wait(loaded)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Starts a run from the setup as it stands, calling the one going off.
    fn drive(self: &Arc<Shared>, state: &mut State) {
        if let Some((_, running)) = state.running.take() {
            running.cancel("replaced");
        }
        state.runs += 1;
        let cancel = Cancel::new();
        state.running = Some((state.runs, cancel.clone()));
        let turning_on = std::mem::take(&mut state.systemd_wanted);
        let run = drive::Run::new(Arc::clone(self), state.runs, cancel, turning_on);
        std::thread::spawn(move || run.go());
    }

    /// The setup running again, from where it stopped.
    fn begin(self: &Arc<Shared>, state: &mut State) {
        let Some(setup) = state.setup.as_mut() else {
            return;
        };
        setup.phase = SetupPhase::Running;
        setup.problem = None;
        setup.host_key = None;
        self.changed(state);
        self.drive(state);
    }
}

/// The setup, one for the whole app.
pub struct Setups {
    shared: Arc<Shared>,
}

impl Setups {
    /// Opens on what was kept, read on a thread of its own. `changed` is told each change, `None` once it's dismissed.
    pub fn new(
        system: Arc<dyn SetupSystem>,
        changed: impl Fn(Option<&WorkspaceSetup>) + Send + Sync + 'static,
    ) -> Setups {
        let saved_at = system.home().join("home-setup.json");
        let shared = Arc::new(Shared {
            writes: kept::Writes::new(Arc::clone(&system), saved_at.clone()),
            system,
            changed: Box::new(changed),
            state: Mutex::new(State::default()),
            loaded: (Mutex::new(false), Condvar::new()),
            saved_at,
        });
        let loading = Arc::clone(&shared);
        std::thread::spawn(move || {
            let text = loading.system.read_file(&loading.saved_at);
            {
                let mut state = loading.state();
                if let Some(text) = text
                    && state.setup.is_none()
                    && let Some(setup) = kept::setup_of(&text)
                {
                    state.saved = text;
                    state.setup = Some(setup);
                    (loading.changed)(state.setup.as_ref());
                }
            }
            let (loaded, woken) = &loading.loaded;
            *locked(loaded) = true;
            woken.notify_all();
        });
        Setups { shared }
    }

    /// The setup now, once what was kept is read and written.
    pub fn state(&self) -> Option<WorkspaceSetup> {
        self.shared.wait_loaded();
        self.shared.writes.flush();
        self.shared.state().setup.clone()
    }

    /// Sets a workspace up on this target, from the start: another under way is called off. A target OpenSSH or WSL
    /// wouldn't take is refused in its words.
    pub fn start(&self, given: SetupTarget) -> Result<(), String> {
        let target = match given {
            SetupTarget::Wsl(wsl) => {
                // Its user is found as it's set up: the distro's default, or althar made in its place.
                let distro = WslTarget {
                    distro: wsl.distro,
                    user: None,
                };
                if !self.shared.system.has_wsl() || !is_wsl_target(&distro) {
                    return Err(words().main.app.workspace_store.target.to_owned());
                }
                SetupTarget::Wsl(distro)
            }
            SetupTarget::Ssh(ssh) => {
                // It installs althar-host where it always goes, with its own profile: a launcher or profile given would
                // read another.
                let ssh = SshTarget {
                    launcher: None,
                    profile: None,
                    ..ssh
                };
                ssh_arguments(&ssh, None, None).map_err(|error| error.message)?;
                SetupTarget::Ssh(ssh)
            }
        };
        let mut state = self.shared.state();
        if let Some((_, running)) = state.running.take() {
            running.cancel("replaced");
        }
        state.pending_key = None;
        state.systemd_wanted = false;
        state.setup = Some(WorkspaceSetup {
            target,
            phase: SetupPhase::Running,
            at: 0,
            progress: None,
            upload: false,
            host_key: None,
            problem: None,
            facts: None,
            made_user: false,
            linger: None,
            systemd: None,
            version: None,
            identity: None,
            log: Vec::new(),
        });
        self.shared.changed(&mut state);
        self.shared.drive(&mut state);
        Ok(())
    }

    /// What the person does to the setup. Blocks while a host key is kept, so not on the window's thread.
    pub fn act(&self, action: SetupAction) {
        let shared = &self.shared;
        shared.wait_loaded();
        let said = &words().main.app.setup;
        let mut state = shared.state();
        let Some(setup) = state.setup.as_mut() else {
            return;
        };
        match action {
            SetupAction::Trust => {
                if setup.phase != SetupPhase::Trust {
                    return;
                }
                let Some(key) = state.pending_key.take() else {
                    return;
                };
                drop(state);
                // Kept where OpenSSH looks, then the same run goes on: unless it was stopped, called off or replaced
                // meanwhile.
                let file = PathBuf::from(&key.file);
                let existing = shared.system.read_file(&file).unwrap_or_default();
                let separator = if existing.is_empty() || existing.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                let kept = shared
                    .system
                    .append_file(&file, &format!("{separator}{}\n", key.line));
                let mut state = shared.state();
                let current = state
                    .running
                    .as_ref()
                    .is_some_and(|(run, _)| *run == key.run)
                    && !key.cancel.is_cancelled()
                    && state
                        .setup
                        .as_ref()
                        .is_some_and(|setup| setup.phase == SetupPhase::Trust);
                if !current {
                    return;
                }
                let Some(setup) = state.setup.as_mut() else {
                    return;
                };
                if let Err(why) = kept {
                    setup.phase = SetupPhase::Failed;
                    setup.problem = Some("KnownHostsUnwritable".to_owned());
                    setup.host_key = None;
                    setup.log.push(said.key_not_kept(&key.file, Some(&why)));
                    (shared.changed)(state.setup.as_ref());
                    return;
                }
                let (host, fingerprint) = setup
                    .host_key
                    .as_ref()
                    .map_or((String::new(), String::new()), |key| {
                        (key.host.clone(), key.fingerprint.clone())
                    });
                setup.log.push(said.trusted(&host, &fingerprint, &key.file));
                shared.begin(&mut state);
            }
            SetupAction::Stop => {
                if !matches!(
                    setup.phase,
                    SetupPhase::Running | SetupPhase::Reconnecting | SetupPhase::Trust
                ) {
                    return;
                }
                setup.phase = SetupPhase::Stopped;
                setup.log.push(said.stopped.to_owned());
                if let Some((_, running)) = state.running.take() {
                    running.cancel("stopped");
                }
                (shared.changed)(state.setup.as_ref());
            }
            SetupAction::Upload => {
                if setup.phase != SetupPhase::Failed
                    || setup.problem.as_deref() != Some("CannotDownload")
                {
                    return;
                }
                setup.upload = true;
                shared.begin(&mut state);
            }
            SetupAction::Systemd => {
                if setup.phase != SetupPhase::Failed || !setup.target.is_wsl() {
                    return;
                }
                if !matches!(
                    setup.problem.as_deref(),
                    Some("NoSystemd" | "SystemdPending")
                ) {
                    return;
                }
                state.systemd_wanted = true;
                shared.begin(&mut state);
            }
            SetupAction::Resume => {
                if !matches!(setup.phase, SetupPhase::Failed | SetupPhase::Stopped) {
                    return;
                }
                if setup.phase == SetupPhase::Failed
                    && is_final(&setup.target, setup.problem.as_deref())
                {
                    return;
                }
                setup.log.push(
                    if setup.phase == SetupPhase::Stopped {
                        said.resuming
                    } else {
                        said.trying_again
                    }
                    .to_owned(),
                );
                shared.begin(&mut state);
            }
            SetupAction::Dismiss => {
                if let Some((_, running)) = state.running.take() {
                    running.cancel("dismissed");
                }
                state.pending_key = None;
                state.setup = None;
                shared.changed(&mut state);
            }
        }
    }

    /// Calls the run off, as Althar quits, and waits for what was kept to be written.
    pub fn stop(&self) {
        if let Some((_, running)) = self.shared.state().running.take() {
            running.cancel("stopped");
        }
        self.shared.wait_loaded();
        self.shared.writes.flush();
    }
}
