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
//! - A page turns as the web's does, its words moving into the next's ([`turning`]); what the web copies of the page before
//!   is drawn again here, still.

mod arrival;
mod pages;
mod turning;

use std::rc::Rc;
use std::time::Duration;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    control::focus_handle,
    css::{El, Module, el},
    dom::focus_quietly,
    foundations::{
        Brand, BrandMark, Icon, IconName, Light, ProjectInk, device::device, vocabulary::TaskStatus,
    },
    motion::{now, reduced_motion},
    observe::{Observe as _, still_copy},
    primitives::{Button, ButtonVariant, LinkButton, StepTrack, after_frame, track_of},
};
use althar_tokens::CubicBezier;
use althar_words::{types::WorkspaceWelcomeText, words};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    Pixels, RenderOnce, Role, SharedString, Size, StatefulInteractiveElement as _, StyleRefinement,
    Styled, Window,
    base::{Transition, transition},
    div,
};
use serde::Deserialize;

use crate::account_door::{Press, nothing};
use crate::update_workspace::WorkspaceUpdateOffer;
use crate::whats_new::sub;
use turning::{Copied, PAST, Piece, Stand, Stands, Still, Turning, What};

static STYLES: Module = Module::new("screens/WorkspaceWelcome/WorkspaceWelcome.module.css");

/// How long Copied says so on its button.
const COPIED_FOR: Duration = Duration::from_millis(1600);
/// How tall the light stands on the card, of the stage, and how long it takes to stretch as the card opens.
const LOW: f32 = 0.55;
const RISING: Duration = Duration::from_millis(1400);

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

impl Does {
    /// The same presses, doing nothing: what a page offers is there by what can be done with it.
    fn idle(&self) -> Does {
        let press = |does: &Option<Press>| does.as_ref().map(|_| nothing());
        let by_id = |does: &Option<ById>| -> Option<ById> {
            does.as_ref().map(|_| -> ById { Rc::new(|_, _, _| {}) })
        };
        Does {
            update: press(&self.update),
            cancel_update: press(&self.cancel_update),
            check_again: press(&self.check_again),
            sign_in: by_id(&self.sign_in),
            connect: by_id(&self.connect),
            door: Rc::new(|_, _, _| {}),
            copy: Rc::new(|_, _, _, _| {}),
            guide: Rc::new(|_, _, _| {}),
        }
    }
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
    draws: Draws,
}

