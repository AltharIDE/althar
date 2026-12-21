//! `outputs/ChecksWait`: what a merge waits on, under Ship at its merge stop: its checks as ticks, how many to go,
//! and Don't merge, quietly.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    observe::Observe as _,
    primitives::LinkButton,
};
use althar_words::{types::ChecksWaitText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("outputs/ChecksWait/ChecksWait.module.css");

/// What is done when the person takes it out of the merge.
type OnLeave = Rc<dyn Fn(&mut Window, &mut App)>;

/// How a check stands (`passed` once done).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckState {
    Queued,
    Running,
    Passed,
    Failed,
    Skipped,
    Cancelled,
    Neutral,
}

impl CheckState {
    /// As the web's `data-state` and the words say it.
    pub fn as_str(self) -> &'static str {
        match self {
            CheckState::Queued => "queued",
            CheckState::Running => "running",
            CheckState::Passed => "passed",
            CheckState::Failed => "failed",
            CheckState::Skipped => "skipped",
            CheckState::Cancelled => "cancelled",
            CheckState::Neutral => "neutral",
        }
    }
}

/// A tick, one for each thing merging counts: its name, said on hover, and how it stands.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChecksWaitCheck {
    pub name: SharedString,
    pub state: CheckState,
}

/// What a story's JSON gives it beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChecksWaitProps {
    /// A tick for each thing the requirement counts, in its own count: none where the host doesn't say.
    pub checks: Vec<ChecksWaitCheck>,
    /// How many of them are done and how many merging needs, as the host's requirement counts them; absent where it
    /// doesn't say, said generally.
    pub have: Option<f64>,
    pub need: Option<f64>,
    /// Its checks are done, whatever the host counts: only its turn, or the merge, is left, so no wait on them is said.
    pub passed: bool,
}

/// What the line says, and whether its ticks show: the ticks' name where they do, then its words.
fn said(props: &ChecksWaitProps, t: &ChecksWaitText) -> (Option<String>, String) {
    let counted = match (props.have, props.need) {
        (Some(have), Some(need)) if need > 0. => Some((have, need)),
        _ => None,
    };
    let left = counted.map_or(0., |(have, need)| (need - have).max(0.));
    let done = props.passed || (counted.is_some() && left == 0.);
    let ticks = counted
        .filter(|_| !done && !props.checks.is_empty())
        .map(|(have, need)| t.passed(have, need));
    let says = match (done, left == 0.) {
        (true, _) => t.next.to_owned(),
        (false, true) => t.waiting.to_owned(),
        (false, false) => t.to_go(left),
    };
    (ticks, says)
}

/// What a merge waits on: `ChecksWait::new("wait", props, on_leave)`.
#[derive(IntoElement)]
pub struct ChecksWait {
    id: ElementId,
    props: ChecksWaitProps,
    /// Don't merge: it stops at Ready instead.
    on_leave: OnLeave,
    text: ChecksWaitText,
}

impl ChecksWait {
    pub fn new(
        id: impl Into<ElementId>,
        props: ChecksWaitProps,
        on_leave: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ChecksWait {
        ChecksWait {
            id: id.into(),
            props,
            on_leave: Rc::new(on_leave),
            text: words().kit.outputs.checks_wait,
        }
    }
}

impl RenderOnce for ChecksWait {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = self.text;
        let (ticks, says) = said(&self.props, &t);
        let child = |name: &'static str| ElementId::from((self.id.clone(), name));
        let on_leave = self.on_leave;
        el(&STYLES, "line")
            .on(div().id(self.id.clone()).role(Role::Status))
            .finish(|line| {
                line.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .when_some(ticks, |line, passed| {
                // `<span role="img" aria-label>`: the ticks as one picture, named by how many are done.
                line.child(
                    el(&STYLES, "ticks")
                        .tag("span")
                        .on(div()
                            .id(child("ticks"))
                            .role(Role::Image)
                            .aria_label(passed))
                        .observed()
                        .children(self.props.checks.iter().map(|one| {
                            El::new()
                                .tag("i")
                                .attr("data-state", one.state.as_str())
                                .attr("title", t.tick(&one.name, one.state.as_str()))
                        })),
                )
            })
            .child(el(&STYLES, "says").tag("span").text(says))
            .child(
                el(&STYLES, "leave").styling(
                    LinkButton::new(child("leave"), t.leave)
                        .on_click(move |_, window, cx| on_leave(window, cx)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(have: Option<f64>, need: Option<f64>, passed: bool, checks: usize) -> ChecksWaitProps {
        ChecksWaitProps {
            checks: (0..checks)
                .map(|at| ChecksWaitCheck {
                    name: format!("check {at}").into(),
                    state: CheckState::Running,
                })
                .collect(),
            have,
            need,
            passed,
        }
    }

    /// How many are to go where the host counts them, with its ticks; generally where it doesn't; and what is next
    /// once they are done, with no ticks.
    #[test]
    fn says_how_many_are_to_go_or_what_is_next() {
        let t = words().kit.outputs.checks_wait;
        assert_eq!(
            said(&props(Some(1.), Some(3.), false, 3), &t),
            (Some("1 of 3 passed".into()), "2 checks to go".into())
        );
        assert_eq!(
            said(&props(Some(2.), Some(3.), false, 3), &t),
            (Some("2 of 3 passed".into()), "1 check to go".into())
        );
        // No ticks to draw, though it counts.
        assert_eq!(
            said(&props(Some(0.), Some(1.), false, 0), &t),
            (None, "1 check to go".into())
        );
        // The host doesn't say what merging requires.
        assert_eq!(
            said(&props(None, None, false, 2), &t),
            (None, t.waiting.into())
        );
        // Done, by its count or told so.
        assert_eq!(
            said(&props(Some(3.), Some(3.), false, 3), &t),
            (None, t.next.into())
        );
        assert_eq!(said(&props(None, None, true, 1), &t), (None, t.next.into()));
    }

    /// Drawn: a status, its ticks one picture named by how many passed, and Don't merge, which says so.
    #[test]
    fn draws_its_ticks_its_words_and_its_way_out() {
        use std::cell::Cell;

        use gpui_kit::accesskit;

        use crate::harness::{app, click, nodes, open};

        let t = words().kit.outputs.checks_wait;
        let left = Rc::new(Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let left = left.clone();
            move |_, _| {
                let left = left.clone();
                ChecksWait::new("wait", props(Some(1.), Some(3.), false, 3), move |_, _| {
                    left.set(left.get() + 1)
                })
                .into_any_element()
            }
        });
        let all = nodes(cx);
        assert!(
            all.iter()
                .any(|node| node.node.role() == accesskit::Role::Status)
        );
        let ticks = all
            .iter()
            .find(|node| node.node.role() == accesskit::Role::Image)
            .expect("its ticks");
        assert_eq!(ticks.node.label(), Some("1 of 3 passed"));
        // Three ticks, 4 px each, 2 px between.
        assert_eq!(f32::from(ticks.bounds.size.width), 16.);
        let leave = all
            .iter()
            .find(|node| {
                node.node.role() == accesskit::Role::Button && node.node.label() == Some(t.leave)
            })
            .expect("its way out")
            .bounds
            .center();
        click(leave, cx);
        assert_eq!(left.get(), 1);
    }
}
