//! Connect a workspace (the renderer's `ConnectWorkspace.tsx`, `useFlow.tsx`, `useWsl.ts` and `useSetup`), its state. A
//! first workspace opens on what a workspace is, then how to set one up; the form asks for a server over SSH, a pairing
//! code, or on a PC a distro in WSL. A server is checked first (read-only, and called off by any edit), its identity
//! shown to compare, then connected under a name that starts as its host's until it is typed; a code reads where it leads.
//! Althar sets a server or a distro up itself, as a run of steps the app drives (`setup`): each press shows what comes
//! next at once, and what the app says since wins over it.
//!
//! The model is GPUI-free: it reaches the app's workspaces through a [`ConnectHost`], which a test fakes.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use althar_client::elsewhere::model::{
    CheckedWorkspace, PairingInfo, SetupAction, SetupPhase, SetupTarget, WorkspaceSetup, WslDistro,
    WslFolder, WslLook,
};
use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::WslTarget;
use althar_words::words;
use futures_lite::future::BoxedLocal;

use super::edit::{OptionField, Options, options_of, target_of};
use super::setup::{self, Actions, FlowStage, Going, Other, Secondary, SetupView};
use crate::model::{Scope, State};

/// How long a workspace connected shows as it opens, before the dialog goes.
const SHOWN_CONNECTED: u64 = 700;

/// What Connect a workspace reaches of the app's workspaces.
pub trait ConnectHost {
    /// Checks a server or a distro: what it says it is.
    fn inspect(&self, target: &SetupTarget) -> BoxedLocal<Result<CheckedWorkspace, String>>;
    /// Calls off the check under way.
    fn cancel_check(&self) {}
    /// Saves the workspace checked, under a name, and opens it in this window's place: on New project with a folder in a
    /// WSL distro picked there, by its id, where one is given.
    fn connect(&self, check_id: &str, name: &str, folder: Option<&str>) -> Result<(), String>;
    /// Where a pairing code leads.
    fn pairing_info(&self, code: &str) -> Result<PairingInfo, String>;
    /// Pairs a workspace by its code, under a name, and opens it in this window's place.
    fn pair(&self, code: &str, name: &str) -> BoxedLocal<Result<(), String>>;
    /// Whether Althar can set a workspace up itself from here.
    fn sets_up(&self) -> bool {
        false
    }
    /// The setup as it stands, one for the whole app; none where there is none.
    fn setup(&self) -> Option<WorkspaceSetup> {
        None
    }
    /// Tells `told` as the setup changes, while it stands.
    fn hear_setup(&self, _told: Weak<dyn Fn()>) {}
    /// Sets a workspace up there, from the start; refused in words for a target it can't use.
    fn set_up(&self, _target: SetupTarget) -> Result<(), String> {
        Ok(())
    }
    fn setup_act(&self, _action: SetupAction) {}
    /// WSL on this PC, read afresh where asked; none where this isn't Windows.
    fn wsl(&self, _fresh: bool) -> Option<BoxedLocal<Result<WslLook, String>>> {
        None
    }
    /// The distros that are workspaces already.
    fn saved_distros(&self) -> HashSet<String> {
        HashSet::new()
    }
    /// The workspace a distro is already, by its id.
    fn workspace_in(&self, _distro: &str) -> Option<String> {
        None
    }
    /// Opens a saved workspace in this window's place, on New project with a folder in its distro, by its id.
    fn open_with(&self, _id: &str, _folder: &str) -> Result<(), String> {
        Ok(())
    }
}

/// A folder in a WSL distro its workspace is set up for: once set up and found, it opens at once, on New project with it.
struct Bound {
    folder: WslFolder,
    /// Its window is open.
    done: Rc<dyn Fn()>,
}

/// How the workspace is reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    Ssh,
    #[default]
    Pair,
    Wsl,
}

/// What the dialog is on: what a workspace is, how to set one up, or the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Intro,
    Setup,
    #[default]
    Form,
}

/// Where the connection stands, as one word the drawing draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Empty,
    Draft,
    Checking,
    Refused,
    Found,
    Connecting,
    Connected,
}

/// How a check of a server or a distro stands.
#[derive(Clone, Debug, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Checking,
    Checked(CheckedWorkspace),
    Refused(String),
    Connecting(CheckedWorkspace),
}

impl Phase {
    fn found(&self) -> Option<&CheckedWorkspace> {
        match self {
            Phase::Checked(found) | Phase::Connecting(found) => Some(found),
            _ => None,
        }
    }

    fn problem(&self) -> Option<&String> {
        match self {
            Phase::Refused(problem) => Some(problem),
            _ => None,
        }
    }

    fn stage(&self, empty: bool) -> Stage {
        match self {
            Phase::Connecting(_) => Stage::Connecting,
            Phase::Checked(_) => Stage::Found,
            Phase::Checking => Stage::Checking,
            Phase::Refused(_) => Stage::Refused,
            Phase::Idle if empty => Stage::Empty,
            Phase::Idle => Stage::Draft,
        }
    }
}

#[derive(Clone, Default)]
struct Ssh {
    target: String,
    options: Options,
    name: String,
    named: bool,
    phase: Phase,
}

#[derive(Clone, Default)]
struct Pair {
    code: String,
    name: String,
    named: bool,
    info: Option<PairingInfo>,
    problem: Option<String>,
    pending: bool,
}

