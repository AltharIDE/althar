//! Connect a workspace, drawn (the renderer's `ConnectWorkspace.tsx`, `Drawing.tsx`, `Distros.tsx` and `SetUp.tsx`): this
//! computer and the workspace joined by a line drawn as the connection stands, the workspace's card filling in as it's
//! typed and found, over what the dialog asks: what a workspace is, how to set one up, or the form, with the steps of a
//! setup as they go. Laid out by the renderer's own `Connect.module.css`, `SetUp.module.css` and `Workspaces.module.css`.
//!
//! One page becomes another as a morph, as the web's view transition has it: the page before is drawn again, still,
//! read from the model as it was ([`Connect::as_on`]), under the new one ([`PageTurn`]).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use althar_client::elsewhere::model::WslDistro;
use althar_kit::css::{El, Module, el};
use althar_kit::forced::{self, Kind};
use althar_kit::foundations::keys::{chord, keys};
use althar_kit::foundations::{Icon, IconName, ProjectInk, ProjectMark};
use althar_kit::motion::page_turn::PageTurn;
use althar_kit::motion::size_motion::size_motion;
use althar_kit::motion::{now, reduced_motion};
use althar_kit::observe::{Observe as _, still_copy};
use althar_kit::primitives::{
    Button, ButtonVariant, Caret, Code, CopyButton, CopyTone, Dialog, DialogWas, Disclosure,
    DisclosureTrigger, Field, Fold, LinkButton, LiveDot, OpenWith, Opening, Pressable, Problem,
    ProblemSize, SegmentedOption, Spinner, SpinnerSize,
};
use althar_kit::slot::Slotted;
use althar_kit_setup::setup_walk::{
    SetupBoard, SetupBoardHere, SetupBoardThere, SetupField, SetupMethod, SetupStage,
};
use althar_words::{Part, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement, ParentElement, Render,
    RenderOnce, Role, StatefulInteractiveElement as _, Styled as _, Task, Window, div, px,
};

use super::connect::{Connect, Method, Page, Stage, View};
use super::edit::OptionField;
use super::experimental::Experimental;
use super::setup::{BY_HAND, Other, Secondary, SetupView};
use super::steps_view::{Steps, left_to_do};
use crate::shared::words::device;

static CONNECT: Module = Module::new("renderer/features/workspaces/Connect.module.css");
static SET_UP: Module = Module::new("renderer/features/workspaces/SetUp.module.css");
static WORKSPACES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// Prints a workspace's identity on its host: a command, not words.
const STATUS_COMMAND: &str = "althar-host status";
const PAIR_COMMAND: &str = "althar-host pair";
const PROGRAM: &str = "althar-host";
const INSTALL_WSL: &str = "wsl --install";
/// The longest a host, or an option of its connection, is.
pub(super) const LONGEST_HOST: usize = 4096;
/// The longest a pairing code is.
const LONGEST_CODE: usize = althar_contract::transport::pairing::PAIRING_CODE_MAX_LENGTH;

type Press = Rc<dyn Fn(&mut Window, &mut App)>;
/// Opens a page in the person's browser.
pub type OpensPage = Rc<dyn Fn(&str, &mut App)>;

/// Connect a workspace, as a window shows it over its screens.
pub struct ConnectWorkspace {
    model: Rc<Connect>,
    /// The person's first workspace: it opens on what a workspace is.
    first: bool,
    /// Whether the dialog opened on a setup under way: its first field doesn't take the focus.
    under: bool,
    drawn: Cell<bool>,
    /// The last turn of a page shown, and since when.
    turn: Cell<Option<(u32, Instant)>>,
    close: Press,
    opens: OpensPage,
    experimental: Experimental,
    _telling: Task<()>,
}

impl ConnectWorkspace {
    /// `telling` is what tells the view its model changed, as long as it stands.
    pub fn new(
        model: Rc<Connect>,
        first: bool,
        close: impl Fn(&mut Window, &mut App) + 'static,
        opens: OpensPage,
        telling: Task<()>,
    ) -> ConnectWorkspace {
        ConnectWorkspace {
            under: model.outlives(),
            model,
            first,
            drawn: Cell::new(false),
            turn: Cell::new(None),
            close: Rc::new(close),
            opens,
            experimental: Experimental::default(),
            _telling: telling,
        }
    }

    /// Whether it says that workspaces are experimental, as claimed.
    pub fn saying(mut self, experimental: Experimental) -> ConnectWorkspace {
        self.experimental = experimental;
        self
    }
}

/// Words with a command in code or a link among them.
fn said_with<T>(line: El, parts: Vec<Part<T>>, item: impl Fn(T) -> AnyElement) -> El {
    parts.into_iter().fold(line, |line, part| match part {
        Part::Words(said) => line.text(said.into_owned()),
        Part::Item(one) => line.inline(item(one)),
    })
}

