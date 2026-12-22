//! Setting a workspace up (the renderer's `features/workspaces/SetUp.tsx`, its pure parts): a run of steps on a server
//! over SSH, or in a distro in WSL on this PC, as main runs it. Here: what stopped a setup in words ([`trouble_of`]),
//! how each step stands ([`SetupView::step_state`]), what each says under it, which buttons the footer offers where the
//! setup stands ([`actions`]), and the chip a setup going on with its dialog closed leaves on the window's workspaces.
//!
//! The model is GPUI-free. A body the renderer draws as a React node is a list of [`Piece`]s the view draws later: words,
//! a command in code, or a link. What the form knows (its method, its typed target, where its own check stands) is given
//! as a [`Flow`]; the hooks (`useSetup`'s state, its effects, the calls to the host) are the view model's, not here.
//!
//! Not ported here: `InstallSteps`, `InstallDone`, `LeftToDo` and `SetupChip`'s drawing (the views), and the effects of
//! `useSetup` that follow main's setup into the form.

use althar_client::elsewhere::model::{
    CheckedWorkspace, SETUP_STEPS, SetupPhase, SetupTarget, WorkspaceSetup,
};
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_words::{Part, words};

use crate::shared::words::device;

/// Setting a workspace up on a server by hand, in the workspaces docs.
pub const BY_HAND: &str = "https://althar.ai/docs/homes#setting-up";

const JOURNAL: &str = "journalctl --user -u althar-host.service -n 60";
const SSH_CONFIG: &str = "~/.ssh/config";
const PRINT_HOST_KEY: &str = "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub";
const SHUTDOWN: &str = "wsl --shutdown";

/// A piece of a body the view draws: its words, a command in code, or a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Code(String),
    Link { label: String, href: &'static str },
}

/// A body of plain words.
fn plain(text: impl Into<String>) -> Vec<Piece> {
    vec![Piece::Text(text.into())]
}

/// A sentence's parts, as pieces: its words, and the element it was given where it falls.
fn pieces(parts: Vec<Part<Piece>>) -> Vec<Piece> {
    parts
        .into_iter()
        .map(|part| match part {
            Part::Words(text) => Piece::Text(text.into_owned()),
            Part::Item(piece) => piece,
        })
        .collect()
}

/// A way round a trouble, beside Try again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Other {
    /// Send althar-host from here.
    Upload,
    /// Turn systemd on in a distro and restart it.
    Systemd,
    /// Only restart the distro, where systemd is on already.
    Restart,
    /// Choose another distro.
    Pick,
}

/// What stopped a setup: what happened, what to do about it, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    /// What happened, in a line.
    pub title: String,
    /// What to do about it.
    pub body: Vec<Piece>,
    /// A command to copy, for the server or a terminal here.
    pub command: Option<String>,
    /// Try again can help; where it can't (a server that can't run a workspace), there's none.
    pub retry: bool,
    pub other: Option<Other>,
}

/// A host as the target says it: past the user it's given with (`hostOf`).
pub fn host_of(target: &str) -> &str {
    target.rsplit('@').next().unwrap_or(target)
}

fn trouble(title: String, body: Vec<Piece>, command: Option<String>, retry: bool) -> Trouble {
    Trouble {
        title,
        body,
        command,
        retry,
        other: None,
    }
}

