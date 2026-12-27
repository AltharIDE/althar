//! `coordinator/TaskLaunch`: the plan's card, before a task starts: what it is, where it runs, a row for each step's
//! agent and for how the work ends, and Start now, Hold and the countdown. While the coordinator drafts it, its rows
//! fill as the plan comes; waiting on other tasks, it shows them first.
//!
//! A row's picker opens where its row was pressed, as the web's `useAtPointer` has it: the cover its button fills
//! narrows to 16px there until its menu has gone.

use std::{
    cell::Cell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup, Live},
    css::{self, El, Module, el},
    dom::{Rhythm, on_screen},
    forced::{self, Kind},
    foundations::{
        Brand, BrandMark, Icon, IconName,
        vocabulary::{BlockerStands, TaskEnd, TaskStatus, WorksIn},
        vocabulary_text::{blocker_stands_text, task_end_text},
    },
    motion::now,
    observe::{Observe as _, ObservePart as _, press_x},
    primitives::{
        Align, BranchSelect, BranchSelectProps, BranchVariant, Button, ButtonVariant, ClickHandler,
        CountdownRing, LinkButton, LiveDot, Menu, MenuItem, MenuRadioGroup, MenuRadioItem,
        MenuSeparator, ModelInfo, OpenWith, Opening, OptionTip, OverlayBoundary, Placement,
        Pressable, Problem, ProblemSize, Segmented, SegmentedOption, Skeleton, TaskGlyph,
        VisuallyHidden, Width,
    },
};
use althar_words::{
    Part,
    args::{KitCoordinatorTaskLaunchOwnerStep, KitCoordinatorTaskLaunchSkipStepStep},
    words,
};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Div, ElementId, Entity, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Pixels, RenderOnce, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{IssueRef, IssueRefProps};

static STYLES: Module = Module::new("coordinator/TaskLaunch/TaskLaunch.module.css");

const FRAME: Duration = Duration::from_millis(17);

const ROLL: [Brand; 5] = [
    Brand::Anthropic,
    Brand::OpenAI,
    Brand::Google,
    Brand::Alibaba,
    Brand::Moonshot,
];

const ENDS: [TaskEnd; 4] = [
    TaskEnd::DraftPr,
    TaskEnd::ReadyPr,
    TaskEnd::PushOnly,
    TaskEnd::KeepHere,
];

/// One step of the plan.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LaunchStep {
    pub id: SharedString,
    pub label: SharedString,
    pub agents: Vec<ModelInfo>,
    pub optional: bool,
    pub fixed: Option<SharedString>,
    pub note: Option<SharedString>,
    pub skipped: bool,
    pub waits: bool,
    pub effort: Option<SharedString>,
    pub default_effort: Option<SharedString>,
}

/// Skips a step.
pub type Skip = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a row's picker is given: the seat it picks for.
pub struct LaunchPick {
    pub step: LaunchStep,
    pub agent: ModelInfo,
    /// Which of the step's agents.
    pub k: usize,
    pub owner: SharedString,
    /// Where the step can be skipped: what the picker's row says, and the skip.
    pub skip: Option<(SharedString, Skip)>,
    /// What the picker says as it opens and shuts: the row keeps its button where it was pressed while it is open.
    pub on_open_change: OpenChange,
}

/// Says a row's picker opened or shut.
pub type OpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Where a row was pressed, while its picker is there.
#[derive(Default)]
struct Pressed {
    x: Option<f32>,
    open: bool,
    /// Whether the cover is narrowed to it: from the press's release, so it lets go on the button it pressed.
    placed: bool,
    /// Whether a press on the cover is still down, so its release counts wherever it lands, and no other does.
    down: bool,
    /// Whether it is waiting out a shut menu's fade to go back over the whole row: frames run until it has.
    returning: bool,
    /// The row's left edge in the window, as last drawn.
    row: Rc<Cell<f32>>,
    /// The row's box, which its menu keeps within.
    kept: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Whether the press going on is on a branch picker over the row ([`OverCover`]).
    branch: Rc<Cell<bool>>,
}

/// How long a shut menu takes to fade: moving its anchor sooner drags it along.
const FADE: Duration = Duration::from_millis(200);

fn at_pointer(id: &ElementId, key: &str, window: &mut Window, cx: &mut App) -> Entity<Pressed> {
    let pressed = window.use_keyed_state(named(id, format!("pressed-{key}")), cx, |_, _| {
        Pressed::default()
    });
    if pressed.read(cx).returning {
        window.request_animation_frame();
    }
    pressed
}

fn open_change(pressed: &Entity<Pressed>) -> OpenChange {
    let pressed = pressed.clone();
    Rc::new(move |open, window, cx| {
        pressed.update(cx, |pressed, _| pressed.open = open);
        if !open {
            back(&pressed, FADE, window, cx);
        }
    })
}

/// The cover over its whole row again, after `after`, unless a menu is open by then.
fn back(pressed: &Entity<Pressed>, after: Duration, window: &mut Window, cx: &mut App) {
    let pressed = pressed.clone();
    if !after.is_zero() {
        pressed.update(cx, |pressed, _| pressed.returning = true);
    }
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            let _ = cx.update(|window, cx| {
                pressed.update(cx, |pressed, _| {
                    if !after.is_zero() {
                        pressed.returning = false;
                    }
                });
                if !pressed.read(cx).open {
                    pressed.update(cx, |pressed, _| (pressed.x, pressed.placed) = (None, false));
                    window.refresh();
                }
            });
        })
        .detach();
}

