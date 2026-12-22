//! `screens/WorkspaceWelcome`: a workspace with no projects yet, opened in a window. The first time, a short tour on a
//! card: what the workspace is (its name, its cores, memory and room, its system and tools), then what work on it has
//! there (its agents, git, its code hosts), each one that isn't ready with the one thing that makes it so. Then the card
//! opens into the window while Althar's light rises, onto the arrival: "Welcome to runner-1", and its ways in, each drawn
//! as what's behind it. Skip goes straight there, and every visit after starts there. A repository's address pasted
//! anywhere goes straight in. An older workspace has its update in place of the ways in
//! ([`crate::update_workspace`]).
//!
//! It only draws: the consumer reads the workspace and does what's pressed.
//!
//! - The web morphs a page's title and line into the next's by still copies of the page (`morph.ts`), which the engine has
//!   no way to take: here the next page's words come in as they do on the first, and the card's paper still grows into the
//!   window.
//! - `.light`'s `mask-image` isn't drawn by the engine: the ground is drawn over the light by what the mask lets go of.

mod arrival;
mod pages;

use std::rc::Rc;
use std::time::Duration;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, el},
    dom::focus_quietly,
    foundations::{
        Brand, BrandMark, Icon, IconName, Light, ProjectInk, device::device, vocabulary::TaskStatus,
    },
    motion::{Timing, reduced_motion},
    observe::Observe as _,
    primitives::{Button, ButtonVariant, LinkButton, StepTrack, after_frame, track_of},
    theme::colour,
};
use althar_tokens::{CubicBezier, Easing};
use althar_words::{types::WorkspaceWelcomeText, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, ElementId, Entity, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
    base::{Transition, transition},
    div, linear_color_stop, linear_gradient, relative,
};
use serde::Deserialize;

use crate::account_door::{Press, nothing};
use crate::update_workspace::WorkspaceUpdateOffer;
use crate::whats_new::sub;

static STYLES: Module = Module::new("screens/WorkspaceWelcome/WorkspaceWelcome.module.css");

/// How long Copied says so on its button.
const COPIED_FOR: Duration = Duration::from_millis(1600);
/// The card opening into the window.
const OPENING: Duration = Duration::from_millis(1300);
const GROWING: Timing = Timing {
    duration: Duration::from_millis(960),
    easing: Easing::CubicBezier(CubicBezier::new(0.55, 0., 0.15, 1.)),
};
/// How tall the light stands on the card, of the stage, and how long it takes to rise.
const LOW: f32 = 0.55;
const RISING: Duration = Duration::from_millis(1400);
/// `.touring`'s padding, round the card.
const PADDING: f32 = 28.;

/// The room on the disk projects go on, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct WorkspaceDisk {
    pub free: f64,
    pub size: f64,
}

/// What the workspace's computer is, as it says.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WorkspaceMachine {
    /// As the system names itself: Ubuntu 24.04.1 LTS.
    pub system: SharedString,
    pub cores: u32,
    /// In bytes.
    pub memory: f64,
    /// None where it couldn't be read.
    pub disk: Option<WorkspaceDisk>,
}

/// How something work on the workspace needs stands there.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NeedState {
    Ready,
    /// Installed and signed out: its own command for signing in, run in a terminal on the workspace.
    SignedOut {
        command: SharedString,
    },
    /// Not installed: its maker's page on installing it, where there's one.
    Missing {
        #[serde(default)]
        guide: Option<SharedString>,
    },
    /// Couldn't be checked, and why, in a sentence.
    Unchecked {
        why: SharedString,
    },
    /// A code host it isn't connected to, connected from the window.
    Connect,
}

/// Something work on the workspace needs: an agent, git, a code host.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WelcomeNeed {
    pub id: SharedString,
    pub name: SharedString,
    /// Its mark; without one, `icon`.
    #[serde(default)]
    pub brand: Option<Brand>,
    #[serde(default)]
    pub icon: Option<IconName>,
    /// What else says how it stands, in a few words: its version, who it's signed in as.
    #[serde(default)]
    pub note: Option<SharedString>,
    #[serde(flatten)]
    pub state: NeedState,
}