/// What stopped a setup, in words: what happened, what to do, and the command that does it (`troubleOf`).
pub fn trouble_of(code: &str, setup: &WorkspaceSetup) -> Trouble {
    let ssh = match &setup.target {
        SetupTarget::Wsl(wsl) => return wsl_trouble_of(code, wsl, setup.at),
        SetupTarget::Ssh(ssh) => ssh,
    };
    let target = ssh.target.as_str();
    let host = host_of(target);
    let port = ssh.port.map_or(String::new(), |port| format!(" -p {port}"));
    let this = device().this;
    let troubles = &words().app.connections.set_up.troubles;
    let ssh_in = || Some(format!("ssh{port} {target}"));
    match code {
        "AuthFailed" => trouble(
            troubles.auth_failed.title(this),
            pieces(
                troubles
                    .auth_failed
                    .body(Piece::Code(SSH_CONFIG.to_owned())),
            ),
            Some(format!("ssh-copy-id{port} {target}")),
            true,
        ),
        "Unreachable" => trouble(
            troubles.unreachable.title(host),
            plain(troubles.unreachable.body),
            ssh_in(),
            true,
        ),
        "Dropped" => trouble(
            troubles.dropped.title(host),
            plain(troubles.dropped.body),
            ssh_in(),
            true,
        ),
        "HostKeyChanged" => trouble(
            troubles.key_changed.title(host, this),
            plain(troubles.key_changed.body),
            Some(format!("ssh-keygen -R {host}")),
            true,
        ),
        "KeyScanFailed" => trouble(
            troubles.key_scan.title(host),
            plain(troubles.key_scan.body),
            ssh_in(),
            true,
        ),
        "UnsupportedOS" | "UnsupportedArchitecture" => trouble(
            troubles.unsupported.title(host),
            plain(troubles.unsupported.body),
            None,
            false,
        ),
        "NoSystemd" => trouble(
            troubles.no_systemd.title.to_owned(),
            plain(troubles.no_systemd.body),
            None,
            false,
        ),
        "NoUserManager" => trouble(
            troubles.no_user_manager.title.to_owned(),
            plain(troubles.no_user_manager.body),
            None,
            true,
        ),
        "NotEnoughDisk" | "DiskUnavailable" => trouble(
            troubles.disk.title(host),
            plain(troubles.disk.body),
            Some("df -h ~".to_owned()),
            true,
        ),
        "NoRelease" => trouble(
            troubles.no_release.title.to_owned(),
            no_release_body(),
            None,
            false,
        ),
        "CannotDownload" => Trouble {
            other: Some(Other::Upload),
            ..trouble(
                troubles.cannot_download.title(host),
                plain(troubles.cannot_download.body(this)),
                None,
                true,
            )
        },
        "UploadFailed" => trouble(
            troubles.upload_failed.title(this),
            plain(troubles.upload_failed.body(this)),
            None,
            true,
        ),
        "SignatureMismatch" | "ReleaseExtractionFailed" | "ReleaseRejected" => trouble(
            troubles.bad_release.title.to_owned(),
            plain(troubles.bad_release.body),
            None,
            true,
        ),
        "NeedsNewerApp" => trouble(
            troubles.needs_newer_app.title.to_owned(),
            plain(troubles.needs_newer_app.body),
            None,
            false,
        ),
        "KnownHostsUnwritable" => trouble(
            troubles.known_hosts.title(host),
            plain(troubles.known_hosts.body),
            ssh_in(),
            true,
        ),
        "IdentityMismatch" => trouble(
            troubles.identity.title(host),
            plain(troubles.identity.body),
            Some(JOURNAL.to_owned()),
            true,
        ),
        "LockHeld" => trouble(
            troubles.lock_held.title(host),
            plain(troubles.lock_held.body),
            None,
            true,
        ),
        "AccountConflict" => trouble(
            troubles.account_conflict.title(host),
            plain(troubles.account_conflict.body),
            None,
            false,
        ),
        "DedicatedUserRequired"
        | "AccountCreationFailed"
        | "AccountKeyFailed"
        | "AccountLingerFailed"
        | "InvalidPublicKey"
        | "NoPublicKey" => trouble(
            troubles.account.title(host),
            plain(if matches!(code, "NoPublicKey" | "InvalidPublicKey") {
                troubles.account.no_key
            } else {
                troubles.account.body
            }),
            None,
            true,
        ),
        _ => trouble(
            troubles.other.title(host, setup.at as f64),
            plain(troubles.other.body),
            Some(JOURNAL.to_owned()),
            true,
        ),
    }
}

/// With no release to install: it's said by hand, with the link to how.
fn no_release_body() -> Vec<Piece> {
    let no_release = &words().app.connections.set_up.troubles.no_release;
    pieces(no_release.body(Piece::Link {
        label: no_release.by_hand.to_owned(),
        href: BY_HAND,
    }))
}

/// A command run in the distro from a Windows terminal, as the user the workspace runs as there.
fn in_distro(target: &WslTarget, command: &str) -> String {
    let user = target
        .user
        .as_ref()
        .map_or(String::new(), |user| format!(" --user {user}"));
    format!("wsl --distribution {}{user} -- {command}", target.distro)
}

