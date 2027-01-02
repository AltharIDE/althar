//! `thread/Checked`: what a lead checked, other than by looking, under its result: a quiet line each, ticked or
//! crossed, opening to what it printed; then what it couldn't check, in plain words.

use althar_kit::{
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{Caret, Disclosure, DisclosureTrigger, Fold, OpenWith},
};
use althar_words::{types::CheckedText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Window, div,
};
use serde::Deserialize;

use crate::markdown::Markdown;

static STYLES: Module = Module::new("thread/Checked/Checked.module.css");

/// What a piece of evidence is, as far as Checked reads it: a picture (left out here), a run's output, or a note.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "form", rename_all = "camelCase")]
pub enum PieceForm {
    Picture {},
    Output {
        /// What ran; none for a response or a log.
        #[serde(default)]
        command: Option<String>,
        #[serde(default)]
        exit: Option<i64>,
        /// Its end, which is where a run says how it went.
        #[serde(default)]
        lines: Vec<String>,
    },
    Note {
        #[serde(default)]
        text: Option<String>,
    },
}

/// A piece of what a task showed of its work.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct EvidencePiece {
    pub id: SharedString,
    pub caption: String,
    #[serde(flatten)]
    pub form: PieceForm,
}

impl EvidencePiece {
    /// Whether it says anything: a caption, or something it ran, printed or noted. One that says nothing is no check.
    pub fn says(&self) -> bool {
        !self.caption.trim().is_empty()
            || match &self.form {
                PieceForm::Output { command, lines, .. } => {
                    command.is_some() || lines.iter().any(|line| !line.trim().is_empty())
                }
                PieceForm::Note { text } => text.as_deref().is_some_and(|t| !t.trim().is_empty()),
                PieceForm::Picture {} => false,
            }
    }

    /// A run that ended in a failure.
    pub fn failing(&self) -> bool {
        matches!(self.form, PieceForm::Output { exit: Some(exit), .. } if exit != 0)
    }
}

/// How many of a run's last lines show when it opens.
const SHOWN: usize = 30;

/// What a story's JSON gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheckedProps {
    /// What it showed other than by a picture: runs, responses, logs and notes. Pictures here are left out.
    pub pieces: Vec<EvidencePiece>,
    /// What it changed but couldn't show working, which is still the person's to check.
    pub unverified: Vec<String>,
}

/// What a lead checked, other than by looking. Nothing to say, nothing drawn.
#[derive(IntoElement)]
pub struct Checked {
    id: ElementId,
    props: CheckedProps,
    text: CheckedText,
}

impl Checked {
    pub fn new(id: impl Into<ElementId>, props: CheckedProps) -> Checked {
        Checked {
            id: id.into(),
            props,
            text: words().kit.thread.checked,
        }
    }

    pub fn text(mut self, text: CheckedText) -> Checked {
        self.text = text;
        self
    }
}