impl WelcomeNeed {
    fn ready(&self) -> bool {
        self.state == NeedState::Ready
    }

    /// Its mark: a brand's, or an icon.
    fn mark(&self, size: f32) -> El {
        let mark = El::new().tag("svg");
        match self.brand {
            Some(brand) => mark.styling(BrandMark::new(brand).size(size)),
            None => mark.styling(Icon::new(self.icon.unwrap_or(IconName::Plug)).size(size)),
        }
    }

    /// What it says beside its name: how it stands where it isn't ready, else its note.
    fn said(&self, t: &WorkspaceWelcomeText) -> Option<SharedString> {
        match &self.state {
            NeedState::SignedOut { .. } => Some(t.signed_out.clone().into()),
            NeedState::Missing { .. } => Some(t.missing.clone().into()),
            NeedState::Unchecked { why } => Some(why.clone()),
            NeedState::Connect => Some(t.not_connected.clone().into()),
            NeedState::Ready => self.note.clone(),
        }
    }

    /// As the web's `data-state` names it.
    fn state_name(&self) -> &'static str {
        match self.state {
            NeedState::Ready => "ready",
            NeedState::SignedOut { .. } => "signedOut",
            NeedState::Missing { .. } => "missing",
            NeedState::Unchecked { .. } => "unchecked",
            NeedState::Connect => "connect",
        }
    }
}

/// A repository or a project, as a door's art draws its mark.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WelcomeMark {
    pub id: SharedString,
    pub ink: ProjectInk,
}

/// The repositories found on the workspace, by where they are (~/code/site).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FoundThere {
    #[default]
    Looking,
    /// They couldn't be looked for.
    Failed,
    At(Vec<SharedString>),
}

/// A way a new project's code comes in: `Here`, one of this computer's projects, cloned on the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceDoor {
    Clone,
    Here,
    Folder,
    Fresh,
}

/// What the welcome shows, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceWelcomeProps {
    /// The workspace, by its name: runner-1.
    pub name: SharedString,
    /// Where it's reached, over its name: althar@runner-1.
    pub at: SharedString,
    /// What its computer is; none while it's asked.
    pub machine: Option<WorkspaceMachine>,
    /// git there, by its version, where it has it.
    pub git: Option<SharedString>,
    /// What work there needs, as it stands there; none while it's read.
    pub needs: Option<Vec<WelcomeNeed>>,
    /// The newest of its repositories on the code hosts it's connected to, drawn on the clone door.
    pub repositories: Vec<WelcomeMark>,
    /// This computer's projects whose code is on a host, to clone there: their door, or none.
    pub here: Vec<WelcomeMark>,
    pub found: FoundThere,
    /// The workspace is older than making projects from a window: its update, in place of the ways in, and no tour.
    pub update: Option<WorkspaceUpdateOffer>,
    /// It makes projects, but is older than setting it up from the window: its update, under what it has.
    pub behind: Option<WorkspaceUpdateOffer>,
    /// The tour was seen on this workspace before: it starts on the arrival.
    pub toured: bool,
}

type ById = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

type OnDoor = Rc<dyn Fn(WorkspaceDoor, &mut Window, &mut App)>;
type OnCommand = Rc<dyn Fn(&SharedString, &SharedString, &mut Window, &mut App)>;

/// What's pressed in it.
#[derive(Clone)]
struct Does {
    update: Option<Press>,
    cancel_update: Option<Press>,
    check_again: Option<Press>,
    sign_in: Option<ById>,
    connect: Option<ById>,
    door: OnDoor,
    /// Copies a command, and says so on the button of the need named.
    copy: OnCommand,
    guide: ById,
}

type OnPaste = Rc<dyn Fn(&str, &mut Window, &mut App) -> bool>;

#[derive(IntoElement)]
pub struct WorkspaceWelcome {
    id: ElementId,
    props: WorkspaceWelcomeProps,
    does: Does,
    on_copy: ById,
    on_toured: Press,
    on_paste: Option<OnPaste>,
    style: StyleRefinement,
}

