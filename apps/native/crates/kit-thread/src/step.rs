//! `thread/Step`: a step reads like the lead changing: a line across the thread. The track says where in the graph
//! this is, the label what, the model who. Why a step was added is behind "by your rule". A finished step can open
//! to its summary; its own thread opens beside this one.
//!
//! `StepRow`, `StepMore` and `StepPosition` are the line every step is drawn as, which a review is built on too.

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::StepState},
    primitives::{
        ActionButton, ActionSize, Caret, Disclosure, DisclosureTrigger, Flush, Fold, HoverCard,
        Model, ModelInfo, OpenWith, Placement, Pressable, Spinner, SpinnerSize,
    },
};
use althar_kit_reads::shell::{StepRef, thread_shell};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/Step/Step.module.css");

/// How one pip of the track looks: before this step, this step, or still to come.
fn pip(k: usize, n: usize, state: StepState) -> Option<&'static str> {
    if k < n {
        return Some("done");
    }
    if k > n {
        return None;
    }
    Some(match state {
        StepState::Done => "done",
        StepState::Stopped => "halted",
        StepState::Started | StepState::Running => "now",
    })
}

/// Where a step is in the task, as pips: done, now, stopped, still to come.
pub fn step_position(id: impl Into<ElementId>, n: usize, of: usize, state: StepState) -> El {
    let label = words().kit.thread.step.track(n as f64, of as f64);
    el(&STYLES, "track")
        .tag("span")
        .on(div().id(id).role(Role::Image).aria_label(label))
        .observed()
        .children((1..=of).map(|k| match pip(k, n, state) {
            Some(class) => el(&STYLES, class).tag("i"),
            None => El::new().tag("i"),
        }))
}

/// The state's own glyph, after the track.
fn glyph(id: &ElementId, state: StepState) -> Option<El> {
    match state {
        StepState::Started => None,
        StepState::Running => Some(
            El::new()
                .tag("span")
                .element(Spinner::new((id.clone(), "spinner")).size(SpinnerSize::Small)),
        ),
        StepState::Done => Some(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Check).size(11.)),
        ),
        StepState::Stopped => Some(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Square).size(9.)),
        ),
    }
}

/// The line every step is drawn as: track, glyph, what, a rule across, and its thread.
pub struct StepRow {
    id: ElementId,
    n: usize,
    of: usize,
    label: SharedString,
    state: StepState,
    glyph: Option<El>,
    mid: Vec<El>,
    more: Option<AnyElement>,
    thread: Option<StepRef>,
}

impl StepRow {
    /// Step `n` of `of`, named `label` (for its Thread button's name).
    pub fn new(
        id: impl Into<ElementId>,
        n: usize,
        of: usize,
        label: impl Into<SharedString>,
        state: StepState,
    ) -> StepRow {
        StepRow {
            id: id.into(),
            n,
            of,
            label: label.into(),
            state,
            glyph: None,
            mid: Vec::new(),
            more: None,
            thread: None,
        }
    }

    /// What sits after the track, in place of the state's own glyph.
    pub fn glyph(mut self, glyph: El) -> StepRow {
        self.glyph = Some(glyph);
        self
    }

    /// The middle of the line: the label, who, how it went.
    pub fn mid(mut self, part: El) -> StepRow {
        self.mid.push(part);
        self
    }

    /// A control before the rule, like the caret that opens the step.
    pub fn more(mut self, more: impl IntoElement) -> StepRow {
        self.more = Some(more.into_any_element());
        self
    }

    /// Its own thread, which opens beside this one.
    pub fn thread(mut self, thread: Option<StepRef>) -> StepRow {
        self.thread = thread;
        self
    }
}

