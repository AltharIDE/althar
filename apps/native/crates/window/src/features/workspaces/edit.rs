//! A saved workspace's connection, changed (the renderer's `EditConnection.tsx`, `useEdit`): the host checked first,
//! and kept only where it still has the same workspace, at once, put back where the app refuses it. A host with
//! another workspace isn't this one any more: it can be saved beside it instead, without opening it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::elsewhere::model::{CheckedWorkspace, RemoteWorkspace};
use althar_contract::transport::ssh::SshTarget;
use futures_lite::future::BoxedLocal;

use super::connect::name_from;

/// What Edit connection asks of the app, beside its check (`ConnectHost::inspect`).
pub trait EditHost {
    /// Checks the host `target` names, as Connect a workspace does.
    fn inspect(&self, target: &SshTarget) -> BoxedLocal<Result<CheckedWorkspace, String>>;
    /// Calls off the check under way.
    fn cancel_check(&self) {}
    /// Keeps the saved workspace `id` reached as the check `check_id` found it.
    fn change(&self, id: &str, check_id: &str) -> Result<(), String>;
    /// Saves what the check `check_id` found as a workspace of its own, named `name`, without opening it.
    fn save(&self, check_id: &str, name: &str) -> Result<(), String>;
}

/// A connection's options as its fields hold them, each as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub profile: String,
    pub launcher: String,
    pub config: String,
    pub port: String,
}

/// Which of a connection's options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionField {
    Profile,
    Launcher,
    Config,
    Port,
}

/// The options a connection has, as its fields show them (`optionsOf`).
pub fn options_of(ssh: &SshTarget) -> Options {
    Options {
        profile: ssh.profile.clone().unwrap_or_default(),
        launcher: ssh.launcher.clone().unwrap_or_default(),
        config: ssh.config_file.clone().unwrap_or_default(),
        port: ssh.port.map(|port| port.to_string()).unwrap_or_default(),
    }
}

/// The connection the fields say (`targetOf`): each option left out where it's blank.
pub fn target_of(host: &str, options: &Options) -> SshTarget {
    let some = |value: &str| Some(value.trim().to_owned()).filter(|value| !value.is_empty());
    SshTarget {
        target: host.trim().to_owned(),
        profile: some(&options.profile),
        launcher: some(&options.launcher),
        config_file: some(&options.config),
        port: options.port.trim().parse().ok(),
    }
}

/// Where its check stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Refused(String),
    Checked(CheckedWorkspace),
}

struct State {
    /// What is kept: the saved connection, or the one just kept, ahead of the app saying so.
    kept: SshTarget,
    target: String,
    options: Options,
    phase: Phase,
    same: bool,
    saved_new: Option<String>,
    problem: Option<String>,
    /// How many times its fields were put back, which names them afresh.
    resets: u32,
    /// Which check the fields wait on: one begun before they changed is another's.
    checks: u32,
}

/// Edit connection's model, for the saved workspace it was opened on.
pub struct Edit {
    host: Rc<dyn EditHost>,
    workspace: RemoteWorkspace,
    state: RefCell<State>,
    drawn: Cell<bool>,
}

impl Edit {
    /// Its fields as `workspace` is reached; `None` where it isn't reached over SSH.
    pub fn new(host: Rc<dyn EditHost>, workspace: RemoteWorkspace) -> Option<Rc<Edit>> {
        let kept = workspace.ssh()?.clone();
        let state = State {
            target: kept.target.clone(),
            options: options_of(&kept),
            kept,
            phase: Phase::Idle,
            same: false,
            saved_new: None,
            problem: None,
            resets: 0,
            checks: 0,
        };
        Some(Rc::new(Edit {
            host,
            workspace,
            state: RefCell::new(state),
            drawn: Cell::new(false),
        }))
    }

    /// Whether it is drawn for the first time.
    pub fn opens(&self) -> bool {
        !self.drawn.replace(true)
    }

    pub fn workspace(&self) -> &RemoteWorkspace {
        &self.workspace
    }

    pub fn target(&self) -> String {
        self.state.borrow().target.clone()
    }

    pub fn options(&self) -> Options {
        self.state.borrow().options.clone()
    }

    pub fn phase(&self) -> Phase {
        self.state.borrow().phase.clone()
    }

    /// What it keeps: the saved connection, or the one just kept.
    pub fn kept(&self) -> SshTarget {
        self.state.borrow().kept.clone()
    }

