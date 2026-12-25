//! `thread/Permission/PermissionAnswers`: a permission's answers in small, where a whole card won't fit, as on a call
//! on the home: Deny and Allow once as buttons, and the rest in a menu beside them, the same set the card offers:
//! always allow and never allow by each scope the request carries, and deny with what to do instead, which opens a
//! note in place of the buttons.
//!
//! The note put away, focus goes back to the menu's button (`useRefocus`): the web gives it back where focus went with
//! the note, which is every time it is put away, as Escape and Cancel are both inside it.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use althar_kit::half_written::half_written;
use althar_kit::{
    css::{Module, el},
    foundations::{
        IconName,
        vocabulary::{Decision, PermissionScope},
    },
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, Menu, MenuItem,
        MenuSeparator, NoteForm, NoteFormText, OpenWith, Opening, after_frame,
    },
};
use althar_words::{types::PermissionAnswersText, words};
use gpui_kit::{
    App, ElementId, FocusHandle, IntoElement, ParentElement as _, RenderOnce, SharedString,
    StyleRefinement, Styled, Window, px,
};
use serde::Deserialize;

use crate::permission::{PermissionAnswer, PermissionRequest, offers_for, scope_choices};

static STYLES: Module = Module::new("thread/Permission/Permission.module.css");

/// What a story's JSON gives the answers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionAnswersProps {
    /// What it asks, and what an "always" may keep: its prefix, kind, offers and scopes, as the card takes them.
    pub request: PermissionRequest,
    /// The project whose rules an "always" is kept in.
    pub project: SharedString,
}

/// One row of the menu beside the buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum More {
    /// An answer, by its words.
    Answer(SharedString, PermissionAnswer),
    /// Deny with what to do instead: it opens the note.
    Note(SharedString),
    Separator,
}

/// A no from its button: no note.
pub fn denied(request: &PermissionRequest) -> PermissionAnswer {
    denied_with(request, SharedString::default())
}

/// A no, with what to do instead.
pub fn denied_with(request: &PermissionRequest, note: SharedString) -> PermissionAnswer {
    PermissionAnswer {
        decision: Decision::Deny,
        cmd: request.cmd.clone(),
        scope: None,
        note: Some(note),
    }
}

/// A yes, this once.
pub fn allowed_once(request: &PermissionRequest) -> PermissionAnswer {
    PermissionAnswer {
        decision: Decision::AllowOnce,
        cmd: request.cmd.clone(),
        scope: None,
        note: None,
    }
}

/// An "always", by a scope the request offers it for.
fn kept(
    request: &PermissionRequest,
    decision: Decision,
    scope: PermissionScope,
) -> PermissionAnswer {
    PermissionAnswer {
        decision,
        cmd: request.cmd.clone(),
        scope: Some(scope),
        note: None,
    }
}

/// The scopes `decision` offers, with their words, where the request offers it at all.
fn choices(
    request: &PermissionRequest,
    decision: Decision,
    t: &PermissionAnswersText,
) -> Vec<(PermissionScope, SharedString)> {
    match offers_for(request).contains(&decision) {
        true => scope_choices(request, decision, t.exact, &|start| t.prefix(start)),
        false => Vec::new(),
    }
}

/// The menu's rows: every always allow the request can keep, a rule under them, the note, and every never allow.
pub fn more(request: &PermissionRequest, t: &PermissionAnswersText) -> Vec<More> {
    let always = choices(request, Decision::AllowAlways, t);
    let never = choices(request, Decision::DenyAlways, t);
    let mut rows = Vec::new();
    for (scope, label) in &always {
        rows.push(More::Answer(
            t.always_allow(label).into(),
            kept(request, Decision::AllowAlways, *scope),
        ));
    }
    if !always.is_empty() {
        rows.push(More::Separator);
    }
    rows.push(More::Note(t.deny_with_note.into()));
    for (scope, label) in &never {
        rows.push(More::Answer(
            t.never_allow(label).into(),
            kept(request, Decision::DenyAlways, *scope),
        ));
    }
    rows
}

/// Whether the menu says where an "always" is kept: only where it holds one.
pub fn keeps(rows: &[More]) -> bool {
    rows.iter().any(|row| matches!(row, More::Answer(..)))
}

type OnAnswer = Rc<dyn Fn(PermissionAnswer, &mut Window, &mut App)>;