impl RenderOnce for Checked {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Checked { id, props, text: t } = self;
        let child_id =
            |what: String| ElementId::NamedChild(std::sync::Arc::new(id.clone()), what.into());
        // what failed first: a problem is what the person reads before what is fine
        let mut checks: Vec<EvidencePiece> = props
            .pieces
            .into_iter()
            .filter(|piece| !matches!(piece.form, PieceForm::Picture {}) && piece.says())
            .collect();
        checks.sort_by_key(|piece| !piece.failing());
        let unchecked: Vec<String> = props
            .unverified
            .into_iter()
            .filter(|line| !line.trim().is_empty())
            .collect();
        if checks.is_empty() && unchecked.is_empty() {
            return div().into_any_element();
        }
        let mut root = el(&STYLES, "checks");
        if !checks.is_empty() {
            let mut part = el(&STYLES, "part").child(el(&STYLES, "head").tag("p").text(t.checked));
            for piece in checks {
                let failed = piece.failing();
                let printed: Vec<String> = match &piece.form {
                    PieceForm::Output { command, lines, .. } => command
                        .iter()
                        .map(|command| format!("$ {command}"))
                        .chain(lines[lines.len().saturating_sub(SHOWN)..].iter().cloned())
                        .collect(),
                    _ => Vec::new(),
                };
                let said = match &piece.form {
                    PieceForm::Note { text } => text.clone().unwrap_or_default(),
                    _ => String::new(),
                };
                let opens = !printed.is_empty() || !said.is_empty();
                let row = |row: El| {
                    let row = row
                        .child(
                            el(&STYLES, if failed { "bad" } else { "good" })
                                .tag("svg")
                                .styling(Icon::new(if failed {
                                    IconName::Close
                                } else {
                                    IconName::Check
                                })),
                        )
                        .child(
                            el(&STYLES, "caption")
                                .tag("span")
                                .text(piece.caption.clone()),
                        );
                    if opens {
                        row.element(Caret::new())
                    } else {
                        row
                    }
                };
                if !opens {
                    part = part.child(row(el(&STYLES, "row")));
                    continue;
                }
                let name: SharedString = t.printed(&piece.caption).into();
                let press = child_id(format!("row-{}", piece.id));
                // A cell of the gallery's may force the row's hover, as the web's pseudo-states do.
                let forced = forced::take(Kind::new("button").attr("aria-label", &name));
                let mut trigger = row(el(&STYLES, "row").tag("button"));
                if forced.hover {
                    trigger = trigger.state(State::Hover, true);
                }
                let opener = OpenWith(Box::new(move |opening| {
                    let expanded = opening.expanded;
                    let mut host = div()
                        .id(press.clone())
                        .role(Role::Button)
                        .aria_label(name)
                        .track_focus(&opening.focus);
                    if let Some(expanded) = expanded {
                        host = host.aria_expanded(expanded);
                    }
                    let button = trigger.id(press).on(host).observed();
                    (button.into_any_element(), true)
                }));
                let inside = if printed.is_empty() {
                    el(&STYLES, "note").tag("p").text(said)
                } else {
                    el(&STYLES, "out").tag("pre").text(printed.join("\n"))
                };
                part = part.child(
                    el(&STYLES, "check").element(
                        Disclosure::new(child_id(format!("check-{}", piece.id)))
                            .child(DisclosureTrigger::new(opener))
                            .child(Fold::new().bleed(false).child(inside)),
                    ),
                );
            }
            root = root.child(part);
        }
        if !unchecked.is_empty() {
            let source = unchecked
                .iter()
                .map(|line| format!("- {line}"))
                .collect::<Vec<_>>()
                .join("\n");
            root = root.child(
                el(&STYLES, "part")
                    .child(el(&STYLES, "head").tag("p").text(t.not_checked))
                    .element(Markdown::new(child_id("unchecked".into()), source)),
            );
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(json: &str) -> EvidencePiece {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_piece_that_says_nothing_is_no_check() {
        assert!(
            !piece(
                r#"{ "id": "a", "kind": "run", "caption": " ", "form": "output", "lines": [" "] }"#
            )
            .says()
        );
        assert!(piece(r#"{ "id": "a", "kind": "run", "caption": "", "form": "output", "command": "bun test", "lines": [] }"#).says());
        assert!(!piece(r#"{ "id": "a", "kind": "note", "caption": "", "form": "note" }"#).says());
        assert!(
            piece(r#"{ "id": "a", "kind": "note", "caption": "", "form": "note", "text": "ok" }"#)
                .says()
        );
    }

    #[test]
    fn a_run_that_exits_otherwise_fails() {
        assert!(piece(r#"{ "id": "a", "kind": "run", "caption": "t", "form": "output", "exit": 1, "lines": [] }"#).failing());
        assert!(!piece(r#"{ "id": "a", "kind": "run", "caption": "t", "form": "output", "exit": 0, "lines": [] }"#).failing());
    }

    #[test]
    fn a_note_and_a_run_with_nothing_in_them_say_nothing_beside_a_run_that_ran_tests() {
        let empty_note =
            piece(r#"{ "id": "n", "kind": "note", "caption": " ", "form": "note", "text": "" }"#);
        let empty_run = piece(
            r#"{ "id": "r", "kind": "log", "caption": "", "form": "output", "lines": ["", "  "] }"#,
        );
        let tests = piece(
            r#"{ "id": "t", "kind": "run", "caption": "The refund tests", "form": "output",
                "command": "bun run test refunds", "exit": 0, "lines": ["1 passed"] }"#,
        );
        assert!(!empty_note.says());
        assert!(!empty_run.says());
        assert!(tests.says());
        assert!(!tests.failing());
    }
}
