//! `setup/Computers/AddWorker`: add a worker (ADR-103), the same walk as connecting a workspace: the workspace and the
//! new worker joined by a line drawn as the connection stands, the worker's card filling in as its address is typed
//! and it's reached. An SSH address, and Althar installs the worker there as a service, from the signed release, and
//! has the workspace sign its key; or, for a machine without SSH, a one-time code and the one line that takes it. Its
//! steps show as they go, each with what it did, a host key to trust the first time, and where it stopped with what
//! to do. Its last step waits for it to connect, as a worker calls its workspace and not the other way round: where
//! it doesn't, the worker is asked over SSH whether it reaches its workspace, and the step fails there with what it
//! found and what to do, rather than ending done.
//!
//! The field takes the focus as the dialog opens (`autoFocus`); GPUI's field has no `spellCheck`, `autoCapitalize`,
//! `autoCorrect` or `autoComplete`, which only a browser reads.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    foundations::IconName,
    primitives::{
        Button, ButtonVariant, Dialog, Field, Problem, ProblemSize, SegmentedOption, Spinner,
        SpinnerSize,
    },
};
use althar_words::{types::AddWorkerText, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::worker_reach_strip::{STYLES, WorkerReachStrip, WorkerReachView};
use crate::setup_walk::{
    SetupBoard, SetupBoardHere, SetupBoardThere, SetupCommand, SetupFailed, SetupField,
    SetupHostKey, SetupMethod, SetupProgress, SetupStage, SetupStep, SetupStepState, SetupSteps,
};

static CODE: Module = Module::new("primitives/Code/Code.module.css");

/// The steps of adding a worker over SSH, in order: a test run, so what would fail a task fails here; then its
/// connection to its workspace, so a worker that can't reach it fails here too.
pub const WORKER_STEP_COUNT: usize = 7;
/// Its check, a test run: the step a worker that can't run a task stops at.
const CHECK_STEP: usize = 5;
/// Its connection to its workspace: the step it waits at once checked.
const CONNECT_STEP: usize = 6;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnWay = Rc<dyn Fn(WorkerWay, &mut Window, &mut App)>;
type OnAddress = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// How a worker is added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerWay {
    #[default]
    Ssh,
    Code,
}

impl WorkerWay {
    fn as_str(self) -> &'static str {
        match self {
            WorkerWay::Ssh => "ssh",
            WorkerWay::Code => "code",
        }
    }
}

/// Where adding it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkerPhase {
    #[default]
    Running,
    Trust,
    Enroll,
    Failed,
    Done,
}

/// The release, while it comes: how far, and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerProgress {
    pub fraction: f64,
    pub megabytes: f64,
    pub sending: bool,
}

/// Its SSH host key, seen the first time: its fingerprint, and its type (ED25519, ECDSA, RSA) to read it by there.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerHostKey {
    pub fingerprint: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

/// Where it stopped: what happened, what to do, and whether trying again can help.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerProblem {
    pub title: String,
    pub body: Option<String>,
    pub command: Option<String>,
    pub retry: bool,
}

/// Checked, and not connected yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerConnect {
    /// It is finding out if the worker reaches its workspace.
    pub reaching: bool,
    /// What it found, where it should have connected by now and hasn't.
    pub reach: Option<WorkerReachView>,
    /// The step's own line where it failed.
    pub failed: Option<String>,
}

/// Where adding a worker over SSH stands, as the window words it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerSetupView {
    /// The machine, as the person gave it.
    pub name: String,
    /// Where it is reached, as an address.
    pub address: Option<String>,
    pub phase: WorkerPhase,
    /// The step it is at, 0 to 6.
    pub at: usize,
    /// What step 1 found: Linux · arm64 · 62 GB free.
    pub facts: Option<String>,
    pub progress: Option<WorkerProgress>,
    pub version: Option<String>,
    pub host_key: Option<WorkerHostKey>,
    pub problem: Option<WorkerProblem>,
    /// What its check found, in a line.
    pub checked: Option<String>,
    /// Its check runs again.
    pub checking: bool,
    /// Allowing the sandbox is one press here: sudo over SSH, where the login may.
    pub can_allow: bool,
    pub connect: Option<WorkerConnect>,
}

/// A one-time code for a machine without SSH, and the line that takes it there.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerCodeView {
    /// The line to run on the machine; none while it is being made.
    pub command: Option<String>,
    pub failed: Option<String>,
    /// Nothing has used the code in a while: the ways a machine reaches its workspace.
    pub waited: Option<WorkerReachView>,
}

/// No release can add a worker yet.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkerUnavailable {
    pub title: String,
    pub body: Option<String>,
}

/// The file of the type the machine offered: ed25519 where it has one, else ECDSA or RSA.
pub fn key_command(kind: Option<&str>) -> String {
    let file = match kind {
        Some("ECDSA") => "ecdsa",
        Some("RSA") => "rsa",
        _ => "ed25519",
    };
    format!("ssh-keygen -lf /etc/ssh/ssh_host_{file}_key.pub")
}

/// The host in an address: build-box, of build@build-box:2222.
fn host_of(address: &str) -> String {
    let trimmed = address.trim();
    let trimmed = trimmed
        .strip_prefix("ssh")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map_or(trimmed, str::trim_start);
    let rest = trimmed.rsplit('@').next().unwrap_or("");
    if rest.starts_with('[') {
        rest[..rest.find(']').map_or(rest.len(), |end| end + 1)].to_string()
    } else {
        rest.split(':').next().unwrap_or("").to_string()
    }
}

/// What the stage of the line between the workspace and the worker is made of.
struct Standing<'a> {
    chosen: WorkerWay,
    blocked: bool,
    setup: Option<&'a WorkerSetupView>,
    address: &'a str,
    address_error: bool,
    code: Option<&'a WorkerCodeView>,
    unready: bool,
    unreached: bool,
}