/// How its pages are drawn, as one turns into the next.
#[derive(Clone, Default)]
struct Draws {
    /// Where its parts are kept as they stand; none for a copy of a page, whose parts have gone.
    stands: Option<Stands>,
    /// The pieces drawn by their copies, whose own places are held.
    hides: Vec<Piece>,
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
            draws: Draws::default(),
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
    stands: Stands,
    /// The last turn, which may have landed.
    turning: Option<Turning>,
    /// Whether the title is to be focused as the card lands open.
    lands: bool,
    /// Whether the page turned to is still to be drawn, which stands as it will: what comes to it later clears in.
    settles: bool,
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
            let (now, still) = (now(cx), reduced_motion(cx));
            kept.update(cx, |kept, cx| {
                kept.page = to;
                kept.ended |= ends;
                let stood = kept.stands.borrow();
                // Turned again before it landed, the paper goes on from where it is.
                let mid = (kept.turning).is_some_and(|turning| turning.runs(now));
                let paper = match was == LAST {
                    _ if mid => stood.paper,
                    true => stood.card.dilate(PAST),
                    false => stood.card,
                };
                let turning = Turning {
                    from: was,
                    to,
                    since: now,
                    card: stood.card,
                    paper,
                    head: stood.head,
                };
                drop(stood);
                kept.turning = (!still).then_some(turning);
                kept.lands = to == LAST && !still;
                kept.settles = !still;
                cx.notify();
            });
            if ends {
                on_toured(window, cx);
            }
            // Opened, onto the arrival's title; on the card, onto Next, which stays put between pages.
            if to == LAST && !still {
                // Its title is held empty till its copy lands on it, and is focused then.
                window.blur(cx);
            } else if to == LAST || was == LAST {
                let onto = if to == LAST { &title } else { &next }.clone();
                after_frame(window, cx, move |window, cx| {
                    focus_quietly(&onto, None, window, cx);
                });
            }
            window.refresh();
        })
    }

    /// The card's head: whose welcome it is, the track of its pages, and Skip, or Back once it is open.
    fn head(
        &self,
        page: usize,
        gliding: Option<(Bounds<Pixels>, f32)>,
        turn: &Turn,
        t: &WorkspaceWelcomeText,
    ) -> El {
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
        // Known by its id, whatever is drawn before it: the paper goes once it has melted.
        let head = el(&STYLES, "head").tag("header").id(sub(&self.id, "head"));
        let head = match self.draws.stands {
            Some(_) => head.sampled("head", 3),
            None => head,
        };
        self.stood(head, What::Head(gliding))
            .child(
                el(&STYLES, "brand")
                    .tag("span")
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Home).size(16.)),
                    )
                    .child(
                        el(&STYLES, "brandName")
                            .tag("span")
                            .attr("title", name.clone())
                            .text(name),
                    ),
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
            .child(el(&STYLES, "grow").tag("span").id(sub(&self.id, "grow")))
            .element(
                Button::new(sub(&self.id, "next"), says.clone())
                    .variant(ButtonVariant::Signal)
                    .track_focus(&focus)
                    .on_click(move |_, window, cx| on(page + 1, window, cx)),
            )
    }

    /// The light at the foot, `height` of the stage tall.
    fn light(&self, height: f32) -> El {
        veiled(fills().element(Light::new(sub(&self.id, "light")).height(height)))
    }

    /// The card's light, stretched from its foot to `lift` times as tall.
    fn lifted(&self, lift: f32) -> El {
        let above = format!("{}%", (1. - lift) * 100.);
        let light = Light::new(sub(&self.id, "light")).height(LOW).stretch(lift);
        veiled(
            el(&STYLES, "lift")
                .id(sub(&self.id, "lifted"))
                // `scaleY`, which the engine doesn't draw: what fills it is as tall as it is.
                .style("top", above)
                .sampled("lift", 2)
                .element(light),
        )
    }

    /// How far the card's light is stretched, as tall as the arrival's once the card opens (`.lift`).
    fn lift(&self, open: bool, window: &mut Window, cx: &mut App) -> f32 {
        let to = if open { 1.5 } else { 1. };
        if reduced_motion(cx) {
            return to;
        }
        let rising = CubicBezier::new(0.3, 0.8, 0.2, 1.);
        let policy = Transition::new(RISING).ease(move |at| rising.sample(at));
        transition(sub(&self.id, "lift"), to, policy, window, cx)
    }

    /// The card's paper, where it lies still.
    fn paper(&self) -> El {
        el(&STYLES, "paper")
            .tag("span")
            .sampled("paper", 4)
            .attr("aria-hidden", "true")
            .style("z-index", "0")
    }

    /// `part`, its place kept, for a turn to go from.
    fn stood(&self, part: El, what: What) -> El {
        let Some(stands) = self.draws.stands.clone() else {
            return part;
        };
        part.around(move |child| {
            let part = Stand {
                stands,
                what,
                child,
            };
            part.into_any_element()
        })
    }

    /// A page's piece, drawn on its page: kept where it stands, and held empty while its copies are on their way.
    fn piece(&self, page: usize, piece: Piece, drawn: El) -> El {
        let drawn = match self.draws.hides.contains(&piece) {
            true => drawn.style("visibility", "hidden"),
            false => drawn,
        };
        self.stood(drawn, What::Piece(page, piece))
    }

    /// The card's page `page`, and its foot where it has one.
    fn page(
        &self,
        page: usize,
        copied: Option<&SharedString>,
        t: &WorkspaceWelcomeText,
        window: &mut Window,
        cx: &mut App,
    ) -> El {
        let body = match page {
            0 => self.facts(t),
            LAST => self.arrival(copied, t, window, cx),
            _ => self.what_it_has(copied, t),
        };
        body.id(ElementId::from((self.id.clone(), format!("page-{page}"))))
    }

    /// What is laid over the card as a page turns: the page before, still, clearing; and the pieces both pages have, each
    /// from where it was into where it goes.
    fn copies(
        &self,
        turning: Turning,
        elapsed: Duration,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Still> {
        let Some(stands) = self.draws.stands.clone() else {
            return Vec::new();
        };
        let t = text();
        let still = |copied| Still {
            turning,
            stands: stands.clone(),
            elapsed,
            copied,
        };
        let pieces = Piece::ALL.into_iter().filter(|one| turning.pairs(*one));
        let mut copies = Vec::new();
        let clears = turning.pace().out(elapsed);
        let from = turning.from;
        // Offering what it offered; pressed, it does nothing.
        let nowhere: Turn = Rc::new(|_, _, _| {});
        let before = WorkspaceWelcome {
            draws: Draws {
                stands: None,
                hides: pieces.clone().collect(),
            },
            does: self.does.idle(),
            ..WorkspaceWelcome::new(sub(&self.id, "before"), self.props.clone())
        };
        let mut card = copy(&turning.card.size, clears)
            .class(&STYLES, "card")
            // The second of its class, after the card.
            .sampled("card#2", 1)
            .id(sub(&before.id, "card"))
            .when(from == LAST, |card| card.attr("data-open", "true"))
            .child(before.head(from, None, &nowhere, &t));
        // Cleared, only its layer is left.
        if clears > 0. {
            card = card.child(before.page(from, None, &t, window, cx));
            if from != LAST {
                let foot = before.foot(from, &nowhere, &t, window, cx);
                // On the card its foot stays; opening, it goes with the rest.
                card = card.child(match turning.opens() {
                    true => foot,
                    false => foot.style("visibility", "hidden"),
                });
            }
        }
        copies.push(still(Copied::Card(Some(still_copy(
            card.into_any_element(),
        )))));
        for piece in pieces {
            for (page, old) in [(turning.from, true), (turning.to, false)] {
                let (props, t) = (self.props.clone(), t.clone());
                let words = {
                    let (props, t) = (self.props.clone(), t.clone());
                    move |page: usize, font: f32| {
                        let words = said(&props, page, piece, &t)
                            .style("margin", "0")
                            .style("font-size", format!("{font}px"));
                        let layer = el(&STYLES, "ghost").style("position", "relative");
                        still_copy(layer.child(words).into_any_element())
                    }
                };
                let kept = 10 + piece as u64 * 2 + u64::from(!old);
                let makes = move |shows: f32, at: Size<Pixels>, font: f32| {
                    let words = said(&props, page, piece, &t)
                        .style("margin", "0")
                        .style("font-size", format!("{font}px"));
                    let layer = copy(&at, shows).sampled("ghost", kept).child(
                        words
                            .style("width", format!("{}px", f32::from(at.width)))
                            .style("height", format!("{}px", f32::from(at.height))),
                    );
                    let layer = match page {
                        LAST => layer.style("text-align", "center"),
                        _ => layer,
                    };
                    still_copy(layer.into_any_element())
                };
                copies.push(still(Copied::Piece {
                    piece,
                    old,
                    words: Box::new(words),
                    makes: Box::new(makes),
                }));
            }
        }
        copies
    }
}