/// A task this one waits for.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchBlocker {
    pub id: SharedString,
    pub name: SharedString,
    pub stands: BlockerStands,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceKind {
    Workspace,
    Any,
    Worker,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPlace {
    pub value: SharedString,
    pub label: SharedString,
    pub kind: PlaceKind,
    #[serde(default)]
    pub hint: Option<SharedString>,
    #[serde(default)]
    pub disabled: bool,
}

/// Where it runs, and where else it could.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRunsOn {
    pub value: SharedString,
    pub places: Vec<LaunchPlace>,
    #[serde(default)]
    pub note: Option<SharedString>,
    #[serde(default)]
    pub problem: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchPhase {
    Writing,
    Sizing,
    Lead,
    Review,
    End,
}

/// Drafting stopped short of a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchEnded {
    Unplanned,
    Discarded,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchDrafting {
    pub phase: LaunchPhase,
    #[serde(default)]
    pub ended: Option<LaunchEnded>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPreset {
    pub name: SharedString,
    pub about: SharedString,
    #[serde(default)]
    pub label: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Limited {
    pub name: SharedString,
    pub until: SharedString,
}

/// What a story's JSON gives the card beside its handlers and slots.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskLaunchProps {
    pub task: SharedString,
    pub preset: Option<SharedString>,
    pub preset_label: Option<SharedString>,
    pub presets: Vec<LaunchPreset>,
    pub title: SharedString,
    pub from: Option<IssueRefProps>,
    /// The plan, where the consumer keeps it (with `on_steps_change`); else what the card starts from.
    pub steps: Vec<LaunchStep>,
    pub default_steps: Vec<LaunchStep>,
    pub end: Option<TaskEnd>,
    pub default_end: Option<TaskEnd>,
    pub rule_end: Option<TaskEnd>,
    /// Projects have no rule for how a task ends, so no ending's note says it is the rule's.
    pub no_rule: bool,
    pub project: SharedString,
    pub estimate: Option<SharedString>,
    pub limited: Option<Limited>,
    /// Seconds before it starts on its own.
    pub wait: Option<u32>,
    /// When it starts, in milliseconds since the epoch, where the runtime keeps the clock.
    pub starts_at: Option<i64>,
    pub held: Option<bool>,
    pub queued: Option<SharedString>,
    pub queued_title: Option<SharedString>,
    pub default_held: bool,
    pub hide_end: bool,
    pub works_in: Option<WorksIn>,
    pub works_in_why: Option<SharedString>,
    pub local_taken: Option<SharedString>,
    pub runs_on: Option<LaunchRunsOn>,
    pub toward: Option<SharedString>,
    pub default_branch: Option<SharedString>,
    pub branches: Vec<SharedString>,
    pub start_disabled: bool,
    pub drafting: Option<LaunchDrafting>,
    pub waits_for: Vec<LaunchBlocker>,
}

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type ActWith<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type OnStart = Rc<dyn Fn(&[LaunchStep], TaskEnd, &mut Window, &mut App)>;
type Picker = Rc<dyn Fn(LaunchPick, &mut Window, &mut App) -> AnyElement>;

/// A blocker's own ways, each where the consumer offers it.
#[derive(Clone, Default)]
pub struct BlockerActs {
    pub on_open: Option<Act>,
    pub on_reopen: Option<Act>,
    pub on_stop_waiting: Option<Act>,
}

/// The card.
#[derive(IntoElement)]
pub struct TaskLaunch {
    id: ElementId,
    props: TaskLaunchProps,
    picker: Picker,
    foot_note: Option<AnyElement>,
    on_start: Option<OnStart>,
    on_held_change: Option<ActWith<bool>>,
    on_steps_change: Option<ActWith<Vec<LaunchStep>>>,
    on_end_change: Option<ActWith<TaskEnd>>,
    on_preset_change: Option<ActWith<SharedString>>,
    on_works_in_change: Option<ActWith<WorksIn>>,
    on_runs_on_change: Option<ActWith<SharedString>>,
    on_toward_change: Option<ActWith<SharedString>>,
    on_create_branch: Option<ActWith<SharedString>>,
    on_plan: Option<Act>,
    on_discard: Option<Act>,
    blockers: HashMap<SharedString, BlockerActs>,
    use_home: Option<SharedString>,
}

macro_rules! setter {
    ($($(#[$doc:meta])* $name:ident($kind:ty)),+ $(,)?) => {
        $($(#[$doc])*
        pub fn $name(mut self, on: impl Fn($kind, &mut Window, &mut App) + 'static) -> TaskLaunch {
            self.$name = Some(Rc::new(on));
            self
        })+
    };
}

impl TaskLaunch {
    /// `picker` draws the model picker of a row's seat.
    pub fn new(
        id: impl Into<ElementId>,
        props: TaskLaunchProps,
        picker: impl Fn(LaunchPick, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> TaskLaunch {
        TaskLaunch {
            id: id.into(),
            props,
            picker: Rc::new(picker),
            foot_note: None,
            on_start: None,
            on_held_change: None,
            on_steps_change: None,
            on_end_change: None,
            on_preset_change: None,
            on_works_in_change: None,
            on_runs_on_change: None,
            on_toward_change: None,
            on_create_branch: None,
            on_plan: None,
            on_discard: None,
            blockers: Default::default(),
            use_home: None,
        }
    }

    /// The way back to the workspace from a worker that can't run it, where the workspace has no name to say.
    pub fn use_home(mut self, said: Option<SharedString>) -> TaskLaunch {
        self.use_home = said;
        self
    }

    /// Starts it, with the plan and how it ends.
    pub fn on_start(
        mut self,
        on: impl Fn(&[LaunchStep], TaskEnd, &mut Window, &mut App) + 'static,
    ) -> TaskLaunch {
        self.on_start = Some(Rc::new(on));
        self
    }

    setter!(
        /// Hold pressed: it starts when the person says.
        on_held_change(bool),
        /// The plan changed; with it, `steps` is the consumer's.
        on_steps_change(Vec<LaunchStep>),
        on_end_change(TaskEnd),
        on_preset_change(SharedString),
        on_works_in_change(WorksIn),
        on_runs_on_change(SharedString),
        on_toward_change(SharedString),
        on_create_branch(SharedString),
    );

    /// Plans it, after drafting stopped short.
    pub fn on_plan(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskLaunch {
        self.on_plan = Some(Rc::new(on));
        self
    }

    pub fn on_discard(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskLaunch {
        self.on_discard = Some(Rc::new(on));
        self
    }

    pub fn foot_note(mut self, note: impl IntoElement) -> TaskLaunch {
        self.foot_note = Some(note.into_any_element());
        self
    }

    /// The ways a blocker's menu offers, by its id.
    pub fn blocker(mut self, id: impl Into<SharedString>, acts: BlockerActs) -> TaskLaunch {
        self.blockers.insert(id.into(), acts);
        self
    }
}

/// What the card keeps.
#[derive(Default)]
struct Kept {
    steps: Option<Vec<LaunchStep>>,
    end: Option<TaskEnd>,
    held: Option<bool>,
    started: bool,
    /// It has shown: that it starts on its own is said from then on.
    announced: bool,
    /// Seconds left of its own countdown, once it counts.
    left: Option<u32>,
    /// The time as last read, in milliseconds since the epoch, where something else keeps the clock.
    read: Option<i64>,
    ticking: bool,
    /// What the last frame drew, and whether each part moved in as it came; none before the first.
    mounted: Option<HashMap<String, bool>>,
    since: Option<Instant>,
}

/// Which parts move in: those that come once the card is on screen, read as each comes, so one taken away and put
/// back moves in again. A card being drafted moves in from the start.
struct Arrivals {
    mounted: Option<HashMap<String, bool>>,
    all: bool,
    here: HashMap<String, bool>,
}

impl Arrivals {
    fn arrives(&mut self, key: impl Into<String>) -> bool {
        let key = key.into();
        let arrives = match &self.mounted {
            Some(mounted) => mounted.get(&key).copied().unwrap_or(true),
            None => self.all,
        };
        self.here.insert(key, arrives);
        arrives
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeState {
    Idle,
    Next,
    Choosing,
    Filled,
}

impl NodeState {
    fn as_str(self) -> &'static str {
        match self {
            NodeState::Idle => "idle",
            NodeState::Next => "next",
            NodeState::Choosing => "choosing",
            NodeState::Filled => "filled",
        }
    }
}

fn named(id: &ElementId, what: impl Into<SharedString>) -> ElementId {
    (id.clone(), what.into()).into()
}

fn svg(component: impl gpui_kit::Styled + IntoElement + 'static) -> El {
    El::new().tag("svg").styling(component)
}

/// Words that roll in as they change.
fn roll(arrivals: &mut Arrivals, key: String) -> El {
    el(&STYLES, "words")
        .tag("span")
        .when(arrivals.arrives(key), |words| words.class(&STYLES, "roll"))
}

/// What is under way, with a light over it.
fn going(arrivals: &mut Arrivals, key: String, words_of: SharedString) -> El {
    roll(arrivals, key).child(
        el(&STYLES, "going")
            .tag("span")
            .text(words_of.clone())
            .child(
                el(&STYLES, "sheen")
                    .tag("span")
                    .attr("data-words", words_of)
                    .attr("aria-hidden", "true"),
            ),
    )
}

/// The row's branch picker over its cover, which the web puts there with `z-index: 3`. The engine draws none, and the
/// cover, later in the tree, hears the same press: this says the press is the branch's, so the cover leaves it.
#[derive(IntoElement)]
struct OverCover {
    select: BranchSelect,
    took: Rc<Cell<bool>>,
}

impl Styled for OverCover {
    fn style(&mut self) -> &mut StyleRefinement {
        self.select.style()
    }
}

impl RenderOnce for OverCover {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (down, up, out) = (self.took.clone(), self.took.clone(), self.took);
        // Given back once the press has been dealt with, by everything it reaches.
        let done = |took: Rc<Cell<bool>>, cx: &mut App| cx.defer(move |_| took.set(false));
        div()
            .flex()
            .min_w_0()
            .capture_any_mouse_down(move |_, _, _| down.set(true))
            .capture_any_mouse_up(move |_, _, cx| done(up.clone(), cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| done(out.clone(), cx))
            .child(self.select)
    }
}

/// An invisible button a menu opens from, laid over its row.
fn cover_trigger(id: ElementId, name: SharedString, title: Option<SharedString>) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let forced = forced::take(Kind::new("button"));
        let pressable = Pressable {
            focus: Some(opening.focus.clone()),
            expanded: opening.expanded,
            // A title says the button's description, as Chromium reads it.
            description: opening.description.clone().or_else(|| title.clone()),
            ..Pressable::new(id, name, forced)
        };
        (
            Cover {
                pressable,
                popup: opening.popup,
                title,
            }
            .into_any_element(),
            true,
        )
    }))
}

#[derive(IntoElement)]
struct Cover {
    pressable: Pressable,
    popup: Option<HasPopup>,
    title: Option<SharedString>,
}

impl RenderOnce for Cover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let expanded = self.pressable.expanded;
        let (root, pointer) = self.pressable.build(window, cx);
        let popup = self.popup;
        El::new()
            .tag("button")
            .attr("type", "button")
            // `.row:has([aria-expanded='true'])`: the row stays lit while its menu is open.
            .when_some(expanded, |button, open| {
                button.attr("aria-expanded", open.to_string())
            })
            .when_some(self.title, |button, title| button.attr("title", title))
            .pointer(pointer)
            .on(root)
            .finish(move |host| popping(host, popup))
    }
}

/// The button's node, saying what it opens.
fn popping(host: Stateful<Div>, popup: Option<HasPopup>) -> AnyElement {
    host.aria(Aria {
        has_popup: popup,
        ..Aria::default()
    })
    .observe()
    .into_any_element()
}

struct Row {
    i: usize,
    node: El,
    /// The line to the next node: its state, and the dots it draws.
    link: Option<&'static str>,
    label: SharedString,
    struck: bool,
    under: Option<El>,
    who: Vec<El>,
    /// What changes it, and where its row was pressed.
    pick: Option<(AnyElement, Entity<Pressed>)>,
    chevron: bool,
    truncating: bool,
    out: bool,
}

fn row(id: &ElementId, arrivals: &mut Arrivals, key: String, row: Row, cx: &App) -> El {
    let link = row.link.map(|state| {
        el(&STYLES, "link")
            .tag("span")
            .when(arrivals.arrives(format!("link-{key}")), |link| {
                link.class(&STYLES, "drawn")
            })
            .attr("data-state", state)
            .attr("aria-hidden", "true")
    });
    let who = el(&STYLES, "who")
        .tag("span")
        .when(row.truncating, |who| who.class(&STYLES, "truncating"))
        .children(row.who)
        .when(row.pick.is_some() && row.chevron, |who| {
            who.child(
                el(&STYLES, "chev")
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(10.)),
            )
        });
    let lines = el(&STYLES, "lines")
        .tag("span")
        .child(
            el(&STYLES, "label")
                .tag("span")
                .when(row.struck, |label| label.class(&STYLES, "struck"))
                .text(row.label),
        )
        .when_some(row.under, |lines, under| {
            lines.child(el(&STYLES, "under").tag("span").child(under))
        });
    let body = el(&STYLES, "row")
        .when(row.pick.is_some(), |body| body.class(&STYLES, "pickable"))
        .when(row.out, |body| body.class(&STYLES, "out"))
        .id(named(id, format!("row-{key}")))
        .child(row.node)
        .child(lines)
        .child(who)
        .when_some(row.pick, |body, (pick, pressed)| {
            let left = pressed.read(cx).row.clone();
            let at = pressed.read(cx).x.filter(|_| pressed.read(cx).placed);
            let edge = left.clone();
            let kept = pressed.read(cx).kept.clone();
            // Its menu keeps within the row: shifted, and narrowed where the row is narrower than it.
            let pick = OverlayBoundary::new(kept.clone(), pick);
            body.element(
                canvas(
                    move |bounds, _, _| {
                        edge.set(f32::from(bounds.origin.x));
                        kept.set(Some(bounds));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                el(&STYLES, "cover")
                    .tag("span")
                    // The menu's button says it is open from a tree of its own, which the row's `:has` doesn't
                    // see into: said here too, so the row stays lit.
                    .when(pressed.read(cx).open, |cover| {
                        cover.attr("aria-expanded", "true")
                    })
                    .when_some(at, |cover, x| {
                        cover
                            .style("left", format!("{}px", x - 8.))
                            .style("right", "auto")
                            .style("width", "16px")
                    })
                    .on_div(
                        div()
                            .capture_any_mouse_down({
                                let pressed = pressed.clone();
                                move |event, _, cx| {
                                    // A menu open keeps its anchor where it is, and the branch's press is its own.
                                    if pressed.read(cx).open || pressed.read(cx).branch.get() {
                                        return;
                                    }
                                    let x = press_x(f32::from(event.position.x)) - left.get();
                                    pressed.update(cx, |pressed, _| {
                                        (pressed.x, pressed.down) = (Some(x), true)
                                    });
                                }
                            })
                            // A menu opens on the press's click, as it lets go: none by then, it's back over the whole row.
                            .capture_any_mouse_up({
                                let pressed = pressed.clone();
                                move |_, window, cx| {
                                    pressed.update(cx, |pressed, _| {
                                        (pressed.placed, pressed.down) = (true, false)
                                    });
                                    back(&pressed, Duration::ZERO, window, cx);
                                    window.refresh();
                                }
                            })
                            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                                if pressed.read(cx).down {
                                    pressed.update(cx, |pressed, _| pressed.down = false);
                                    back(&pressed, Duration::ZERO, window, cx)
                                }
                            }),
                    )
                    // The cover's own box, for the motion capture: the web moves it to the pointer by its style.
                    .element(div().absolute().inset_0().sized_part("cover"))
                    .element(pick),
            )
        });
    el(&STYLES, "item")
        .tag("li")
        .when(arrivals.arrives(format!("item-{key}")), |item| {
            item.class(&STYLES, "rises")
        })
        .style("--i", row.i.to_string())
        .on(div()
            .id(named(id, format!("item-{key}")))
            .role(Role::ListItem))
        .observed()
        .when_some(link, |item, link| item.child(link))
        .child(body)
}

/// A step's seat on the rail: empty, turning while one is chosen, or filled with its maker's mark.
fn node(
    id: &ElementId,
    arrivals: &mut Arrivals,
    key: &str,
    state: NodeState,
    mark: Option<El>,
    turn: usize,
) -> El {
    let face = el(&STYLES, "face").tag("span");
    let face = match (state, mark) {
        (NodeState::Filled, Some(mark)) => face.child(
            el(&STYLES, "mark")
                .tag("span")
                .when(arrivals.arrives(format!("mark-{key}")), |mark| {
                    mark.class(&STYLES, "land")
                })
                .child(mark),
        ),
        (NodeState::Choosing, None) => face.child(
            el(&STYLES, "reel")
                .tag("span")
                .child(svg(BrandMark::new(ROLL[turn % ROLL.len()]).size(20.))),
        ),
        _ => face,
    };
    let _ = id;
    el(&STYLES, "node")
        .tag("span")
        .attr("data-state", state.as_str())
        .attr("aria-hidden", "true")
        .child(el(&STYLES, "arc").tag("span"))
        .child(face)
        .when(
            state == NodeState::Filled && arrivals.arrives(format!("pulse-{key}")),
            |node| node.child(el(&STYLES, "pulse").tag("span")),
        )
}

fn blocker_node(id: &ElementId, stands: BlockerStands) -> El {
    use BlockerStands as S;
    let state = match stands {
        S::Working | S::Review => "choosing",
        S::Planned | S::Abandoned => "idle",
        _ => "filled",
    };
    let glyph = |status| {
        El::new()
            .tag("span")
            .style("display", "contents")
            .element(TaskGlyph::new(named(id, "glyph"), status))
    };
    let glyph = match stands {
        S::Working | S::Review => glyph(TaskStatus::Running),
        S::Stuck => glyph(TaskStatus::Stopped),
        S::Merged => glyph(TaskStatus::Done),
        S::Abandoned => svg(Icon::new(IconName::Close).size(11.)),
        S::Planned => glyph(TaskStatus::Queued),
    };
    el(&STYLES, "node blockerNode")
        .tag("span")
        .attr("data-state", state)
        .attr("data-stands", stands.as_str())
        .attr("aria-hidden", "true")
        .child(el(&STYLES, "arc").tag("span"))
        .child(
            el(&STYLES, "face")
                .tag("span")
                .child(El::new().tag("span").child(glyph)),
        )
}

fn place_icon(kind: PlaceKind) -> IconName {
    match kind {
        PlaceKind::Workspace => IconName::House,
        _ => IconName::Worker,
    }
}

fn place_menu(id: &ElementId, runs_on: &LaunchRunsOn, on: Option<ActWith<SharedString>>) -> Menu {
    let text = &words().kit.coordinator.task_launch;
    let chosen = runs_on
        .places
        .iter()
        .find(|place| place.value == runs_on.value)
        .or(runs_on.places.first())
        .cloned();
    let label: SharedString = chosen
        .as_ref()
        .map(|place| place.label.clone())
        .unwrap_or_default();
    let kind = chosen.map_or(PlaceKind::Workspace, |place| place.kind);
    let name: SharedString = text.named(text.runs_on, &label).into();
    let trigger_id = named(id, "place");
    let shown = label.clone();
    let trigger = OpenWith(Box::new(move |opening: Opening| {
        let forced = forced::take(Kind::new("button"));
        let pressable = Pressable {
            focus: Some(opening.focus.clone()),
            expanded: opening.expanded,
            ..Pressable::new(trigger_id, name, forced)
        };
        (
            PlaceButton {
                pressable,
                popup: opening.popup,
                kind,
                label: shown,
                open: opening.expanded == Some(true),
            }
            .into_any_element(),
            true,
        )
    }));
    let item = |place: &LaunchPlace| {
        let mut item = MenuRadioItem::new(place.value.clone(), place.label.clone())
            .lead(Icon::new(place_icon(place.kind)).size(13.))
            .disabled(place.disabled);
        if let Some(hint) = &place.hint {
            item = item.hint(hint.clone());
        }
        item.into_any_element()
    };
    let (workspace, workers): (Vec<_>, Vec<_>) = runs_on
        .places
        .iter()
        .partition(|place| place.kind == PlaceKind::Workspace);
    let mut group = MenuRadioGroup::new(text.runs_on, runs_on.value.clone());
    if let Some(on) = on {
        group = group.on_change(move |value, window, cx| on(value, window, cx));
    }
    let divide = !workspace.is_empty() && !workers.is_empty();
    group = group
        .children(workspace.into_iter().map(item))
        .when(divide, |group| group.child(MenuSeparator::new()))
        .children(workers.into_iter().map(item));
    let mut menu = Menu::new(named(id, "places"), trigger, text.runs_on)
        .width(300.)
        .placement(Placement::Below)
        .align(Align::End)
        .child(group);
    if let Some(note) = &runs_on.note {
        menu = menu.note(note.clone());
    }
    menu
}

#[derive(IntoElement)]
struct PlaceButton {
    pressable: Pressable,
    popup: Option<HasPopup>,
    kind: PlaceKind,
    label: SharedString,
    open: bool,
}

impl RenderOnce for PlaceButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = self.pressable.build(window, cx);
        let popup = self.popup;
        el(&STYLES, "place")
            .tag("button")
            .attr("type", "button")
            .attr("title", self.label.clone())
            .when(self.open, |button| button.attr("data-state", "open"))
            .pointer(pointer)
            .on(root)
            .finish(move |host| popping(host, popup))
            .child(
                el(&STYLES, "placeMark")
                    .tag("svg")
                    .styling(Icon::new(place_icon(self.kind)).size(12.)),
            )
            .child(el(&STYLES, "placeName").tag("span").text(self.label))
            .child(
                el(&STYLES, "placeChevron")
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(9.)),
            )
    }
}