/// How the line between the workspace and the worker stands: drafted, being set up, waiting for it to call, or broken.
fn stage_of(on: &Standing) -> SetupStage {
    if on.blocked {
        return SetupStage::Empty;
    }
    if on.chosen == WorkerWay::Code {
        return match on.code {
            Some(code) if code.failed.is_some() => SetupStage::Refused,
            Some(WorkerCodeView {
                command: Some(_), ..
            }) => SetupStage::Connecting,
            _ => SetupStage::Draft,
        };
    }
    let Some(setup) = on.setup else {
        return if on.address_error {
            SetupStage::Refused
        } else if on.address.trim().is_empty() {
            SetupStage::Empty
        } else {
            SetupStage::Draft
        };
    };
    if on.unready {
        return if setup.checking {
            SetupStage::Checking
        } else {
            SetupStage::Refused
        };
    }
    if setup.phase == WorkerPhase::Failed || on.unreached {
        return SetupStage::Refused;
    }
    if setup.phase == WorkerPhase::Trust {
        return SetupStage::Draft;
    }
    // Started and checked: it calls its workspace now.
    if setup.phase == WorkerPhase::Done {
        return SetupStage::Connecting;
    }
    SetupStage::Checking
}

/// The worker as far as it's known: its host and address as typed, inked once it's reached.
fn worker_card(
    chosen: WorkerWay,
    setup: Option<&WorkerSetupView>,
    address: &str,
    t: &AddWorkerText,
) -> SetupBoardThere {
    if chosen == WorkerWay::Code {
        let mut there = SetupBoardThere::new(IconName::Worker, t.new_worker);
        there.unnamed = true;
        there.place = Some(t.from_code.into());
        there.nowhere = true;
        return there;
    }
    let name = setup.map_or_else(|| host_of(address), |setup| setup.name.clone());
    let place = match setup {
        None => Some(address.trim().to_string()),
        Some(setup) => setup.address.clone(),
    };
    let mut there = SetupBoardThere::new(
        IconName::Worker,
        if name.is_empty() {
            SharedString::from(t.new_worker)
        } else {
            name.clone().into()
        },
    );
    there.unnamed = name.is_empty();
    if let Some(place) = place {
        there.nowhere = place.is_empty();
        there.place = Some(if place.is_empty() {
            t.no_address.into()
        } else {
            place.into()
        });
    }
    there.found = setup.is_some_and(|setup| setup.at > 0);
    there
}

/// Adding a worker: over SSH, as it goes; or with a code.
#[derive(IntoElement)]
pub struct AddWorkerDialog {
    id: ElementId,
    /// The workspace it joins, by name.
    workspace: SharedString,
    way: WorkerWay,
    on_way: Option<OnWay>,
    /// This Althar can reach the person's SSH keys; a Flatpak's can't, and adds with a code only.
    ssh: bool,
    address: String,
    on_address: Option<OnAddress>,
    /// What is wrong with the address, at its field.
    address_error: Option<SharedString>,
    on_add: Option<Then>,
    /// Adding it over SSH, once started.
    setup: Option<WorkerSetupView>,
    on_trust: Option<Then>,
    on_again: Option<Then>,
    on_stop: Option<Then>,
    /// Its check again, once added; and allowing its sandbox where only root may, with sudo over SSH.
    on_check_worker: Option<Then>,
    /// Asks the worker again whether it reaches its workspace, where it hasn't connected.
    on_reach: Option<Then>,
    on_allow: Option<Then>,
    /// The code, while that way is chosen.
    code: Option<WorkerCodeView>,
    /// No release can add a worker yet: said in place of both ways, until a setup has started.
    unavailable: Option<WorkerUnavailable>,
    /// Asks again whether one can, or for the code where it couldn't be given.
    on_check: Option<Then>,
    /// Check again is pressed and not yet answered.
    checking: bool,
    on_close: Then,
    /// At its foot, over SSH: reaching the workspace through Althar's relay from another network.
    relay: Option<AnyElement>,
    text: AddWorkerText,
}