fn code(command: &'static str) -> AnyElement {
    Code::new().child(command).into_any_element()
}

impl ConnectWorkspace {
    /// A link out, to setting one up by hand.
    fn by_hand(&self) -> El {
        let t = &words().app.connections.drawing;
        let opens = self.opens.clone();
        el(&CONNECT, "aside")
            .tag("p")
            .text(t.not_running)
            .text(" ")
            .inline(
                LinkButton::new("by-hand", t.by_hand)
                    .link(true)
                    .on_click(move |_, _, cx| opens(BY_HAND, cx)),
            )
    }

    /// The drawing: the two computers, and the line between them.
    fn board(&self, setup: &SetupView) -> SetupBoard {
        let t = &words().app.connections.drawing;
        let model = &self.model;
        let (view, stage) = (model.view(), model.drawn(setup));
        let way = match view {
            View::Setup => model.route(),
            _ => model.method(),
        };
        let how = match (view, way) {
            (View::Intro, _) => words().app.connections.connect_workspace.always_on,
            (_, Method::Wsl) => "wsl",
            (_, Method::Ssh) => "ssh",
            (_, Method::Pair) => "https",
        };
        let stage = match (view, stage) {
            (View::Intro, _) => SetupStage::Intro,
            (View::Setup, _) => SetupStage::Setup,
            (_, Stage::Empty) => SetupStage::Empty,
            (_, Stage::Draft) => SetupStage::Draft,
            (_, Stage::Checking) => SetupStage::Checking,
            (_, Stage::Refused) => SetupStage::Refused,
            (_, Stage::Found) => SetupStage::Found,
            (_, Stage::Connecting) => SetupStage::Connecting,
            (_, Stage::Connected) => SetupStage::Connected,
        };
        let form = view == View::Form;
        let found = model.found().filter(|_| form);
        let (here, mut there) = if way == Method::Wsl && view != View::Intro {
            self.distro_card(form)
        } else {
            self.server_card(view)
        };
        there.revealed = found.is_some();
        there.reveal = found.map(|identity| chunked(&identity));
        there.aside = (form && model.stage() == Stage::Connected).then(|| {
            el(&CONNECT, "live")
                .tag("span")
                .element(LiveDot::new("connected"))
                .text(t.open)
                .into_any_element()
        });
        SetupBoard::new("connect-board", stage, how, here, there)
    }

    fn server_card(&self, view: View) -> (SetupBoardHere, SetupBoardThere) {
        let t = &words().app.connections.drawing;
        let here = SetupBoardHere {
            icon: IconName::Computer,
            name: device().This.into(),
            place: Some(t.can_sleep.into()),
        };
        let name = match view {
            View::Form => self.model.name().trim().to_owned(),
            _ => t.your_server.to_owned(),
        };
        let place = match view {
            View::Intro => None,
            View::Setup => Some((t.not_set_up_yet.to_owned(), true)),
            View::Form => {
                let place = self.model.place();
                Some(match (place.is_empty(), self.model.method()) {
                    (false, _) => (place, false),
                    (true, Method::Ssh) => (t.user_at_host.to_owned(), true),
                    (true, _) => (t.from_code.to_owned(), true),
                })
            }
        };
        let mut there = SetupBoardThere::new(
            IconName::Home,
            if name.is_empty() {
                t.new_workspace.to_owned()
            } else {
                name.clone()
            },
        );
        there.unnamed = name.is_empty();
        there.nowhere = place.as_ref().is_some_and(|(_, nowhere)| *nowhere);
        there.place = place.map(|(place, _)| place.into());
        there.found = view == View::Intro || (view == View::Form && self.model.found().is_some());
        // What it will hold: some projects of the person's, running.
        there.under = (view == View::Intro).then(|| {
            [
                ("prj_kestrel", ProjectInk::Clay),
                ("prj_ledger", ProjectInk::Moss),
                ("prj_atlas", ProjectInk::Indigo),
            ]
            .into_iter()
            .fold(el(&CONNECT, "shelf").tag("span"), |shelf, (seed, ink)| {
                shelf.element(ProjectMark::new(seed, ink).size(26.).running(true))
            })
            .into_any_element()
        });
        (here, there)
    }

