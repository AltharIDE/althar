//! `board/SettledRow`: settled work is a ledger, not a pile of cards: what each piece of work came to, and when.
//! Merged is green, as merges are; the rest is ink, and what was abandoned is quieter. What it left to put right,
//! such as a pull request still open on its host, is one quiet button under it, above the row's own; what went wrong
//! pressing it is said under that.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    foundations::{Icon, IconName, vocabulary::Outcome},
    primitives::{Button, ButtonSize, ButtonVariant, Problem, ProblemSize},
    theme::{ActiveTheme as _, colour},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{BOARD, Open, Shape, card::Moves, card::moving_card, card_title};

static STYLES: Module = Module::new("board/SettledRow/SettledRow.module.css");

/// What it left to put right, as one button: Close PR #145.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledAction {
    pub label: SharedString,
    #[serde(default)]
    pub busy: bool,
}

/// What a story's JSON gives a row beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettledRowProps {
    pub outcome: Outcome,
    pub task: SharedString,
    #[serde(default)]
    pub kind: Option<SharedString>,
    pub title: SharedString,
    /// What it left, in a line: PR 1184 · 2 review cycles.
    #[serde(default)]
    pub meta: Option<SharedString>,
    /// When it settled.
    pub at: SharedString,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub action: Option<SettledAction>,
    /// What went wrong doing it, in words.
    #[serde(default)]
    pub error: Option<SharedString>,
}

/// The window's own words for a task's reference.
type TaskWords = Rc<dyn Fn(&str) -> String>;

/// One row of the settled ledger. Put it in a [`board_list`](crate::board_list).
#[derive(Clone, IntoElement)]
pub struct SettledRow {
    id: ElementId,
    props: SettledRowProps,
    on_open: Option<Open>,
    on_action: Option<Open>,
    task_words: Option<TaskWords>,
    style: StyleRefinement,
    /// Its task's key among the board's cards (`data-move`).
    moves: Option<SharedString>,
}

impl SettledRow {
    pub fn new(id: impl Into<ElementId>, props: SettledRowProps) -> SettledRow {
        SettledRow {
            id: id.into(),
            props,
            on_open: None,
            on_action: None,
            task_words: None,
            style: StyleRefinement::default(),
            moves: None,
        }
    }