fn status(
    id: ElementId,
    classes: &'static str,
    title: Option<SharedString>,
    words_of: SharedString,
) -> El {
    el(&STYLES, classes)
        .tag("span")
        .on(div()
            .id(id)
            .role(Role::Status)
            // Its title names it, as the web's does.
            .when_some(title.clone(), |status, title| status.aria_label(title)))
        .when_some(title, |status, title| status.attr("title", title))
        // `role="status"`, read out politely.
        .finish(|host| {
            host.aria(Aria {
                live: Some(Live::Polite),
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        })
        .text(words_of)
}

/// How it ends, said in the card's words.
fn end_value(end: TaskEnd) -> &'static str {
    match end {
        TaskEnd::DraftPr => "draft",
        TaskEnd::ReadyPr => "ready",
        TaskEnd::PushOnly => "none",
        TaskEnd::KeepHere => "here",
    }
}

fn end_of(value: &str) -> Option<TaskEnd> {
    ENDS.iter().copied().find(|end| end_value(*end) == value)
}

/// The time, in milliseconds since the epoch.
fn read_clock() -> i64 {
    althar_kit::clock::now().as_millisecond()
}

/// One second off the card's own countdown, or off the runtime's clock.
fn tick(kept: &Entity<Kept>, after: Duration, window: &mut Window, cx: &mut App) {
    if kept.read(cx).ticking {
        return;
    }
    kept.update(cx, |kept, _| kept.ticking = true);
    let kept = kept.clone();
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            let _ = cx.update(|window, cx| {
                kept.update(cx, |kept, cx| {
                    kept.ticking = false;
                    kept.read = Some(read_clock());
                    if let Some(left) = &mut kept.left {
                        *left = left.saturating_sub(1);
                    }
                    cx.notify();
                });
                window.refresh();
            });
        })
        .detach();
}