impl AddWorkerDialog {
    pub fn new(
        id: impl Into<ElementId>,
        workspace: impl Into<SharedString>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AddWorkerDialog {
        AddWorkerDialog {
            id: id.into(),
            workspace: workspace.into(),
            way: WorkerWay::Ssh,
            on_way: None,
            ssh: true,
            address: String::new(),
            on_address: None,
            address_error: None,
            on_add: None,
            setup: None,
            on_trust: None,
            on_again: None,
            on_stop: None,
            on_check_worker: None,
            on_reach: None,
            on_allow: None,
            code: None,
            unavailable: None,
            on_check: None,
            checking: false,
            on_close: Rc::new(on_close),
            relay: None,
            text: words().kit.setup.add_worker,
        }
    }

    pub fn way(mut self, way: WorkerWay) -> AddWorkerDialog {
        self.way = way;
        self
    }

    pub fn on_way(
        mut self,
        on: impl Fn(WorkerWay, &mut Window, &mut App) + 'static,
    ) -> AddWorkerDialog {
        self.on_way = Some(Rc::new(on));
        self
    }

    pub fn ssh(mut self, ssh: bool) -> AddWorkerDialog {
        self.ssh = ssh;
        self
    }

    pub fn address(mut self, address: impl Into<String>) -> AddWorkerDialog {
        self.address = address.into();
        self
    }

    pub fn on_address(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> AddWorkerDialog {
        self.on_address = Some(Rc::new(on));
        self
    }

    pub fn address_error(mut self, error: Option<SharedString>) -> AddWorkerDialog {
        self.address_error = error;
        self
    }

    pub fn on_add(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_add = Some(Rc::new(on));
        self
    }

    pub fn setup(mut self, setup: Option<WorkerSetupView>) -> AddWorkerDialog {
        self.setup = setup;
        self
    }

    pub fn on_trust(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_trust = Some(Rc::new(on));
        self
    }

    pub fn on_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_again = Some(Rc::new(on));
        self
    }

    pub fn on_stop(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_stop = Some(Rc::new(on));
        self
    }

    pub fn on_check_worker(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AddWorkerDialog {
        self.on_check_worker = Some(Rc::new(on));
        self
    }

    pub fn on_reach(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_reach = Some(Rc::new(on));
        self
    }

    pub fn on_allow(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_allow = Some(Rc::new(on));
        self
    }

    pub fn code(mut self, code: Option<WorkerCodeView>) -> AddWorkerDialog {
        self.code = code;
        self
    }

    pub fn unavailable(mut self, unavailable: Option<WorkerUnavailable>) -> AddWorkerDialog {
        self.unavailable = unavailable;
        self
    }

    pub fn on_check(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddWorkerDialog {
        self.on_check = Some(Rc::new(on));
        self
    }

    pub fn checking(mut self, checking: bool) -> AddWorkerDialog {
        self.checking = checking;
        self
    }

    pub fn relay(mut self, relay: impl IntoElement) -> AddWorkerDialog {
        self.relay = Some(relay.into_any_element());
        self
    }

    /// Its words, where a consumer says them its own way.
    pub fn text(mut self, text: AddWorkerText) -> AddWorkerDialog {
        self.text = text;
        self
    }
}

/// What a press does, where there is something to do.
fn call(on: &Option<Then>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on = on.clone();
    move |_, window, cx| {
        if let Some(on) = &on {
            on(window, cx);
        }
    }
}

impl RenderOnce for AddWorkerDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            workspace,
            way,
            on_way,
            ssh,
            address,
            on_address,
            address_error,
            on_add,
            setup,
            on_trust,
            on_again,
            on_stop,
            on_check_worker,
            on_reach,
            on_allow,
            code,
            unavailable,
            on_check,
            checking,
            on_close,
            relay,
            text: t,
        } = self;
        let going = setup
            .as_ref()
            .is_some_and(|setup| !matches!(setup.phase, WorkerPhase::Failed | WorkerPhase::Done));
        // Added, and its check found what stops a task there: what to do about it.
        let unready = setup
            .as_ref()
            .is_some_and(|setup| setup.phase == WorkerPhase::Done && setup.at <= CHECK_STEP);
        // Checked, and its way back found wanting: it stays added, and Check again asks it again.
        let unreached = setup.as_ref().is_some_and(|setup| {
            setup.phase == WorkerPhase::Done
                && setup.at >= CONNECT_STEP
                && setup
                    .connect
                    .as_ref()
                    .is_some_and(|connect| connect.failed.is_some())
        });
        let chosen = if ssh { way } else { WorkerWay::Code };
        let blocked = setup.is_none() && unavailable.is_some();
        let button = |part: &'static str, label: &'static str| Button::new(sub(&id, part), label);
        let close = || {
            button("close", t.close)
                .on_click({
                    let on_close = on_close.clone();
                    move |_, window, cx| on_close(window, cx)
                })
                .into_any_element()
        };
        let check_again = || {
            on_check.as_ref().map(|_| {
                button("check", if checking { t.checking } else { t.check_again })
                    .variant(ButtonVariant::Signal)
                    .disabled(checking)
                    .on_click(call(&on_check))
                    .into_any_element()
            })
        };
        let actions: Vec<AnyElement> = if blocked
            || (chosen == WorkerWay::Code
                && code.as_ref().is_some_and(|code| code.failed.is_some()))
        {
            [Some(close()), check_again()]
                .into_iter()
                .flatten()
                .collect()
        } else if chosen == WorkerWay::Code {
            vec![close()]
        } else if let Some(setup) = setup.as_ref() {
            if setup.phase == WorkerPhase::Trust {
                vec![
                    button("stop", t.stop)
                        .on_click(call(&on_stop))
                        .into_any_element(),
                    button("trust", t.trust)
                        .variant(ButtonVariant::Signal)
                        .on_click(call(&on_trust))
                        .into_any_element(),
                ]
            } else if unreached {
                let reaching = setup
                    .connect
                    .as_ref()
                    .is_some_and(|connect| connect.reaching);
                [
                    Some(close()),
                    on_reach.as_ref().map(|_| {
                        button("reach", if reaching { t.checking } else { t.check_again })
                            .variant(ButtonVariant::Signal)
                            .disabled(reaching)
                            .on_click(call(&on_reach))
                            .into_any_element()
                    }),
                ]
                .into_iter()
                .flatten()
                .collect()
            } else if unready {
                [
                    Some(close()),
                    on_check_worker.as_ref().map(|_| {
                        button(
                            "check-worker",
                            if setup.checking {
                                t.checking
                            } else {
                                t.check_again
                            },
                        )
                        .variant(if setup.can_allow {
                            ButtonVariant::Default
                        } else {
                            ButtonVariant::Signal
                        })
                        .disabled(setup.checking)
                        .on_click(call(&on_check_worker))
                        .into_any_element()
                    }),
                    (setup.can_allow && on_allow.is_some()).then(|| {
                        button("allow", t.allow)
                            .variant(ButtonVariant::Signal)
                            .disabled(setup.checking)
                            .on_click(call(&on_allow))
                            .into_any_element()
                    }),
                ]
                .into_iter()
                .flatten()
                .collect()
            } else if setup.phase == WorkerPhase::Failed {
                [
                    Some(close()),
                    setup
                        .problem
                        .as_ref()
                        .is_none_or(|problem| problem.retry)
                        .then(|| {
                            button("again", t.again)
                                .variant(ButtonVariant::Signal)
                                .on_click(call(&on_again))
                                .into_any_element()
                        }),
                ]
                .into_iter()
                .flatten()
                .collect()
            } else if going {
                vec![
                    button("stop", t.stop)
                        .on_click(call(&on_stop))
                        .into_any_element(),
                ]
            } else {
                vec![close()]
            }
        } else {
            vec![
                button("cancel", t.cancel)
                    .on_click({
                        let on_close = on_close.clone();
                        move |_, window, cx| on_close(window, cx)
                    })
                    .into_any_element(),
                button("add", t.add)
                    .variant(ButtonVariant::Signal)
                    .submit(true)
                    .disabled(address.trim().is_empty())
                    .into_any_element(),
            ]
        };

        let title = t.title(&workspace);
        let mut dialog = Dialog::new(id.clone(), title.clone(), {
            let on_close = on_close.clone();
            move |window, cx| on_close(window, cx)
        })
        .holding(going)
        // Its steps, or what it found of its way back: higher, its buttons kept in sight.
        .tall(
            (chosen == WorkerWay::Ssh && setup.is_some())
                || (chosen == WorkerWay::Code
                    && code.as_ref().is_some_and(|code| code.waited.is_some())),
        )
        .actions(actions)
        .width(660.);
        if setup.is_none() && !blocked {
            dialog = dialog.description(t.note);
        }
        if chosen == WorkerWay::Ssh && setup.is_none() && !blocked {
            let on_add = on_add.clone();
            dialog = dialog.on_submit(move |window, cx| {
                if let Some(on_add) = &on_add {
                    on_add(window, cx);
                }
            });
        }

        let stage = stage_of(&Standing {
            chosen,
            blocked,
            setup: setup.as_ref(),
            address: &address,
            address_error: address_error.is_some(),
            code: code.as_ref(),
            unready,
            unreached,
        });
        let board = SetupBoard::new(
            sub(&id, "board"),
            stage,
            if chosen == WorkerWay::Ssh {
                "ssh"
            } else {
                "https"
            },
            SetupBoardHere {
                icon: IconName::House,
                name: workspace.clone(),
                place: Some(t.workspace_line.into()),
            },
            worker_card(chosen, setup.as_ref(), &address, &t),
        );

        // The one thing to type, as the dialog opens. The dialog gives the focus to its first control a frame after it
        // opens, so the field takes it in the draw after that, as `autoFocus` keeps it on the web.
        let focus = window.use_keyed_state((id.clone(), "opened"), cx, |window, cx| {
            let asked = Rc::new(Cell::new(false));
            let later = asked.clone();
            cx.on_next_frame(window, move |_, window, _| {
                later.set(true);
                window.refresh();
            });
            asked
        });
        let focus = focus.read(cx).clone();

        let method = (setup.is_none() && ssh && !blocked).then(|| {
            let on_way = on_way.clone();
            SetupMethod::new(
                sub(&id, "method"),
                t.title(&workspace),
                vec![
                    SegmentedOption::new("ssh", t.over_ssh),
                    SegmentedOption::new("code", t.with_code),
                ],
                Some(chosen.as_str().into()),
            )
            .on_change(move |value, window, cx| {
                if let Some(on_way) = &on_way {
                    on_way(
                        if value.as_ref() == "code" {
                            WorkerWay::Code
                        } else {
                            WorkerWay::Ssh
                        },
                        window,
                        cx,
                    );
                }
            })
        });
        let field = (chosen == WorkerWay::Ssh && setup.is_none() && !blocked).then(|| {
            let on_address = on_address.clone();
            let line = Field::new(sub(&id, "address-field"))
                .spell_check(false)
                .default_value(address.clone())
                .placeholder(t.address_placeholder)
                .focus_when(focus)
                .on_change(move |value, window, cx| {
                    if let Some(on_address) = &on_address {
                        on_address(value, window, cx);
                    }
                });
            let field = SetupField::new(sub(&id, "address"), t.address, line)
                .help(t.address_hint)
                .mono(true);
            match &address_error {
                Some(error) => field.problem(error.clone()),
                None => field,
            }
        });
        let reach = (chosen == WorkerWay::Ssh)
            .then_some(setup.as_ref())
            .flatten()
            .filter(|setup| setup.phase == WorkerPhase::Done)
            .and_then(|setup| setup.connect.as_ref())
            .and_then(|connect| connect.reach.clone());

        let adding = el(&STYLES, "adding")
            .element(board)
            .when(blocked, |adding| {
                let unavailable = unavailable.clone().unwrap_or_default();
                adding.child(
                    el(&STYLES, "stopped")
                        .tag("span")
                        .live(sub(&id, "stopped"))
                        .element(
                            Problem::new(sub(&id, "unavailable"), unavailable.title)
                                .size(ProblemSize::Small),
                        )
                        .when_some(unavailable.body, |stopped, body| {
                            stopped.child(el(&STYLES, "addressHint").tag("span").text(body))
                        }),
                )
            })
            .when_some(method, |adding, method| adding.element(method))
            .when_some(field, |adding, field| adding.element(field))
            .when(chosen == WorkerWay::Ssh && setup.is_some(), |adding| {
                let setup = setup.as_ref().expect("checked");
                adding.element(worker_steps(&id, setup, &workspace, &t))
            })
            .when_some(reach, |adding, reach| {
                adding.element(WorkerReachStrip::new(sub(&id, "reach"), reach))
            })
            .when(unreached, |adding| {
                adding.child(el(&STYLES, "addressHint").tag("span").text(t.stays_added))
            })
            .when(chosen == WorkerWay::Code && !blocked, |adding| {
                adding.child(worker_code(&id, code.as_ref(), &workspace, &t))
            })
            .when(chosen == WorkerWay::Ssh, |adding| {
                adding.when_some(relay, |adding, relay| adding.element(relay))
            });
        dialog.child(adding)
    }
}