impl WorkspaceWelcome {
    pub fn new(id: impl Into<ElementId>, props: WorkspaceWelcomeProps) -> WorkspaceWelcome {
        WorkspaceWelcome {
            id: id.into(),
            props,
            does: Does {
                update: None,
                cancel_update: None,
                check_again: None,
                sign_in: None,
                connect: None,
                door: Rc::new(|_, _, _| {}),
                copy: Rc::new(|_, _, _, _| {}),
                guide: Rc::new(|_, _, _| {}),
            },
            on_copy: Rc::new(|_, _, _| {}),
            on_toured: nothing(),
            on_paste: None,
            style: StyleRefinement::default(),
        }
    }

    /// Update pressed, or Try again: the window updates the workspace itself, or asks first.
    pub fn on_update(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.does.update = Some(Rc::new(on));
        self
    }

    /// Not now, asked before a release that moves the workspace's data.
    pub fn on_cancel_update(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.does.cancel_update = Some(Rc::new(on));
        self
    }

    /// Check again pressed, where the workspace was updated by hand.
    pub fn on_check_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.does.check_again = Some(Rc::new(on));
        self
    }

    /// Sign in pressed on an agent signed out there, by its id. Without it, its command is copied.
    pub fn on_sign_in(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.does.sign_in = Some(Rc::new(on));
        self
    }

    /// Connect pressed on a code host, by its id. Without it, no host is offered.
    pub fn on_connect(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.does.connect = Some(Rc::new(on));
        self
    }

    /// A way in pressed.
    pub fn on_door(mut self, on: impl Fn(WorkspaceDoor, &mut Window, &mut App) + 'static) -> Self {
        self.does.door = Rc::new(on);
        self
    }

    /// Something pasted anywhere but a field: true where it was a repository's address, taken in as a clone.
    pub fn on_paste(mut self, on: impl Fn(&str, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.on_paste = Some(Rc::new(on));
        self
    }

    /// The tour was ended or skipped.
    pub fn on_toured(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toured = Rc::new(on);
        self
    }

    /// Copies a command to the clipboard.
    pub fn on_copy(mut self, on: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_copy = Rc::new(on);
        self
    }

    /// Opens a maker's page on installing their tool, in the browser.
    pub fn on_guide(mut self, on: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.does.guide = Rc::new(on);
        self
    }
}

