//! `chrome/TaskHeader`: the head of a task that has the window, as it sits in the window's bar, after the way back and
//! the task's title (`BackCrumb`): where it stands, the switch between its faces, the conversation and what it made,
//! and what else it opens, the consumer's buttons.
//!
//! Where it stands is one soft chip, the only thing in the bar in colour: violet when it waits on you, blue while it
//! runs, grey otherwise. What you do about it sits inside it (`beside`); while its plan runs, so do its steps' bars.
//!
//! While a plan of two steps or more is under way, pointing at or focusing where it stands opens a card: who does each
//! step, the one it is on and for how long, and how long it has run in all. Where its word has a why the chip has no
//! room for, pointing or focusing says that. A task that waits for other tasks says when it starts, and its words are
//! a button: they open what it waits for and what waits for it ([`TaskWaits`]).
//!
//! The words are the kit's (`words().kit.chrome.task_header`); the web's `text` override is not ported.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    control::focus_handle,
    css::{El, Module, el},
    foundations::{Icon, IconName, TaskStatus, TrackStep},
    observe::Observe as _,
    primitives::{
        HoverCard, Opener, Opening, Placement, Pressable, Segmented, SegmentedOption, StepTrack,
        TaskGlyph, Tooltip, TrackItem,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    OnPress,
    task_waits::{TaskWaits, TaskWaitsPopover, WaitedByTask, WaitsForTask},
    turning::Turning,
};

static STYLES: Module = Module::new("chrome/TaskHeader/TaskHeader.module.css");

/// The plan's card, `width={280}`.
const CARD: f32 = 280.;

/// A step of its plan: its name, where it is, and who does it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TaskHeaderStep {
    pub label: SharedString,
    pub state: TrackStep,
    /// The agent and model that does it, by name: Claude Opus.
    pub who: SharedString,
}

/// What a story's JSON gives a header, beside its handlers and the nodes it holds (`beside`, `parts`, `actions`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskHeaderProps {
    /// Which task, for a screen reader: the bar shows it beside the way back.
    pub title: SharedString,
    pub status: Option<TaskStatus>,
    /// Where it stands, in words. Without it, no chip, as while it is still read.
    pub state: Option<SharedString>,
    /// Why it stands so, where its word doesn't say, on pointing at or focusing it: what stopped it.
    pub why: Option<SharedString>,
    pub steps: Vec<TaskHeaderStep>,
    /// How long the step it is on has run: 4m.
    pub took: Option<SharedString>,
    /// How long it has run in all.
    pub elapsed: Option<SharedString>,
    /// Its faces, with their keys: always both, so the switch is always where it is.
    pub faces: Vec<SegmentedOption>,
    pub face: Option<SharedString>,
}

/// What it waits for and what waits for it: its words open them, while it waits.
#[derive(Clone, Default)]
pub struct HeaderWaits {
    pub waits_for: Vec<WaitsForTask>,
    pub waited_by: Vec<WaitedByTask>,
    pub on_start_now: Option<OnPress>,
}

type OnFace = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// The head of a task: `TaskHeader::new("header", "Repair token refresh", TaskStatus::Running).state("Reviewing")`.
#[derive(IntoElement)]
pub struct TaskHeader {
    id: ElementId,
    props: TaskHeaderProps,
    on_face: Option<OnFace>,
    waits: Option<HeaderWaits>,
    state_node: Option<AnyElement>,
    beside: Option<AnyElement>,
    parts: Option<AnyElement>,
    actions: Vec<AnyElement>,
    /// What its faces are called, where the consumer's `text.faces` says (a project's views).
    faces_label: Option<SharedString>,
    style: StyleRefinement,
}