/// What stopped a setup in a distro, in words: WSL's own troubles, and a server's said of the distro, each command for a
/// Windows terminal (`wslTroubleOf`).
pub fn wsl_trouble_of(code: &str, target: &WslTarget, at: usize) -> Trouble {
    let distro = target.distro.as_str();
    let this = device().this;
    let wsl = &words().app.connections.wsl.set_up.troubles;
    let shared = &words().app.connections.set_up.troubles;
    let with = |trouble: Trouble, other: Option<Other>| Trouble { other, ..trouble };
    match code {
        "WslDistroMissing" => with(
            trouble(
                wsl.missing.title(distro),
                plain(wsl.missing.body),
                None,
                false,
            ),
            Some(Other::Pick),
        ),
        "WslNotInstalled" => trouble(
            wsl.not_installed.title(this),
            plain(wsl.not_installed.body(this)),
            Some("wsl --install".to_owned()),
            true,
        ),
        "WslWontStart" => trouble(
            wsl.wont_start.title(distro),
            plain(wsl.wont_start.body),
            Some(SHUTDOWN.to_owned()),
            true,
        ),
        "Unreachable" | "Dropped" => trouble(
            wsl.dropped.title(distro),
            plain(wsl.dropped.body),
            Some(in_distro(target, "true")),
            true,
        ),
        "NoSystemd" => with(
            trouble(
                wsl.no_systemd.title(distro),
                plain(wsl.no_systemd.body(distro)),
                None,
                false,
            ),
            Some(Other::Systemd),
        ),
        "SystemdPending" => with(
            trouble(
                wsl.systemd_pending.title(distro),
                plain(wsl.systemd_pending.body(distro)),
                Some(format!("wsl --terminate {distro}")),
                false,
            ),
            Some(Other::Restart),
        ),
        "NoUserManager" => trouble(
            wsl.no_user_manager.title(distro),
            plain(wsl.no_user_manager.body(distro)),
            Some(format!("wsl --terminate {distro}")),
            true,
        ),
        "UnsupportedOS" | "UnsupportedArchitecture" => with(
            trouble(
                wsl.unsupported.title(distro),
                plain(wsl.unsupported.body),
                None,
                false,
            ),
            Some(Other::Pick),
        ),
        "AccountConflict" => with(
            trouble(
                wsl.account_conflict.title(distro),
                plain(wsl.account_conflict.body(distro)),
                None,
                false,
            ),
            Some(Other::Pick),
        ),
        "DedicatedUserRequired" | "AccountCreationFailed" | "AccountLingerFailed" => trouble(
            wsl.account.title(distro),
            plain(wsl.account.body(distro)),
            None,
            true,
        ),
        "UploadFailed" | "CannotDownload" => trouble(
            wsl.upload_failed.title(this, distro),
            plain(wsl.upload_failed.body),
            Some(SHUTDOWN.to_owned()),
            true,
        ),
        "NotEnoughDisk" | "DiskUnavailable" => trouble(
            shared.disk.title(distro),
            plain(shared.disk.body),
            Some(in_distro(target, "df -h ~")),
            true,
        ),
        "NoRelease" => trouble(
            shared.no_release.title.to_owned(),
            no_release_body(),
            None,
            false,
        ),
        "SignatureMismatch" | "ReleaseExtractionFailed" | "ReleaseRejected" => trouble(
            shared.bad_release.title.to_owned(),
            plain(shared.bad_release.body),
            None,
            true,
        ),
        "NeedsNewerApp" => trouble(
            shared.needs_newer_app.title.to_owned(),
            plain(shared.needs_newer_app.body),
            None,
            false,
        ),
        "IdentityMismatch" => trouble(
            shared.identity.title(distro),
            plain(shared.identity.body),
            Some(in_distro(target, JOURNAL)),
            true,
        ),
        "LockHeld" => trouble(
            shared.lock_held.title(distro),
            plain(shared.lock_held.body),
            None,
            true,
        ),
        _ => trouble(
            wsl.other.title(distro, at as f64),
            plain(wsl.other.body),
            Some(in_distro(target, JOURNAL)),
            true,
        ),
    }
}

/// How a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Now,
    Later,
    Failed,
}

/// Where the form's own check of the workspace stands, which the last step reads (`flow.stage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowStage {
    Idle,
    Checking,
    Found,
    Connecting,
    Connected,
    Refused,
}

/// What the form gives a setup to go by: its method and what it holds, and where its check stands.
#[derive(Clone, Copy, Debug)]
pub struct Flow<'a> {
    /// The form is on a distro in WSL, not a server.
    pub wsl: bool,
    /// The distro picked, by its name.
    pub wsl_name: &'a str,
    /// The server as typed.
    pub ssh_target: &'a str,
    pub stage: FlowStage,
    /// What the check found, where it did.
    pub found: Option<&'a CheckedWorkspace>,
}

