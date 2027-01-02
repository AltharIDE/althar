//! `outputs/ChecksWait`: what a merge waits on, under Ship at its merge stop: its checks as ticks, how many to go, and
//! Don't merge, quietly.
//!
//! The web's `title` on a tick (its name and how it stands, on hover) has no counterpart in GPUI.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    observe::{Observe as _, ObservePart as _},
    primitives::LinkButton,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("outputs/ChecksWait/ChecksWait.module.css");

/// A tick, one for each thing merging counts: its name, and how it stands (`passed` once done).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChecksWaitCheck {
    pub name: SharedString,
    /// `queued`, `running`, `passed`, `failed`, `skipped`, `cancelled` or `neutral`.
    pub state: SharedString,
}

/// What a story's JSON gives it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChecksWaitProps {
    /// A tick for each thing the requirement counts, in its own count: none where the host doesn't say.
    pub checks: Vec<ChecksWaitCheck>,
    /// How many of them are done and how many merging needs, as the host's requirement counts them; absent where it
    /// doesn't say, said generally.
    pub have: Option<f64>,
    pub need: Option<f64>,
    /// Its checks are done, whatever the host counts: only its turn, or the merge, is left.
    pub passed: bool,
}

/// What it says of the wait, and whether its ticks show: `(ticks, words)`.
fn said(props: &ChecksWaitProps) -> (bool, String) {
    let text = &words().kit.outputs.checks_wait;
    let counts = match (props.have, props.need) {
        (Some(have), Some(need)) if need > 0. => Some((need - have).max(0.)),
        _ => None,
    };
    let left = counts.unwrap_or(0.);
    let done = props.passed || counts == Some(0.);
    let words = if done {
        text.next.to_owned()
    } else if left == 0. {
        text.waiting.to_owned()
    } else {
        text.to_go(left)
    };
    (!done && counts.is_some() && !props.checks.is_empty(), words)
}

type Leave = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a merge waits on.
#[derive(IntoElement)]
pub struct ChecksWait {
    id: ElementId,
    props: ChecksWaitProps,
    on_leave: Option<Leave>,
    style: StyleRefinement,
}

impl ChecksWait {
    pub fn new(id: impl Into<ElementId>, props: ChecksWaitProps) -> ChecksWait {
        ChecksWait {
            id: id.into(),
            props,
            on_leave: None,
            style: StyleRefinement::default(),
        }
    }

    /// Don't merge: it stops at Ready instead.
    pub fn on_leave(mut self, leave: impl Fn(&mut Window, &mut App) + 'static) -> ChecksWait {
        self.on_leave = Some(Rc::new(leave));
        self
    }
}

impl Styled for ChecksWait {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ChecksWait {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.outputs.checks_wait;
        let id = self.id;
        let (ticks, words) = said(&self.props);
        let ticks = ticks.then(|| {
            let (have, need) = (self.props.have.unwrap_or(0.), self.props.need.unwrap_or(0.));
            self.props.checks.iter().enumerate().fold(
                el(&STYLES, "ticks")
                    .tag("span")
                    .attr("role", "img")
                    .on(div()
                        .id((id.clone(), "ticks"))
                        .role(Role::Image)
                        .aria_label(text.passed(have, need)))
                    .observed(),
                |ticks, (at, one)| {
                    let tick = El::new()
                        .tag("i")
                        .attr("data-state", one.state.clone())
                        .attr("title", text.tick(&one.name, &one.state));
                    // One that breathes (`running`, `queued`) is a part that moves, named as the web's capture
                    // names it.
                    match &*one.state {
                        "running" | "queued" => {
                            let tick_id: ElementId = (id.clone(), format!("tick-{at}")).into();
                            ticks.child(
                                tick.id(tick_id.clone())
                                    .on(div().id(tick_id))
                                    .finish(|tick| tick.part("ticks i").into_any_element()),
                            )
                        }
                        _ => ticks.child(tick),
                    }
                },
            )
        });
        let mut leave = LinkButton::new((id.clone(), "leave"), text.leave).class(&STYLES, "leave");
        if let Some(on_leave) = self.on_leave {
            leave = leave.on_click(move |_, window, cx| on_leave(window, cx));
        }
        let mut line = div().id(id).role(Role::Status);
        *line.style() = self.style;
        el(&STYLES, "line")
            .attr("role", "status")
            .on(line)
            // Read out politely as it changes, as Chromium gives `role="status"`.
            .finish(|line| {
                line.aria(Aria {
                    live: Some(Live::Polite),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .children(ticks)
            .child(el(&STYLES, "says").tag("span").text(words))
            .element(leave)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(state: &str) -> ChecksWaitCheck {
        ChecksWaitCheck {
            name: "unit".into(),
            state: state.to_owned().into(),
        }
    }

    #[test]
    fn it_counts_what_is_left_and_shows_its_ticks() {
        let props = ChecksWaitProps {
            checks: vec![check("passed"), check("running")],
            have: Some(2.),
            need: Some(4.),
            passed: false,
        };
        assert_eq!(said(&props), (true, "2 checks to go".to_owned()));
        let one = ChecksWaitProps {
            have: Some(3.),
            ..props
        };
        assert_eq!(said(&one), (true, "1 check to go".to_owned()));
    }

    #[test]
    fn where_the_host_counts_none_it_says_so_generally() {
        let props = ChecksWaitProps {
            checks: vec![check("running")],
            ..ChecksWaitProps::default()
        };
        assert_eq!(said(&props), (false, "Merges once checks pass".to_owned()));
    }

    #[test]
    fn done_it_says_only_that_it_merges_next() {
        let counted = ChecksWaitProps {
            checks: vec![check("passed")],
            have: Some(4.),
            need: Some(4.),
            passed: false,
        };
        assert_eq!(said(&counted), (false, "Merges next".to_owned()));
        let passed = ChecksWaitProps {
            checks: vec![check("running")],
            have: Some(1.),
            need: Some(4.),
            passed: true,
        };
        assert_eq!(said(&passed), (false, "Merges next".to_owned()));
    }

    /// Drawn: a status, its ticks one picture named by how many passed, and Don't merge, which says so.
    #[test]
    fn draws_its_ticks_its_words_and_its_way_out() {
        use std::cell::Cell;

        use gpui_kit::accesskit;

        use crate::harness::{app, click, nodes, open};

        let left = Rc::new(Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let left = left.clone();
            move |_, _| {
                let left = left.clone();
                let props = ChecksWaitProps {
                    checks: (0..3)
                        .map(|at| ChecksWaitCheck {
                            name: format!("check {at}").into(),
                            state: "running".into(),
                        })
                        .collect(),
                    have: Some(1.),
                    need: Some(3.),
                    passed: false,
                };
                ChecksWait::new("wait", props)
                    .on_leave(move |_, _| left.set(left.get() + 1))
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
                node.node.role() == accesskit::Role::Button
                    && node.node.label() == Some(words().kit.outputs.checks_wait.leave)
            })
            .expect("its way out")
            .bounds
            .center();
        click(leave, cx);
        assert_eq!(left.get(), 1);
    }
}