/// Where step `index` of adding a worker stands.
fn step_state(setup: &WorkerSetupView, index: usize) -> SetupStepState {
    // Checked, it waits to connect: failed only where it found it can't reach its workspace.
    let connecting = setup.phase == WorkerPhase::Done && setup.at >= CONNECT_STEP;
    let unreached = connecting
        && setup
            .connect
            .as_ref()
            .is_some_and(|connect| connect.failed.is_some());
    let at = setup.at.min(CONNECT_STEP);
    if index < at || (setup.phase == WorkerPhase::Done && index > setup.at && index < CONNECT_STEP)
    {
        SetupStepState::Done
    } else if index == at {
        if connecting {
            if unreached {
                SetupStepState::Failed
            } else {
                SetupStepState::Now
            }
        } else if setup.phase == WorkerPhase::Failed
            || (setup.phase == WorkerPhase::Done && !setup.checking)
        {
            SetupStepState::Failed
        } else {
            SetupStepState::Now
        }
    } else {
        SetupStepState::Later
    }
}

/// Adding a worker over SSH, a step a line: what each did, the host key to trust, and where it stopped.
fn worker_steps(
    id: &ElementId,
    setup: &WorkerSetupView,
    workspace: &str,
    t: &AddWorkerText,
) -> SetupSteps {
    let labels = t.steps(workspace);
    let connecting = setup.phase == WorkerPhase::Done && setup.at >= CONNECT_STEP;
    let unreached = connecting
        && setup
            .connect
            .as_ref()
            .is_some_and(|connect| connect.failed.is_some());
    let coming = setup.progress.filter(|progress| progress.megabytes > 0.);
    let detail = |index: usize, state: SetupStepState| -> Option<String> {
        // Stopped at its last step: what that found takes the room; the ticks say enough of the rest.
        if unreached && index < CONNECT_STEP {
            return None;
        }
        if index == CONNECT_STEP && state == SetupStepState::Now {
            return Some(
                if setup
                    .connect
                    .as_ref()
                    .is_some_and(|connect| connect.reaching)
                {
                    t.reaching(workspace)
                } else {
                    t.connecting.to_string()
                },
            );
        }
        // Reaching it: the drawing says where.
        match (index, state) {
            (1, SetupStepState::Done) => setup.facts.clone(),
            (2, SetupStepState::Now) => coming.map(|coming| {
                let done = (coming.fraction * coming.megabytes).round();
                if coming.sending {
                    t.sent(done, coming.megabytes)
                } else {
                    t.downloading(done, coming.megabytes)
                }
            }),
            (2, SetupStepState::Done) => setup.version.as_deref().map(|version| t.checked(version)),
            (3, SetupStepState::Done) => Some(t.enrolled(workspace)),
            (4, SetupStepState::Done) => Some(t.started.to_string()),
            (5, SetupStepState::Done) => setup.checked.clone(),
            _ => None,
        }
    };
    let under = |index: usize, state: SetupStepState| -> Option<AnyElement> {
        let part = sub(id, format!("under-{index}"));
        if state == SetupStepState::Now
            && setup.phase == WorkerPhase::Trust
            && let Some(key) = &setup.host_key
        {
            let command = key_command(key.kind.as_deref());
            let note = El::new()
                .tag("span")
                .text(t.key_where.before)
                .child(el(&CODE, "code").tag("code").text(command))
                .text(t.key_where.after);
            return Some(
                SetupHostKey::new(
                    part,
                    t.first_time,
                    t.is_this_key(&setup.name),
                    key.fingerprint.clone(),
                )
                .note(note)
                .into_any_element(),
            );
        }
        if state == SetupStepState::Failed
            && index == CONNECT_STEP
            && let Some(failed) = setup
                .connect
                .as_ref()
                .and_then(|connect| connect.failed.clone())
        {
            return Some(SetupFailed::new(part, failed).into_any_element());
        }
        if state == SetupStepState::Failed
            && index != CONNECT_STEP
            && let Some(problem) = &setup.problem
        {
            let mut failed = SetupFailed::new(part, problem.title.clone());
            if let Some(body) = &problem.body {
                failed = failed.body(body.clone());
            }
            if let Some(command) = &problem.command {
                failed = failed.command(command.clone());
            }
            return Some(failed.into_any_element());
        }
        None
    };
    let steps = labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            let state = step_state(setup, index);
            let mut step = SetupStep::new(label, state);
            step.asks = setup.phase == WorkerPhase::Trust;
            step.detail = detail(index, state).map(IntoElement::into_any_element);
            step.progress = (index == 2 && state == SetupStepState::Now)
                .then_some(coming)
                .flatten()
                .map(|coming| SetupProgress {
                    fraction: coming.fraction as f32,
                    paused: false,
                });
            step.children = under(index, state);
            step
        })
        .collect();
    SetupSteps::new(sub(id, "steps"), t.title(workspace), steps)
}