    /// Whether the fields say other than what's kept.
    pub fn dirty(&self) -> bool {
        let state = self.state.borrow();
        target_of(&state.target, &state.options) != state.kept
    }

    pub fn checking(&self) -> bool {
        self.state.borrow().phase == Phase::Checking
    }

    /// Whether the check just kept found the same workspace.
    pub fn same(&self) -> bool {
        self.state.borrow().same
    }

    /// The name of the workspace just saved beside it.
    pub fn saved_new(&self) -> Option<String> {
        self.state.borrow().saved_new.clone()
    }

    pub fn problem(&self) -> Option<String> {
        self.state.borrow().problem.clone()
    }

    /// What the check found where it's another workspace than this one.
    pub fn other(&self) -> Option<CheckedWorkspace> {
        match &self.state.borrow().phase {
            Phase::Checked(checked) if checked.workspace_id != self.workspace.workspace_id => {
                Some(checked.clone())
            }
            _ => None,
        }
    }

    /// The fields change, or are put back: the check under way isn't of them any more.
    fn changes(&self) {
        let checking = {
            let mut state = self.state.borrow_mut();
            state.checks += 1;
            state.phase == Phase::Checking
        };
        if checking {
            self.host.cancel_check();
        }
    }

    fn touched(state: &mut State) {
        state.same = false;
        state.saved_new = None;
        state.problem = None;
    }

    pub fn set_target(&self, typed: &str) {
        self.changes();
        let mut state = self.state.borrow_mut();
        Self::touched(&mut state);
        state.target = typed.to_owned();
        state.phase = Phase::Idle;
    }

    pub fn set_option(&self, which: OptionField, typed: &str) {
        self.changes();
        let mut state = self.state.borrow_mut();
        Self::touched(&mut state);
        let field = match which {
            OptionField::Profile => &mut state.options.profile,
            OptionField::Launcher => &mut state.options.launcher,
            OptionField::Config => &mut state.options.config,
            OptionField::Port => &mut state.options.port,
        };
        *field = typed.to_owned();
        state.phase = Phase::Idle;
    }

    /// Checks the host the fields say, and keeps it at once where it has the same workspace.
    pub fn save(self: &Rc<Self>) -> BoxedLocal<()> {
        let (next, mine) = {
            let mut state = self.state.borrow_mut();
            Self::touched(&mut state);
            state.phase = Phase::Checking;
            state.checks += 1;
            (target_of(&state.target, &state.options), state.checks)
        };
        let checking = self.host.inspect(&next);
        let this = self.clone();
        Box::pin(async move {
            let checked = checking.await;
            if this.state.borrow().checks != mine {
                return;
            }
            let checked = match checked {
                Ok(checked) => checked,
                Err(why) => {
                    this.state.borrow_mut().phase = Phase::Refused(why);
                    return;
                }
            };
            let same = checked.workspace_id == this.workspace.workspace_id;
            let check_id = checked.check_id.clone();
            let previous = {
                let mut state = this.state.borrow_mut();
                state.phase = Phase::Checked(checked);
                if !same {
                    return;
                }
                state.same = true;
                std::mem::replace(&mut state.kept, next.clone())
            };
            if let Err(why) = this.host.change(&this.workspace.id, &check_id) {
                let mut state = this.state.borrow_mut();
                if state.kept == next {
                    state.kept = previous;
                }
                state.same = false;
                state.problem = Some(why);
            }
        })
    }

    /// Saves the other workspace the check found beside this one, and puts the fields back to what's kept.
    pub fn save_new(&self) {
        let Some(other) = self.other() else { return };
        let name = name_from(&self.target());
        self.reset();
        self.state.borrow_mut().saved_new = Some(name.clone());
        if let Err(why) = self.host.save(&other.check_id, &name) {
            let mut state = self.state.borrow_mut();
            state.saved_new = None;
            state.problem = Some(why);
        }
    }

    /// Puts the fields back to what's kept.
    pub fn reset(&self) {
        self.changes();
        let mut state = self.state.borrow_mut();
        Self::touched(&mut state);
        state.target = state.kept.target.clone();
        state.options = options_of(&state.kept);
        state.phase = Phase::Idle;
        state.resets += 1;
    }

    /// How many times its fields were put back: a field named by it shows what's kept again.
    pub fn resets(&self) -> u32 {
        self.state.borrow().resets
    }
}
