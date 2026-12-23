//! `thread/ReviewLine`: a round of review, in one quiet line of the task's thread: who reviewed, what it found and what
//! became of it ("Review · GPT-5.2 · 3 findings · 2 fixed, 1 declined"). It opens to the findings and what the
//! reviewer said. While the review runs, the line says so.
//!
//! The chevron turns as the line opens on the web (`rotate(90deg)` over `--fold`); the engine draws no turn, so its
//! quarter turn is drawn here ([`Chevron`]), as Fold's caret draws its half turn.

use std::sync::Arc;

use althar_kit::{
    control::eased_number_over,
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, icon::drawing, vocabulary::Verdict},
    observe::{Looped, ObservePart as _},
    primitives::{
        Disclosure, DisclosureTrigger, Fold, Model, ModelInfo, OpenWith, Spinner, SpinnerSize,
    },
};
use althar_tokens as tokens;
use althar_words::{types::ReviewLineText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    Refineable as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Transformation, Window, div, prelude::FluentBuilder as _, px, radians,
    svg,
};
use serde::Deserialize;

use crate::part::{IntoEl, lazy};

static STYLES: Module = Module::new("thread/ReviewLine/ReviewLine.module.css");

/// The chevron's size, as the line gives its `Icon`.
const CHEVRON: f32 = 11.;

/// The line's chevron, `turned` of its quarter turn (`.review[data-state='open'] .chevron`'s `rotate(90deg)`, over
/// `--fold`), in the style its class gives it. At rest it is the icon as drawn, pointing right or down; while it
/// turns, the same drawing turned about its middle, named for the motion capture with how far.
#[derive(IntoElement)]
struct Chevron {
    turned: f32,
    style: StyleRefinement,
}

impl Styled for Chevron {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Chevron {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if self.turned <= 0. || self.turned >= 1. {
            let mut chevron = Icon::new(if self.turned >= 1. {
                IconName::ChevronD
            } else {
                IconName::Chevron
            })
            .size(CHEVRON);
            chevron.style().refine(&self.style);
            return chevron.into_element().part("chevron").into_any_element();
        }
        let mut chevron = svg()
            .flex_none()
            .size(px(CHEVRON))
            .data(drawing(IconName::Chevron.file(), CHEVRON).as_bytes())
            .with_transformation(Transformation::rotate(radians(
                std::f32::consts::FRAC_PI_2 * self.turned,
            )));
        chevron.style().refine(&self.style);
        chevron
            .looping_part(
                "chevron",
                Looped {
                    rotate: Some(90. * self.turned),
                    ..Looped::default()
                },
            )
            .into_any_element()
    }
}

/// What a story's JSON gives a review's line beside what it opens to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewLineProps {
    /// Who reviewed.
    pub model: ModelInfo,
    /// What it found, once it reported; absent while it reviews.
    #[serde(default)]
    pub verdict: Option<Verdict>,
    #[serde(default)]
    pub findings: u32,
    /// What became of its findings, in words, once the lead settled them.
    #[serde(default)]
    pub settled: Option<SharedString>,
    /// It is reviewing now.
    #[serde(default)]
    pub live: bool,
    /// While it reviews, how long it has been at it.
    #[serde(default)]
    pub took: SharedString,
    #[serde(default)]
    pub default_open: bool,
}

/// What its line says it found.
pub fn found(props: &ReviewLineProps, t: &ReviewLineText) -> String {
    let n = f64::from(props.findings);
    match (props.live, props.verdict, props.findings) {
        (true, ..) => props.took.to_string(),
        (false, Some(Verdict::Pass), 0) => t.passed.to_owned(),
        (false, Some(Verdict::Pass), _) => format!("{} · {}", t.passed, t.notes(n)),
        (false, _, 0) => t.changes.to_owned(),
        (false, _, _) => t.findings(n),
    }
}

/// A round of review, in one quiet line.
#[derive(IntoElement)]
pub struct ReviewLine {
    id: ElementId,
    props: ReviewLineProps,
    children: Vec<AnyElement>,
    revealed: usize,
    text: ReviewLineText,
}

impl ReviewLine {
    pub fn new(id: impl Into<ElementId>, props: ReviewLineProps) -> ReviewLine {
        ReviewLine {
            id: id.into(),
            props,
            children: Vec::new(),
            revealed: 0,
            text: words().kit.thread.review_line,
        }
    }

    /// How many times the person was taken to it from elsewhere: each opens it, and gives it the keys.
    pub fn revealed(mut self, times: usize) -> ReviewLine {
        self.revealed = times;
        self
    }

    /// Its verdict, findings and words, shown when opened. Without them, the line doesn't open.
    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> ReviewLine {
        self.children.extend(children);
        self
    }
}