/// What a step carries under its progress while it's downloading or sending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepProgress {
    pub fraction: f64,
    pub paused: bool,
}

/// What shows under a failed step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Trouble(Trouble),
    /// Set up, but its identity couldn't be read yet: the line says it.
    Unread(String),
}

/// The setup as the dialog draws it, worked out of main's and the form's (`useSetup`'s returned values).
#[derive(Clone, Debug)]
pub struct SetupView {
    pub setup: Option<WorkspaceSetup>,
    /// `None`: idle, with no setup.
    pub phase: Option<SetupPhase>,
    pub at: usize,
    /// How much of what's coming over has: 0 to 1.
    pub progress: f64,
    pub megabytes: u64,
    pub problem: Option<Trouble>,
    /// What's still to do on the server once it runs.
    pub warning: Option<String>,
    pub upload: bool,
    pub log: Vec<String>,
    /// A distro by its name; a server by its host.
    pub host: String,
    pub target: String,
    pub in_wsl: bool,
    /// The user it runs as in the distro, where it's said.
    pub login: Option<String>,
    /// Logged in as root: Althar made the workspace its own user.
    pub own: bool,
    pub version: Option<String>,
    /// Set up, but the workspace its login reaches isn't the one it made.
    pub stranger: bool,
    /// Under way, where the form holds still.
    pub busy: bool,
    pub stage: FlowStage,
}

impl SetupView {
    pub fn of(setup: Option<&WorkspaceSetup>, flow: &Flow) -> SetupView {
        let phase = setup.map(|setup| setup.phase);
        let found = flow.found;
        let stranger = phase == Some(SetupPhase::Done)
            && found.is_some_and(|found| {
                setup
                    .and_then(|setup| setup.identity.as_ref())
                    .is_none_or(|identity| {
                        found.workspace_id != identity.workspace_id
                            || found.host_device_id != identity.host_device_id
                    })
            });
        let problem = setup.and_then(|setup| {
            (setup.phase == SetupPhase::Failed)
                .then(|| setup.problem.as_deref().map(|code| trouble_of(code, setup)))
                .flatten()
        });
        let in_wsl = setup.map_or(flow.wsl, |setup| setup.target.is_wsl());
        let target = match setup {
            Some(setup) => setup.target.name().to_owned(),
            None if in_wsl => flow.wsl_name.to_owned(),
            None => flow.ssh_target.trim().to_owned(),
        };
        let progress = setup
            .and_then(|setup| setup.progress)
            .filter(|progress| progress.total > 0)
            .map_or(0.0, |progress| {
                (progress.bytes as f64 / progress.total as f64).min(1.0)
            });
        let megabytes = setup
            .and_then(|setup| setup.progress)
            .map_or(0, |progress| {
                (progress.total as f64 / 1_048_576.0).round() as u64
            });
        let login = setup.and_then(|setup| match &setup.target {
            SetupTarget::Wsl(wsl) => wsl.user.clone(),
            SetupTarget::Ssh(_) => None,
        });
        SetupView {
            phase,
            at: setup.map_or(0, |setup| setup.at),
            progress,
            megabytes,
            problem,
            warning: setup.and_then(|setup| setup.linger.clone()),
            upload: setup.is_some_and(|setup| setup.upload),
            log: setup.map_or_else(Vec::new, |setup| setup.log.clone()),
            host: if in_wsl {
                target.clone()
            } else {
                host_of(&target).to_owned()
            },
            target,
            in_wsl,
            login,
            own: setup.is_some_and(|setup| setup.made_user),
            version: setup.and_then(|setup| setup.version.clone()),
            stranger,
            busy: matches!(phase, Some(SetupPhase::Running | SetupPhase::Reconnecting))
                || (phase == Some(SetupPhase::Done) && flow.stage == FlowStage::Checking),
            stage: flow.stage,
            setup: setup.cloned(),
        }
    }

    /// Set up: what is left is its identity.
    pub fn is_done(&self) -> bool {
        self.phase == Some(SetupPhase::Done)
    }