impl RenderOnce for TaskLaunch {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.task_launch;
        let id = self.id.clone();
        let props = std::mem::take(&mut self.props);
        let kept = window.use_keyed_state(named(&id, "launch"), cx, |_, _| Kept::default());
        let drafting = props.drafting;
        let steps: Vec<LaunchStep> = if self.on_steps_change.is_some() {
            props.steps.clone()
        } else {
            kept.read(cx).steps.clone().unwrap_or_else(|| {
                if props.steps.is_empty() {
                    props.default_steps.clone()
                } else {
                    props.steps.clone()
                }
            })
        };
        let rule_end = props.rule_end.unwrap_or(TaskEnd::DraftPr);
        let end = match (props.end, &self.on_end_change) {
            (Some(end), Some(_)) => end,
            _ => kept
                .read(cx)
                .end
                .or(props.end)
                .or(props.default_end)
                .unwrap_or(rule_end),
        };
        let held = match (props.held, &self.on_held_change) {
            (Some(held), _) => held,
            _ => kept.read(cx).held.unwrap_or(props.default_held),
        };
        let started = kept.read(cx).started;
        let blocked = drafting.is_none() && !props.waits_for.is_empty();
        let wait = props.wait.unwrap_or(30);
        // Its own clock, or the runtime's.
        let mut first = false;
        let left = match props.starts_at {
            // The last second starts it, so its clock never shows zero.
            None => kept.read(cx).left.unwrap_or(wait).max(wait.min(1)),
            // As read when it last ticked, however often the card is drawn between.
            Some(at) => {
                first = kept.read(cx).read.is_none();
                let read = kept.update(cx, |kept, _| *kept.read.get_or_insert_with(read_clock));
                (((at - read).max(0) as f64 / 1000.).ceil()) as u32
            }
        };
        let due = props.starts_at.is_some() && !held && left == 0;
        let start: Act = {
            let (kept, on) = (kept.clone(), self.on_start.clone());
            let (steps, disabled) = (steps.clone(), props.start_disabled);
            Rc::new(move |window, cx| {
                if kept.read(cx).started || drafting.is_some() || disabled {
                    return;
                }
                kept.update(cx, |kept, _| kept.started = true);
                if let Some(on) = &on {
                    on(&steps, end, window, cx);
                }
                window.refresh();
            })
        };
        let counting =
            drafting.is_none() && !held && !started && !blocked && props.queued.is_none();
        // Its own clock runs only while the card shows, nine tenths of it (`useOnScreen`).
        let watch = on_screen(named(&id, "seen"), window, cx);
        let seen = watch.shows;
        if seen && !kept.read(cx).announced {
            kept.update(cx, |kept, _| kept.announced = true);
        }
        let announced = kept.read(cx).announced;
        if counting && (seen || props.starts_at.is_some()) {
            if props.starts_at.is_none() {
                kept.update(cx, |kept, _| {
                    kept.left.get_or_insert(wait);
                });
                if kept.read(cx).left == Some(0) {
                    start(window, cx);
                } else {
                    // Its own clock runs once the card has been seen, a frame after it is first drawn, as the web's
                    // does; a card with the switch is seen at once there.
                    let unseen = match kept.read(cx).left == Some(wait) && props.works_in.is_none()
                    {
                        true => FRAME,
                        false => Duration::ZERO,
                    };
                    tick(&kept, Duration::from_secs(1) + unseen, window, cx);
                }
            } else if left > 0 {
                // Each second until then, and then: it says it is starting as it is.
                let to_go = (props.starts_at.unwrap_or_default() - read_clock()).max(0) as u64;
                // It counts from a frame after it is first drawn, as an effect of the web's does.
                let drawn = if first { FRAME } else { Duration::ZERO };
                tick(
                    &kept,
                    Duration::from_millis(to_go.min(1000)) + drawn,
                    window,
                    cx,
                );
            }
        }
        let when: SharedString = if due || started {
            text.starting.into()
        } else if held {
            text.held.into()
        } else if seen || props.starts_at.is_some() {
            text.starts_in(f64::from(left)).into()
        } else {
            text.starts_after_seen(f64::from(left)).into()
        };
        let share = (left as f32 / wait.max(1) as f32).min(1.);
        let hold: Act = {
            let (kept, on) = (kept.clone(), self.on_held_change.clone());
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| kept.held = Some(true));
                if let Some(on) = &on {
                    on(true, window, cx);
                }
                window.refresh();
            })
        };
        let set_steps: ActWith<Vec<LaunchStep>> = {
            let (kept, on) = (kept.clone(), self.on_steps_change.clone());
            Rc::new(move |steps, window, cx| {
                kept.update(cx, |kept, _| kept.steps = Some(steps.clone()));
                if let Some(on) = &on {
                    on(steps, window, cx);
                }
                window.refresh();
            })
        };
        let patch = |step: &SharedString, skipped: bool| -> Act {
            let (set, steps, step) = (set_steps.clone(), steps.clone(), step.clone());
            Rc::new(move |window, cx| {
                let next = steps
                    .iter()
                    .cloned()
                    .map(|mut one| {
                        if one.id == step {
                            one.skipped = skipped;
                        }
                        one
                    })
                    .collect();
                set(next, window, cx);
            })
        };

        // The choice of branch, where there is more than one, or one can be made, or it already goes elsewhere.
        let picks = drafting.is_none()
            && self.on_toward_change.is_some()
            && (props.branches.len() > 1
                || (self.on_create_branch.is_some() && !props.branches.is_empty())
                || (props.toward.is_some() && props.toward != props.default_branch));
        // Whether the press going on is on the branch picker, which lies over the end row's cover.
        let branch_took = window
            .use_keyed_state(named(&id, "branch-press"), cx, |_, _| {
                Rc::new(Cell::new(false))
            })
            .read(cx)
            .clone();
        let branch_pick = picks.then(|| {
            let value = props
                .toward
                .clone()
                .or(props.default_branch.clone())
                .or(props.branches.first().cloned())
                .unwrap_or_default();
            let mut select = BranchSelect::new(
                named(&id, "branch"),
                BranchSelectProps {
                    label: text.toward.into(),
                    value,
                    branches: props.branches.clone(),
                    default_branch: props.default_branch.clone(),
                    variant: BranchVariant::Bare,
                    note: (!text.toward_note.is_empty()).then(|| text.toward_note.into()),
                    ..BranchSelectProps::default()
                },
            );
            if let Some(on) = self.on_toward_change.clone() {
                select = select.on_change(move |next, window, cx| on(next, window, cx));
            }
            if let Some(on) = self.on_create_branch.clone() {
                select = select.on_create(move |next, window, cx| on(next, window, cx));
            }
            el(&STYLES, "branch").styling(OverCover {
                select,
                took: branch_took.clone(),
            })
        });

        // Which parts move in.
        let mut arrivals = Arrivals {
            mounted: kept.read(cx).mounted.clone(),
            all: drafting.is_some(),
            here: HashMap::new(),
        };
        // The reel's turn, a maker every 130ms.
        let since = kept.read(cx).since.unwrap_or_else(|| now(cx));
        kept.update(cx, |kept, _| kept.since = Some(since));
        let turn = if cx.reduce_motion() {
            0
        } else {
            (now(cx).saturating_duration_since(since).as_millis() / 130) as usize
        };

        let ended = drafting.and_then(|drafting| drafting.ended);
        let phase = drafting
            .filter(|_| ended.is_none())
            .map(|drafting| drafting.phase);
        let choosing_step = match phase {
            Some(LaunchPhase::Lead) => Some(0),
            Some(LaunchPhase::Review) => Some(1),
            _ => None,
        };
        let seats: Vec<(usize, usize, Option<ModelInfo>)> = steps
            .iter()
            .enumerate()
            .flat_map(|(i, step)| {
                if step.agents.is_empty() {
                    vec![(i, 0, None)]
                } else {
                    step.agents
                        .iter()
                        .enumerate()
                        .map(|(k, agent)| (i, k, Some(agent.clone())))
                        .collect()
                }
            })
            .collect();
        let end_row = !props.hide_end || picks;
        let end_known = drafting.is_none() || props.end.is_some();
        let mut states: Vec<NodeState> = seats
            .iter()
            .map(|(i, _, agent)| {
                if agent.is_some() && !steps[*i].skipped {
                    NodeState::Filled
                } else if Some(*i) == choosing_step {
                    NodeState::Choosing
                } else if *i == 0
                    && matches!(phase, Some(LaunchPhase::Writing | LaunchPhase::Sizing))
                {
                    NodeState::Next
                } else {
                    NodeState::Idle
                }
            })
            .collect();
        if end_row {
            states.push(if end_known && ended.is_none() {
                NodeState::Filled
            } else if phase == Some(LaunchPhase::End) {
                NodeState::Choosing
            } else {
                NodeState::Idle
            });
        }
        if states.contains(&NodeState::Choosing) && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        let link_at = |n: usize| -> Option<&'static str> {
            let next = *states.get(n + 1)?;
            Some(if next == NodeState::Filled {
                "done"
            } else if states[n] == NodeState::Filled && next == NodeState::Choosing {
                "flow"
            } else {
                "idle"
            })
        };

        let mut rows: Vec<El> = Vec::new();
        if blocked {
            let alone = props.waits_for.len() == 1;
            for (n, blocker) in props.waits_for.iter().enumerate() {
                let key = format!("after-{}", blocker.id);
                let stands = blocker_stands_text(blocker.stands);
                let acts = self.blockers.get(&blocker.id).cloned().unwrap_or_default();
                let after: SharedString = text.after(&blocker.name).into();
                let trigger = cover_trigger(
                    named(&id, format!("pick-{key}")),
                    text.named(&after, stands).into(),
                    None,
                );
                let mut menu = Menu::new(named(&id, format!("menu-{key}")), trigger, after)
                    .width(280.)
                    .placement(Placement::Below)
                    .align(Align::End);
                let pressed = at_pointer(&id, &key, window, cx);
                let changed = open_change(&pressed);
                menu = menu.on_open_change(move |open, window, cx| changed(open, window, cx));
                if let Some(on) = acts.on_open {
                    menu = menu.child(
                        MenuItem::new(text.open_blocker(&blocker.name))
                            .icon(IconName::Arrow)
                            .on_select(move |_, window, cx| on(window, cx)),
                    );
                }
                if blocker.stands == BlockerStands::Abandoned
                    && let Some(on) = acts.on_reopen
                {
                    menu = menu.child(
                        MenuItem::new(text.reopen_blocker(&blocker.name))
                            .icon(IconName::Reload)
                            .on_select(move |_, window, cx| on(window, cx)),
                    );
                }
                menu = menu.child(MenuSeparator::new());
                menu = match acts.on_stop_waiting.filter(|_| !alone) {
                    Some(on) => menu.child(
                        MenuItem::new(text.stop_waiting(&blocker.name))
                            .icon(IconName::Close)
                            .on_select(move |_, window, cx| on(window, cx)),
                    ),
                    None => {
                        let start = start.clone();
                        menu.child(
                            MenuItem::new(text.start_without)
                                .icon(IconName::Play)
                                .disabled(props.start_disabled || started)
                                .on_select(move |_, window, cx| start(window, cx)),
                        )
                    }
                };
                rows.push(row(
                    &id,
                    &mut arrivals,
                    key.clone(),
                    Row {
                        i: n,
                        node: blocker_node(&named(&id, key), blocker.stands),
                        link: Some("idle"),
                        label: text.merges(&blocker.name).into(),
                        struck: blocker.stands == BlockerStands::Abandoned,
                        under: None,
                        who: vec![
                            el(&STYLES, "stands")
                                .tag("span")
                                .attr("data-stands", blocker.stands.as_str())
                                .text(stands),
                        ],
                        pick: Some((menu.into_any_element(), pressed)),
                        chevron: true,
                        truncating: false,
                        out: false,
                    },
                    cx,
                ));
            }
        }
        for (n, (i, k, agent)) in seats.iter().enumerate() {
            let (i, k) = (*i, *k);
            let step = steps[i].clone();
            let state = states[n];
            let key = format!("{}-{k}", step.id);
            let agent_slots: Vec<()> = vec![(); step.agents.len()];
            let owner: SharedString = text
                .owner(
                    i as f64,
                    &KitCoordinatorTaskLaunchOwnerStep {
                        agents: &agent_slots,
                        label: &step.label,
                    },
                    k as f64,
                )
                .into();
            let under = if step.skipped {
                None
            } else if step.waits
                && let Some(limited) = &props.limited
            {
                Some(
                    el(&STYLES, "waits")
                        .tag("span")
                        .child(svg(Icon::new(IconName::Clock).size(10.)))
                        .text(text.waits(&limited.name, &limited.until)),
                )
            } else if let Some(fixed) = &step.fixed {
                Some(
                    El::new()
                        .tag("span")
                        .style("display", "contents")
                        .text(fixed.clone()),
                )
            } else if let Some(note) = &step.note {
                Some(
                    El::new()
                        .tag("span")
                        .style("display", "contents")
                        .text(note.clone()),
                )
            } else if i == 0 && phase == Some(LaunchPhase::Writing) {
                Some(going(
                    &mut arrivals,
                    "writing".into(),
                    text.going(text.phase.writing).into(),
                ))
            } else if i == 0 && phase == Some(LaunchPhase::Sizing) {
                Some(going(
                    &mut arrivals,
                    "sizing".into(),
                    text.going(text.phase.sizing).into(),
                ))
            } else {
                None
            };
            // The effort it runs at: the one set for it, or else its default.
            let chosen = step
                .effort
                .as_ref()
                .is_some_and(|effort| !effort.is_empty());
            let effort: SharedString = if chosen {
                step.effort.clone()
            } else {
                step.default_effort.clone()
            }
            .unwrap_or_default();
            let who = if step.skipped {
                roll(&mut arrivals, format!("skipped-{key}"))
                    .child(el(&STYLES, "faint").tag("span").text(text.skipped))
            } else {
                match agent {
                    None if state == NodeState::Choosing => going(
                        &mut arrivals,
                        format!("choosing-{key}"),
                        text.choosing.into(),
                    ),
                    None => roll(&mut arrivals, format!("open-{key}"))
                        .child(el(&STYLES, "faint").tag("span").text(text.open)),
                    Some(agent) => roll(&mut arrivals, format!("{key}-{}-{effort}", agent.id))
                        .text(agent.short.clone())
                        .when(!effort.is_empty(), |who| {
                            who.child(
                                el(&STYLES, "effort")
                                    .tag("span")
                                    .when(!chosen, |effort| effort.class(&STYLES, "byDefault"))
                                    .text(format!(" {effort}"))
                                    // Said with the effort, painted nowhere.
                                    .when(!chosen, |said| {
                                        said.inline(VisuallyHidden::new(format!(
                                            " {}",
                                            text.by_default
                                        )))
                                    }),
                            )
                        }),
                }
            };
            let mark = agent.as_ref().map(|agent| match agent.mark {
                Some(brand) => svg(BrandMark::new(brand).size(20.)),
                None => svg(Icon::new(IconName::Agents).size(16.)),
            });
            let seat = named(&id, key.clone());
            let pressed = at_pointer(&id, &key, window, cx);
            let pick = match agent {
                Some(_) if drafting.is_none() && step.skipped => {
                    // Its picker went with the step, and says nothing of shutting.
                    pressed.update(cx, |pressed, _| (pressed.open, pressed.x) = (false, None));
                    let add = patch(&step.id, false);
                    let click: ClickHandler =
                        Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            add(window, cx)
                        });
                    Some(
                        AddBack {
                            id: named(&id, format!("add-{key}")),
                            name: text.named(text.add_back, &step.label).into(),
                            click,
                        }
                        .into_any_element(),
                    )
                }
                Some(agent) if drafting.is_none() => {
                    let skip = (step.optional && step.fixed.is_none()).then(|| {
                        let label: SharedString = text
                            .skip_step(&KitCoordinatorTaskLaunchSkipStepStep { label: &step.label })
                            .into();
                        (label, patch(&step.id, true))
                    });
                    Some((self.picker)(
                        LaunchPick {
                            step: step.clone(),
                            agent: agent.clone(),
                            k,
                            owner,
                            skip,
                            on_open_change: open_change(&pressed),
                        },
                        window,
                        cx,
                    ))
                }
                _ => None,
            }
            .map(|pick| (pick, pressed));
            let node_state = if step.skipped { NodeState::Idle } else { state };
            let node = node(&seat, &mut arrivals, &key, node_state, mark, turn);
            rows.push(row(
                &id,
                &mut arrivals,
                key,
                Row {
                    i: n,
                    node,
                    link: link_at(n),
                    label: step.label.clone(),
                    struck: step.skipped,
                    under,
                    who: vec![who],
                    pick,
                    chevron: true,
                    truncating: false,
                    out: step.waits && !step.skipped,
                },
                cx,
            ));
        }
        if end_row {
            let state = states.last().copied().unwrap_or(NodeState::Idle);
            let icon = if end == TaskEnd::KeepHere {
                IconName::Computer
            } else if props.hide_end || end == TaskEnd::PushOnly {
                IconName::Branch
            } else {
                IconName::Pr
            };
            let title: SharedString = task_end_text(end).title;
            let who: Vec<El> = if props.hide_end {
                branch_pick.into_iter().collect()
            } else if !end_known {
                vec![if state == NodeState::Choosing {
                    going(&mut arrivals, "deciding".into(), text.deciding.into())
                } else {
                    roll(&mut arrivals, "wait".into())
                        .child(el(&STYLES, "faint").tag("span").text(text.not_yet))
                }]
            } else {
                let mut who = vec![
                    roll(&mut arrivals, format!("end-{}", end_value(end))).text(title.clone()),
                ];
                if let Some(branch) = branch_pick {
                    who.push(
                        el(&STYLES, "towardIn")
                            .tag("span")
                            .child(
                                el(&STYLES, "into")
                                    .tag("span")
                                    .text((*text).into(end_value(end))),
                            )
                            .child(branch),
                    );
                }
                who
            };
            let pick = (drafting.is_none() && !props.hide_end).then(|| {
                let trigger = cover_trigger(
                    named(&id, "pick-end"),
                    text.named(text.end_label, &title).into(),
                    Some(title.clone()),
                );
                let (kept, on) = (kept.clone(), self.on_end_change.clone());
                let mut group = MenuRadioGroup::new(text.end_label, end_value(end)).on_change(
                    move |value, window, cx| {
                        if let Some(next) = end_of(&value) {
                            kept.update(cx, |kept, _| kept.end = Some(next));
                            if let Some(on) = &on {
                                on(next, window, cx);
                            }
                            window.refresh();
                        }
                    },
                );
                for one in ENDS {
                    let words_of = task_end_text(one);
                    let hint: SharedString = if one == rule_end && !props.no_rule {
                        text.rule_note(&props.project, &words_of.note).into()
                    } else {
                        words_of.note.clone()
                    };
                    group = group.child(
                        MenuRadioItem::new(end_value(one), words_of.title.clone()).hint(hint),
                    );
                }
                let pressed = at_pointer(&id, "end", window, cx);
                let changed = open_change(&pressed);
                let took = branch_took.clone();
                pressed.update(cx, |pressed, _| pressed.branch = took.clone());
                let menu = Menu::new(named(&id, "ends"), trigger, text.end_label)
                    .width(420.)
                    .open(pressed.read(cx).open)
                    .on_open_change(move |open, window, cx| {
                        if !(open && took.get()) {
                            changed(open, window, cx)
                        }
                    })
                    .child(group)
                    .into_any_element();
                (menu, pressed)
            });
            let n = seats.len();
            let seat = named(&id, "end");
            let node = node(
                &seat,
                &mut arrivals,
                "end",
                state,
                Some(svg(Icon::new(icon).size(17.))),
                turn,
            );
            rows.push(row(
                &id,
                &mut arrivals,
                "end".into(),
                Row {
                    i: n,
                    node,
                    link: None,
                    label: if props.hide_end {
                        text.toward.into()
                    } else {
                        text.end_label.into()
                    },
                    struck: false,
                    under: None,
                    who,
                    pick,
                    chevron: !picks,
                    truncating: true,
                    out: false,
                },
                cx,
            ));
        }

        // The head: its preset and where it came from, its title, where it runs.
        let kicker =
            (props.preset.is_some() || props.from.is_some() || drafting.is_some()).then(|| {
                let mut kicker = el(&STYLES, "kicker").tag("span");
                if props.preset.is_none() && drafting.is_some() {
                    kicker = kicker.text(if ended.is_none() {
                        text.drafting
                    } else {
                        text.draft
                    });
                }
                if let Some(preset) = &props.preset {
                    let label = props.preset_label.clone().unwrap_or(preset.clone());
                    let menu_on = self
                        .on_preset_change
                        .clone()
                        .filter(|_| drafting.is_none() && props.presets.len() >= 2);
                    kicker = match menu_on {
                        None => kicker
                            .child(roll(&mut arrivals, format!("preset-{preset}")).text(label)),
                        Some(on) => {
                            let trigger = preset_trigger(named(&id, "preset"), label);
                            let mut group = MenuRadioGroup::new(text.presets, preset.clone())
                                .on_change(move |value, window, cx| on(value, window, cx));
                            for one in &props.presets {
                                group = group.child(
                                    MenuRadioItem::new(
                                        one.name.clone(),
                                        one.label.clone().unwrap_or(one.name.clone()),
                                    )
                                    .description(one.about.clone()),
                                );
                            }
                            kicker.inline(
                                Menu::new(named(&id, "presets"), trigger, text.presets)
                                    .width(320.)
                                    .child(group),
                            )
                        }
                    };
                }
                if let Some(from) = props.from.clone() {
                    if props.preset.is_some() || drafting.is_some() {
                        kicker = kicker.text(" · ");
                    }
                    for part in text.from(IssueRef::new(from).el()) {
                        kicker = match part {
                            Part::Words(words_of) => kicker.text(words_of.into_owned()),
                            Part::Item(item) => kicker.child(item),
                        };
                    }
                }
                kicker
            });
        let title = el(&STYLES, "title")
            .tag("p")
            // The engine sizes a grid's row for a wrapped inline-block as if it didn't wrap: a flex item, as wide as
            // its words, is the same box.
            .style("display", "flex")
            .style("flex-direction", "column")
            .style("align-items", "flex-start")
            .when(!props.title.is_empty(), |title| {
                title.attr("title", text.task(&props.task))
            })
            .child(if props.title.is_empty() {
                El::new().tag("span").style("display", "contents").element(
                    Skeleton::new(named(&id, "title-to-come"))
                        .width(Width::Share(0.58))
                        .height(11.),
                )
            } else {
                roll(&mut arrivals, format!("title-{}", props.title)).text(props.title.clone())
            });
        let where_line = props
            .works_in
            .filter(|_| drafting.is_none())
            .and_then(|works_in| {
                let reason = props
                    .works_in_why
                    .clone()
                    .map(|why| why.to_string())
                    .or_else(|| {
                        (works_in == WorksIn::Worktree)
                            .then_some(props.local_taken.as_ref())
                            .flatten()
                            .map(|taken| text.local_taken(taken))
                    });
                let waits = (works_in == WorksIn::Local)
                    .then_some(props.local_taken.as_ref())
                    .flatten()
                    .map(|taken| text.local_note(taken));
                let lines: Vec<String> = [reason.map(|why| text.sentence(&why)), waits]
                    .into_iter()
                    .flatten()
                    .collect();
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                (!lines.is_empty()).then(|| text.sentences(&lines))
            });
        let place = (props.works_in.is_some() || props.runs_on.is_some()) && drafting.is_none();
        let head = el(&STYLES, "head")
            .when_some(kicker, |head, kicker| head.child(kicker))
            .child(title)
            .when(place, |head| {
                let mut place = el(&STYLES, "where");
                if let Some(runs_on) = &props.runs_on {
                    place = place
                        // `:has(.place)` can't see into the menu that draws the button: this says it is there.
                        .child(el(&STYLES, "place").tag("span").style("display", "none"))
                        .element(place_menu(&id, runs_on, self.on_runs_on_change.clone()));
                }
                if let Some(works_in) = props.works_in {
                    let on = self.on_works_in_change.clone();
                    let option = |value: &str, label: &str, tip: &str| SegmentedOption {
                        tooltip: Some(OptionTip {
                            label: tip.to_owned().into(),
                            kbd: None,
                        }),
                        ..SegmentedOption::new(value.to_owned(), label.to_owned())
                    };
                    let segmented = Segmented::new(
                        named(&id, "works-in"),
                        vec![
                            option("checkout", text.local, text.local_tip),
                            option("worktree", text.worktree, text.worktree_tip),
                        ],
                        Some(match works_in {
                            WorksIn::Local => "checkout".into(),
                            WorksIn::Worktree => "worktree".into(),
                        }),
                    )
                    .label(text.works_in)
                    .on_change(move |value, window, cx| {
                        let next = if value.as_ref() == "checkout" {
                            WorksIn::Local
                        } else {
                            WorksIn::Worktree
                        };
                        if let Some(on) = &on {
                            on(next, window, cx);
                        }
                    });
                    place = place.element(segmented);
                }
                head.child(place)
            })
            .when_some(where_line, |head, line| {
                head.child(el(&STYLES, "whereLine").tag("p").text(line))
            })
            .when_some(
                props
                    .runs_on
                    .as_ref()
                    .filter(|_| drafting.is_none())
                    .and_then(|runs_on| Some((runs_on.clone(), runs_on.problem.clone()?))),
                |head, (runs_on, problem)| {
                    let mut said =
                        Problem::new(named(&id, "place-problem"), problem).size(ProblemSize::Small);
                    let workspace = runs_on
                        .places
                        .iter()
                        .find(|place| place.kind == PlaceKind::Workspace)
                        .filter(|place| place.value != runs_on.value);
                    if let (Some(workspace), Some(on)) = (workspace, self.on_runs_on_change.clone())
                    {
                        let value = workspace.value.clone();
                        said = said.action(
                            LinkButton::new(
                                named(&id, "use-home"),
                                self.use_home
                                    .clone()
                                    .unwrap_or_else(|| text.use_home(&workspace.label).into()),
                            )
                            .on_click(move |_, window, cx| on(value.clone(), window, cx)),
                        );
                    }
                    head.child(el(&STYLES, "placeProblem").styling(said))
                },
            );

        // The foot: what it takes, where it stands, and Start and Hold.
        let estimate = || {
            el(&STYLES, "estimate")
                .tag("span")
                .when_some(props.estimate.clone(), |span, words_of| span.text(words_of))
        };
        let noted = |note: Option<AnyElement>, span: El| match note {
            Some(note) => span
                .when(props.estimate.is_some(), |span| span.text(" · "))
                // What is offered there is set in the middle of the line (PresetOffer.module.css, `.offer`), which an
                // element can't say itself.
                .child(
                    El::new()
                        .tag("span")
                        .style("display", "inline-flex")
                        .style("vertical-align", "middle")
                        .element(note),
                ),
            None => span,
        };
        let button = |what: &'static str, words_of: &'static str, quiet: bool, act: Act| {
            Button::new(named(&id, what), words_of)
                .variant(if quiet {
                    ButtonVariant::Quiet
                } else {
                    ButtonVariant::Default
                })
                .on_click(move |_, window, cx| act(window, cx))
        };
        let foot = el(&STYLES, "foot");
        let foot = if let Some(ended) = ended {
            let mut foot = foot.child(estimate()).child(status(
                named(&id, "when"),
                "when",
                None,
                if ended == LaunchEnded::Discarded {
                    text.discarded.into()
                } else {
                    text.unplanned.into()
                },
            ));
            if ended == LaunchEnded::Unplanned {
                if let Some(on) = self.on_discard.clone() {
                    foot = foot.element(button("discard", text.discard, true, on));
                }
                if let Some(on) = self.on_plan.clone() {
                    foot = foot.element(button("plan", text.plan, false, on));
                }
            }
            foot
        } else if let Some(drafting) = drafting {
            let foot = foot.child(estimate());
            if held {
                foot.child(el(&STYLES, "when").tag("span").text(text.held_drafting))
            } else {
                let phase = match drafting.phase {
                    LaunchPhase::Writing => text.phase.writing,
                    LaunchPhase::Sizing => text.phase.sizing,
                    LaunchPhase::Lead => text.phase.lead,
                    LaunchPhase::Review => text.phase.review,
                    LaunchPhase::End => text.phase.end,
                };
                foot.child(
                    el(&STYLES, "when phase")
                        .tag("span")
                        .live(named(&id, "phase"))
                        .element(LiveDot::new(named(&id, "phase-dot")))
                        .child(roll(&mut arrivals, format!("phase-{phase}")).text(phase)),
                )
                .element(button("hold", text.hold, true, hold.clone()))
            }
        } else if blocked {
            let line: SharedString = if props
                .waits_for
                .iter()
                .any(|one| one.stands == BlockerStands::Abandoned)
            {
                text.abandoned.into()
            } else {
                text.starts_when(props.waits_for.len() as f64).into()
            };
            let line: SharedString = if held {
                text.held_blocked(text.held, &line).into()
            } else {
                line
            };
            let foot = foot
                .child(noted(self.foot_note.take(), estimate()))
                .child(status(named(&id, "when"), "when", None, line));
            if held {
                foot.element(
                    button("start", text.start, false, start.clone())
                        .disabled(props.start_disabled || started),
                )
            } else {
                foot.element(button("hold", text.hold, true, hold.clone()))
            }
        } else if let Some(queued) = props.queued.clone().filter(|_| !held) {
            foot.child(noted(self.foot_note.take(), estimate()))
                .child(status(
                    named(&id, "when"),
                    "when",
                    props.queued_title.clone(),
                    queued,
                ))
                .element(button("hold", text.hold, true, hold.clone()))
        } else {
            let mut foot = foot.child(noted(self.foot_note.take(), estimate()));
            if !held {
                // Each a part of its own, here and the bar: it moves for as long as the wait is, and the card and the
                // conversation it is in stay as they were drawn.
                let ring = named(&id, "ring");
                foot = foot.element(css::kept(
                    named(&id, "ring-part"),
                    share.to_bits(),
                    move |_, _| CountdownRing::new(ring.clone(), share),
                ));
            }
            foot = foot.child(el(&STYLES, "when").tag("span").text(when));
            // That it starts on its own is said once, when it is first seen; the region stays.
            let says = El::new().tag("span").live(named(&id, "says"));
            foot = foot.child(says.when(announced && !held && !started, |live| {
                live.element(VisuallyHidden::new(text.announce(f64::from(wait))))
            }));
            if !held {
                foot = foot.element(button("hold", text.hold, true, hold.clone()));
            }
            foot = foot.element(
                button(
                    "start",
                    if held { text.start } else { text.start_now },
                    false,
                    start.clone(),
                )
                .disabled(props.start_disabled || started),
            );
            if !held {
                let bar = named(&id, "bar");
                foot = foot.element(css::kept(
                    named(&id, "bar-part"),
                    share.to_bits(),
                    move |_, _| {
                        let bar = el(&STYLES, "bar")
                            .tag("i")
                            // Kept, so its width eases from where it was (`transition: width`).
                            .id(bar.clone())
                            .style("--left", share.to_string())
                            .attr("aria-hidden", "true");
                        // In a strip as long as the foot: a part that grew itself would have what is round it drawn too.
                        div()
                            .absolute()
                            .left_0()
                            .bottom_0()
                            .w_full()
                            .h(px(2.))
                            .child(bar)
                    },
                ));
            }
            foot
        };

        let here = std::mem::take(&mut arrivals.here);
        kept.update(cx, |kept, _| kept.mounted = Some(here));

        let card = el(&STYLES, "launch")
            .when(held, |launch| launch.maybe_class(&STYLES, "held"))
            .when(drafting.is_some(), |launch| {
                launch.maybe_class(&STYLES, "drafting")
            })
            .when(ended == Some(LaunchEnded::Discarded), |launch| {
                launch.class(&STYLES, "discarded")
            })
            .attr("data-rhythm", Rhythm::Card.name())
            .child(head)
            .child(
                el(&STYLES, "roster")
                    .tag("ol")
                    .on(div().id(named(&id, "roster")).role(Role::List))
                    .observed()
                    .children(rows),
            )
            .child(foot);
        watch.watch(0.9, card)
    }
}