    /// With a distro in WSL: this PC, and the distro inside it.
    fn distro_card(&self, form: bool) -> (SetupBoardHere, SetupBoardThere) {
        let t = &words().app.connections.wsl;
        let picked = self.model.wsl().picked;
        let here = SetupBoardHere {
            icon: IconName::Computer,
            name: device().This.into(),
            place: Some(t.windows.into()),
        };
        let name = if form {
            self.model.name()
        } else {
            picked
                .as_ref()
                .map(|picked| picked.name.clone())
                .unwrap_or_default()
        };
        let mut there = SetupBoardThere::new(
            IconName::Terminal,
            if name.is_empty() {
                t.a_distro.to_owned()
            } else {
                name.clone()
            },
        );
        there.unnamed = name.is_empty();
        there.nowhere = picked.is_none();
        there.found = picked.is_some();
        there.place = Some(
            match &picked {
                Some(picked) => t.form.line(picked.version.into(), picked.running, false),
                None => t.not_here_yet(device().this),
            }
            .into(),
        );
        (here, there)
    }

    /// The ways a computer becomes a workspace, as cards, and what the one chosen means.
    fn routes(&self) -> El {
        let t = &words().app.connections.drawing;
        let wsl_words = &words().app.connections.wsl;
        let (model, route) = (&self.model, self.model.route());
        let (installs, on_pc, wsl) = (model.sets_up(), model.on_pc(), model.wsl());
        let easiest = on_pc && wsl.easiest();
        let card = |way: Method, id, icon, title: &'static str, line: String, tag| {
            let choosing = model.clone();
            route_card(
                RouteCard {
                    id,
                    on: route == way,
                    icon,
                    title: title.to_owned(),
                    line,
                    tag,
                    quiet_tag: false,
                    disabled: false,
                    faint: false,
                },
                move |_, _| choosing.choose_route(way),
            )
        };
        let distro = || {
            let usable: Vec<_> = (wsl.distros().iter())
                .filter(|one| wsl.usable(one))
                .collect();
            let line = match &wsl.look {
                None => wsl_words.route.looking.to_owned(),
                Some(look) => wsl_words.route.line(
                    look.installed,
                    usable.len() as f64,
                    usable.first().map_or("", |one| one.name.as_str()),
                    device().this,
                ),
            };
            card(
                Method::Wsl,
                "route-wsl",
                IconName::Terminal,
                wsl_words.route.title,
                line,
                easiest.then_some(t.easiest),
            )
        };
        let mut routes = el(&CONNECT, "routes").on(div()
            .id("connect-routes")
            .role(Role::RadioGroup)
            .aria_label(t.how_to_set_up));
        if on_pc {
            routes = routes.attr("data-ways", "3");
        }
        routes = routes
            .when(easiest, |routes| routes.child(distro()))
            .child(card(
                Method::Ssh,
                "route-ssh",
                IconName::Terminal,
                t.over_ssh,
                if installs {
                    t.installs_for_you
                } else {
                    t.set_up_there
                }
                .to_owned(),
                (installs && !easiest).then_some(t.easiest),
            ))
            .child(card(
                Method::Pair,
                "route-pair",
                IconName::Globe,
                t.with_code,
                t.prints_one.to_owned(),
                None,
            ))
            .when(on_pc && !easiest, |routes| routes.child(distro()));
        let copy = || el(&CONNECT, "copy").tag("p");
        let detail = el(&CONNECT, "detail");
        let detail = match route {
            Method::Wsl if wsl.look.is_some() && wsl.distros().is_empty() => self.install_wsl(),
            Method::Wsl => detail.child(copy().text(wsl_words.route.linux(device().this))),
            Method::Ssh if installs => detail.child(said_with(
                copy(),
                t.any_server_installs("ssh", device().this, PROGRAM),
                code,
            )),
            Method::Ssh => detail
                .child(said_with(
                    copy(),
                    t.any_server_by_hand("ssh", device().this),
                    code,
                ))
                .child(self.by_hand()),
            Method::Pair => detail
                .child(term("$", PAIR_COMMAND.to_owned()))
                .child(copy().text(t.over_https))
                .child(self.by_hand()),
        };
        el(&CONNECT, "setup").child(routes).child(detail)
    }

    /// Where WSL has no distro, or isn't on this PC: how to install one.
    fn install_wsl(&self) -> El {
        let t = &words().app.connections.wsl.form;
        let installed = (self.model.wsl().look).is_none_or(|look| look.installed);
        let said = if installed {
            t.no_distro(device().this)
        } else {
            t.not_installed(device().this)
        };
        el(&CONNECT, "detail")
            .child(el(&CONNECT, "copy").tag("p").text(said))
            .child(term(">", INSTALL_WSL.to_owned()))
    }

    /// The form with WSL chosen: this PC's distros, to pick the one Althar sets up.
    fn distros(&self) -> El {
        let t = &words().app.connections.wsl.form;
        let wsl = self.model.wsl();
        let aside = |says: String| el(&CONNECT, "aside").tag("p").text(says);
        if wsl.failed {
            // Read out as it appears, as an alert is.
            return (aside(t.unread.to_owned()))
                .on(div().id("connect-unread").role(Role::Alert))
                .observed();
        }
        if wsl.look.is_none() {
            return working(t.looking);
        }
        if wsl.distros().is_empty() {
            return self.install_wsl();
        }
        let picked = wsl.picked.as_ref();
        let list = (wsl.distros().iter()).fold(
            el(&CONNECT, "distros").on(div()
                .id("connect-distros")
                .role(Role::RadioGroup)
                .aria_label(t.distros)),
            |list, one: &WslDistro| {
                let saved = wsl.saved.contains(&one.name);
                let (picking, name) = (self.model.clone(), one.name.clone());
                list.child(route_card(
                    RouteCard {
                        id: &one.name,
                        on: picked.is_some_and(|picked| picked.name == one.name),
                        icon: IconName::Terminal,
                        title: one.name.clone(),
                        line: t.line(one.version.into(), one.running, saved),
                        tag: one.default.then_some(t.default),
                        quiet_tag: true,
                        disabled: saved,
                        faint: saved || one.version == 1,
                    },
                    move |_, _| picking.pick_distro(&name),
                ))
            },
        );
        let again = self.model.clone();
        el(&CONNECT, "detail")
            .child(el(&CONNECT, "copy").tag("p").text(t.runs_inside))
            .child(list)
            .map(|detail| match picked {
                Some(picked) if picked.version == 1 => detail
                    .child(aside(t.version_one(&picked.name)))
                    .child(term(">", format!("wsl --set-version {} 2", picked.name))),
                Some(picked) if !picked.running && !wsl.saved.contains(&picked.name) => {
                    detail.child(aside(t.stopped(&picked.name)))
                }
                _ => detail,
            })
            .child(
                el(&CONNECT, "aside").tag("p").inline(
                    LinkButton::new("look-again", t.look_again)
                        .disabled(wsl.looking)
                        .on_click(move |_, _, _| again.look_again()),
                ),
            )
    }

    /// The server's address over SSH.
    fn host_field(&self, setup: &SetupView, focus: bool) -> SetupField {
        let t = &words().app.connections.drawing;
        let model = self.model.clone();
        let held = (setup.phase.is_some() && setup.problem.is_none())
            || self.model.stage() == Stage::Connecting;
        let line = Field::new(("ssh-host", self.model.resets() as usize))
            .spell_check(false)
            .default_value(self.model.target())
            .placeholder(t.host_placeholder)
            .max_length(LONGEST_HOST)
            .read_only(held)
            .focus_when(Rc::new(Cell::new(focus)))
            .on_change(move |value, _, _| model.set_target(value));
        let field = SetupField::new("connect-host", t.ssh_host, line).mono(true);
        match self.model.problem().or_else(|| self.model.refused()) {
            Some(problem) => field.problem(problem),
            None if self.model.installs() && setup.phase.is_none() => {
                field.help(words().app.connections.connect_workspace.installs_there)
            }
            None => field,
        }
    }

    /// A pairing code, and how to have one.
    fn code_field(&self, focus: bool) -> El {
        let t = &words().app.connections;
        let model = self.model.clone();
        let line = Field::new("pairing-code")
            .spell_check(false)
            .default_value(self.model.code())
            .masked(true)
            .max_length(LONGEST_CODE)
            .disabled(self.model.busy())
            .focus_when(Rc::new(Cell::new(focus)))
            .on_change(move |value, _, _| model.set_code(value));
        let named = |line: Field| SetupField::new("connect-code", t.drawing.pairing_code, line);
        let problem = self
            .model
            .problem()
            .filter(|_| self.model.found().is_none());
        if let Some(problem) = problem {
            return El::new().element(named(line).problem(problem));
        }
        // How to have one describes the field, as it is drawn under it.
        let unset = (self.model.sets_up()).then(|| t.connect_workspace.not_set_up.to_owned());
        let described: String = (t.connect_workspace)
            .code_help(PAIR_COMMAND.to_owned(), unset)
            .into_iter()
            .map(|part| match part {
                Part::Words(words) => words.into_owned(),
                Part::Item(item) => item,
            })
            .collect();
        let field = named(line.description(described));
        let setting = self.model.clone();
        let help = t.connect_workspace.code_help(
            code(PAIR_COMMAND),
            self.model.sets_up().then(|| {
                LinkButton::new("not-set-up", t.connect_workspace.not_set_up)
                    .on_click(move |_, _, _| setting.show_routes())
                    .into_any_element()
            }),
        );
        let help = said_with(el(&CONNECT, "note").tag("p"), help, |item| item);
        el(&CONNECT, "form").element(field).child(help)
    }

    fn name_field(&self) -> SetupField {
        let t = &words().app.connections.drawing;
        let model = self.model.clone();
        let held = matches!(self.model.stage(), Stage::Connecting | Stage::Connected);
        let line = Field::new("workspace-name")
            .default_value(self.model.name())
            // Another code's workspace has another name, until the person gives it one.
            .given_again_on(self.model.name())
            .placeholder(t.name_placeholder)
            .max_length(120)
            .disabled(held)
            .on_change(move |value, _, _| model.set_name(value));
        SetupField::new("connect-name", t.name, line)
    }

    /// The form: how it's reached, what it asks, and a setup's steps as they go.
    fn form(&self, setup: &SetupView, focus: bool) -> El {
        let (t, model) = (&words().app.connections, &self.model);
        let (method, stage) = (model.method(), model.stage());
        let (installs, installing) = (model.installs(), model.installing(setup));
        let found = model.found().is_some();
        let sets = method != Method::Pair;
        let done = setup.is_done();
        let mut form = el(&CONNECT, "form");
        if !installing && !done {
            form = form.element(self.methods());
        }
        form = match method {
            Method::Wsl if installing || done => form,
            Method::Wsl => form
                .child(self.distros())
                .when_some(model.refused(), |form, refused| {
                    form.element(refusal("setup-refused", refused))
                }),
            Method::Ssh => form.element(self.host_field(setup, focus)),
            Method::Pair => form.child(self.code_field(focus)),
        };
        if installing {
            form = form.child(Steps::new(self.opens.clone()).draw(setup));
        }
        if method == Method::Ssh && !found && stage != Stage::Checking && setup.phase.is_none() {
            form = form.element(self.options());
        }
        if found && !(installs && setup.stranger) {
            form = if installs && sets && done {
                // Althar made this workspace itself, over a key the person trusted or in a distro on this PC: there's
                // no identity to compare.
                form.child(self.installed(setup))
            } else if method == Method::Ssh {
                form.child(said_with(
                    el(&CONNECT, "note").tag("p"),
                    t.connect_workspace.same_identity(STATUS_COMMAND),
                    code,
                ))
            } else {
                let paired = t.connect_workspace.paired(model.relayed());
                form.child(el(&CONNECT, "note").tag("p").text(paired))
            };
            // A distro's workspace is named after it: Rename in Manage workspaces changes it.
            if method != Method::Wsl {
                form = form.element(self.name_field());
            }
        }
        // What went wrong with what was found, or in a distro, where no field has it.
        let later = method == Method::Wsl || (method == Method::Pair && found);
        form.when_some(model.problem().filter(|_| later), |form, problem| {
            form.element(refusal("connect-problem", problem))
        })
    }

    fn methods(&self) -> SetupMethod {
        let t = &words().app.connections;
        let (model, busy) = (self.model.clone(), self.model.busy());
        let option = |value: &'static str, label: &'static str| SegmentedOption {
            disabled: busy,
            ..SegmentedOption::new(value, label)
        };
        let mut options = Vec::new();
        if self.model.on_pc() {
            options.push(option("wsl", t.wsl.method));
        }
        options.push(option("pair", t.drawing.pairing_code));
        options.push(option("ssh", t.drawing.ssh));
        let value = match self.model.method() {
            Method::Wsl => "wsl",
            Method::Pair => "pair",
            Method::Ssh => "ssh",
        };
        SetupMethod::new(
            "connect-method",
            t.drawing.method,
            options,
            Some(value.into()),
        )
        .on_change(move |value, _, _| {
            model.choose_method(match value.as_ref() {
                "wsl" => Method::Wsl,
                "ssh" => Method::Ssh,
                _ => Method::Pair,
            });
        })
    }

    /// The connection's options, for a host that needs them.
    fn options(&self) -> Disclosure {
        let model = self.model.clone();
        let fields = option_fields(
            &self.model.options(),
            self.model.resets(),
            move |field, value, _| {
                model.set_option(field, value);
            },
        );
        more(
            "connect-options",
            &CONNECT,
            words().app.connections.drawing.options,
        )
        .child(Fold::new().bleed(false).child(fields))
    }

    /// Set up and found: what it is now, and anything still to do on the server, kept in view as it's named.
    fn installed(&self, setup: &SetupView) -> El {
        let wsl = &words().app.connections.wsl.form;
        el(&SET_UP, "install")
            .child(
                el(&SET_UP, "doneNote")
                    .tag("p")
                    .child(
                        el(&SET_UP, "doneTick")
                            .tag("span")
                            .glyph(Icon::new(IconName::Check).size(10.)),
                    )
                    .text(setup.done_note()),
            )
            .when(setup.in_wsl, |install| {
                // A distro's window is a keystroke away from this PC's: the one that goes between any workspaces.
                let between = chord(&[keys().r#mod, keys().shift, "H"]);
                let opens = wsl.opens(device().This, &setup.host, &between);
                install.child(el(&SET_UP, "note").tag("p").text(opens))
            })
            .when_some(setup.warning.as_deref(), |install, command| {
                install.element(left_to_do(command))
            })
    }

    /// The dialog's buttons.
    fn actions(&self, setup: &SetupView) -> Vec<AnyElement> {
        let t = &words().app.connections;
        let footer = self.model.footer(setup);
        let (model, close) = (self.model.clone(), self.close.clone());
        let mut actions = vec![match footer.secondary {
            // Stop and Cancel are one button, as the web's: it keeps focus from one to the other.
            Secondary::Stop => Button::new("connect-cancel", t.connect_workspace.stop)
                .on_click(move |_, _, _| model.stop())
                .into_any_element(),
            Secondary::Cancel => {
                let label = if footer.not_now {
                    t.connect_workspace.not_now
                } else {
                    t.connect_workspace.cancel
                };
                let dismisses = self.model.view() == View::Form;
                Button::new("connect-cancel", label)
                    .on_click(move |_, window, cx| {
                        if dismisses {
                            model.dismiss();
                        }
                        close(window, cx);
                    })
                    .into_any_element()
            }
        }];
        if let Some((other, main)) = footer.other {
            let label = match other {
                Other::Pick => t.wsl.form.another,
                _ => t.connect_workspace.send_from_here,
            };
            let model = self.model.clone();
            let mut button =
                Button::new("connect-other", label).on_click(move |_, _, _| model.other(other));
            if main {
                button = button.variant(ButtonVariant::Signal);
            }
            actions.push(button.into_any_element());
        }
        if let Some(main) = footer.main {
            let model = self.model.clone();
            let mut button = Button::new("connect-act", main.label)
                .busy(main.busy)
                .disabled(main.disabled)
                .on_click(move |_, _, _| model.submit());
            if main.signal {
                button = button.variant(ButtonVariant::Signal);
            }
            actions.push(button.into_any_element());
        }
        actions
    }
}

/// A way to choose, as a card: a way to set a workspace up, or a distro to set up.
struct RouteCard<'a> {
    id: &'a str,
    on: bool,
    icon: IconName,
    title: String,
    line: String,
    tag: Option<&'static str>,
    /// The tag says a fact (WSL's default), not a recommendation.
    quiet_tag: bool,
    disabled: bool,
    /// It can't be the one: a distro on WSL 1, or a workspace already.
    faint: bool,
}