/// A still copy's layer, as large as what it copies, showing `shows`.
fn copy(at: &Size<Pixels>, shows: f32) -> El {
    el(&STYLES, "ghost")
        .attr("aria-hidden", "true")
        .style("position", "relative")
        .style("width", format!("{}px", f32::from(at.width)))
        .style("height", format!("{}px", f32::from(at.height)))
        .style("opacity", shows.to_string())
}

/// What a page's piece says, dressed as it is there.
fn said(props: &WorkspaceWelcomeProps, page: usize, piece: Piece, t: &WorkspaceWelcomeText) -> El {
    let name = &props.name;
    match (piece, page) {
        (Piece::Eyebrow, LAST) => {
            let at = match &props.machine {
                None => props.at.clone(),
                Some(machine) => format!("{} · {}", props.at, machine.system).into(),
            };
            el(&STYLES, "eyebrow").tag("span").text(at)
        }
        (Piece::Eyebrow, _) => el(&STYLES, "eyebrow")
            .tag("span")
            .child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
            .text(props.at.clone()),
        (Piece::Title, 0) => el(&STYLES, "display")
            .class(&STYLES, "title")
            .class(&STYLES, "hello")
            .tag("h1")
            .child(El::new().tag("span").text(t.this_is("")))
            .child(letters(name)),
        (Piece::Title, LAST) => el(&STYLES, "display")
            .class(&STYLES, "arrivalTitle")
            .tag("h1")
            .child(
                el(&STYLES, "welcome")
                    .tag("span")
                    .text(t.welcome_to.clone()),
            )
            .child(letters(name)),
        (Piece::Title, _) => el(&STYLES, "display")
            .class(&STYLES, "title")
            .tag("h1")
            .text(t.ready_title(name)),
        (Piece::Line, LAST) => el(&STYLES, "arrivalLine")
            .tag("p")
            .text(match &props.update {
                None => t.arrival_line(name),
                Some(update) => arrival::older_line(t, name, update),
            }),
        (Piece::Line, 0) => el(&STYLES, "line").tag("p").text(t.workspace_line.clone()),
        (Piece::Line, _) => el(&STYLES, "line").tag("p").text(t.ready_line(name)),
    }
}