impl IntoEl for StepRow {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        let t = words().kit.thread.step;
        let id = self.id.clone();
        let running = self.state == StepState::Running;
        let mut row = el(&STYLES, "step")
            .class(&STYLES, self.state.as_str())
            .on(div().id((id.clone(), "row")))
            .finish(move |row| {
                row.aria(Aria {
                    busy: running,
                    ..Aria::default()
                })
                .into_any_element()
            })
            .child(step_position(
                (id.clone(), "track"),
                self.n,
                self.of,
                self.state,
            ));
        if let Some(glyph) = self.glyph.or_else(|| glyph(&id, self.state)) {
            row = row.child(glyph);
        }
        row = row.child(el(&STYLES, "mid").tag("span").children(self.mid));
        if let Some(more) = self.more {
            row = row.element(more);
        }
        row = row.child(
            el(&STYLES, "line")
                .tag("span")
                .attr("aria-hidden", "true"),
        );
        // Its thread opens where the host can open one: the shell this is made in.
        if let (Some(thread), Some(open)) = (self.thread, thread_shell().open_step.clone()) {
            let label: SharedString = t.open_thread(&self.label).into();
            let go: ElementId = (id, "go").into();
            row = row.child(
                // The button is a flex row of its own, as `.model` is.
                el(&STYLES, "go").style("display", "inline-flex").styling(
                    ActionButton::new(go, t.thread)
                        .size(ActionSize::Small)
                        .flush(Flush::End)
                        .aria_label(label)
                        .on_click(move |_, window, cx| open(thread.clone(), window, cx)),
                ),
            );
        }
        row
    }
}

/// The caret that opens a step, as a row's `more`. Inside a disclosure.
pub fn step_more(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl IntoElement {
    let (id, label): (ElementId, SharedString) = (id.into(), label.into());
    DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
        (
            lazy(move |window, cx| {
                let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                let mut pressable = Pressable::new(id.clone(), label, forced);
                pressable.focus = Some(opening.focus);
                pressable.expanded = opening.expanded;
                let (root, pointer) = pressable.build(window, cx);
                el(&STYLES, "more")
                    .tag("button")
                    .id(id)
                    .pointer(pointer)
                    .on(root)
                    .observed()
                    .element(Caret::new())
            })
            .into_any_element(),
            true,
        )
    })))
}

type OnOpenChange = std::rc::Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A step of the task's graph, as a line across the thread.
#[derive(IntoElement)]
pub struct Step {
    id: ElementId,
    n: usize,
    of: usize,
    label: SharedString,
    model: Option<ModelInfo>,
    state: StepState,
    why: Option<SharedString>,
    outcome: Option<SharedString>,
    took: Option<SharedString>,
    detail: Option<AnyElement>,
    thread: Option<StepRef>,
    open: Option<bool>,
    default_open: bool,
    on_open_change: Option<OnOpenChange>,
}

impl Step {
    /// Step `n` of `of`: what it is.
    pub fn new(
        id: impl Into<ElementId>,
        n: usize,
        of: usize,
        label: impl Into<SharedString>,
    ) -> Step {
        Step {
            id: id.into(),
            n,
            of,
            label: label.into(),
            model: None,
            state: StepState::Started,
            why: None,
            outcome: None,
            took: None,
            detail: None,
            thread: None,
            open: None,
            default_open: false,
            on_open_change: None,
        }
    }

    pub fn model(mut self, model: ModelInfo) -> Step {
        self.model = Some(model);
        self
    }

    pub fn state(mut self, state: StepState) -> Step {
        self.state = state;
        self
    }

    /// Why the step was added, when a rule or you added it.
    pub fn why(mut self, why: impl Into<SharedString>) -> Step {
        self.why = Some(why.into());
        self
    }

    /// How it ended, in a few words.
    pub fn outcome(mut self, outcome: impl Into<SharedString>) -> Step {
        self.outcome = Some(outcome.into());
        self
    }

    pub fn took(mut self, took: impl Into<SharedString>) -> Step {
        self.took = Some(took.into());
        self
    }

    /// A summary, for a finished step.
    pub fn detail(mut self, detail: impl IntoElement) -> Step {
        self.detail = Some(detail.into_any_element());
        self
    }