fn route_card(card: RouteCard, on_pick: impl Fn(&mut Window, &mut App) + 'static) -> El {
    let id = gpui_kit::SharedString::from(card.id.to_owned());
    // Named by what it holds, as a button is.
    let name = match card.tag {
        Some(tag) => format!("{} {tag} {}", card.title, card.line),
        None => format!("{} {}", card.title, card.line),
    };
    let mut route = el(&CONNECT, "route").tag("button").id(id.clone()).on(div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_toggled(card.on.into())
        .when(!card.disabled, |route| {
            route
                .tab_index(0)
                .on_click(move |_, window, cx| on_pick(window, cx))
        }));
    route = route.attr("aria-checked", if card.on { "true" } else { "false" });
    if card.faint {
        route = route.attr("data-faint", "true");
    }
    if card.disabled {
        route = route.attr("disabled", "");
    }
    let title = el(&CONNECT, "routeTitle")
        .tag("span")
        .text(card.title)
        .when_some(card.tag, |title, tag| {
            let mut said = el(&CONNECT, "tag").tag("span").text(tag);
            if card.quiet_tag {
                said = said.attr("data-quiet", "true");
            }
            title.child(said)
        });
    route
        .observed()
        .child(
            el(&CONNECT, "glyph")
                .tag("span")
                .glyph(Icon::new(card.icon).size(14.)),
        )
        .child(
            el(&CONNECT, "words")
                .tag("span")
                .child(title)
                .child(el(&CONNECT, "routeLine").tag("span").text(card.line)),
        )
}