impl TaskHeader {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        status: TaskStatus,
    ) -> TaskHeader {
        TaskHeader {
            id: id.into(),
            props: TaskHeaderProps {
                title: title.into(),
                status: Some(status),
                ..TaskHeaderProps::default()
            },
            on_face: None,
            waits: None,
            state_node: None,
            beside: None,
            parts: None,
            actions: Vec::new(),
            faces_label: None,
            style: StyleRefinement::default(),
        }
    }

    /// `text={{ faces }}`: what the switch of its faces is called, in place of the kit's word.
    pub fn faces_label(mut self, label: impl Into<SharedString>) -> TaskHeader {
        self.faces_label = Some(label.into());
        self
    }

    pub fn props(mut self, props: TaskHeaderProps) -> TaskHeader {
        self.props = props;
        self
    }

    pub fn state(mut self, state: impl Into<SharedString>) -> TaskHeader {
        self.props.state = Some(state.into());
        self
    }

    /// Where it stands as a way into it that says it (a bare `WorkStatus`), in place of words.
    pub fn state_node(mut self, state: impl IntoElement) -> TaskHeader {
        self.state_node = Some(state.into_any_element());
        self
    }

    pub fn why(mut self, why: impl Into<SharedString>) -> TaskHeader {
        self.props.why = Some(why.into());
        self
    }

    pub fn steps(mut self, steps: Vec<TaskHeaderStep>) -> TaskHeader {
        self.props.steps = steps;
        self
    }

    pub fn took(mut self, took: impl Into<SharedString>) -> TaskHeader {
        self.props.took = Some(took.into());
        self
    }

    pub fn elapsed(mut self, elapsed: impl Into<SharedString>) -> TaskHeader {
        self.props.elapsed = Some(elapsed.into());
        self
    }

    pub fn faces(
        mut self,
        faces: Vec<SegmentedOption>,
        face: impl Into<SharedString>,
    ) -> TaskHeader {
        self.props.faces = faces;
        self.props.face = Some(face.into());
        self
    }

    pub fn on_face(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> TaskHeader {
        self.on_face = Some(Rc::new(on));
        self
    }

    pub fn waits(mut self, waits: HeaderWaits) -> TaskHeader {
        self.waits = Some(waits);
        self
    }

    /// What the person does to it next, inside where it stands.
    pub fn beside(mut self, beside: impl IntoElement) -> TaskHeader {
        self.beside = Some(beside.into_any_element());
        self
    }

    /// Its parts (`TaskParts`), just before the faces.
    pub fn parts(mut self, parts: impl IntoElement) -> TaskHeader {
        self.parts = Some(parts.into_any_element());
        self
    }

    /// What else it opens, at the end.
    pub fn action(mut self, action: impl IntoElement) -> TaskHeader {
        self.actions.push(action.into_any_element());
        self
    }
}

impl Styled for TaskHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// How where it stands is made: words in a span, or a button that opens what it waits for.
enum Said {
    Span { tabbable: bool },
    Opens,
}

/// Where it stands, as what a hover card, a tooltip or the waits' popover wraps.
struct State {
    id: ElementId,
    status: TaskStatus,
    words: Option<SharedString>,
    node: Option<AnyElement>,
    said: Said,
}

impl State {
    /// The glyph, the words in a span of their own, and for a button the chevron that turns over while it is open.
    fn content(self, element: El, chevron: Option<bool>) -> El {
        let words = el(&STYLES, "").tag("span");
        let words = match (self.words, self.node) {
            (_, Some(node)) => words.element(node),
            (Some(text), None) => words.text(text),
            (None, None) => words,
        };
        let chev = self.id.clone();
        element
            .element(TaskGlyph::new((self.id, "glyph"), self.status))
            .child(words)
            // `.opens[aria-expanded='true'] .chev { transform: rotate(180deg) }`: the chevron turns over.
            .when_some(chevron, |element, expanded| {
                element.child(
                    el(&STYLES, "chev").tag("svg").styling(
                        Turning::new(
                            (chev, "chev"),
                            IconName::ChevronD,
                            IconName::ChevronU,
                            180.,
                            9.,
                        )
                        .turned(expanded),
                    ),
                )
            })
    }
}

impl althar_kit::primitives::Presses for State {}

impl Opener for State {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        let focusable = !matches!(self.said, Said::Span { tabbable: false });
        (StateView(self, Some(opening)).into_any_element(), focusable)
    }
}

#[derive(IntoElement)]
struct StateView(State, Option<Opening>);

impl RenderOnce for StateView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let StateView(state, opening) = self;
        let id = state.id.clone();
        let opening = opening.unwrap_or_else(|| Opening {
            popup: None,
            expanded: None,
            description: None,
            focus: focus_handle(&id, window, cx),
        });
        match state.said {
            Said::Opens => {
                let expanded = opening.expanded == Some(true);
                let popup = opening.popup.or(Some(HasPopup::Dialog));
                let name: SharedString = state
                    .words
                    .clone()
                    .unwrap_or_else(|| SharedString::from(""));
                let (root, pointer) = Pressable {
                    slot: Slotted::from(&opening),
                    ..Pressable::new(id.clone(), name, Default::default())
                }
                .build(window, cx);
                let button = el(&STYLES, "state opens")
                    .tag("button")
                    .id(id)
                    .pointer(pointer)
                    .when(expanded, |button| button.attr("aria-expanded", "true"))
                    .on(root)
                    .finish(move |button| {
                        button
                            .aria(Aria {
                                has_popup: popup,
                                ..Aria::default()
                            })
                            .observe()
                            .into_any_element()
                    });
                state.content_into(button, Some(expanded))
            }
            Said::Span { tabbable } => {
                let mut slot = Slotted::from(&opening);
                slot.focus = tabbable.then(|| opening.focus.clone().tab_stop(true));
                // `<span className={s.state} tabIndex={0}>` where there is more to say: a stop the keyboard reaches.
                let span = el(&STYLES, "state")
                    .tag("span")
                    .when(tabbable, |span| span.attr("tabindex", "0"))
                    .id(id.clone())
                    .on(div().id(id))
                    .finish(move |span| slot.apply(span).observe().into_any_element());
                state.content_into(span, None)
            }
        }
    }
}