/// The preset's name, which opens the others.
fn preset_trigger(id: ElementId, label: SharedString) -> OpenWith {
    OpenWith(Box::new(move |opening: Opening| {
        let forced = forced::take(Kind::new("button"));
        let pressable = Pressable {
            focus: Some(opening.focus.clone()),
            expanded: opening.expanded,
            ..Pressable::new(id, label.clone(), forced)
        };
        (
            PresetButton {
                pressable,
                popup: opening.popup,
                label,
            }
            .into_any_element(),
            true,
        )
    }))
}

#[derive(IntoElement)]
struct PresetButton {
    pressable: Pressable,
    popup: Option<HasPopup>,
    label: SharedString,
}

impl RenderOnce for PresetButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = self.pressable.build(window, cx);
        let popup = self.popup;
        el(&STYLES, "preset")
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .finish(move |host| popping(host, popup))
            .text(self.label)
            .child(svg(Icon::new(IconName::ChevronD).size(9.)))
    }
}

/// A skipped step's row, which puts it back.
#[derive(IntoElement)]
struct AddBack {
    id: ElementId,
    name: SharedString,
    click: ClickHandler,
}

impl RenderOnce for AddBack {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let forced = forced::take(Kind::new("button"));
        let (root, pointer) = Pressable {
            on_click: Some(self.click),
            ..Pressable::new(self.id, self.name, forced)
        }
        .build(window, cx);
        El::new()
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed()
    }
}

#[cfg(test)]
mod tests;