/// A command to run in a terminal, with Copy.
pub(super) fn term(prompt: &'static str, command: String) -> El {
    el(&CONNECT, "term")
        .child(el(&CONNECT, "prompt").tag("span").text(prompt))
        .child(el(&CONNECT, "command").tag("code").text(command.clone()))
        .child(
            el(&CONNECT, "termCopy")
                .element(CopyButton::new("copy-command", command).tone(CopyTone::OnDark)),
        )
        // The web's button is followed by where it says Copied aloud, empty here, which the row keeps a gap for.
        .child(El::new().tag("span"))
}

/// An identity in groups of four, for comparing by eye with what the host prints, with Copy.
fn chunked(identity: &str) -> AnyElement {
    let (kind, rest) = identity.split_once('_').unwrap_or((identity, ""));
    let groups: Vec<char> = rest.chars().collect();
    let shown = groups.chunks(4).fold(
        el(&CONNECT, "workspaceId")
            .tag("code")
            .on(div()
                .id("workspace-identity")
                .role(gpui_kit::Role::Code)
                .aria_label(identity.to_owned()))
            .observed()
            .child(el(&CONNECT, "kind").tag("span").text(format!("{kind}_"))),
        |shown, group| {
            let group: String = group.iter().collect();
            shown.child(el(&CONNECT, "group").tag("span").text(group))
        },
    );
    el(&CONNECT, "identity")
        .child(shown)
        .child(
            el(&CONNECT, "copyId")
                .element(CopyButton::new("copy-identity", identity.to_owned()).ghost(true)),
        )
        .into_any_element()
}