/// What the answers keep across frames.
#[derive(Default)]
struct Kept {
    /// The note is open, in place of the buttons.
    noting: bool,
    /// Picking the note takes focus to its field, so the menu closing doesn't hand it back to the button.
    to_field: bool,
    /// The note was put away: the menu's button is given focus once it is drawn again.
    refocus: bool,
    /// The menu's button's focus, as the menu makes it.
    button: Rc<RefCell<Option<FocusHandle>>>,
}

/// A permission's answers in small: two buttons and a menu.
#[derive(IntoElement)]
pub struct PermissionAnswers {
    id: ElementId,
    props: PermissionAnswersProps,
    on_answer: Option<OnAnswer>,
    text: PermissionAnswersText,
    style: StyleRefinement,
}

impl PermissionAnswers {
    pub fn new(id: impl Into<ElementId>, props: PermissionAnswersProps) -> PermissionAnswers {
        PermissionAnswers {
            id: id.into(),
            props,
            on_answer: None,
            text: words().kit.thread.permission_answers,
            style: StyleRefinement::default(),
        }
    }

    /// Answered: called at once. The consumer folds the call.
    pub fn on_answer(
        mut self,
        on: impl Fn(PermissionAnswer, &mut Window, &mut App) + 'static,
    ) -> PermissionAnswers {
        self.on_answer = Some(Rc::new(on));
        self
    }
}

impl Styled for PermissionAnswers {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PermissionAnswers {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let PermissionAnswers {
            id,
            props,
            on_answer,
            text: t,
            style,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let request = Rc::new(props.request);
        let unsent = request.unsent.clone();
        let kept = window.use_keyed_state(child("kept"), cx, |_, _| Kept {
            noting: unsent.is_some()
                || half_written::<SharedString>(request.memory.as_ref()).is_some(),
            ..Kept::default()
        });
        let answer = move |answer: PermissionAnswer, window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_answer {
                on(answer, window, cx);
            }
        };
        let answer = Rc::new(answer);

        if kept.read(cx).noting {
            let (sent, asked, away) = (answer.clone(), request.clone(), kept.clone());
            let mut note = NoteForm::new(
                child("note"),
                move |note, window, cx| sent(denied_with(&asked, note), window, cx),
                move |window, cx| {
                    away.update(cx, |kept, _| {
                        kept.to_field = false;
                        kept.noting = false;
                        kept.refocus = true;
                    });
                    window.refresh();
                },
            )
            .text(NoteFormText {
                placeholder: Some(t.note.placeholder.into()),
                submit: Some(t.note.submit.into()),
                ..NoteFormText::default()
            });
            if let Some(unsent) = unsent {
                note = note.unsent(unsent);
            }
            note = note.memory(request.memory.clone());
            // `.noting > form`: the form takes the row
            note.style().flex_grow = Some(1.);
            note.style().flex_shrink = Some(1.);
            note.style().flex_basis = Some(gpui_kit::relative(0.).into());
            note.style().min_size.width = Some(px(0.).into());
            return el(&STYLES, "answers noting").refine(&style).element(note);
        }

        let button = kept.read(cx).button.clone();
        if kept.update(cx, |kept, _| std::mem::take(&mut kept.refocus)) {
            let button = button.clone();
            after_frame(window, cx, move |window, cx| {
                if let Some(button) = button.borrow().as_ref() {
                    button.focus(window, cx);
                }
            });
        }

        let (deny, asked) = (answer.clone(), request.clone());
        let deny = Button::new(child("deny"), t.deny)
            .size(ButtonSize::Small)
            .on_click(move |_, window, cx| deny(denied(&asked), window, cx));
        let (once, asked) = (answer.clone(), request.clone());
        let once = Button::new(child("once"), t.allow_once)
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Signal)
            .on_click(move |_, window, cx| once(allowed_once(&asked), window, cx));

        let chevron =
            IconButton::new(child("more"), IconName::ChevronD, t.more).size(IconButtonSize::Small);
        let trigger = OpenWith(Box::new(move |opening: Opening| {
            *button.borrow_mut() = Some(opening.focus.clone());
            let mut chevron = chevron.track_focus(&opening.focus);
            if let Some(popup) = opening.popup {
                chevron = chevron.has_popup(popup);
            }
            if let Some(expanded) = opening.expanded {
                chevron = chevron.expanded(expanded);
            }
            (chevron.into_any_element(), true)
        }));
        let rows = more(&request, &t);
        let to_field = kept.clone();
        let mut menu = Menu::new(child("menu"), trigger, t.more)
            .align(Align::End)
            .return_focus(move |cx| !to_field.read(cx).to_field);
        if keeps(&rows) {
            menu = menu.note(t.kept(&props.project));
        }
        for row in rows {
            menu = match row {
                More::Answer(label, given) => {
                    let answer = answer.clone();
                    menu.child(
                        MenuItem::new(label)
                            .on_select(move |_, window, cx| answer(given.clone(), window, cx)),
                    )
                }
                More::Note(label) => {
                    let kept = kept.clone();
                    menu.child(MenuItem::new(label).on_select(move |_, window, cx| {
                        kept.update(cx, |kept, _| {
                            kept.to_field = true;
                            kept.noting = true;
                        });
                        window.refresh();
                    }))
                }
                More::Separator => menu.child(MenuSeparator::new()),
            };
        }