/// The one-time code's way: the line to run on the machine, and the wait for it to call its workspace.
fn worker_code(
    id: &ElementId,
    code: Option<&WorkerCodeView>,
    workspace: &str,
    t: &AddWorkerText,
) -> El {
    if let Some(failed) = code.and_then(|code| code.failed.clone()) {
        return El::new()
            .element(Problem::new(sub(id, "code-failed"), failed).size(ProblemSize::Small));
    }
    let waiting = |part: &'static str, words: &'static str| {
        el(&STYLES, "making")
            .tag("span")
            .element(Spinner::new(sub(id, part)).size(SpinnerSize::Small))
            .text(words)
    };
    let way = el(&STYLES, "codeWay").child(
        el(&STYLES, "addressHint")
            .tag("span")
            .text(t.code_note(workspace)),
    );
    match code.and_then(|code| code.command.clone()) {
        None => way.child(waiting("making", t.making)),
        Some(command) => way
            .element(SetupCommand::new(sub(id, "command"), command))
            .child(waiting("waiting", t.waiting).live(sub(id, "says-waiting")))
            .when_some(code.and_then(|code| code.waited.clone()), |way, waited| {
                way.element(WorkerReachStrip::new(sub(id, "waited"), waited))
            }),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{
        Role, SharedString, TestAppContext, VisualTestContext, accesskit::Invalid, div,
    };
    use serde_json::json;

    use super::*;
    use crate::{
        computers::worker_reach_strip::WorkerReachTone,
        harness::{Count, app, click, frame, keys, named, nodes, of_role, open, painted, press},
    };

    /// The test app, with GPUI's inputs set up.
    fn app_with_input() -> gpui_kit::TestAppContext {
        let app = app();
        app.update(gpui_kit::base::init);
        app
    }

    fn running() -> WorkerSetupView {
        WorkerSetupView {
            name: "build-box".into(),
            ..WorkerSetupView::default()
        }
    }

    #[test]
    fn asks_for_the_address_in_a_field_named_for_it() {
        let mut app = app_with_input();
        let cx = open(&mut app, |_, _| {
            AddWorkerDialog::new("add", "This Mac", |_, _| {}).into_any_element()
        });
        frame(cx);
        let found = nodes(cx);
        let field = found
            .iter()
            .find(|node| node.node.role() == Role::TextInput)
            .expect("the address field");
        assert_eq!(field.node.label(), Some("SSH address"));
        let add = found
            .iter()
            .find(|node| node.node.label() == Some("Add worker"))
            .expect("Add worker");
        assert!(add.node.is_disabled(), "nothing to add yet");
    }

    #[test]
    fn says_the_steps_it_is_at() {
        let at = |phase, at| WorkerSetupView {
            phase,
            at,
            ..running()
        };
        let states = |setup: &WorkerSetupView| {
            (0..WORKER_STEP_COUNT)
                .map(|index| step_state(setup, index))
                .collect::<Vec<_>>()
        };
        use SetupStepState::{Done, Failed, Later, Now};
        assert_eq!(
            states(&at(WorkerPhase::Running, 2)),
            [Done, Done, Now, Later, Later, Later, Later]
        );
        // Added and checked: waiting for it to connect, its last step.
        assert_eq!(
            states(&at(WorkerPhase::Done, 6)),
            [Done, Done, Done, Done, Done, Done, Now]
        );
        // Stopped at its check.
        assert_eq!(
            states(&at(WorkerPhase::Done, 5))[5],
            Failed,
            "its check found what stops a task"
        );
        let unreached = WorkerSetupView {
            connect: Some(WorkerConnect {
                failed: Some("It can’t reach This Mac.".into()),
                ..WorkerConnect::default()
            }),
            ..at(WorkerPhase::Done, 6)
        };
        assert_eq!(states(&unreached)[6], Failed);
    }

    #[test]
    fn names_the_key_file_of_the_type_the_machine_offered() {
        assert_eq!(
            key_command(Some("RSA")),
            "ssh-keygen -lf /etc/ssh/ssh_host_rsa_key.pub"
        );
        assert_eq!(
            key_command(Some("ECDSA")),
            "ssh-keygen -lf /etc/ssh/ssh_host_ecdsa_key.pub"
        );
        assert_eq!(
            key_command(None),
            "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub"
        );
    }

    #[test]
    fn reads_the_host_of_an_address() {
        assert_eq!(host_of("build@build-box:2222"), "build-box");
        assert_eq!(host_of("ssh build@build-box"), "build-box");
        assert_eq!(host_of("[fe80::1]:22"), "[fe80::1]");
        assert_eq!(host_of(""), "");
    }

    #[test]
    fn draws_the_line_as_the_connection_stands() {
        let stage = |setup: Option<&WorkerSetupView>, address: &str, chosen| {
            stage_of(&Standing {
                chosen,
                blocked: false,
                setup,
                address,
                address_error: false,
                code: None,
                unready: false,
                unreached: false,
            })
        };
        assert_eq!(stage(None, "", WorkerWay::Ssh), SetupStage::Empty);
        assert_eq!(stage(None, "build@box", WorkerWay::Ssh), SetupStage::Draft);
        assert_eq!(stage(None, "", WorkerWay::Code), SetupStage::Draft);
        let done = WorkerSetupView {
            phase: WorkerPhase::Done,
            at: 6,
            ..running()
        };
        assert_eq!(
            stage(Some(&done), "", WorkerWay::Ssh),
            SetupStage::Connecting
        );
    }

    /// What the web tests' `dialog` hears.
    #[derive(Clone, Default)]
    struct Heard {
        add: Count,
        trust: Count,
        again: Count,
        stop: Count,
        reach: Count,
        allow: Count,
        check_worker: Count,
        ways: Rc<RefCell<Vec<WorkerWay>>>,
    }

    /// What varies between the web tests' dialogs.
    #[derive(Clone, Default)]
    struct With {
        way: WorkerWay,
        setup: Option<WorkerSetupView>,
        code: Option<WorkerCodeView>,
        address_error: Option<&'static str>,
        relay: Option<&'static str>,
        no_ssh: bool,
        workspace: Option<&'static str>,
    }

    /// The web tests' `dialog`: it holds the address typed, as their `Held` does.
    fn dialog<'a>(
        app: &'a mut TestAppContext,
        with: With,
        heard: &Heard,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        let address = Rc::new(RefCell::new(String::new()));
        let cx = open(app, move |_, _| {
            let h = heard.clone();
            let kept = address.clone();
            let mut dialog =
                AddWorkerDialog::new("add", with.workspace.unwrap_or("This Mac"), |_, _| {})
                    .way(with.way)
                    .ssh(!with.no_ssh)
                    .address(address.borrow().clone())
                    .address_error(with.address_error.map(SharedString::from))
                    .setup(with.setup.clone())
                    .code(with.code.clone())
                    .on_address(move |value, window, _| {
                        *kept.borrow_mut() = value.to_string();
                        window.refresh();
                    })
                    .on_way(move |way, _, _| h.ways.borrow_mut().push(way));
            let h = heard.clone();
            dialog = dialog.on_add(move |_, _| h.add.bump());
            let h = heard.clone();
            dialog = dialog.on_trust(move |_, _| h.trust.bump());
            let h = heard.clone();
            dialog = dialog.on_again(move |_, _| h.again.bump());
            let h = heard.clone();
            dialog = dialog.on_stop(move |_, _| h.stop.bump());
            let h = heard.clone();
            dialog = dialog.on_reach(move |_, _| h.reach.bump());
            let h = heard.clone();
            dialog = dialog.on_allow(move |_, _| h.allow.bump());
            let h = heard.clone();
            dialog = dialog.on_check_worker(move |_, _| h.check_worker.bump());
            if let Some(line) = with.relay {
                dialog = dialog.relay(div().child(line));
            }
            dialog.into_any_element()
        });
        frame(cx);
        frame(cx);
        cx
    }

    fn with_setup(setup: WorkerSetupView) -> With {
        With {
            setup: Some(setup),
            ..With::default()
        }
    }

    /// The web tests' `UNREACHED`: what a worker that can't reach its workspace found.
    fn unreached() -> WorkerReachView {
        serde_json::from_value(json!({
            "title": "build-box can’t reach This Mac",
            "line": "It’s on another network, 10.0.4.x, without Tailscale.",
            "ways": [
                {
                    "title": "Install Tailscale on build-box",
                    "body": "Signed in to the same tailnet as This Mac.",
                    "command": "curl -fsSL https://tailscale.com/install.sh | sh"
                },
                {
                    "title": "Or put it on This Mac’s network",
                    "body": "192.168.1.x, where This Mac is at 192.168.1.24."
                }
            ],
            "tried": [
                {
                    "address": "192.168.1.24:6770",
                    "via": "Local network",
                    "said": "No answer",
                    "answered": false
                },
                {
                    "address": "100.88.12.7:6770",
                    "via": "Tailscale",
                    "said": "build-box isn’t on Tailscale",
                    "answered": false
                }
            ]
        }))
        .expect("a reach")
    }

    fn reads(cx: &mut VisualTestContext, words: &str) {
        let said = painted(cx);
        assert!(said.contains(words), "no {words:?} in {said:?}");
    }

    fn unread(cx: &mut VisualTestContext, words: &str) {
        let said = painted(cx);
        assert!(!said.contains(words), "{words:?} in {said:?}");
    }

    /// The state of the last step, as its `data-state` says.
    fn last_step(cx: &mut VisualTestContext) -> String {
        frame(cx);
        cx.update(|window, _| althar_kit::observe::dom(window))
            .iter()
            .filter(|element| element.tag == "li")
            .filter_map(|element| {
                element
                    .attrs
                    .iter()
                    .find(|(name, _)| name == "data-state")
                    .map(|(_, value)| value.to_string())
            })
            .next_back()
            .expect("a step")
    }

    #[test]
    fn takes_an_ssh_address_as_for_a_workspace_and_adds_it_on_enter() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let cx = dialog(&mut app, With::default(), &heard);
        assert!(named(cx, Role::Dialog, "Add a worker to This Mac").is_some());
        let add = named(cx, Role::Button, "Add worker").expect("Add worker");
        assert!(add.node.is_disabled());
        cx.simulate_input("build@build-box");
        frame(cx);
        keys("enter", cx);
        assert_eq!(heard.add.get(), 1);
        let code = named(cx, Role::RadioButton, "With a code").expect("With a code");
        click(code.bounds.center(), cx);
        assert_eq!(*heard.ways.borrow(), [WorkerWay::Code]);
    }

    #[test]
    fn offers_the_relay_at_its_foot_over_ssh_not_with_a_code() {
        let mut app = app_with_input();
        let relay = Some("The relay’s line");
        let over = With {
            relay,
            ..With::default()
        };
        let cx = dialog(&mut app, over, &Heard::default());
        reads(cx, "The relay’s line");
        let mut app = app_with_input();
        let code = With {
            way: WorkerWay::Code,
            relay,
            ..With::default()
        };
        let cx = dialog(&mut app, code, &Heard::default());
        unread(cx, "The relay’s line");
    }

    #[test]
    fn says_what_is_wrong_with_the_address_at_its_field() {
        let mut app = app_with_input();
        let with = With {
            address_error: Some("That isn’t an SSH address."),
            ..With::default()
        };
        let cx = dialog(&mut app, with, &Heard::default());
        let field = of_role(cx, Role::TextInput).pop().expect("the field");
        assert_eq!(field.node.invalid(), Some(Invalid::True));
        assert_eq!(of_role(cx, Role::Alert).len(), 1);
        reads(cx, "That isn’t an SSH address.");
    }

    #[test]
    fn shows_its_steps_what_each_did_the_release_coming_and_stop_while_it_goes() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            at: 2,
            facts: Some("Linux · arm64 · 62 GB free".into()),
            progress: Some(WorkerProgress {
                fraction: 0.5,
                megabytes: 148.,
                sending: true,
            }),
            ..running()
        };
        let cx = dialog(&mut app, with_setup(setup), &heard);
        reads(cx, "build-box");
        reads(cx, "Linux · arm64 · 62 GB free");
        reads(cx, "Sending from this computer · 74 of 148 MB");
        press("Stop", cx);
        assert_eq!(heard.stop.get(), 1);
    }

    #[test]
    fn downloads_on_the_machine() {
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            at: 2,
            progress: Some(WorkerProgress {
                fraction: 0.25,
                megabytes: 100.,
                sending: false,
            }),
            ..running()
        };
        let cx = dialog(&mut app, with_setup(setup), &Heard::default());
        reads(cx, "Downloading · 25 of 100 MB");
    }

    #[test]
    fn asks_to_trust_the_machines_key_the_first_time_with_where_to_read_it_there() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            phase: WorkerPhase::Trust,
            host_key: Some(WorkerHostKey {
                fingerprint: "SHA256:abc".into(),
                kind: None,
            }),
            ..running()
        };
        let cx = dialog(&mut app, with_setup(setup), &heard);
        reads(cx, "Is this build-box’s key?");
        reads(cx, "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub");
        press("Trust and go on", cx);
        assert_eq!(heard.trust.get(), 1);
    }

    fn failed(at: usize, problem: WorkerProblem) -> WorkerSetupView {
        WorkerSetupView {
            phase: WorkerPhase::Failed,
            at,
            problem: Some(problem),
            ..running()
        }
    }

    #[test]
    fn says_where_it_stopped_and_what_to_do_with_try_again_where_it_can_help() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let problem = WorkerProblem {
            title: "Couldn’t sign in to build-box over SSH.".into(),
            body: Some("Check that this works:".into()),
            command: Some("ssh build-box".into()),
            retry: true,
        };
        let cx = dialog(&mut app, with_setup(failed(0, problem)), &heard);
        reads(cx, "Couldn’t sign in to build-box over SSH.");
        reads(cx, "ssh build-box");
        press("Try again", cx);
        assert_eq!(heard.again.get(), 1);
    }

    #[test]
    fn offers_no_try_again_where_nothing_can_be_installed_yet() {
        let mut app = app_with_input();
        let problem = WorkerProblem {
            title: "There’s no Althar release to install yet.".into(),
            retry: false,
            ..WorkerProblem::default()
        };
        let cx = dialog(&mut app, with_setup(failed(2, problem)), &Heard::default());
        assert!(named(cx, Role::Button, "Try again").is_none());
        assert!(named(cx, Role::Button, "Close").is_some());
    }

    fn done(at: usize) -> WorkerSetupView {
        WorkerSetupView {
            phase: WorkerPhase::Done,
            at,
            ..running()
        }
    }

    #[test]
    fn once_started_and_checked_waits_for_it_to_connect_its_last_step() {
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            version: Some("0.11.0".into()),
            checked: Some("Its sandbox starts, and Codex started.".into()),
            ..done(6)
        };
        let cx = dialog(&mut app, with_setup(setup), &Heard::default());
        reads(cx, "0.11.0, signature checked");
        reads(cx, "Signed by This Mac");
        reads(cx, "Starts with the machine, updates as it connects");
        reads(cx, "Its sandbox starts, and Codex started.");
        reads(cx, "Connect to This Mac");
        assert_eq!(last_step(cx), "now");
        reads(cx, "Waiting for it to connect");
        assert!(named(cx, Role::Button, "Close").is_some());
    }

    #[test]
    fn says_it_is_finding_out_whether_it_reaches_its_workspace() {
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            connect: Some(WorkerConnect {
                reaching: true,
                ..WorkerConnect::default()
            }),
            ..done(6)
        };
        let cx = dialog(&mut app, with_setup(setup), &Heard::default());
        reads(
            cx,
            "Not connected yet: checking whether it reaches This Mac",
        );
    }

    #[test]
    fn fails_its_last_step_where_it_cant_reach_its_workspace() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            checked: Some("Its sandbox starts.".into()),
            connect: Some(WorkerConnect {
                reaching: false,
                reach: Some(unreached()),
                failed: Some("It can’t reach This Mac.".into()),
            }),
            ..done(6)
        };
        let cx = dialog(&mut app, with_setup(setup), &heard);
        assert_eq!(last_step(cx), "failed");
        reads(cx, "It can’t reach This Mac.");
        // What the other steps did gives way to what this one found.
        unread(cx, "Its sandbox starts.");
        assert!(named(cx, Role::Region, "build-box can’t reach This Mac").is_some());
        reads(cx, "It’s on another network, 10.0.4.x, without Tailscale.");
        reads(cx, "curl -fsSL https://tailscale.com/install.sh | sh");
        reads(cx, "It stays added, and connects by itself once it can.");
        press("What it tried", cx);
        reads(cx, "build-box isn’t on Tailscale");
        press("Check again", cx);
        assert_eq!(heard.reach.get(), 1);
    }

    #[test]
    fn keeps_its_last_step_to_come_where_its_check_stopped_it() {
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            problem: Some(WorkerProblem {
                title: "Its agents’ sandbox can’t start on box.".into(),
                retry: true,
                ..WorkerProblem::default()
            }),
            ..done(5)
        };
        let cx = dialog(&mut app, with_setup(setup), &Heard::default());
        assert_eq!(last_step(cx), "later");
    }

    #[test]
    fn stops_at_its_check_where_it_found_what_stops_a_task() {
        let heard = Heard::default();
        let mut app = app_with_input();
        let setup = WorkerSetupView {
            can_allow: true,
            problem: Some(WorkerProblem {
                title: "Its agents’ sandbox can’t start on box.".into(),
                body: Some("Allow the worker’s once:".into()),
                command: Some("sudo sh -c x".into()),
                retry: true,
            }),
            ..done(5)
        };
        let cx = dialog(&mut app, with_setup(setup), &heard);
        reads(cx, "Its agents’ sandbox can’t start on box.");
        reads(cx, "sudo sh -c x");
        unread(cx, "Waiting for it to connect");
        press("Allow with sudo", cx);
        assert_eq!(heard.allow.get(), 1);
        press("Check again", cx);
        assert_eq!(heard.check_worker.get(), 1);
    }

    fn coded(code: WorkerCodeView) -> With {
        With {
            way: WorkerWay::Code,
            code: Some(code),
            ..With::default()
        }
    }

    const JOIN: &str = "curl … | sh -s -- join 'althar-worker1.x'";

    #[test]
    fn gives_a_codes_line_and_says_while_it_is_made() {
        let mut app = app_with_input();
        let with = With {
            workspace: Some("studio"),
            ..coded(WorkerCodeView::default())
        };
        let cx = dialog(&mut app, with, &Heard::default());
        reads(cx, "Making a code…");
        let mut app = app_with_input();
        let code = WorkerCodeView {
            command: Some(JOIN.into()),
            ..WorkerCodeView::default()
        };
        let cx = dialog(&mut app, coded(code), &Heard::default());
        reads(cx, JOIN);
        // Only what the person needs: the line, not how long it lasts or where the worker will show.
        unread(cx, "Works for");
        unread(cx, "once it connects");
        reads(cx, "Waiting for it to connect…");
    }

    #[test]
    fn says_the_ways_a_machine_reaches_its_workspace_once_nothing_used_the_code_in_a_while() {
        let mut app = app_with_input();
        let code = WorkerCodeView {
            command: Some(JOIN.into()),
            failed: None,
            waited: Some(WorkerReachView {
                title: "Nothing has used the code yet".into(),
                line: Some("If the line says it can’t reach This Mac:".into()),
                tone: Some(WorkerReachTone::Waiting),
                ways: unreached().ways,
                ..WorkerReachView::default()
            }),
        };
        let cx = dialog(&mut app, coded(code), &Heard::default());
        assert!(named(cx, Role::Region, "Nothing has used the code yet").is_some());
        reads(cx, "Install Tailscale on build-box");
        // Nothing to check again from here: the machine says why itself.
        assert!(named(cx, Role::Button, "Check again").is_none());
    }

    #[test]
    fn without_ssh_here_offers_only_the_code() {
        let mut app = app_with_input();
        let with = With {
            no_ssh: true,
            code: Some(WorkerCodeView {
                failed: Some("The workspace couldn’t make a code.".into()),
                ..WorkerCodeView::default()
            }),
            ..With::default()
        };
        let cx = dialog(&mut app, with, &Heard::default());
        assert!(named(cx, Role::RadioButton, "Over SSH").is_none());
        reads(cx, "The workspace couldn’t make a code.");
    }
}