/// A workspace's identity, whole, with Copy: what `althar-host status` prints on its host.
pub(super) fn identity(workspace_id: &str) -> El {
    el(&WORKSPACES, "identity")
        .child(
            el(&WORKSPACES, "workspaceId")
                .tag("code")
                .text(workspace_id.to_owned()),
        )
        .child(el(&WORKSPACES, "copy").element(CopyButton::new(
            "copy-workspace-id",
            workspace_id.to_owned(),
        )))
}

/// Work under way, with what it is.
fn working(says: &'static str) -> El {
    el(&WORKSPACES, "working")
        .tag("output")
        .element(Spinner::new("connect-working").size(SpinnerSize::Small))
        .text(says)
}

/// A refused check, connection or setup, where no field has it.
fn refusal(id: &'static str, problem: String) -> Problem {
    Problem::new(id, problem).size(ProblemSize::Small)
}

/// What opens more under it: a button of the module's own look, `<button className={s.more}>`, never a link's underline.
#[derive(IntoElement)]
struct MoreButton {
    id: gpui_kit::ElementId,
    module: &'static Module,
    label: &'static str,
    opening: Opening,
}

impl RenderOnce for MoreButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted {
                expanded: self.opening.expanded,
                focus: Some(self.opening.focus),
                ..Slotted::default()
            },
            ..Pressable::new(
                self.id,
                self.label.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(self.module, "more")
            .tag("button")
            .pointer(pointer)
            .on(root)
            .finish(|button| button.observe().into_any_element())
            .text(self.label)
            .element(Caret::new())
    }
}