impl State {
    fn content_into(self, element: El, chevron: Option<bool>) -> El {
        self.content(element, chevron)
    }
}

impl RenderOnce for TaskHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_header;
        let waits_words = &words().kit.chrome.task_waits;
        let Self {
            id,
            props,
            on_face,
            waits,
            state_node,
            beside,
            parts,
            actions,
            faces_label,
            style,
        } = self;
        let status = props.status.unwrap_or(TaskStatus::Running);
        // Its plan under way: the only time there is more to say than the chip's words.
        let plan =
            (status == TaskStatus::Running && props.steps.len() > 1).then(|| props.steps.clone());
        let has_state = props.state.is_some() || state_node.is_some();
        let state_id: ElementId = (id.clone(), "state").into();
        let make = |said: Said, node: Option<AnyElement>| State {
            id: state_id.clone(),
            status,
            words: props.state.clone(),
            node,
            said,
        };

        let mut header = el(&STYLES, "header")
            .tag("header")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::Banner)
                .aria_label(props.title.clone()))
            .observed()
            .refine(&style);

        if has_state {
            let parted = plan.is_some() || beside.is_some();
            let mut chip = el(&STYLES, "chip")
                .id((id.clone(), "chip"))
                .when(parted, |chip| chip.class(&STYLES, "parted"))
                .attr("data-status", status_name(status));
            let said: AnyElement = match (&waits, &plan) {
                (Some(waits), None) => {
                    let list = TaskWaits::new(
                        (id.clone(), "waits"),
                        waits.waits_for.clone(),
                        waits.waited_by.clone(),
                    );
                    let list = match waits.on_start_now.clone() {
                        Some(start) => list.on_start_now(move |w, cx| start(w, cx)),
                        None => list,
                    };
                    TaskWaitsPopover::new(
                        (id.clone(), "popover"),
                        make(Said::Opens, state_node),
                        waits_words.title,
                        list,
                    )
                    .into_any_element()
                }
                _ => {
                    let tabbable = plan.is_some() || props.why.is_some();
                    let state = make(Said::Span { tabbable }, state_node);
                    match (&plan, &props.why) {
                        (None, None) => StateView(state, None).into_any_element(),
                        (None, Some(why)) => Tooltip::new((id.clone(), "why"), state, why.clone())
                            .placement(Placement::Below)
                            .into_any_element(),
                        (Some(steps), _) => {
                            let card = plan_card(
                                steps.clone(),
                                status,
                                props.why.clone(),
                                props.took.clone(),
                                props.elapsed.clone(),
                            );
                            HoverCard::new(
                                (id.clone(), "plan"),
                                state,
                                card,
                                plan_words(steps, &props),
                            )
                            .placement(Placement::Below)
                            .width(CARD)
                            .into_any_element()
                        }
                    }
                }
            };
            chip = chip.element(said);
            if let Some(steps) = &plan {
                let items = steps
                    .iter()
                    .map(|step| TrackItem {
                        label: step.label.clone(),
                        state: step.state,
                    })
                    .collect();
                // `<StepTrack className={s.track}>`: the class on the track's own root, whose `i` it sizes.
                chip = chip.element(
                    StepTrack::new((id.clone(), "track"), items)
                        .status(status)
                        .class(&STYLES, "track"),
                );
            }
            if let Some(beside) = beside {
                chip = chip.element(beside);
            }
            header = header.child(chip.tag("span"));
        }
        if let Some(parts) = parts {
            header = header.child(el(&STYLES, "parts").tag("span").element(parts));
        }
        if props.faces.len() > 1
            && let (Some(face), Some(on)) = (props.face.clone(), on_face)
        {
            header = header.child(
                el(&STYLES, "faces").element(
                    Segmented::new((id.clone(), "faces"), props.faces.clone(), Some(face))
                        .label(faces_label.unwrap_or_else(|| t.faces.into()))
                        .on_change(move |value, w, cx| on(value, w, cx)),
                ),
            );
        }
        if !actions.is_empty() {
            let mut row = el(&STYLES, "actions");
            for action in actions {
                row = row.element(action);
            }
            header = header.child(row);
        }
        header
    }
}

fn status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Running => "running",
        TaskStatus::Yours => "you",
        TaskStatus::Done => "done",
        TaskStatus::Paused => "paused",
        TaskStatus::Queued => "queued",
        TaskStatus::Stopped => "stopped",
    }
}

