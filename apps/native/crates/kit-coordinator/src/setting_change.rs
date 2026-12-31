//! `coordinator/SettingChange`: an agent's change to a setting, in its conversation (ADR-097). Made, it is a line of
//! what changed, in plain words and real names, with Undo. Several changes fold to a count, with each one a press away.
//! One that loosens what asks, and that no message of the person's asked for, is a card they press first: Change makes
//! it, Not now leaves it; such a card never folds away what loosens. Once undone, declined or overtaken, a line saying so.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    dom::Rhythm,
    foundations::IconName,
    primitives::{AskAnswered, AskCard, AskFoot, AskNote, Button, ButtonVariant, LinkButton},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("coordinator/SettingChange/SettingChange.module.css");

/// How many lines a made change reads in full, beside its Undo, before it folds to a count.
const FEW: usize = 2;
/// A card's lines, which it shows whole up to this many.
const CARD_FEW: usize = 5;
/// The longest a value is let run in a line, as a change kept before its lines were words may hold a whole list.
const LONGEST: usize = 60;

/// One setting's move.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingChangeMove {
    pub label: SharedString,
    pub before: SharedString,
    pub after: SharedString,
    /// What moved, a line for each thing, in plain words.
    #[serde(default)]
    pub changes: Option<Vec<SharedString>>,
    /// On a card, that it is what the person is asked for, as it lets agents do more: always shown.
    #[serde(default)]
    pub widens: Option<bool>,
}

/// Where the change stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingChangeState {
    #[default]
    Asked,
    Done,
    Undone,
    Declined,
    Moot,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingChangeProps {
    /// The section's title, as Settings names it.
    pub section: SharedString,
    /// The project, by name; none for Althar's own settings.
    #[serde(default)]
    pub project: Option<SharedString>,
    pub moves: Vec<SettingChangeMove>,
    /// Where it stands; asked where a story's own harness leaves it to itself.
    #[serde(default)]
    pub state: SettingChangeState,
    /// The person's words it acted on, where it did.
    #[serde(default)]
    pub words: Option<SharedString>,
    /// Why the agent asks, on a card, in its own words.
    #[serde(default)]
    pub why: Option<SharedString>,
    /// Why there was nothing to do, where it was overtaken.
    #[serde(default)]
    pub said: Option<SharedString>,
    #[serde(default)]
    pub busy: bool,
}

type OnAnswer = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnUndo = Rc<dyn Fn(&mut Window, &mut App)>;

/// The change.
#[derive(IntoElement)]
pub struct SettingChange {
    id: ElementId,
    props: SettingChangeProps,
    on_answer: Option<OnAnswer>,
    on_undo: Option<OnUndo>,
}

impl SettingChange {
    pub fn new(id: impl Into<ElementId>, props: SettingChangeProps) -> SettingChange {
        SettingChange {
            id: id.into(),
            props,
            on_answer: None,
            on_undo: None,
        }
    }

    /// Answers a card: yes makes the change. Without it, no buttons.
    pub fn on_answer(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> SettingChange {
        self.on_answer = Some(Rc::new(on));
        self
    }

    /// Puts back what was there. Without it, no Undo.
    pub fn on_undo(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SettingChange {
        self.on_undo = Some(Rc::new(on));
        self
    }
}

/// The person's words, on one line and cut short.
fn short(quote: &str) -> String {
    let line = quote.split_whitespace().collect::<Vec<_>>().join(" ");
    let units: Vec<u16> = line.encode_utf16().collect();
    if units.len() > 120 {
        words()
            .kit
            .coordinator
            .setting_change
            .cut(&String::from_utf16_lossy(&units[..119]))
    } else {
        line
    }
}

/// What a move says, a line for each thing that moved. A change kept before it had its lines says what it can: a short
/// value before and after, and for a long one, which is a list or an object, only that the setting changed.
fn lines_of(step: &SettingChangeMove) -> Vec<SharedString> {
    if let Some(changes) = &step.changes {
        return changes.clone();
    }
    let text = &words().kit.coordinator.setting_change;
    let plain =
        |value: &str| value.encode_utf16().count() <= LONGEST && !value.starts_with(['[', '{']);
    vec![
        if plain(&step.before) && plain(&step.after) {
            text.moved(&step.label, &step.before, &step.after)
        } else {
            text.changed(&step.label)
        }
        .into(),
    ]
}

/// How many of a card's lines, from the first, it always shows: all that let agents do more, whatever else is asked with
/// them, and up to a few where those are fewer. Every one where none is said to, as on a card kept from before it was
/// said.
fn always_shown(moves: &[SettingChangeMove]) -> usize {
    let last = moves.iter().rposition(|step| step.widens == Some(true));
    let shown = &moves[..last.map_or(moves.len(), |last| last + 1)];
    let count = shown.iter().map(|step| lines_of(step).len()).sum::<usize>();
    count.max(CARD_FEW)
}

/// Lines, one under another.
fn lines_list(id: &ElementId, lines: &[SharedString]) -> El {
    el(&STYLES, "lines")
        .tag("ul")
        .on(div().id((id.clone(), "lines")).role(Role::List))
        .observed()
        .children(lines.iter().enumerate().map(|(at, line)| {
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("line-{at}"))))
                    .role(Role::ListItem))
                .observed()
                .text(line.clone())
        }))
}