/// A line that opens more under it.
pub(super) fn more(id: &'static str, module: &'static Module, label: &'static str) -> Disclosure {
    let trigger = OpenWith(Box::new(move |opening: Opening| {
        let opens = MoreButton {
            id: (gpui_kit::ElementId::from(id), "trigger").into(),
            module,
            label,
            opening,
        };
        (opens.into_any_element(), true)
    }));
    // A column, so the line is as wide as its words, as an inline button is.
    Disclosure::new(id)
        .flex()
        .flex_col()
        .child(DisclosureTrigger::new(trigger))
}

/// A connection's options, a field each: its port, its SSH config, its profile and its launcher.
pub(super) fn option_fields(
    options: &super::edit::Options,
    resets: u32,
    on_change: impl Fn(OptionField, &str, &mut App) + Clone + 'static,
) -> El {
    let t = &words().app.connections.connect_workspace.options;
    let rows = [
        (OptionField::Port, "port", t.port, &options.port, "22", 5),
        (
            OptionField::Config,
            "config",
            t.config,
            &options.config,
            t.config_hint,
            LONGEST_HOST,
        ),
        (
            OptionField::Profile,
            "profile",
            t.profile,
            &options.profile,
            t.profile_hint,
            LONGEST_HOST,
        ),
        (
            OptionField::Launcher,
            "launcher",
            t.launcher,
            &options.launcher,
            PROGRAM,
            LONGEST_HOST,
        ),
    ];
    rows.into_iter().fold(
        el(&WORKSPACES, "options"),
        |fields, (field, id, label, value, hint, longest)| {
            let changes = on_change.clone();
            fields.child(
                el(&WORKSPACES, "option")
                    .tag("label")
                    .child(El::new().tag("span").text(label))
                    .element(
                        Field::new((gpui_kit::ElementId::from(id), format!("option-{resets}")))
                            .spell_check(false)
                            .default_value(value.clone())
                            .placeholder(hint)
                            .aria_label(label)
                            .max_length(longest)
                            .on_change(move |value, _, cx| changes(field, value, cx)),
                    ),
            )
        },
    )
}