    /// Its task's key among the board's cards, as the web's `data-move`.
    pub fn moves(mut self, key: impl Into<SharedString>) -> SettledRow {
        self.moves = Some(key.into());
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> SettledRow {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// The window's own words for its task's reference (`text.task`).
    pub fn task_words(mut self, words: impl Fn(&str) -> String + 'static) -> SettledRow {
        self.task_words = Some(Rc::new(words));
        self
    }

    /// What its action's button does.
    pub fn on_action(mut self, action: impl Fn(&mut Window, &mut App) + 'static) -> SettledRow {
        self.on_action = Some(Rc::new(action));
        self
    }
}

impl Styled for SettledRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn glyph(outcome: Outcome) -> IconName {
    match outcome {
        Outcome::Merged | Outcome::Done => IconName::Check,
        Outcome::Answered => IconName::Answer,
        Outcome::Artifact => IconName::Artifact,
        Outcome::Knowledge => IconName::Knowledge,
        Outcome::Abandoned => IconName::Stop,
    }
}

fn class_of(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Merged => "merged",
        Outcome::Done => "done",
        Outcome::Answered => "answered",
        Outcome::Artifact => "artifact",
        Outcome::Knowledge => "knowledge",
        Outcome::Abandoned => "abandoned",
    }
}

impl RenderOnce for SettledRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.settled_row;
        let id = self.id;
        let props = self.props;
        let outcome = props.outcome;
        let said = match outcome {
            Outcome::Merged => text.outcome.merged,
            Outcome::Done => text.outcome.done,
            Outcome::Answered => text.outcome.answered,
            Outcome::Artifact => text.outcome.artifact,
            Outcome::Knowledge => text.outcome.knowledge,
            Outcome::Abandoned => text.outcome.abandoned,
        };
        let ground = colour(cx.theme().tokens.n_2);
        let moves = self.moves.clone().map(|key| {
            let (gone, row, words) = (
                ElementId::from((id.clone(), "gone")),
                props.clone(),
                self.task_words.clone(),
            );
            Moves {
                key,
                behind: Some(ground),
                copy: Some(Rc::new(move |_, _| {
                    let mut copy = SettledRow::new(gone.clone(), row.clone());
                    copy.task_words = words.clone();
                    copy.into_any_element()
                })),
            }
        });
        let row = moving_card(&id, Shape::Row, props.current, self.on_open.clone(), moves)
            .when_some(self.moves, |row, key| row.attr("data-move", key))
            .maybe_class(&STYLES, class_of(outcome))
            .refine(&self.style);
        let title = card_title(&id, props.title, self.on_open, window, cx).class(&STYLES, "title");
        let reference = match &self.task_words {
            Some(words) => words(&props.task),
            None => text.task(&props.task),
        };
        let kind = props.kind.filter(|kind| !kind.is_empty());
        let meta = props.meta.filter(|meta| !meta.is_empty());
        row.child(
            el(&BOARD, "top")
                .child(
                    el(&STYLES, "outcome")
                        .tag("span")
                        .glyph(Icon::new(glyph(outcome)).size(11.))
                        .text(said),
                )
                // No words in it where the window names no task, so `.ref:empty` takes its gap away.
                .child(match reference.is_empty() {
                    true => el(&BOARD, "ref").tag("span"),
                    false => el(&BOARD, "ref").tag("span").text(reference),
                })
                .child(el(&BOARD, "at").tag("span").text(props.at)),
        )
        .child(title)
        .when(kind.is_some() || meta.is_some(), |row| {
            row.child(
                el(&STYLES, "meta")
                    .tag("p")
                    .when_some(kind, |p, kind| {
                        p.child(el(&STYLES, "kind").tag("span").text(kind))
                    })
                    .when_some(meta, |p, meta| p.text(meta)),
            )
        })
        .when_some(props.action.zip(self.on_action), |row, (action, on)| {
            row.child(
                el(&STYLES, "action")
                    .on(div()
                        .id((id.clone(), "above"))
                        .on_click(|_, _, cx| crate::own_press(cx)))
                    .element(
                        Button::new((id.clone(), "action"), action.label)
                            .variant(ButtonVariant::Quiet)
                            .size(ButtonSize::Small)
                            .busy(action.busy)
                            .on_click(move |_, window, cx| on(window, cx)),
                    ),
            )
        })
        .when_some(props.error.filter(|e| !e.is_empty()), |row, error| {
            row.child(
                el(&STYLES, "error")
                    .element(Problem::new((id.clone(), "error"), error).size(ProblemSize::Small)),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use crate::harness::{app, click, nodes, open};
    use althar_kit::foundations::vocabulary::Outcome;

    use super::{SettledAction, SettledRow, SettledRowProps};

    fn press(name: &str, cx: &mut VisualTestContext) {
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.role() == Role::Button && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("a button named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    #[test]
    fn its_action_is_pressed_apart_from_the_rows_own_press() {
        let (acted, opened) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        let (a, o) = (acted.clone(), opened.clone());
        let cx = open(&mut app, move |_, _| {
            let (a, o) = (a.clone(), o.clone());
            SettledRow::new(
                "row",
                SettledRowProps {
                    outcome: Outcome::Abandoned,
                    task: "409".into(),
                    kind: None,
                    title: "Prototype the lane".into(),
                    meta: Some("PR #145 still open".into()),
                    at: "2 days ago".into(),
                    current: false,
                    action: Some(SettledAction {
                        label: "Close PR #145".into(),
                        busy: false,
                    }),
                    error: None,
                },
            )
            .on_open(move |_, _| o.set(o.get() + 1))
            .on_action(move |_, _| a.set(a.get() + 1))
            .into_any_element()
        });
        press("Close PR #145", cx);
        assert_eq!((acted.get(), opened.get()), (1, 0));
        press("Prototype the lane", cx);
        assert_eq!((acted.get(), opened.get()), (1, 1));
    }
}