    /// How a step stands (`stepState`).
    pub fn step_state(&self, step: usize) -> StepState {
        if self.setup.is_none() {
            return StepState::Later;
        }
        let phase = self.phase;
        let last = SETUP_STEPS.len() - 1;
        if step == last {
            if phase != Some(SetupPhase::Done) {
                return match (self.at == last, phase == Some(SetupPhase::Failed)) {
                    (true, true) => StepState::Failed,
                    (true, false) => StepState::Now,
                    _ => StepState::Later,
                };
            }
            if self.stranger {
                return StepState::Failed;
            }
            return match self.stage {
                FlowStage::Found | FlowStage::Connecting | FlowStage::Connected => StepState::Done,
                FlowStage::Refused => StepState::Failed,
                FlowStage::Idle | FlowStage::Checking => StepState::Now,
            };
        }
        if step < self.at || phase == Some(SetupPhase::Done) {
            return StepState::Done;
        }
        if step > self.at {
            return StepState::Later;
        }
        match phase {
            Some(SetupPhase::Failed) => StepState::Failed,
            Some(SetupPhase::Stopped) => StepState::Later,
            _ => StepState::Now,
        }
    }

    /// The label of a step: a distro's start is named by it.
    pub fn step_label(&self, index: usize) -> Option<String> {
        let connections = &words().app.connections;
        if self.in_wsl {
            connections
                .wsl
                .set_up
                .steps(&self.target)
                .into_iter()
                .nth(index)
        } else {
            connections
                .set_up
                .steps
                .get(index)
                .map(|label| (*label).to_owned())
        }
    }

    /// What a step says of itself under its label (`detail`).
    pub fn step_detail(&self, index: usize, state: StepState) -> Option<String> {
        let text = &words().app.connections.set_up;
        let wsl = &words().app.connections.wsl.set_up;
        let this = device().this;
        let mb = self.megabytes;
        let facts = self.setup.as_ref().and_then(|setup| setup.facts.as_ref());
        match (index, state) {
            (0, StepState::Done) => {
                if self.in_wsl {
                    self.login.as_deref().map(|login| wsl.runs_as(login))
                } else {
                    Some(self.target.clone())
                }
            }
            (1, StepState::Done) => facts.map(|facts| {
                text.facts(
                    &facts.arch,
                    (facts.free_kib as f64 / 1_048_576.0).round(),
                    self.own,
                )
            }),
            (2, StepState::Now) if self.phase == Some(SetupPhase::Reconnecting) => {
                Some(text.dropped.to_owned())
            }
            (2, StepState::Now) if self.in_wsl && self.upload && mb == 0 => Some(wsl.copying(this)),
            (2, StepState::Now) if mb > 0 => {
                let done = (self.progress * mb as f64).round();
                Some(if self.upload {
                    text.sending(this, done, mb as f64)
                } else {
                    text.downloading(done, mb as f64)
                })
            }
            (2, StepState::Done) => self
                .version
                .as_deref()
                .map(|version| text.checked(version, self.upload)),
            (4, StepState::Done) => Some(if self.in_wsl {
                wsl.starts(this)
            } else {
                text.starts.to_owned()
            }),
            _ => None,
        }
    }

    /// A step's progress bar, while it's downloading or sending.
    pub fn step_progress(&self, index: usize, state: StepState) -> Option<StepProgress> {
        (index == 2 && state == StepState::Now && self.megabytes > 0).then_some(StepProgress {
            fraction: self.progress,
            paused: self.phase == Some(SetupPhase::Reconnecting),
        })
    }

    /// The step waits on the person's word for the server's key, which it shows to trust.
    pub fn asks(&self) -> bool {
        self.phase == Some(SetupPhase::Trust)
    }

    /// Under a step that's now, the key to trust, where there is one.
    pub fn shows_host_key(&self, state: StepState) -> bool {
        state == StepState::Now
            && self.asks()
            && self
                .setup
                .as_ref()
                .is_some_and(|setup| setup.host_key.is_some())
    }

    /// Under a failed step: where it stopped and what to do; on the last, a workspace that isn't the one made, or one
    /// whose identity couldn't be read.
    pub fn failure_under(&self, index: usize, state: StepState) -> Option<Failure> {
        if state != StepState::Failed {
            return None;
        }
        if let Some(problem) = &self.problem {
            return Some(Failure::Trouble(problem.clone()));
        }
        if index != SETUP_STEPS.len() - 1 || self.phase != Some(SetupPhase::Done) {
            return None;
        }
        let text = &words().app.connections.set_up;
        Some(if self.stranger {
            Failure::Trouble(Trouble {
                title: text.stranger.title(&self.target),
                body: plain(text.stranger.body),
                command: (!self.in_wsl)
                    .then(|| format!("ssh -G {} | grep -E '^(user|hostname|port) '", self.target)),
                retry: true,
                other: None,
            })
        } else {
            Failure::Unread(text.identity_unread.to_owned())
        })
    }