impl RenderOnce for SettingChange {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.coordinator.setting_change;
        let id = self.id;
        let props = self.props;
        let answered = window.use_keyed_state((id.clone(), "answered"), cx, |_, _| false);
        let all = window.use_keyed_state((id.clone(), "all"), cx, |_, _| false);
        let open = *all.read(cx);
        let place = text.r#where(&props.section, props.project.as_deref());
        let lines: Vec<SharedString> = props.moves.iter().flat_map(lines_of).collect();
        let count = lines.len();
        let toggle = |limit: usize| {
            let all = all.clone();
            (count > limit).then(|| {
                let words = if open {
                    SharedString::from(text.hide)
                } else {
                    text.show(count as f64).into()
                };
                LinkButton::new((id.clone(), "toggle"), words)
                    .expanded(open)
                    .on_click(move |_, window, cx| {
                        all.update(cx, |all, _| *all = !*all);
                        window.refresh();
                    })
            })
        };
        if props.state == SettingChangeState::Asked {
            let few = always_shown(&props.moves);
            let shown = if open {
                &lines[..]
            } else {
                &lines[..count.min(few)]
            };
            let more = toggle(few).map(|toggle| el(&STYLES, "more").tag("p").inline(toggle));
            let foot = self.on_answer.map(|on| {
                let (no, yes) = (on.clone(), on);
                let (first, second) = (answered.clone(), answered.clone());
                AskFoot::new()
                    .child(
                        Button::new((id.clone(), "not-now"), text.not_now)
                            .variant(ButtonVariant::Quiet)
                            .disabled(props.busy)
                            .on_click(move |_, window, cx| {
                                first.update(cx, |answered, _| *answered = true);
                                no(false, window, cx);
                            }),
                    )
                    .child(
                        Button::new((id.clone(), "change"), text.change)
                            .variant(ButtonVariant::Signal)
                            .busy(props.busy)
                            .on_click(move |_, window, cx| {
                                second.update(cx, |answered, _| *answered = true);
                                yes(true, window, cx);
                            }),
                    )
            });
            return El::new()
                .attr("data-rhythm", Rhythm::Card.name())
                .element(
                    AskCard::new((id.clone(), "card"), IconName::Gear, text.kicker)
                        .what(El::new().tag("p").text(text.ask(count as f64, &place)))
                        .child(lines_list(&id, shown))
                        .when_some(more, |card, more| card.child(more))
                        .when_some(props.why, |card, why| {
                            card.child(el(&STYLES, "why").tag("p").text(text.agent_says(&why)))
                        })
                        .when_some(foot, |card, foot| card.child(foot)),
                )
                .into_any_element();
        }
        let focus = *answered.read(cx);
        let line = |said: SharedString| {
            AskAnswered::new((id.clone(), "line"), said)
                .flow(true)
                .focus_on_mount(focus)
        };
        let answered_line = if props.state == SettingChangeState::Done {
            let folded = count > FEW;
            let said: SharedString = if folded {
                text.many(count as f64).into()
            } else {
                let all: Vec<&str> = lines.iter().map(SharedString::as_ref).collect();
                text.joined(&all).into()
            };
            let note = match &props.words {
                Some(asked) => text.as_asked(&place, &short(asked)),
                None => place,
            };
            line(said)
                .when_some(self.on_undo, |line, undo| {
                    line.on_undo(move |window, cx| undo(window, cx))
                })
                .when(folded && open, |line| line.detail(lines_list(&id, &lines)))
                .child(AskNote::new(note))
                .when_some(toggle(FEW).filter(|_| folded), |line, toggle| {
                    line.child(toggle)
                })
        } else {
            let said = match props.state {
                SettingChangeState::Undone => text.undone,
                SettingChangeState::Declined => text.declined,
                _ => text.moot,
            };
            let note: SharedString = match (props.state, props.said) {
                (SettingChangeState::Moot, Some(said)) => said,
                _ if count == 1 => lines[0].clone(),
                _ => text.many(count as f64).into(),
            };
            line(said.into())
                .denied(props.state != SettingChangeState::Undone)
                .child(AskNote::new(note))
        };
        El::new()
            .attr("data-rhythm", Rhythm::Fold.name())
            .element(answered_line)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(lines: usize, widens: Option<bool>) -> SettingChangeMove {
        SettingChangeMove {
            label: "Never".into(),
            before: "a".into(),
            after: "b".into(),
            changes: Some(vec!["Added a to Never".into(); lines]),
            widens,
        }
    }

    #[test]
    fn a_card_never_folds_away_what_lets_agents_do_more() {
        assert_eq!(always_shown(&[step(1, Some(true)), step(9, None)]), 5);
        assert_eq!(
            always_shown(&[step(4, Some(true)), step(4, Some(true)), step(9, None)]),
            8
        );
        // One said after another is no less shown.
        assert_eq!(always_shown(&[step(7, None), step(1, Some(true))]), 8);
        // Kept before it was said: every line.
        assert_eq!(always_shown(&[step(7, None), step(2, None)]), 9);
    }
}