/// Who does each step, the one it is on timed, then how long in all where that says more.
fn plan_card(
    steps: Vec<TaskHeaderStep>,
    status: TaskStatus,
    why: Option<SharedString>,
    took: Option<SharedString>,
    elapsed: Option<SharedString>,
) -> El {
    let t = &words().kit.chrome.task_header;
    let mut rows = el(&STYLES, "steps").tag("span");
    for (at, step) in steps.iter().enumerate() {
        let mark = el(&STYLES, "mark").tag("span");
        let mark = match step.state {
            TrackStep::Done => mark.child(
                el(&STYLES, "")
                    .tag("svg")
                    .styling(Icon::new(IconName::Check).size(11.)),
            ),
            TrackStep::Now => mark.element(TaskGlyph::new(("mark", at), status)),
            _ => mark.child(El::new().tag("i")),
        };
        let now = step.state == TrackStep::Now;
        rows = rows.child(
            el(&STYLES, "step")
                .tag("span")
                .attr("data-state", state_name(step.state))
                .child(mark)
                .child(el(&STYLES, "stepName").tag("span").text(step.label.clone()))
                .child(el(&STYLES, "who").tag("span").text(step.who.clone()))
                .child(
                    el(&STYLES, "took")
                        .tag("span")
                        .when_some(took.clone().filter(|_| now), |took_el, took| {
                            took_el.text(took)
                        }),
                ),
        );
    }
    el(&STYLES, "plan")
        .tag("span")
        .when_some(why, |plan, why| plan.child(El::new().tag("span").text(why)))
        .child(rows)
        .when_some(
            elapsed.filter(|elapsed| Some(elapsed) != took.as_ref()),
            |plan, elapsed| plan.child(el(&STYLES, "inAll").tag("span").text(t.in_all(&elapsed))),
        )
}

fn state_name(state: TrackStep) -> &'static str {
    match state {
        TrackStep::Done => "done",
        TrackStep::Now => "now",
        TrackStep::Seen => "seen",
        TrackStep::Next => "next",
    }
}

/// The card's text as a browser reads it, which describes where it stands.
fn plan_words(steps: &[TaskHeaderStep], props: &TaskHeaderProps) -> SharedString {
    let t = &words().kit.chrome.task_header;
    let mut words: Vec<String> = Vec::new();
    if let Some(why) = &props.why {
        words.push(why.to_string());
    }
    // Each of a step's parts is a box of its own in the card's grid, which Chromium reads a space apart; the step it
    // is on says how long it has taken.
    for step in steps {
        words.push(step.label.to_string());
        words.push(step.who.to_string());
        if step.state == TrackStep::Now
            && let Some(took) = &props.took
        {
            words.push(took.to_string());
        }
    }
    if let Some(elapsed) = &props.elapsed
        && Some(elapsed) != props.took.as_ref()
    {
        words.push(t.in_all(elapsed));
    }
    words.join(" ").into()
}

#[cfg(test)]
mod tests {
    use althar_kit::foundations::TrackStep;
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::run_button::harness;

    fn steps() -> Vec<TaskHeaderStep> {
        vec![
            TaskHeaderStep {
                label: "Implement".into(),
                state: TrackStep::Done,
                who: "Claude Opus".into(),
            },
            TaskHeaderStep {
                label: "Review".into(),
                state: TrackStep::Now,
                who: "GPT Codex".into(),
            },
        ]
    }

    /// The header is a banner named for the task, with its chip saying where it stands.
    #[test]
    fn is_a_banner_named_for_its_task_with_a_chip_saying_where_it_stands() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            TaskHeader::new("header", "Repair token refresh", TaskStatus::Yours)
                .state("Ready to accept")
                .steps(steps())
                .into_any_element()
        });
        assert!(harness::has(cx, Role::Banner, "Repair token refresh"));
        assert!(harness::texts(cx).contains(&"Ready to accept".to_string()));
    }

    /// Where it waits, its words are a button that opens what it waits for and what waits for it.
    #[test]
    fn where_it_waits_its_words_open_what_it_waits_for() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            TaskHeader::new("header", "Set a host up", TaskStatus::Queued)
                .state("Starts when Seal merges")
                .waits(HeaderWaits {
                    waits_for: vec![WaitsForTask::new(
                        "seal",
                        "Seal secrets at rest",
                        althar_kit::foundations::BlockerStands::Working,
                    )],
                    ..HeaderWaits::default()
                })
                .into_any_element()
        });
        harness::press(cx, Role::Button, "Starts when Seal merges");
        assert!(harness::has(cx, Role::Dialog, "What this waits for"));
        assert!(harness::has(
            cx,
            Role::Button,
            "Seal secrets at rest Working"
        ));
    }

    /// With no state there is no chip, as while it is still read.
    #[test]
    fn with_no_state_there_is_no_chip() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            TaskHeader::new("header", "Repair", TaskStatus::Running).into_any_element()
        });
        assert!(harness::texts(cx).is_empty());
    }
}