#[derive(Clone, Default)]
struct Wsl {
    /// This is a PC: WSL is a way in.
    here: bool,
    look: Option<WslLook>,
    failed: bool,
    looking: bool,
    chosen: Option<String>,
    /// The distro it was set up as: its name, and the user it runs as there.
    target: Option<WslTarget>,
    phase: Phase,
}

/// A setup shown from a press, until the app says something since: what it shows, and what the app had said.
#[derive(Clone)]
struct Held {
    setup: Option<WorkspaceSetup>,
    over: Option<WorkspaceSetup>,
}

#[derive(Clone, Default)]
struct Inner {
    view: View,
    method: Method,
    /// The way to set one up that is chosen, and whether the person chose it.
    route: Method,
    routed: bool,
    /// Came through setting up over SSH: Althar installs it there, as a run of steps.
    chose: bool,
    /// The person chose a method in the form.
    switched: bool,
    /// WSL was offered, once its distros were first read.
    offered: bool,
    connected: bool,
    /// Connected, and shown so long enough: the dialog goes.
    over: bool,
    ssh: Ssh,
    pair: Pair,
    wsl: Wsl,
    /// What the app last said of the setup, and what a press shows ahead of it.
    told: Option<WorkspaceSetup>,
    held: Option<Held>,
    /// A setup that couldn't start: a target it can't use.
    refused: Option<String>,
    /// The setup's target the form followed last.
    synced: Option<SetupTarget>,
    /// Each edit, check or switch: what an earlier one comes to is no longer the form's.
    generation: u64,
    /// How many times a field was put to a value the person didn't type, which names the fields afresh.
    resets: u32,
    /// How many times a press turned one page into another, and the page it last turned from.
    turned: Option<(u32, Page)>,
}

/// What the dialog's button does with WSL chosen: set the distro up, start it and set it up, or look for distros again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WslAction {
    SetUp,
    Start,
    Look,
}

/// WSL on this PC, as the dialog shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WslShown {
    /// None until it is first read.
    pub look: Option<WslLook>,
    pub failed: bool,
    pub looking: bool,
    pub picked: Option<WslDistro>,
    /// Those that are workspaces already.
    pub saved: HashSet<String>,
}

impl WslShown {
    /// A distro that can be a workspace: on WSL 2, and not one already.
    pub fn usable(&self, distro: &WslDistro) -> bool {
        distro.version == 2 && !self.saved.contains(&distro.name)
    }

    pub fn distros(&self) -> &[WslDistro] {
        self.look.as_ref().map_or(&[], |look| &look.distros)
    }

    pub fn easiest(&self) -> bool {
        self.distros().iter().any(|one| self.usable(one))
    }

    pub fn action(&self) -> Option<WslAction> {
        if self.failed
            || self
                .look
                .as_ref()
                .is_some_and(|look| look.distros.is_empty())
        {
            return Some(WslAction::Look);
        }
        let picked = self.picked.as_ref().filter(|one| self.usable(one))?;
        Some(if picked.running {
            WslAction::SetUp
        } else {
            WslAction::Start
        })
    }
}

/// The dialog's main button: what it says, whether it does anything now, and what is under way on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act {
    pub label: String,
    pub disabled: bool,
    pub busy: bool,
    pub signal: bool,
}

/// The dialog's buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footer {
    pub secondary: Secondary,
    /// Not now, where the dialog is on what a workspace is.
    pub not_now: bool,
    /// The way round a trouble, and whether it is the main thing to press.
    pub other: Option<(Other, bool)>,
    pub main: Option<Act>,
}

/// A name to start from: the host, without its user or domain (`nameFrom`).
pub fn name_from(target: &str) -> String {
    let host = target.trim().rsplit('@').next().unwrap_or_default();
    host.split('.').next().unwrap_or_default().to_owned()
}

/// The host of an https origin: neither its scheme nor its port.
fn host_in(origin: &str) -> &str {
    let host = origin.split("://").last().unwrap_or(origin);
    let host = host.split('/').next().unwrap_or(host);
    match host.strip_prefix('[') {
        Some(six) => six.split(']').next().unwrap_or(six),
        None => host.split(':').next().unwrap_or(host),
    }
}

/// What the dialog is on: its view, and the ways chosen in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub view: View,
    pub method: Method,
    pub route: Method,
}

/// Connect a workspace.
pub struct Connect {
    host: Rc<dyn ConnectHost>,
    state: State<Inner>,
    /// The page it is read as, while the one before is drawn again.
    reads_as: Cell<Option<Page>>,
    /// The setup is heard while it stands.
    _hears: Rc<dyn Fn()>,
    /// Itself, for what a check comes to.
    me: Weak<Connect>,
    bound: Option<Bound>,
}