    /// The line for the command that prints the server's key.
    pub fn print_host_key(&self) -> Vec<Piece> {
        pieces(
            words()
                .app
                .connections
                .set_up
                .prints_key(Piece::Code(PRINT_HOST_KEY.to_owned())),
        )
    }

    /// What's still to do on the server shows from the step that starts it.
    pub fn leaves_to_do(&self) -> Option<&str> {
        self.warning.as_deref().filter(|_| self.at >= 4)
    }

    /// The note over the steps of a setup stopped partway.
    pub fn stopped_note(&self) -> Option<String> {
        (self.phase == Some(SetupPhase::Stopped))
            .then(|| words().app.connections.set_up.stopped_partway(&self.host))
    }

    /// The label the steps are listed under.
    pub fn steps_label(&self) -> String {
        words().app.connections.set_up.setting_up(&self.target)
    }

    /// Set up and found: what it is now.
    pub fn done_note(&self) -> String {
        let connections = &words().app.connections;
        if self.in_wsl {
            connections.wsl.set_up.running(
                self.version.as_deref(),
                &self.host,
                self.login.as_deref(),
            )
        } else {
            connections.set_up.running(
                self.version.as_deref(),
                &self.host,
                self.own,
                self.warning.is_none(),
            )
        }
    }
}

/// What the footer's second button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secondary {
    Cancel,
    Stop,
}

/// The dialog's buttons, by where the run stands (`installActions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actions {
    pub primary: Option<String>,
    /// The way round a trouble, beside Try again.
    pub other: Option<Other>,
    pub secondary: Secondary,
    /// The primary is waiting on what's under way.
    pub busy: bool,
}

/// Its buttons, by where the run stands: what the dialog's footer offers. `None` where no run stands.
pub fn actions(view: &SetupView) -> Option<Actions> {
    let text = &words().app.connections.set_up;
    let wsl = &words().app.connections.wsl.set_up;
    let (primary, other, secondary, busy) = match view.phase? {
        SetupPhase::Trust => (Some(text.trust.to_owned()), None, Secondary::Cancel, false),
        SetupPhase::Failed => {
            let other = view.problem.as_ref().and_then(|problem| problem.other);
            let primary = match other {
                Some(Other::Systemd) => Some(wsl.turn_on_systemd.to_owned()),
                Some(Other::Restart) => Some(wsl.restart(&view.host)),
                _ if view.problem.as_ref().is_some_and(|problem| problem.retry) => {
                    Some(text.try_again.to_owned())
                }
                _ => None,
            };
            (primary, other, Secondary::Cancel, false)
        }
        SetupPhase::Stopped => (Some(text.resume.to_owned()), None, Secondary::Cancel, false),
        SetupPhase::Running | SetupPhase::Reconnecting => (
            Some(text.in_progress.to_owned()),
            None,
            Secondary::Stop,
            true,
        ),
        SetupPhase::Done => return None,
    };
    Some(Actions {
        primary,
        other,
        secondary,
        busy,
    })
}

/// What the person's press predicts main does next, until it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Going {
    /// Try again, Resume: goes on from where it stopped.
    Resume,
    /// Send althar-host from here.
    Upload,
    /// Turn systemd on in the distro and restart it.
    Systemd,
    /// Trust the key: it's no longer asked.
    Trust,
}

/// The setup going on again, as pressed (`going`).
pub fn going(setup: &WorkspaceSetup, how: Going) -> WorkspaceSetup {
    let mut next = WorkspaceSetup {
        phase: SetupPhase::Running,
        problem: None,
        ..setup.clone()
    };
    match how {
        Going::Resume => {}
        Going::Upload => next.upload = true,
        Going::Systemd => next.systemd = Some(true),
        Going::Trust => next.host_key = None,
    }
    next
}

/// The setup stopped, as Stop shows it.
pub fn stopped(setup: &WorkspaceSetup) -> WorkspaceSetup {
    WorkspaceSetup {
        phase: SetupPhase::Stopped,
        ..setup.clone()
    }
}