/// A layer that fills what it is in.
fn fills() -> El {
    El::new().style("position", "absolute").style("inset", "0")
}

/// `light` on the stage, gone before it reaches the words: its stylesheet's mask, over all of it as one.
fn veiled(light: El) -> El {
    el(&STYLES, "light")
        .attr("aria-hidden", "true")
        // The engine draws what is under the page's words first, in the order it is given.
        .style("z-index", "0")
        .child(light)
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
            stands: Stands::default(),
            turning: None,
            lands: false,
            settles: false,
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
        let (touring, page, last, copied) = {
            let kept = kept.read(cx);
            self.draws.stands = Some(kept.stands.clone());
            (kept.touring, kept.page, kept.turning, kept.copied.clone())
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
            return stage.child(self.light(0.82)).child(arrival);
        }
        let lift = self.lift(open, window, cx);
        let reads = t.page((page + 1) as f64, (LAST + 1) as f64, &title);
        let now = now(cx);
        let elapsed = last.map_or(Duration::MAX, |last| last.elapsed(now));
        if last.is_some_and(|last| last.shows(now)) {
            window.request_animation_frame();
        }
        let turning = last.filter(|last| last.runs(now));
        if turning.is_none() && kept.read(cx).lands {
            kept.update(cx, |kept, _| kept.lands = false);
            let title = focus_handle(&sub(&id, "title"), window, cx);
            after_frame(window, cx, move |window, cx| {
                // Unless focus moved on meanwhile.
                if window.focused(cx).is_none() {
                    focus_quietly(&title, None, window, cx);
                }
            });
        }
        // Copied before the page is drawn, whose pieces are held empty under their copies.
        let copies = turning.map(|turning| self.copies(turning, elapsed, window, cx));
        if let Some(turning) = turning {
            self.draws.hides = (Piece::ALL.into_iter())
                .filter(|one| turning.pairs(*one))
                .collect();
        }
        let whole = turning.filter(|turning| turning.opens() || turning.closes());
        let gliding =
            whole.map(|turning| (turning.head, 1. - turning.pace().glide.progress(elapsed)));
        let comes = turning.map(|turning| turning.pace().comes(elapsed).to_string());
        let mut card = el(&STYLES, "card")
            .when(open, |card| card.attr("data-open", "true"))
            .tag("section")
            .on(div()
                .id(sub(&id, "card"))
                .role(Role::Region)
                .aria_label(t.label.clone()))
            .observed();
        card = self.stood(card, What::Card);
        // Opened, the paper goes on past the landing of the rest, as it melts.
        let moves = last.filter(|last| match last.opens() {
            true => last.shows(now),
            false => last.closes() && last.runs(now),
        });
        let stands = self.draws.stands.clone().unwrap_or_default();
        card = match moves {
            Some(turning) => card.element(Still {
                turning,
                stands,
                elapsed,
                copied: Copied::Paper(Box::new(|shows, at, round| {
                    let paper = el(&STYLES, "paper")
                        .sampled("paper", 4)
                        .style("position", "relative")
                        .style("inset", "0")
                        .style("width", format!("{}px", f32::from(at.width)))
                        .style("height", format!("{}px", f32::from(at.height)))
                        .style("border-radius", format!("{round}px"))
                        .style("opacity", shows.to_string());
                    paper.into_any_element()
                })),
            }),
            // Melted, it is there still, unseen, as the web keeps it.
            None if open => card.child(self.paper().style("opacity", "0")),
            None => card.child(self.paper()),
        };
        card = card.child(self.head(page, gliding, &turn, &t));
        let mut body = self.page(page, copied.as_ref(), &t, window, cx);
        if last.is_some() {
            body = body.sampled(if open { "arrival" } else { "body" }, 20 + page as u64);
        }
        // A page turned to stands as it will, coming in as a whole.
        if kept.update(cx, |kept, _| std::mem::take(&mut kept.settles)) {
            body = body.settled();
        }
        if let Some(comes) = &comes {
            body = body.style("opacity", comes.clone());
        }
        card = card.child(body);
        if !open {
            let foot = self.foot(page, &turn, &t, window, cx);
            card = card.child(match comes.filter(|_| whole.is_some()) {
                Some(comes) => foot.style("opacity", comes),
                None => foot,
            });
        }
        stage
            .child(self.lifted(lift))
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
                    .text(reads),
            )
            .child(card)
            .map(|stage| (copies.into_iter().flatten()).fold(stage, El::element))
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::{Appearance, Theme, observe};
    use gpui_kit::{
        AppContext as _, Context, Modifiers, ParentElement as _, Render, TestAppContext,
        TestDispatcher, VisualTestContext,
    };

    use super::*;

    struct Page;

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let props = WorkspaceWelcomeProps {
                name: "runner-1".into(),
                at: "althar@runner-1".into(),
                needs: Some(vec![WelcomeNeed {
                    id: "github".into(),
                    name: "GitHub".into(),
                    brand: None,
                    icon: None,
                    note: None,
                    state: NeedState::Connect,
                }]),
                ..WorkspaceWelcomeProps::default()
            };
            div()
                .size_full()
                .flex()
                .child(WorkspaceWelcome::new("welcome", props).on_connect(|_, _, _| {}))
        }
    }

    fn after(ms: u64, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        for _ in 0..2 {
            cx.update(|window, cx| {
                observe::begin_frame(window);
                window.refresh();
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    fn part(name: &str, cx: &mut VisualTestContext) -> Option<observe::Part> {
        let parts = cx.update(|window, _| observe::parts(window));
        parts.into_iter().find(|part| part.name == name)
    }

    fn press(name: &str, cx: &mut VisualTestContext) {
        let nodes = cx.update(|window, _| observe::nodes(window));
        let at = (nodes.iter())
            .find(|node| node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {name}"));
        cx.simulate_click(at.bounds.center(), Modifiers::none());
        after(0, cx);
    }

    /// A window on the welcome, its first page come in.
    fn shown(app: &mut TestAppContext) -> &mut VisualTestContext {
        app.update(|cx| {
            gpui_kit::base::init(cx);
            althar_kit::fonts::load(cx);
            Theme::set(Appearance::Light, cx);
        });
        let (_, cx) = app.add_window_view(|window, cx| {
            let view = cx.new(|_| Page);
            gpui_kit::base::Root::new(view, window, cx)
        });
        after(1000, cx);
        cx
    }

    /// Back from the arrival, the paper comes down from past the window's edges onto the card, whole by halfway, and
    /// the head from the window's top; and turned again on its way, it goes on from where it is.
    #[test]
    fn closes_back_into_the_card() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let cx = shown(&mut app);
        let card = part("paper", cx).expect("the card's paper").bounds;
        let skip = text().skip_label;
        press(&skip, cx);
        assert_eq!(part("paper", cx).expect("it opens").bounds, card);
        after(700, cx);
        let grown = part("paper", cx).expect("it grows").bounds;
        assert!(grown.size.width > card.size.width);
        after(1000, cx);
        assert_eq!(part("paper", cx).expect("kept, unseen").opacity, 0.);
        let head = part("head", cx).expect("the head").bounds;

        let back = text().back;
        press(&back, cx);
        let paper = part("paper", cx).expect("it comes back");
        assert!(paper.bounds.size.width > grown.size.width);
        assert_eq!(paper.opacity, 0.);
        assert_eq!(
            part("head", cx).expect("the head").bounds.origin,
            head.origin
        );
        after(500, cx);
        let halfway = part("paper", cx).expect("it shrinks");
        assert_eq!(halfway.opacity, 1.);
        // Skipped again, midway.
        press(&skip, cx);
        assert_eq!(part("paper", cx).expect("it turns").bounds, halfway.bounds);
        after(1400, cx);
        press(&back, cx);
        after(1000, cx);
        assert_eq!(part("paper", cx).expect("the card's paper").bounds, card);
        assert!(part("ghost", cx).is_none());
    }

    /// A door the pointer rests on stays lit once the page has landed, with no move of it.
    #[test]
    fn a_door_under_the_pointer_stays_lit_as_the_page_lands() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let cx = shown(&mut app);
        press(&text().skip_label, cx);
        after(1000, cx);
        let still = part("doorArrow", cx).expect("the door's arrow").bounds;
        cx.simulate_mouse_move(still.center(), None, Modifiers::none());
        after(500, cx);
        let lit = part("doorArrow", cx).expect("lit").bounds.origin.x - still.origin.x;
        assert!(lit > gpui_kit::px(3.), "{lit}");
        for _ in 0..6 {
            after(500, cx);
            let now = part("doorArrow", cx).expect("lit").bounds.origin.x - still.origin.x;
            assert_eq!(now, lit);
        }
    }

    /// The page before goes with all it offered: a host to connect, whose row is there only where it can be.
    #[test]
    fn the_page_before_keeps_its_rows_as_it_clears() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let cx = shown(&mut app);
        let hosts = |cx: &mut VisualTestContext| {
            cx.update(|window, _| window.keep_painted_text(true));
            after(0, cx);
            let lines = cx.update(|window, _| observe::painted_text(window));
            lines
                .iter()
                .filter(|line| line.text.as_ref() == "GitHub")
                .count()
        };
        press(&text().next, cx);
        after(1000, cx);
        assert_eq!(hosts(cx), 1);
        // Turned back, the page it leaves still has it, and the one it comes to has none.
        press(&text().back, cx);
        assert_eq!(hosts(cx), 1);
        after(1000, cx);
        assert_eq!(hosts(cx), 0);
    }

    /// The workspace's name in the head says itself whole as the pointer rests on it.
    #[test]
    fn the_workspaces_name_is_its_title() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let cx = shown(&mut app);
        cx.update(|window, _| window.keep_painted_text(true));
        after(0, cx);
        let at = cx.update(|window, _| {
            (observe::painted_text(window).into_iter())
                .find(|line| line.text.as_ref() == "runner-1")
                .expect("the name in the head")
                .bounds
                .center()
        });
        cx.update(|window, _| window.keep_painted_text(false));
        cx.simulate_mouse_move(at, None, Modifiers::none());
        after(0, cx);
        after(700, cx);
        let said = cx.update(|window, cx| althar_kit::css::titled::said(window, cx));
        assert_eq!(said.as_deref(), Some("runner-1"));
    }
}