impl RenderOnce for ReviewLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// A line of the thread: an element of its tree, so the space round it is read from what stands beside it.
impl IntoEl for ReviewLine {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let ReviewLine {
            id,
            props,
            children,
            revealed,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let opens = !children.is_empty() && !props.live;
        let open = window.use_keyed_state(child("open"), cx, |_, _| props.default_open);
        let seen = window.use_keyed_state(child("revealed"), cx, |_, _| 0);
        let takes = opens && *seen.read(cx) != revealed;
        if takes {
            seen.update(cx, |seen, _| *seen = revealed);
            open.update(cx, |open, _| *open = true);
        }
        let is_open = opens && *open.read(cx);
        let said = found(&props, &t);
        // how far the chevron is turned once it rests: a quarter turn when open
        let rest = if is_open { 1. } else { 0. };
        let line = |row: El, window: &mut Window, cx: &mut App| {
            let mark = el(&STYLES, "mark").tag("span");
            let mark = if props.live {
                mark.element(Spinner::new(child("spinner")).size(SpinnerSize::Small))
            } else if opens {
                mark.child(el(&STYLES, "chevron").tag("svg").styling(Chevron {
                    turned: match cx.reduce_motion() {
                        true => rest,
                        false => eased_number_over(
                            child("turn"),
                            rest,
                            tokens::FOLD,
                            tokens::EASE_FOLD,
                            window,
                            cx,
                        ),
                    },
                    style: StyleRefinement::default(),
                }))
            } else {
                mark
            };
            let mut row = row
                .child(mark)
                .child(el(&STYLES, "what").tag("span").text(t.review))
                // the web's Model is the `.who` itself, an inline flex row (`.model`'s 5 px gap) its "·" stands in
                .child(
                    el(&STYLES, "who")
                        .tag("span")
                        .style("display", "inline-flex")
                        .style("align-items", "baseline")
                        .style("gap", "5px")
                        .inline(Model::new(child("model"), props.model.clone()).text_size(px(12.))),
                );
            if !said.is_empty() {
                row = row.child(el(&STYLES, "found").tag("span").text(said.clone()));
            }
            if let (false, Some(settled)) =
                (props.live, props.settled.clone().filter(|s| !s.is_empty()))
            {
                row = row.child(el(&STYLES, "settled").tag("span").text(settled));
            }
            row
        };
        let mut review = el(&STYLES, "review")
            .attr("data-review", "")
            .attr("data-rhythm", "line");
        if !opens {
            let mut row = el(&STYLES, "row");
            if props.live {
                row = row.attr("aria-busy", "true");
            }
            return review.child(line(row, window, cx));
        }
        review = review.attr("data-state", if is_open { "open" } else { "closed" });
        // a button is as wide as what it holds, as a browser lays one out
        let row = line(el(&STYLES, "row").tag("button"), window, cx);
        // what a story forces on it, taken as it is made: its words ease as under the pointer
        let forced = forced::take(Kind::new("button"));
        let row = row
            .when(forced.hover, |row| row.state(State::Hover, true))
            .when(forced.pressed, |row| row.state(State::Active, true))
            .when(forced.focus_visible, |row| {
                row.state(State::FocusVisible, true)
            });
        // Its name, as a browser makes it of what it holds: the model's "·" a flex item of its own, the others' in
        // their words' lines.
        let mut name = format!("{} · {}", t.review, props.model.name);
        if let Some(via) = &props.model.via {
            name.push_str(&format!(" , {via}"));
        }
        if !said.is_empty() {
            name.push_str(&format!(" ·{said}"));
        }
        if let Some(settled) = props.settled.clone().filter(|settled| !settled.is_empty()) {
            name.push_str(&format!(" ·{settled}"));
        }
        let press = child("press");
        let trigger = OpenWith(Box::new(move |opening| {
            let mut host = div()
                .id(press.clone())
                .role(Role::Button)
                .aria_label(SharedString::from(name))
                .track_focus(&opening.focus);
            if let Some(expanded) = opening.expanded {
                host = host.aria_expanded(expanded);
            }
            let row = row.id(press).on(host).observed();
            let row = match takes {
                false => row.into_any_element(),
                true => {
                    let focus = opening.focus.clone();
                    lazy(move |window, cx| {
                        focus.focus(window, cx);
                        El::new().style("display", "contents").child(row)
                    })
                    .into_any_element()
                }
            };
            (row, true)
        }));
        let opened = open.clone();
        review.element(
            Disclosure::new(child("disclosure"))
                .open(is_open)
                .on_open_change(move |now, window, cx| {
                    opened.update(cx, |open, _| *open = now);
                    window.refresh();
                })
                // a button is as wide as what it holds: a row keeps it so, where GPUI would stretch it
                .child(div().flex().child(DisclosureTrigger::new(trigger)))
                .child(
                    Fold::new().bleed(false).child(
                        children
                            .into_iter()
                            .fold(el(&STYLES, "body"), |body, child| body.element(child)),
                    ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(json: &str) -> ReviewLineProps {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn says_what_a_round_found() {
        let t = words().kit.thread.review_line;
        let model = r#""model": { "id": "codex", "name": "Codex" }"#;
        let changes = props(&format!(
            r#"{{ {model}, "verdict": "changes", "findings": 3 }}"#
        ));
        assert_eq!(found(&changes, &t), t.findings(3.));
        let passed = props(&format!(
            r#"{{ {model}, "verdict": "pass", "findings": 0 }}"#
        ));
        assert_eq!(found(&passed, &t), t.passed);
        let notes = props(&format!(
            r#"{{ {model}, "verdict": "pass", "findings": 2 }}"#
        ));
        assert_eq!(found(&notes, &t), format!("{} · {}", t.passed, t.notes(2.)));
        let live = props(&format!(r#"{{ {model}, "live": true, "took": "1m 12s" }}"#));
        assert_eq!(found(&live, &t), "1m 12s");
    }
}