impl Styled for WorkspaceWelcome {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The tour's last page, which is the arrival.
const LAST: usize = 2;

/// What it keeps from one frame to the next.
struct Kept {
    /// Whether this visit tours, settled as it opens: seen once, every visit after starts on the arrival.
    touring: bool,
    page: usize,
    ended: bool,
    /// How many times the card opened into the window, so each opening plays.
    opened: usize,
    /// The need whose command was copied a moment ago, and which press it was.
    copied: Option<SharedString>,
    copies: usize,
}

fn text() -> WorkspaceWelcomeText {
    words().kit.screens.workspace_welcome(device().this)
}

/// A name a letter at a time, each clearing where it stands; read as a whole by its heading.
fn letters(name: &str) -> El {
    use unicode_segmentation::UnicodeSegmentation as _;
    el(&STYLES, "name")
        .tag("span")
        .attr("aria-hidden", "true")
        .children(name.graphemes(true).enumerate().map(|(i, letter)| {
            El::new()
                .tag("span")
                .style("--i", i.to_string())
                .text(letter.to_owned())
        }))
}

/// What a need that isn't ready takes: its sign-in, started (or its command to copy, where it can't be), its walk to
/// connect it, or its maker's page.
fn fix(
    id: &ElementId,
    workspace: &str,
    need: &WelcomeNeed,
    copied: Option<&SharedString>,
    does: &Does,
    t: &WorkspaceWelcomeText,
) -> Option<AnyElement> {
    use althar_kit::primitives::ButtonSize;
    let button = |says: String| {
        let id = ElementId::from((id.clone(), format!("fix-{}", need.id)));
        Button::new(id, says).size(ButtonSize::Small)
    };
    let by_id = |button: Button, does: ById| {
        let need = need.id.clone();
        button.on_click(move |_, window, cx| does(&need, window, cx))
    };
    let made = match (&need.state, &does.sign_in, &does.connect) {
        (NeedState::Connect, _, Some(connect)) => by_id(button(t.connect.clone()), connect.clone())
            .aria_label(t.connect_label(&need.name, workspace)),
        (NeedState::SignedOut { .. }, Some(sign_in), _) => {
            by_id(button(t.sign_in.clone()), sign_in.clone())
                .aria_label(t.sign_in_label(&need.name, workspace))
        }
        (NeedState::SignedOut { command }, None, _) => {
            let says = copied == Some(&need.id);
            let (need_id, command, copy) = (need.id.clone(), command.clone(), does.copy.clone());
            button(if says {
                t.copied.clone()
            } else {
                t.copy.clone()
            })
            .icon(if says {
                IconName::Check
            } else {
                IconName::Copy
            })
            .aria_label(t.copy_label(&need.name))
            .on_click(move |_, window, cx| copy(&need_id, &command, window, cx))
        }
        (NeedState::Missing { guide: Some(guide) }, _, _) => {
            let (guide, open) = (guide.clone(), does.guide.clone());
            let id = ElementId::from((id.clone(), format!("guide-{}", need.id)));
            return Some(
                LinkButton::new(id, t.guide.clone())
                    .class(&STYLES, "needLink")
                    .on_click(move |_, window, cx| open(&guide, window, cx))
                    .into_any_element(),
            );
        }
        _ => return None,
    };
    Some(made.into_any_element())
}

/// The ground over the light, by what `.light`'s mask lets go of: all of it over the top 18%, 45% at 58%, none at its foot.
fn veil(cx: &App) -> AnyElement {
    let ground = colour(cx.theme().tokens.n_2);
    let part = |share: f32, from: f32, to: f32| {
        div()
            .w_full()
            .h(relative(share))
            .flex_none()
            .bg(linear_gradient(
                180.,
                linear_color_stop(ground.opacity(from), 0.),
                linear_color_stop(ground.opacity(to), 1.),
            ))
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .flex_col()
        .child(part(0.18, 1., 1.))
        .child(part(0.4, 1., 0.45))
        .child(part(0.42, 0.45, 0.))
        .into_any_element()
}

/// The page turned to `to`: the tour ends as it reaches the arrival, and focus follows the page.
type Turn = Rc<dyn Fn(usize, &mut Window, &mut App)>;

impl WorkspaceWelcome {
    fn turning(&self, kept: &Entity<Kept>, window: &mut Window, cx: &mut App) -> Turn {
        let title = focus_handle(&sub(&self.id, "title"), window, cx);
        let next = focus_handle(&sub(&self.id, "next"), window, cx);
        let (kept, on_toured) = (kept.clone(), self.on_toured.clone());
        Rc::new(move |to, window, cx| {
            let to = to.min(LAST);
            let was = kept.read(cx).page;
            if to == was {
                return;
            }
            let ends = to == LAST && !kept.read(cx).ended;
            kept.update(cx, |kept, cx| {
                kept.page = to;
                kept.ended |= ends;
                kept.opened += usize::from(to == LAST);
                cx.notify();
            });
            if ends {
                on_toured(window, cx);
            }
            // Opened, onto the arrival's title; on the card, onto Next, which stays put between pages.
            if to == LAST || was == LAST {
                let onto = if to == LAST { &title } else { &next }.clone();
                after_frame(window, cx, move |window, cx| {
                    focus_quietly(&onto, None, window, cx);
                });
            }
            window.refresh();
        })
    }

    /// The card's head: whose welcome it is, the track of its pages, and Skip, or Back once it is open.
    fn head(&self, page: usize, turn: &Turn, t: &WorkspaceWelcomeText) -> El {
        let name = self.props.name.clone();
        let pages = [&t.pages.workspace, &t.pages.ready, &t.pages.projects].map(String::as_str);
        let track = StepTrack::new(sub(&self.id, "track"), track_of(&pages, page, page, false))
            .status(TaskStatus::Running)
            .labels(true)
            .label(t.track.clone())
            .class(&STYLES, "track");
        let (open, turn) = (page == LAST, turn.clone());
        let skip = if open {
            LinkButton::new(sub(&self.id, "back"), t.back.clone())
        } else {
            LinkButton::new(sub(&self.id, "skip"), t.skip.clone()).aria_label(t.skip_label.clone())
        }
        .class(&STYLES, "skip")
        .on_click(move |_, window, cx| turn(if open { page - 1 } else { LAST }, window, cx));
        el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "brand")
                    .tag("span")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Home).size(16.)),
                    )
                    .child(el(&STYLES, "brandName").tag("span").text(name)),
            )
            .element(track)
            .element(skip)
    }

    fn foot(
        &self,
        page: usize,
        turn: &Turn,
        t: &WorkspaceWelcomeText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let (back, on) = (turn.clone(), turn.clone());
        let back = (page > 0).then(|| {
            LinkButton::new(sub(&self.id, "previous"), t.back.clone())
                .on_click(move |_, window, cx| back(page - 1, window, cx))
        });
        let focus = focus_handle(&sub(&self.id, "next"), window, cx);
        let says = if page == LAST - 1 { &t.open } else { &t.next };
        el(&STYLES, "foot")
            .tag("footer")
            .when_some(back, El::element)
            .child(el(&STYLES, "grow").tag("span"))
            .element(
                Button::new(sub(&self.id, "next"), says.clone())
                    .variant(ButtonVariant::Signal)
                    .track_focus(&focus)
                    .on_click(move |_, window, cx| on(page + 1, window, cx)),
            )
    }

    /// The light at the foot, `height` of the stage tall.
    fn light(&self, height: f32, cx: &App) -> [El; 2] {
        let light = Light::new(sub(&self.id, "light")).height(height);
        let held = el(&STYLES, "light")
            .attr("aria-hidden", "true")
            // The engine draws what is under the page's words first, in the order it is given.
            .style("z-index", "0")
            .element(light);
        [held, El::new().element(veil(cx))]
    }

    /// How tall the light stands on the card, rising as tall as the arrival's as the card opens (`.lift`).
    fn lift(&self, open: bool, window: &mut Window, cx: &mut App) -> f32 {
        let to = if open { LOW * 1.5 } else { LOW };
        if reduced_motion(cx) {
            return to;
        }
        let rising = CubicBezier::new(0.3, 0.8, 0.2, 1.);
        let policy = Transition::new(RISING).ease(move |at| rising.sample(at));
        transition(sub(&self.id, "lift"), to, policy, window, cx)
    }

    /// The card's paper; opening, it grows from the card to past the window's edges and melts into them.
    fn paper(&self, open: bool, opened: usize, window: &Window, cx: &App) -> Option<AnyElement> {
        if !open {
            return Some(
                el(&STYLES, "paper")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .style("z-index", "0")
                    .into_any_element(),
            );
        }
        if opened == 0 || reduced_motion(cx) {
            return None;
        }
        let paper = colour(cx.theme().tokens.paper);
        // How much of the window is outside the card it opens from, on each side.
        let around = |whole: gpui_kit::Pixels, card: f32| {
            let whole = f32::from(whole).max(1.);
            (whole - card.min(whole - 2. * PADDING)) / 2. / whole
        };
        let whole = window.viewport_size();
        let (across, down) = (around(whole.width, 880.), around(whole.height, 600.));
        let grows = div().absolute().bg(paper).with_animation(
            ElementId::from((sub(&self.id, "opening"), format!("{opened}"))),
            Animation::new(OPENING),
            move |sheet, along| {
                // Grown over its first 960 ms, then it stands while it goes.
                let left = 1. - GROWING.progress(OPENING.mul_f32(along));
                sheet
                    .left(relative(left * across))
                    .right(relative(left * across))
                    .top(relative(left * down))
                    .bottom(relative(left * down))
                    .rounded(gpui_kit::px(20. * left))
                    .opacity(1. - ((along - 0.4) / 0.6).clamp(0., 1.))
            },
        );
        Some(grows.into_any_element())
    }
}