        el(&STYLES, "answers")
            .refine(&style)
            .element(deny)
            .element(once)
            .element(menu)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture's request (`STAGING`), which reaches staging.
    fn staging(more: &str) -> PermissionRequest {
        serde_json::from_str(&format!(
            r#"{{ "id": "replay-staging", "what": "Run a command that reaches staging",
                  "cmd": "pnpm replay --env staging --from 2026-09-25 refunds", "prefix": "pnpm replay",
                  "kind": "anything that reaches staging"{more} }}"#
        ))
        .unwrap()
    }

    const EVERY: &str = r#", "offers": ["allow_once", "allow_always", "deny", "deny_always"]"#;

    fn said(rows: &[More]) -> Vec<&str> {
        rows.iter()
            .filter_map(|row| match row {
                More::Answer(label, _) | More::Note(label) => Some(label.as_ref()),
                More::Separator => None,
            })
            .collect()
    }

    #[test]
    fn denies_without_a_note_from_its_button() {
        let request = staging("");
        assert_eq!(
            serde_json::to_string(&denied(&request)).unwrap(),
            r#"{"decision":"deny","cmd":"pnpm replay --env staging --from 2026-09-25 refunds","note":""}"#
        );
        assert_eq!(
            serde_json::to_string(&allowed_once(&request)).unwrap(),
            r#"{"decision":"allow_once","cmd":"pnpm replay --env staging --from 2026-09-25 refunds"}"#
        );
    }

    #[test]
    fn offers_every_always_and_never_the_request_can_keep_by_its_words() {
        let t = words().kit.thread.permission_answers;
        let request = staging(EVERY);
        let rows = more(&request, &t);
        assert_eq!(
            said(&rows),
            [
                "Always allow this exact command",
                "Always allow commands starting “pnpm replay”",
                "Always allow anything that reaches staging",
                "Deny, and say what to do instead",
                "Never allow this exact command",
                "Never allow commands starting “pnpm replay”",
                "Never allow anything that reaches staging",
            ]
        );
        assert_eq!(rows[3], More::Separator);
        assert!(keeps(&rows));
        let never = rows.iter().find_map(|row| match row {
            More::Answer(label, answer) if label.as_ref() == "Never allow this exact command" => {
                Some(answer)
            }
            _ => None,
        });
        assert_eq!(
            serde_json::to_string(never.unwrap()).unwrap(),
            r#"{"decision":"deny_always","cmd":"pnpm replay --env staging --from 2026-09-25 refunds","scope":"exact"}"#
        );
    }

    /// The stories' plays: what is held for the person has no always allow, and an agent that offers no always has the
    /// note alone, with nothing said about rules.
    #[test]
    fn the_menu_holds_what_the_request_offers() {
        let t = words().kit.thread.permission_answers;
        let held = staging(
            r#", "offers": ["allow_once", "allow_always", "deny", "deny_always"],
                 "scopes": { "allow_always": [], "deny_always": ["exact", "kind"] }"#,
        );
        assert_eq!(
            said(&more(&held, &t)),
            [
                "Deny, and say what to do instead",
                "Never allow this exact command",
                "Never allow anything that reaches staging",
            ]
        );
        let once = staging(r#", "offers": ["allow_once", "deny"]"#);
        let rows = more(&once, &t);
        assert_eq!(
            rows,
            [More::Note("Deny, and say what to do instead".into())]
        );
        assert!(!keeps(&rows));
    }

    /// The note says what to do instead; sent empty, the form itself says what is missing (`NoteForm`'s own).
    #[test]
    fn a_note_goes_with_the_no() {
        let request = staging("");
        let answer = denied_with(&request, "Use the fixture log".into());
        assert_eq!(answer.decision, Decision::Deny);
        assert_eq!(answer.note.as_deref(), Some("Use the fixture log"));
    }

    /// What the engine couldn't read of `classes` on one element under the kit's root.
    fn unread(classes: &[&'static str]) -> Vec<String> {
        use althar_kit::css::{
            resolve::{Media, Vars, resolve, root},
            tree::{Node, Tree},
        };
        let media = Media::desktop(althar_tokens::Theme::light(), (900., 700.));
        let mut tree = Tree::default();
        let top = tree.add(None, root());
        let (_, vars) = resolve(&tree, top, None, &Vars::default(), &media, false);
        let mut node = Node::new("div");
        for class in classes {
            node.class(STYLES.sheet(), class);
        }
        let node = tree.add(Some(top), node);
        resolve(&tree, node, None, &vars, &media, false)
            .0
            .unread
            .clone()
    }

    #[test]
    fn its_classes_are_read_whole() {
        assert_eq!(unread(&["answers"]), Vec::<String>::new());
        assert_eq!(unread(&["answers", "noting"]), Vec::<String>::new());
    }

    /// The web's cases, pressed as a person does, in GPUI's test window.
    mod window {
        use std::cell::RefCell;

        use gpui_kit::{AnyElement, Role};

        use super::*;
        use crate::harness::{app, find, nodes, open, press, says};

        const CMD: &str = "pnpm replay --env staging --from 2026-09-25 refunds";

        type Log = Rc<RefCell<Vec<String>>>;

        /// The answers to `request`, each answer written in `log` as the web writes it.
        fn shown(
            request: PermissionRequest,
            log: &Log,
        ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
            let log = log.clone();
            move |_, _| {
                let log = log.clone();
                let props = PermissionAnswersProps {
                    request: request.clone(),
                    project: "Kestrel".into(),
                };
                PermissionAnswers::new("answers", props)
                    .on_answer(move |answer, _, _| {
                        log.borrow_mut()
                            .push(serde_json::to_string(&answer).unwrap())
                    })
                    .into_any_element()
            }
        }

        #[test]
        fn denies_without_a_note_from_its_button() {
            let log = Log::default();
            let mut app = app();
            let cx = open(&mut app, shown(staging(""), &log));
            press(Role::Button, "Deny", cx);
            assert_eq!(
                *log.borrow(),
                [format!(r#"{{"decision":"deny","cmd":"{CMD}","note":""}}"#)]
            );
        }

        #[test]
        fn offers_every_always_and_never_the_request_can_keep_by_its_words() {
            let log = Log::default();
            let mut app = app();
            let cx = open(&mut app, shown(staging(EVERY), &log));
            press(Role::Button, "More answers", cx);
            let items: Vec<String> = nodes(cx)
                .iter()
                .filter(|node| node.node.role() == Role::MenuItem)
                .filter_map(|node| node.node.label().map(str::to_owned))
                .collect();
            assert_eq!(
                items,
                [
                    "Always allow this exact command",
                    "Always allow commands starting “pnpm replay”",
                    "Always allow anything that reaches staging",
                    "Deny, and say what to do instead",
                    "Never allow this exact command",
                    "Never allow commands starting “pnpm replay”",
                    "Never allow anything that reaches staging",
                ]
            );
            press(Role::MenuItem, "Never allow this exact command", cx);
            assert_eq!(
                *log.borrow(),
                [format!(
                    r#"{{"decision":"deny_always","cmd":"{CMD}","scope":"exact"}}"#
                )]
            );
        }

        #[test]
        fn a_note_that_did_not_go_through_is_there_again() {
            let log = Log::default();
            let mut app = app();
            let again = PermissionRequest {
                unsent: Some("Use the snapshot".into()),
                ..staging("")
            };
            let cx = open(&mut app, shown(again, &log));
            press(Role::Button, "Deny", cx);
            assert_eq!(
                *log.borrow(),
                [format!(
                    r#"{{"decision":"deny","cmd":"{CMD}","note":"Use the snapshot"}}"#
                )]
            );
        }

        #[test]
        fn says_what_is_missing_when_the_note_is_sent_empty_and_cancel_puts_it_away() {
            let log = Log::default();
            let mut app = app();
            let cx = open(&mut app, shown(staging(""), &log));
            press(Role::Button, "More answers", cx);
            press(Role::MenuItem, "Deny, and say what to do instead", cx);
            assert!(find(Role::TextInput, "Say what to do instead", cx).is_some());
            // the note's own Deny, in place of the buttons
            press(Role::Button, "Deny", cx);
            assert!(log.borrow().is_empty());
            assert!(says("Write a note first", cx));
            press(Role::Button, "Cancel", cx);
            assert!(find(Role::Button, "Allow once", cx).is_some());
            assert!(find(Role::TextInput, "Say what to do instead", cx).is_none());
        }
    }
}