/// A setup begun, as Set it up shows it before main says: on its first step, with the line it begins with.
pub fn started(target: SetupTarget) -> WorkspaceSetup {
    let first = match &target {
        SetupTarget::Wsl(wsl) => format!("$ wsl --distribution {}", wsl.distro),
        SetupTarget::Ssh(ssh) => format!("$ ssh {}", ssh.target),
    };
    WorkspaceSetup {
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
        log: vec![first],
    }
}

/// The server typed, as setup installs it: where althar-host always goes, with its own profile, so a launcher or profile
/// of the form's isn't used. `None` where nothing is typed.
pub fn typed_ssh(typed: &SshTarget) -> Option<SetupTarget> {
    (!typed.target.trim().is_empty()).then(|| {
        SetupTarget::Ssh(SshTarget {
            launcher: None,
            profile: None,
            ..typed.clone()
        })
    })
}

/// The distro picked, as its default user: setup moves it to the user it makes, where that's root.
pub fn typed_wsl(picked: Option<&str>) -> Option<SetupTarget> {
    picked.map(|distro| {
        SetupTarget::Wsl(WslTarget {
            distro: distro.to_owned(),
            user: None,
        })
    })
}

/// Another server typed, or another distro picked, since it stopped: what was done was done there, so it starts over,
/// there (`movedOn`).
pub fn moved_on(setup: Option<&WorkspaceSetup>, typed: Option<&SetupTarget>) -> bool {
    match (setup, typed) {
        (Some(setup), Some(typed)) => match (typed, &setup.target) {
            (SetupTarget::Wsl(now), SetupTarget::Wsl(then)) => now.distro != then.distro,
            _ => typed != &setup.target,
        },
        _ => false,
    }
}

/// How the chip shows its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipIcon {
    Check,
    Problem,
    Answer,
    Pause,
    Spin,
}

/// How the chip is toned: quiet, red where it stopped on a trouble, or asking where it waits for the person's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipTone {
    Quiet,
    Down,
    Ask,
}

/// A setup going on with its dialog closed, on the window's workspaces chip: where it's got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub icon: ChipIcon,
    /// Where it's got to, in words.
    pub said: String,
    pub tone: ChipTone,
    /// What it's named by on the chip.
    pub name: String,
    /// What it's called to a screen reader.
    pub label: String,
    /// What a hover says: the target whole.
    pub title: String,
}

/// The chip for a setup (`SetupChip`).
pub fn chip_of(setup: &WorkspaceSetup) -> Chip {
    let text = &words().app.connections.set_up;
    let in_wsl = setup.target.is_wsl();
    // A distro by its name, whole (Ubuntu-24.04); a server by its host's first name.
    let host = if in_wsl {
        setup.target.name()
    } else {
        host_of(setup.target.name())
    };
    let percent = setup
        .progress
        .filter(|progress| progress.total > 0)
        .map(|progress| (100.0 * progress.bytes as f64 / progress.total as f64).round());
    let (icon, said, tone) = match setup.phase {
        SetupPhase::Done => (ChipIcon::Check, text.chip.ready.to_owned(), ChipTone::Quiet),
        SetupPhase::Failed => (
            ChipIcon::Problem,
            text.chip.stopped.to_owned(),
            ChipTone::Down,
        ),
        SetupPhase::Trust => (
            ChipIcon::Answer,
            text.chip.needs_you.to_owned(),
            ChipTone::Ask,
        ),
        SetupPhase::Stopped => (
            ChipIcon::Pause,
            text.chip.paused.to_owned(),
            ChipTone::Quiet,
        ),
        SetupPhase::Reconnecting => (
            ChipIcon::Spin,
            text.chip.reconnecting.to_owned(),
            ChipTone::Quiet,
        ),
        SetupPhase::Running => (
            ChipIcon::Spin,
            match percent {
                Some(percent) if setup.at == 2 => text.chip.getting(percent),
                _ if in_wsl => words()
                    .app
                    .connections
                    .wsl
                    .set_up
                    .chip_at(host, setup.at as f64),
                _ => text.chip.at(setup.at as f64),
            },
            ChipTone::Quiet,
        ),
    };
    Chip {
        icon,
        name: if in_wsl {
            host.to_owned()
        } else {
            host.split('.').next().unwrap_or(host).to_owned()
        },
        label: text.chip.label(host, &said),
        title: setup.target.name().to_owned(),
        said,
        tone,
    }
}