/// Whether a key pressed is Paste, on this system.
fn pastes(event: &KeyDownEvent, cx: &App) -> bool {
    let keystroke = &event.keystroke;
    keystroke.key == "v"
        && keystroke.modifiers.secondary(cx)
        && !keystroke.modifiers.alt
        && !keystroke.modifiers.shift
}

impl RenderOnce for WorkspaceWelcome {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = text();
        let id = self.id.clone();
        let touring = !self.props.toured && self.props.update.is_none();
        let ended = self.props.toured;
        let kept = window.use_keyed_state(sub(&id, "kept"), cx, |_, _| Kept {
            touring,
            page: if touring { 0 } else { LAST },
            ended,
            opened: 0,
            copied: None,
            copies: 0,
        });
        let turn = self.turning(&kept, window, cx);
        self.does.copy = {
            let (kept, on_copy) = (kept.clone(), self.on_copy.clone());
            Rc::new(move |need, command, window, cx| {
                on_copy(command, window, cx);
                kept.update(cx, |kept, cx| {
                    kept.copied = Some(need.clone());
                    kept.copies += 1;
                    let copies = kept.copies;
                    cx.spawn(async move |kept, cx| {
                        cx.background_executor().timer(COPIED_FOR).await;
                        let _ = kept.update(cx, |kept, cx| {
                            if kept.copies == copies {
                                kept.copied = None;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                    cx.notify();
                });
                window.refresh();
            })
        };
        let (touring, page, opened, copied) = {
            let kept = kept.read(cx);
            (kept.touring, kept.page, kept.opened, kept.copied.clone())
        };
        let open = page == LAST;
        let name = self.props.name.clone();
        let title: SharedString = match page {
            0 => t.this_is(&name),
            1 => t.ready_title(&name),
            _ => t.welcome_workspace(&name),
        }
        .into();

        // A repository's address pasted anywhere but a field goes straight in; on the card, the arrows turn a page at a
        // time. A field, and what is open over the welcome, keep their own keys.
        let mut root = div()
            .id(id.clone())
            .role(Role::Main)
            .aria_label(title.clone());
        let (on_paste, arrows) = (self.on_paste.clone(), turn.clone());
        root = root.on_key_down(move |event, window, cx| {
            if pastes(event, cx) {
                let said = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .unwrap_or_default();
                let said = said.trim();
                if !said.is_empty()
                    && on_paste
                        .as_ref()
                        .is_some_and(|paste| paste(said, window, cx))
                {
                    cx.stop_propagation();
                }
                return;
            }
            if !touring || open || event.keystroke.modifiers.modified() {
                return;
            }
            match event.keystroke.key.as_str() {
                "right" => arrows(page + 1, window, cx),
                "left" => arrows(page.saturating_sub(1), window, cx),
                _ => return,
            }
            cx.stop_propagation();
        });
        let class = if touring { "touring" } else { "arriving" };
        let stage = el(&STYLES, "stage")
            .class(&STYLES, class)
            .tag("main")
            .on(root)
            .observed()
            .refine(&self.style);

        if !touring {
            let arrival = self.arrival(copied.as_ref(), &t, window, cx);
            return stage.children(self.light(0.82, cx)).child(arrival);
        }
        let lift = self.lift(open, window, cx);
        let said = t.page((page + 1) as f64, (LAST + 1) as f64, &title);
        let mut card = el(&STYLES, "card")
            .when(open, |card| card.attr("data-open", "true"))
            .tag("section")
            .on(div()
                .id(sub(&id, "card"))
                .role(Role::Region)
                .aria_label(t.label.clone()))
            .observed();
        if let Some(paper) = self.paper(open, opened, window, cx) {
            card = card.element(paper);
        }
        card = card.child(self.head(page, &turn, &t));
        card = if open {
            card.child(self.arrival(copied.as_ref(), &t, window, cx))
        } else {
            let body = match page {
                0 => self.facts(&t),
                _ => self.what_it_has(copied.as_ref(), &t),
            };
            card.child(body.id(ElementId::from((id.clone(), format!("page-{page}")))))
                .child(self.foot(page, &turn, &t, window, cx))
        };
        stage
            .children(self.light(lift, cx))
            .child(
                el(&STYLES, "said")
                    .tag("output")
                    // Where a browser stands it: in the middle of the stage, which centres what is in it.
                    .style("top", "50%")
                    .on(div().id(sub(&id, "said")).role(Role::Status))
                    .finish(|said| {
                        said.aria(Aria {
                            live: Some(Live::Polite),
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element()
                    })
                    .text(said),
            )
            .child(card)
    }
}