impl ConnectWorkspace {
    fn title(&self) -> &'static str {
        let t = &words().app.connections.connect_workspace;
        match self.model.view() {
            View::Intro => t.title.intro,
            View::Setup => t.title.setup,
            View::Form => t.title.form,
        }
    }

    /// Its steps, what it set up, or WSL's distros to pick from: more of the window, its buttons kept in sight.
    fn tall(&self, setup: &SetupView) -> bool {
        let model = &self.model;
        model.view() == View::Form
            && ((model.installs() && model.method() != Method::Pair && setup.phase.is_some())
                || model.method() == Method::Wsl)
    }

    /// What is under the drawing.
    fn page(&self, setup: &SetupView, focus: bool) -> El {
        let t = &words().app.connections.connect_workspace;
        let body = el(&CONNECT, "body").when_some(self.experimental.notice(&CONNECT), El::child);
        match self.model.view() {
            View::Intro => body.child(
                el(&CONNECT, "intro")
                    .child(
                        el(&CONNECT, "lede")
                            .tag("h3")
                            .id("connect-lede")
                            .on(div()
                                .id("connect-lede")
                                .role(Role::Heading)
                                .aria_level(3)
                                .aria_label(t.lede(device().this)))
                            .observed()
                            .text(t.lede(device().this)),
                    )
                    .child(el(&CONNECT, "copy").tag("p").text(t.intro)),
            ),
            View::Setup => body.child(self.routes()),
            View::Form => body.child(self.form(setup, focus)),
        }
    }

    /// How far a press is into turning the page, and the page it turned from; none once it has settled, and with less
    /// motion.
    fn turning(&self, window: &mut Window, cx: &App) -> Option<(PageTurn, Page)> {
        let (turns, from) = self.model.turned()?;
        let since = match self.turn.get() {
            Some((shown, since)) if shown == turns => since,
            _ => {
                let since = now(cx);
                self.turn.set(Some((turns, since)));
                since
            }
        };
        if reduced_motion(cx) {
            return None;
        }
        let turn = PageTurn::at(now(cx).saturating_duration_since(since))?;
        window.request_animation_frame();
        Some((turn, from))
    }
}

impl Render for ConnectWorkspace {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<ConnectWorkspace>,
    ) -> impl IntoElement {
        let (model, first) = (self.model.clone(), self.first);
        // Connected, and shown so: the dialog goes, once this frame is drawn.
        if model.over() {
            let close = self.close.clone();
            window.defer(cx, move |window, cx| close(window, cx));
        }
        let view = model.view();
        let setup = model.setup();
        // The first field takes the keys as the dialog opens; a method chosen after keeps focus on its switch.
        let opening = !self.drawn.replace(true);
        let focus = opening && !first && !self.under && !model.switched();
        let turning = self.turning(window, cx);
        // The page before, still, under the one it becomes.
        let was = turning.map(|(turn, page)| {
            model.as_on(page, || {
                let still = div()
                    .id("connect-was")
                    .relative()
                    .opacity(turn.page_out())
                    .child(self.page(&setup, false))
                    .child(div().absolute().inset_0().occlude());
                let dialog = DialogWas {
                    title: self.title().into(),
                    back: page.view == View::Setup,
                    tall: self.tall(&setup),
                    actions: self.actions(&setup),
                };
                (turn, dialog, self.board(&setup), still)
            })
        });
        let (dialog_was, board_was, page_was) = match was {
            Some((turn, dialog, board, still)) => {
                (Some((turn, dialog)), Some((turn, board)), Some(still))
            }
            None => (None, None, None),
        };
        let (shows, under) = turning.map_or((1., 0.), |(turn, _)| turn.page_in());
        let body = size_motion("connect-body").glides(turning.is_some()).child(
            div()
                .relative()
                .when_some(page_was, |body, was| {
                    body.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w_full()
                            .child(still_copy(was.into_any_element())),
                    )
                })
                .child(
                    div()
                        .relative()
                        .top(px(under))
                        .opacity(shows)
                        .child(self.page(&setup, focus)),
                ),
        );
        let title = self.title();
        // Closed while a workspace is being set up, the setup goes on, on the window's workspaces chip.
        let (close, submits) = (self.close.clone(), model.clone());
        let mut dialog = Dialog::new("connect-workspace", title, move |window, cx| {
            close(window, cx);
        })
        .width(660.)
        .holding(model.holding())
        .tall(self.tall(&setup))
        .turning(dialog_was)
        .on_submit(move |_, _| submits.submit())
        .actions(self.actions(&setup));
        if view == View::Setup {
            let back = model.clone();
            dialog = dialog.on_back(move |_, _| back.back(first));
        }
        let board = self.board(&setup).turning(board_was);
        dialog
            .child(el(&CONNECT, "drawing").element(board))
            .child(body)
    }
}

impl Drop for ConnectWorkspace {
    fn drop(&mut self) {
        self.model.closed();
    }
}