    /// Its own thread, which opens beside this one when the host can open one.
    pub fn thread(mut self, thread: StepRef) -> Step {
        self.thread = Some(thread);
        self
    }

    pub fn open(mut self, open: bool) -> Step {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> Step {
        self.default_open = open;
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Step {
        self.on_open_change = Some(std::rc::Rc::new(on));
        self
    }
}

impl RenderOnce for Step {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for Step {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.step;
        let id = self.id.clone();
        let mut row = StepRow::new(id.clone(), self.n, self.of, self.label.clone(), self.state)
            .thread(self.thread)
            .mid(el(&STYLES, "label").tag("b").text(self.label.clone()));
        if let Some(model) = self.model {
            row = row.mid(
                // `.model` is a flex row of its own, which the element it is drawn as would otherwise lay out as a block.
                El::new()
                    .style("display", "inline-flex")
                    .styling(Model::new((id.clone(), "model"), model).short(true)),
            );
        }
        if let Some(outcome) = self.outcome.filter(|outcome| !outcome.is_empty()) {
            row = row.mid(
                el(&STYLES, "outcome")
                    .tag("span")
                    .text(format!("· {outcome}")),
            );
        }
        if let Some(took) = self.took.filter(|took| !took.is_empty()) {
            row = row.mid(el(&STYLES, "took").tag("span").text(format!("· {took}")));
        }
        if let Some(why) = self.why.filter(|why| !why.is_empty()) {
            let (card, why_id): (ElementId, ElementId) =
                ((id.clone(), "why-card").into(), (id.clone(), "why").into());
            let says: SharedString = format!("· {}", t.why).into();
            row = row.mid(
                El::new().tag("span").style("display", "contents").element(
                    HoverCard::new(
                        card,
                        OpenWith(Box::new(move |opening| {
                            (
                                lazy(move |window, cx| {
                                    let forced = forced::take(Kind::new("button"));
                                    let mut pressable =
                                        Pressable::new(why_id.clone(), says.clone(), forced);
                                    pressable.focus = Some(opening.focus);
                                    pressable.description = opening.description;
                                    let (root, pointer) = pressable.build(window, cx);
                                    el(&STYLES, "why")
                                        .tag("button")
                                        .id(why_id)
                                        .pointer(pointer)
                                        .on(root)
                                        .observed()
                                        .text(says)
                                })
                                .into_any_element(),
                                true,
                            )
                        })),
                        div().child(why.clone()),
                        why,
                    )
                    .width(260.)
                    .placement(Placement::Above),
                ),
            );
        }
        let has_detail = self.detail.is_some();
        if has_detail {
            row = row.more(step_more((id.clone(), "more"), t.detail(&self.label)));
        }
        let mut step = El::new()
            .attr("data-rhythm", Rhythm::Step.name())
            .child(row.into_el(window, cx));
        if let Some(detail) = self.detail {
            step = step.element(Fold::new().child(el(&STYLES, "detail").element(detail)));
        }
        let (open, default_open, on) = (self.open, self.default_open, self.on_open_change);
        step.on(div().id((id.clone(), "step"))).finish(move |host| {
            Disclosure::new(id)
                .default_open(default_open)
                .when_some(open, Disclosure::open)
                .when_some(on, |disclosure, on| {
                    disclosure.on_open_change(move |next, window, cx| on(next, window, cx))
                })
                .child(host)
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::foundations::vocabulary::StepState;

    use super::pip;

    #[test]
    fn the_steps_before_this_one_are_done_and_those_after_still_to_come() {
        assert_eq!(pip(1, 3, StepState::Running), Some("done"));
        assert_eq!(pip(4, 3, StepState::Running), None);
    }

    #[test]
    fn this_steps_pip_says_how_it_stands() {
        assert_eq!(pip(3, 3, StepState::Started), Some("now"));
        assert_eq!(pip(3, 3, StepState::Running), Some("now"));
        assert_eq!(pip(3, 3, StepState::Done), Some("done"));
        assert_eq!(pip(3, 3, StepState::Stopped), Some("halted"));
    }
}