/// Whether two distros' names are one: a path's case is Windows' to ignore.
pub fn same_distro(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

impl Connect {
    /// `first`: the person's first workspace, which opens on what a workspace is.
    pub fn new(host: Rc<dyn ConnectHost>, first: bool, scope: &Scope) -> Rc<Connect> {
        Connect::made(host, first, None, scope)
    }

    /// For a folder in a WSL distro, picked on New project: the distro set up as Connect a workspace sets one up, and
    /// opened on it once it is. `done`: its window is open.
    pub fn for_folder(
        host: Rc<dyn ConnectHost>,
        folder: WslFolder,
        done: impl Fn() + 'static,
        scope: &Scope,
    ) -> Rc<Connect> {
        let done = Rc::new(done);
        Connect::made(host, false, Some(Bound { folder, done }), scope)
    }

    fn made(
        host: Rc<dyn ConnectHost>,
        first: bool,
        bound: Option<Bound>,
        scope: &Scope,
    ) -> Rc<Connect> {
        let look = host.wsl(false);
        let state = State::new(
            Inner {
                view: if first { View::Intro } else { View::Form },
                route: Method::Ssh,
                method: match bound {
                    Some(_) => Method::Wsl,
                    None => Method::default(),
                },
                wsl: Wsl {
                    here: look.is_some(),
                    looking: look.is_some(),
                    ..Wsl::default()
                },
                ..Inner::default()
            },
            scope,
        );
        let connect = Rc::new_cyclic(|this: &Weak<Connect>| {
            let (this, me) = (this.clone(), this.clone());
            let hears: Rc<dyn Fn()> = Rc::new(move || {
                if let Some(connect) = this.upgrade() {
                    connect.hear();
                }
            });
            Connect {
                state,
                reads_as: Cell::new(None),
                _hears: hears,
                host,
                me,
                bound,
            }
        });
        connect.host.hear_setup(Rc::downgrade(&connect._hears));
        connect.hear();
        if let Some(look) = look {
            connect.looked(look);
        }
        connect
    }

    /* ---- what it shows ---- */

    /// The page it is on, or is read as.
    pub fn page(&self) -> Page {
        self.reads_as.get().unwrap_or_else(|| {
            self.state.read(|state| Page {
                view: state.view,
                method: state.method,
                route: state.route,
            })
        })
    }

    /// How many times a press has turned one page into another, and the page it last turned from. What comes by itself
    /// (WSL offered once its distros are read, a setup under way) turns nothing.
    pub fn turned(&self) -> Option<(u32, Page)> {
        self.state.read(|state| state.turned)
    }

    /// Reads it as it was on `page`, for as long as `draws` draws that page again.
    pub fn as_on<R>(&self, page: Page, draws: impl FnOnce() -> R) -> R {
        let around = self.reads_as.replace(Some(page));
        let drawn = draws();
        self.reads_as.set(around);
        drawn
    }

    /// A press is about to turn the page to `to`.
    fn turns_to(&self, to: Page) {
        let from = self.page();
        if from != to {
            self.state.quietly(|state| {
                let turns = state.turned.map_or(0, |(turns, _)| turns);
                state.turned = Some((turns + 1, from));
            });
        }
    }

    pub fn view(&self) -> View {
        self.page().view
    }

    pub fn method(&self) -> Method {
        self.page().method
    }

    pub fn route(&self) -> Method {
        self.page().route
    }

    /// The way the connection is made, as the form has it or as chosen to set one up.
    pub fn stage(&self) -> Stage {
        self.state.read(stage_of)
    }

    /// Connected, and shown so: the dialog goes.
    pub fn over(&self) -> bool {
        self.state.read(|state| state.over)
    }

    pub fn target(&self) -> String {
        self.state.read(|state| state.ssh.target.clone())
    }

    pub fn options(&self) -> Options {
        self.state.read(|state| state.ssh.options.clone())
    }

    pub fn code(&self) -> String {
        self.state.read(|state| state.pair.code.clone())
    }

    /// The name it is connected under: a distro's workspace is named after it.
    pub fn name(&self) -> String {
        let method = self.method();
        match method {
            Method::Wsl => self.distro_name(),
            Method::Ssh => self.state.read(|state| state.ssh.name.clone()),
            Method::Pair => self.state.read(|state| state.pair.name.clone()),
        }
    }

    /// How many times the fields were put to what the person didn't type.
    pub fn resets(&self) -> u32 {
        self.state.read(|state| state.resets)
    }

    /// The person chose the method in the form: its switch keeps the focus.
    pub fn switched(&self) -> bool {
        self.state.read(|state| state.switched)
    }

    /// The identity of the workspace found.
    pub fn found(&self) -> Option<String> {
        self.state.read(|state| match state.method {
            Method::Ssh => Some(state.ssh.phase.found()?.workspace_id.clone()),
            Method::Wsl => Some(state.wsl.phase.found()?.workspace_id.clone()),
            Method::Pair => Some(state.pair.info.as_ref()?.workspace_id.clone()),
        })
    }

    /// Where the workspace is, as typed or as found; for a distro, its card says it.
    pub fn place(&self) -> String {
        self.state.read(|state| match state.method {
            Method::Ssh => state.ssh.target.trim().to_owned(),
            Method::Wsl => String::new(),
            Method::Pair => (state.pair.info.as_ref())
                .map(|info| info.origin.clone())
                .unwrap_or_default(),
        })
    }

    /// The code was printed by a workspace its relay reaches too.
    pub fn relayed(&self) -> bool {
        self.state
            .read(|state| (state.pair.info.as_ref()).is_some_and(|info| info.relayed == Some(true)))
    }

    /// Why what was asked for was refused.
    pub fn problem(&self) -> Option<String> {
        self.state.read(|state| match state.method {
            Method::Ssh => state.ssh.phase.problem().cloned(),
            Method::Wsl => state.wsl.phase.problem().cloned(),
            Method::Pair => state.pair.problem.clone(),
        })
    }

    /// A setup that couldn't start.
    pub fn refused(&self) -> Option<String> {
        self.state.read(|state| state.refused.clone())
    }

    /// The methods the form offers. A pairing code always is one; WSL, first, on a PC.
    pub fn on_pc(&self) -> bool {
        self.state.read(|state| state.wsl.here)
    }

    pub fn sets_up(&self) -> bool {
        self.host.sets_up()
    }

    /// Whether something is under way: nothing else may change meanwhile.
    pub fn busy(&self) -> bool {
        let (method, stage) = (self.method(), self.stage());
        (stage == Stage::Checking && method != Method::Pair)
            || matches!(stage, Stage::Connecting | Stage::Connected)
    }

    /// Whether the dialog holds still: not to be closed by a press beside it.
    pub fn holding(&self) -> bool {
        self.busy() || self.setup().busy
    }

    pub fn wsl(&self) -> WslShown {
        let saved = self.host.saved_distros();
        let wsl = self.state.read(|state| state.wsl.clone());
        let mut shown = WslShown {
            look: wsl.look,
            failed: wsl.failed,
            looking: wsl.looking,
            picked: None,
            saved,
        };
        // The one chosen, while WSL has it; else its default, where that can be a workspace; else the first that can.
        let distros = shown.distros();
        shown.picked = (distros.iter())
            .find(|one| Some(&one.name) == wsl.chosen.as_ref())
            .or_else(|| (distros.iter()).find(|one| one.default && shown.usable(one)))
            .or_else(|| distros.iter().find(|one| shown.usable(one)))
            .cloned();
        shown
    }

    /// The distro it's for, as the workspace is named: the one set up, or the one picked.
    fn distro_name(&self) -> String {
        let target = self.state.read(|state| {
            state
                .wsl
                .target
                .as_ref()
                .map(|target| target.distro.clone())
        });
        target
            .or_else(|| self.wsl().picked.map(|picked| picked.name))
            .unwrap_or_default()
    }

    /// The setup, as a press shows it until the app says something since.
    pub(super) fn standing(&self) -> Option<WorkspaceSetup> {
        self.state.read(|state| match &state.held {
            Some(held) if held.over == state.told => held.setup.clone(),
            _ => state.told.clone(),
        })
    }

    /// The setup as the dialog draws it.
    pub fn setup(&self) -> SetupView {
        let (method, stage) = (self.method(), self.stage());
        let wsl_name = self.distro_name();
        let (target, found) = self.state.read(|state| {
            let found = match state.method {
                Method::Ssh => state.ssh.phase.found().cloned(),
                Method::Wsl => state.wsl.phase.found().cloned(),
                Method::Pair => None,
            };
            (state.ssh.target.clone(), found)
        });
        SetupView::of(
            self.standing().as_ref(),
            &setup::Flow {
                wsl: method == Method::Wsl,
                wsl_name: &wsl_name,
                ssh_target: &target,
                stage: match stage {
                    Stage::Empty | Stage::Draft => FlowStage::Idle,
                    Stage::Checking => FlowStage::Checking,
                    Stage::Refused => FlowStage::Refused,
                    Stage::Found => FlowStage::Found,
                    Stage::Connecting => FlowStage::Connecting,
                    Stage::Connected => FlowStage::Connected,
                },
                found: found.as_ref(),
            },
        )
    }

    /// Althar sets it up itself, as a run of steps: over SSH, as chosen, or in a distro, always.
    pub fn installs(&self) -> bool {
        let chose = self.state.read(|state| state.chose);
        (chose || self.method() == Method::Wsl || self.standing().is_some()) && self.sets_up()
    }

    /// The buttons are the setup's own, not Connect: it runs, or found another workspace than the one it made.
    fn running(&self, setup: &SetupView) -> bool {
        self.view() == View::Form
            && self.installs()
            && self.method() != Method::Pair
            && (self.found().is_none() || setup.stranger)
    }

    /// The steps show: the setup has begun.
    pub fn installing(&self, setup: &SetupView) -> bool {
        self.running(setup) && setup.phase.is_some()
    }

    /// A setup under way, or waiting on the person, outlives the dialog: closing it hides it, and the chip brings it back.
    pub fn outlives(&self) -> bool {
        self.installs()
            && self.standing().is_some()
            && !matches!(self.stage(), Stage::Connecting | Stage::Connected)
    }

    /// How the drawing stands: the form's, or the setup's while it runs.
    pub fn drawn(&self, setup: &SetupView) -> Stage {
        let stage = self.stage();
        if !self.installing(setup) {
            return stage;
        }
        match setup.phase {
            Some(SetupPhase::Failed) => Stage::Refused,
            Some(SetupPhase::Done) if stage == Stage::Refused || setup.stranger => Stage::Refused,
            Some(SetupPhase::Running | SetupPhase::Reconnecting | SetupPhase::Done) => {
                Stage::Checking
            }
            _ => Stage::Draft,
        }
    }

    /// The dialog's buttons.
    pub fn footer(&self, setup: &SetupView) -> Footer {
        let t = &words().app.connections.connect_workspace;
        let plain = |label: String| Act {
            label,
            disabled: false,
            busy: false,
            signal: true,
        };
        let cancel = |main| Footer {
            secondary: Secondary::Cancel,
            not_now: false,
            other: None,
            main: Some(main),
        };
        match self.view() {
            View::Intro => {
                return Footer {
                    not_now: true,
                    ..cancel(plain(t.set_one_up.to_owned()))
                };
            }
            View::Setup => {
                let paste = self.route() == Method::Pair;
                return cancel(plain(
                    if paste { t.paste_code } else { t.r#continue }.to_owned(),
                ));
            }
            View::Form if !self.running(setup) => return cancel(self.act_of_form()),
            View::Form => {}
        }
        let stage = self.stage();
        if let Some(Actions {
            primary,
            other,
            secondary,
            busy,
        }) = setup::actions(setup)
        {
            let shown = other.filter(|other| matches!(other, Other::Upload | Other::Pick));
            return Footer {
                secondary,
                not_now: false,
                other: shown.map(|other| (other, primary.is_none())),
                main: primary.map(|label| Act {
                    busy,
                    disabled: busy,
                    ..plain(label)
                }),
            };
        }
        if setup.phase == Some(SetupPhase::Done) {
            let again = stage == Stage::Refused || setup.stranger;
            let label = if again {
                t.try_again
            } else {
                t.reading_identity
            };
            return cancel(Act {
                busy: stage == Stage::Checking && !setup.stranger,
                ..plain(label.to_owned())
            });
        }
        cancel(if self.method() == Method::Wsl {
            let (form, wsl) = (&words().app.connections.wsl.form, self.wsl());
            let action = wsl.action();
            let looking = action == Some(WslAction::Look) && wsl.looking;
            Act {
                disabled: action.is_none() || looking,
                busy: looking,
                ..plain(
                    match action {
                        Some(WslAction::Look) => form.look_again,
                        Some(WslAction::Start) => form.start_and_set_up,
                        _ => form.set_it_up,
                    }
                    .to_owned(),
                )
            }
        } else {
            Act {
                disabled: self.target().trim().is_empty(),
                ..plain(t.set_it_up.to_owned())
            }
        })
    }

    /// The form's own button: what it does next, or what's under way.
    fn act_of_form(&self) -> Act {
        let (t, wsl) = (
            &words().app.connections.flow,
            &words().app.connections.wsl.form,
        );
        let (method, stage, name) = (self.method(), self.stage(), self.name());
        let going = matches!(stage, Stage::Connecting | Stage::Connected);
        let label = match method {
            Method::Pair if going => t.pairing.to_owned(),
            Method::Pair => t.pair.to_owned(),
            Method::Wsl if going => wsl.opening(&name),
            Method::Wsl if stage == Stage::Found => wsl.open(&name),
            Method::Wsl => wsl.reading.to_owned(),
            Method::Ssh if going => t.connecting.to_owned(),
            Method::Ssh if stage == Stage::Checking => t.checking.to_owned(),
            Method::Ssh if stage == Stage::Found => t.connect.to_owned(),
            Method::Ssh => t.check.to_owned(),
        };
        let named = !name.trim().is_empty();
        let ready = match method {
            Method::Pair => self.found().is_some() && named,
            Method::Wsl => stage == Stage::Found,
            Method::Ssh if stage == Stage::Found => named,
            Method::Ssh => !self.target().trim().is_empty(),
        };
        Act {
            label,
            disabled: !ready || self.busy(),
            busy: going || stage == Stage::Checking,
            signal: method != Method::Ssh || going || stage == Stage::Found,
        }
    }

    /* ---- what the person does ---- */

    /// An edit or a switch away: what was under way is called off, and what it comes to is no longer the form's.
    fn edited(&self, change: impl FnOnce(&mut Inner)) {
        self.host.cancel_check();
        self.state.update(|state| {
            state.generation += 1;
            change(state);
        });
    }

    pub fn set_target(&self, target: &str) {
        if self.state.read(|state| state.ssh.target == target) {
            return;
        }
        self.edited(|state| {
            state.ssh.phase = Phase::Idle;
            state.ssh.target = target.to_owned();
            if !state.ssh.named {
                state.ssh.name = name_from(target);
            }
        });
    }

    pub fn set_option(&self, field: OptionField, value: &str) {
        self.edited(|state| {
            state.ssh.phase = Phase::Idle;
            let options = &mut state.ssh.options;
            *match field {
                OptionField::Profile => &mut options.profile,
                OptionField::Launcher => &mut options.launcher,
                OptionField::Config => &mut options.config,
                OptionField::Port => &mut options.port,
            } = value.to_owned();
        });
    }

    pub fn set_name(&self, name: &str) {
        self.state.update(|state| match state.method {
            Method::Ssh => (state.ssh.name, state.ssh.named) = (name.to_owned(), true),
            Method::Pair => (state.pair.name, state.pair.named) = (name.to_owned(), true),
            // A distro's workspace is named after it.
            Method::Wsl => {}
        });
    }

    /// A pairing code: read as it is typed, for where it leads and the name it starts from.
    pub fn set_code(&self, code: &str) {
        let read = (!code.trim().is_empty()).then(|| self.host.pairing_info(code.trim()));
        self.state.update(|state| {
            let pair = &mut state.pair;
            pair.code = code.to_owned();
            (pair.info, pair.problem) = (None, None);
            match read {
                Some(Ok(info)) => {
                    if !pair.named {
                        pair.name = name_from(host_in(&info.origin));
                    }
                    pair.info = Some(info);
                }
                Some(Err(why)) => pair.problem = Some(why),
                None => {}
            }
        });
    }

    /// Changes how it's reached, from the form's switch.
    pub fn choose_method(&self, method: Method) {
        if self.busy() {
            return;
        }
        self.state.quietly(|state| state.switched = true);
        self.turns_to(Page {
            method,
            ..self.page()
        });
        self.set_method(method);
    }

    fn set_method(&self, method: Method) {
        if self.method() == method {
            return;
        }
        self.edited(|state| {
            match state.method {
                Method::Ssh => state.ssh.phase = Phase::Idle,
                Method::Wsl => state.wsl.phase = Phase::Idle,
                Method::Pair => {}
            }
            state.method = method;
        });
    }

    /// Chooses the way to set one up.
    pub fn choose_route(&self, route: Method) {
        self.turns_to(Page {
            route,
            ..self.page()
        });
        self.state
            .update(|state| (state.route, state.routed) = (route, true));
    }

    /// To how to set one up, from the code's help.
    pub fn show_routes(&self) {
        self.turns_to(Page {
            view: View::Setup,
            ..self.page()
        });
        self.state.update(|state| state.view = View::Setup);
    }

    /// Back from how to set one up: to what a workspace is, the first time, else the form.
    pub fn back(&self, first: bool) {
        let to = if first { View::Intro } else { View::Form };
        self.turns_to(Page {
            view: to,
            ..self.page()
        });
        self.state.update(|state| state.view = to);
    }

    pub fn pick_distro(&self, distro: &str) {
        self.edited(|state| {
            state.wsl.phase = Phase::Idle;
            state.wsl.chosen = Some(distro.to_owned());
        });
    }

    pub fn look_again(&self) {
        let Some(look) = self.host.wsl(true) else {
            return;
        };
        self.state.update(|state| state.wsl.looking = true);
        self.looked(look);
    }

    fn looked(&self, look: BoxedLocal<Result<WslLook, String>>) {
        let state = self.state.clone();
        let saved = self.host.saved_distros();
        let bound = (self.bound.as_ref()).map(|bound| bound.folder.distro.clone());
        self.state.scope().detach(async move {
            let look = look.await;
            state.update(|state| {
                state.wsl.looking = false;
                state.wsl.failed = look.is_err();
                if let Ok(look) = look {
                    // The folder's distro, as WSL names it.
                    if let Some(distro) = &bound {
                        let named =
                            (look.distros.iter()).find(|one| same_distro(&one.name, distro));
                        state.wsl.chosen = named.map(|one| one.name.clone());
                    }
                    state.wsl.look = Some(look);
                }
                if bound.is_some() {
                    return;
                }
                let shown = WslShown {
                    look: state.wsl.look.clone(),
                    saved,
                    ..WslShown::default()
                };
                // A distro that can be a workspace: it's the way chosen, until the person chooses, or types.
                if state.offered || !shown.easiest() {
                    return;
                }
                state.offered = true;
                if !state.routed {
                    state.route = Method::Wsl;
                }
                if state.view == View::Form
                    && !state.switched
                    && state.told.is_none()
                    && stage_of(state) == Stage::Empty
                {
                    state.method = Method::Wsl;
                }
            });
        });
    }

    /// The dialog's main button pressed, or Enter in a field.
    pub fn submit(self: &Rc<Self>) {
        match self.view() {
            View::Intro => return self.show_routes(),
            View::Setup => {
                let route = self.route();
                self.turns_to(Page {
                    view: View::Form,
                    method: route,
                    route,
                });
                self.set_method(route);
                return self.state.update(|state| {
                    state.chose = route == Method::Ssh;
                    state.view = View::Form;
                });
            }
            View::Form => {}
        }
        let setup = self.setup();
        if self.footer(&setup).main.is_none_or(|main| main.disabled) {
            return;
        }
        if !self.running(&setup) {
            return match (self.method(), self.stage()) {
                (Method::Pair, _) => self.pair(),
                (_, Stage::Found) => self.connect(),
                (Method::Ssh, _) => self.check(),
                (Method::Wsl, _) => {}
            };
        }
        let problem = setup.problem.as_ref();
        match setup.phase {
            None if self.method() == Method::Wsl
                && self.wsl().action() == Some(WslAction::Look) =>
            {
                self.look_again();
            }
            None => self.start(),
            Some(SetupPhase::Failed)
                if problem.is_some_and(|problem| {
                    matches!(problem.other, Some(Other::Systemd | Other::Restart))
                }) =>
            {
                self.go_on(SetupAction::Systemd, Going::Systemd);
            }
            Some(SetupPhase::Failed) if problem.is_some_and(|problem| problem.retry) => {
                self.resume();
            }
            Some(SetupPhase::Trust) => self.go_on(SetupAction::Trust, Going::Trust),
            Some(SetupPhase::Stopped) => self.resume(),
            Some(SetupPhase::Done) => self.read_identity(),
            _ => {}
        }
    }

    /// The way round a trouble: sends althar-host from here, or picks another distro.
    pub fn other(self: &Rc<Self>, other: Other) {
        match other {
            Other::Upload if self.moved_on() => self.start(),
            Other::Upload => self.go_on(SetupAction::Upload, Going::Upload),
            Other::Pick => self.dismiss(),
            Other::Systemd | Other::Restart => {
                self.go_on(SetupAction::Systemd, Going::Systemd);
            }
        }
    }

    pub fn stop(&self) {
        let stopped = self.standing().map(|setup| setup::stopped(&setup));
        self.act(SetupAction::Stop, stopped);
    }

    /// The setup goes, with all it says.
    pub fn dismiss(&self) {
        if self.standing().is_some() {
            self.act(SetupAction::Dismiss, None);
        }
    }

    /// The dialog closes: a check under way is called off.
    pub fn closed(&self) {
        self.host.cancel_check();
        self.state.quietly(|state| state.generation += 1);
    }

    /// Checks a host or a distro; `at` is what it reads.
    fn inspect(&self, target: SetupTarget, set: fn(&mut Inner, Phase)) {
        let mine = self.state.update(|state| {
            state.generation += 1;
            set(state, Phase::Checking);
            state.generation
        });
        let (checking, state) = (self.host.inspect(&target), self.state.clone());
        let me = self.me.clone();
        self.state.scope().detach(async move {
            let checked = checking.await;
            state.update_if(|state| {
                if state.generation != mine {
                    return false;
                }
                let cancelled = words().main.app.workspace_process.cancelled;
                set(
                    state,
                    match checked {
                        Ok(checked) => Phase::Checked(checked),
                        // One the app called off, as a newer one took its place: no problem to show.
                        Err(why) if why == cancelled => Phase::Idle,
                        Err(why) => Phase::Refused(why),
                    },
                );
                true
            });
            // For a folder, what was set up opens at once: that is what was pressed.
            if let Some(me) = me.upgrade()
                && me.bound.is_some()
                && me.stage() == Stage::Found
                && !me.setup().stranger
            {
                me.connect();
            }
        });
    }

    fn check(&self) {
        let (target, options) = (self.target(), self.options());
        if target.trim().is_empty() {
            return;
        }
        self.state.quietly(|state| {
            if !state.ssh.named {
                state.ssh.name = name_from(&target);
            }
        });
        self.inspect(
            SetupTarget::Ssh(target_of(&target, &options)),
            |state, phase| state.ssh.phase = phase,
        );
    }

    fn check_distro(&self, target: WslTarget) {
        self.state
            .quietly(|state| state.wsl.target = Some(target.clone()));
        self.inspect(SetupTarget::Wsl(target), |state, phase| {
            state.wsl.phase = phase;
        });
    }

    /// Reads the identity of what was set up again; the setup itself stands.
    fn read_identity(&self) {
        match self.standing().map(|setup| setup.target) {
            Some(SetupTarget::Wsl(target)) => self.check_distro(target),
            _ => self.check(),
        }
    }

    fn connect(self: &Rc<Self>) {
        let (method, name) = (self.method(), self.name());
        let phase = |state: &mut Inner, phase| match method {
            Method::Wsl => state.wsl.phase = phase,
            _ => state.ssh.phase = phase,
        };
        let found = self.state.read(|state| match method {
            Method::Wsl => state.wsl.phase.found().cloned(),
            _ => state.ssh.phase.found().cloned(),
        });
        let Some(found) = found.filter(|_| !name.trim().is_empty()) else {
            return;
        };
        self.state
            .update(|state| phase(state, Phase::Connecting(found.clone())));
        let folder = self.bound.as_ref().map(|bound| bound.folder.id.as_str());
        match self.host.connect(&found.check_id, name.trim(), folder) {
            Ok(()) => self.done(),
            Err(why) => self.state.update(|state| phase(state, Phase::Refused(why))),
        }
    }

    fn pair(self: &Rc<Self>) {
        let (code, name) = self.state.update(|state| {
            (state.pair.pending, state.pair.problem) = (true, None);
            (
                state.pair.code.trim().to_owned(),
                state.pair.name.trim().to_owned(),
            )
        });
        let (pairing, this) = (self.host.pair(&code, &name), Rc::downgrade(self));
        self.state.scope().detach(async move {
            let paired = pairing.await;
            let Some(this) = this.upgrade() else {
                return;
            };
            match paired {
                Ok(()) => this.done(),
                Err(why) => this.state.update(|state| {
                    (state.pair.pending, state.pair.problem) = (false, Some(why));
                }),
            }
        });
    }

    /// Connected: shown as its window opens, and then the dialog goes. The setup goes at once, though the dialog still
    /// shows how it went: kept until then, Althar quitting meanwhile would open on it again, stopped partway.
    fn done(self: &Rc<Self>) {
        let set_up = self.standing().is_some();
        self.state.update(|state| state.connected = true);
        if set_up {
            self.host.setup_act(SetupAction::Dismiss);
        }
        let this = Rc::downgrade(self);
        let scope = self.state.scope().clone();
        self.state.scope().detach(async move {
            scope.sleep(SHOWN_CONNECTED).await;
            if let Some(this) = this.upgrade() {
                this.state.update(|state| state.over = true);
                if let Some(bound) = &this.bound {
                    (bound.done)();
                }
            }
        });
    }

    /* ---- the setup ---- */

    /// The app said how the setup stands: what a press showed ahead of it gives way, the form follows where it is, and
    /// once it is done its identity is read as any host's is.
    fn hear(&self) {
        if self.state.read(|state| state.connected) {
            return;
        }
        let told = self.host.setup();
        let was = self
            .state
            .update(|state| std::mem::replace(&mut state.told, told.clone()));
        let Some(setup) = told else {
            return self.state.quietly(|state| state.synced = None);
        };
        // Another's, a server's or another distro's: said, and it waits.
        if let Some(bound) = &self.bound
            && !is_of(&setup.target, &bound.folder.distro)
        {
            return;
        }
        // Opened on a setup under way: on the form, on its way.
        if was.is_none() {
            let method = if setup.target.is_wsl() {
                Method::Wsl
            } else {
                Method::Ssh
            };
            self.state.quietly(|state| state.view = View::Form);
            self.set_method(method);
        }
        if self
            .state
            .read(|state| state.synced.as_ref() != Some(&setup.target))
        {
            self.state
                .quietly(|state| state.synced = Some(setup.target.clone()));
            self.follow(&setup.target);
        }
        if setup.phase == SetupPhase::Done {
            self.read_what_was_made(&setup.target);
        }
    }

    /// The app moves the target (to althar@host, as it makes that user): the form follows.
    fn follow(&self, target: &SetupTarget) {
        match target {
            SetupTarget::Wsl(target) => {
                self.set_method(Method::Wsl);
                if (self.wsl().picked).is_none_or(|picked| picked.name != target.distro) {
                    self.pick_distro(&target.distro);
                }
            }
            SetupTarget::Ssh(target) => {
                if target_of(&self.target(), &self.options()) != *target {
                    self.edited(|state| {
                        state.ssh.phase = Phase::Idle;
                        state.ssh.target = target.target.clone();
                        state.ssh.options = options_of(target);
                        state.resets += 1;
                    });
                }
            }
        }
    }

    fn read_what_was_made(&self, target: &SetupTarget) {
        let (method, idle) = self.state.read(|state| {
            let phase = match state.method {
                Method::Wsl => &state.wsl.phase,
                _ => &state.ssh.phase,
            };
            (state.method, *phase == Phase::Idle)
        });
        match target {
            SetupTarget::Wsl(target) if method == Method::Wsl && idle => {
                self.check_distro(target.clone());
            }
            SetupTarget::Ssh(target)
                if method == Method::Ssh && idle && self.target().trim() == target.target =>
            {
                self.check();
            }
            _ => {}
        }
    }

    /// What is typed or picked, as a setup installs it.
    fn typed(&self) -> Option<SetupTarget> {
        match self.method() {
            Method::Wsl => {
                let picked = self.wsl().picked.map(|picked| picked.name);
                setup::typed_wsl(picked.as_deref())
            }
            _ => {
                let typed: SshTarget = target_of(&self.target(), &self.options());
                setup::typed_ssh(&typed)
            }
        }
    }

    fn moved_on(&self) -> bool {
        setup::moved_on(self.standing().as_ref(), self.typed().as_ref())
    }

    fn predict(&self, setup: Option<WorkspaceSetup>) {
        self.state.update(|state| {
            let over = state.told.clone();
            state.held = Some(Held { setup, over });
        });
    }

    fn act(&self, action: SetupAction, next: Option<WorkspaceSetup>) {
        self.predict(next);
        self.host.setup_act(action);
    }

    fn start(&self) {
        let Some(target) = self.typed() else {
            return;
        };
        self.state.quietly(|state| state.refused = None);
        self.predict(Some(setup::started(target.clone())));
        if let Err(why) = self.host.set_up(target) {
            self.state.update(|state| {
                state.held = None;
                state.refused = Some(why);
            });
        }
    }

    /// Goes on from where it stopped; from the start where another server was typed, or another distro picked, since.
    fn resume(&self) {
        if self.moved_on() {
            self.start();
        } else {
            self.go_on(SetupAction::Resume, Going::Resume);
        }
    }

    fn go_on(&self, action: SetupAction, how: Going) {
        let next = self.standing().map(|setup| setup::going(&setup, how));
        self.act(action, next);
    }
}

/// Whether a setup is of a distro.
pub(super) fn is_of(target: &SetupTarget, distro: &str) -> bool {
    matches!(target, SetupTarget::Wsl(target) if same_distro(&target.distro, distro))
}

fn stage_of(state: &Inner) -> Stage {
    if state.connected {
        return Stage::Connected;
    }
    match state.method {
        Method::Ssh => state.ssh.phase.stage(state.ssh.target.trim().is_empty()),
        Method::Wsl => {
            let empty = state
                .wsl
                .look
                .as_ref()
                .is_none_or(|look| look.distros.is_empty());
            state.wsl.phase.stage(empty)
        }
        Method::Pair => {
            let pair = &state.pair;
            if pair.pending {
                Stage::Connecting
            } else if pair.info.is_some() {
                Stage::Found
            } else if pair.problem.is_some() {
                Stage::Refused
            } else if pair.code.trim().is_empty() {
                Stage::Empty
            } else {
                Stage::Checking
            }
        }
    }
}
