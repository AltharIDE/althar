//! `thread/UndoTurn`: the question undoing a delivered turn asks: one explicit choice, with the original prompt and any
//! refusal kept in place. The prompt is read in a well, three lines of it and the whole on request; a refusal that
//! names files says which, and where it can be mended in the files' own changes, the way there is beside it and undo
//! waits; and what stays when the turn is undone is one fold away.
//!
//! `aria-controls` on the prompt's expander isn't carried: the link button has no such attribute yet.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{
        Button, ButtonVariant, Dialog, Disclosure, DisclosureTrigger, Fold, LinkButton, OpenWith,
        Problem,
    },
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, Window, div,
};

use crate::part::lazy;

static STYLES: Module = Module::new("thread/UndoTurn/UndoTurnDialog.module.css");

/// What the refusal found in the files it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// Edited since the turn.
    Edited,
    /// Staged.
    Staged,
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type GivesFocusTo = Rc<dyn Fn(&mut Window, &mut App) -> Option<FocusHandle>>;

/// A prompt long enough to be cut to three lines: more than 120 characters (as JavaScript counts them), or more than
/// three lines.
pub fn is_long(prompt: &str) -> bool {
    prompt.encode_utf16().count() > 120 || prompt.split('\n').count() > 3
}

/// Whether undo waits: a refusal stands, and the host can take the person to the edits that caused it.
pub fn blocked(error: bool, can_review: bool) -> bool {
    error && can_review
}

/// One explicit choice, with the original prompt and any refusal kept in place.
#[derive(IntoElement)]
pub struct UndoTurnDialog {
    id: ElementId,
    prompt: SharedString,
    busy: bool,
    error: Option<SharedString>,
    error_files: Vec<SharedString>,
    error_kind: Option<ErrorKind>,
    on_review_edits: Option<Then>,
    on_undo: Then,
    on_close: Then,
    return_focus: Option<GivesFocusTo>,
}

impl UndoTurnDialog {
    pub fn new(
        id: impl Into<ElementId>,
        prompt: impl Into<SharedString>,
        on_undo: impl Fn(&mut Window, &mut App) + 'static,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> UndoTurnDialog {
        UndoTurnDialog {
            id: id.into(),
            prompt: prompt.into(),
            busy: false,
            error: None,
            error_files: Vec::new(),
            error_kind: None,
            on_review_edits: None,
            on_undo: Rc::new(on_undo),
            on_close: Rc::new(on_close),
            return_focus: None,
        }
    }

    pub fn busy(mut self, busy: bool) -> UndoTurnDialog {
        self.busy = busy;
        self
    }

    pub fn error(mut self, error: impl Into<SharedString>) -> UndoTurnDialog {
        self.error = Some(error.into());
        self
    }

    /// Files named by the refusal, kept separate from its words so they can be read as code.
    pub fn error_files(mut self, files: Vec<SharedString>) -> UndoTurnDialog {
        self.error_files = files;
        self
    }

    pub fn error_kind(mut self, kind: ErrorKind) -> UndoTurnDialog {
        self.error_kind = Some(kind);
        self
    }

    /// Opens the affected file's changes; returning lets the host recheck undo.
    pub fn on_review_edits(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> UndoTurnDialog {
        self.on_review_edits = Some(Rc::new(on));
        self
    }

    pub fn return_focus(
        mut self,
        to: impl Fn(&mut Window, &mut App) -> Option<FocusHandle> + 'static,
    ) -> UndoTurnDialog {
        self.return_focus = Some(Rc::new(to));
        self
    }
}

/// What the dialog keeps: whether the whole prompt shows, and whether what stays is open.
#[derive(Default)]
struct Kept {
    expanded: bool,
    details: bool,
}

/// The files a refusal names, as code, parted by the words' own separator: `span`s of the sentence's line.
fn files_in(into: El, files: &[SharedString], separator: &'static str) -> El {
    files.iter().enumerate().fold(into, |into, (at, path)| {
        let mut one = El::new().tag("span");
        if at > 0 {
            one = one.text(separator);
        }
        into.child(one.child(El::new().tag("code").text(path.clone())))
    })
}

impl RenderOnce for UndoTurnDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.undo_turn;
        let id = self.id.clone();
        let kept = window.use_keyed_state((id.clone(), "undo-turn"), cx, |_, _| Kept::default());
        let Kept { expanded, details } = {
            let kept = kept.read(cx);
            Kept {
                expanded: kept.expanded,
                details: kept.details,
            }
        };
        let busy = self.busy;
        let stopped = blocked(self.error.is_some(), self.on_review_edits.is_some());
        let close = self.on_close.clone();
        let mut dialog = Dialog::new(id.clone(), t.title, {
            let close = close.clone();
            // Undoing keeps it open: Escape and a press outside wait.
            move |window, cx| {
                if !busy {
                    close(window, cx);
                }
            }
        })
        .description(t.description)
        .width(460.)
        .holding(busy);
        if let Some(to) = self.return_focus {
            dialog = dialog.return_focus(move |window, cx| to(window, cx));
        }
        let cancel = {
            let close = close.clone();
            Button::new((id.clone(), "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .disabled(busy)
                .on_click(move |_, window, cx| close(window, cx))
                .into_any_element()
        };
        let undo = {
            let on_undo = self.on_undo.clone();
            Button::new((id.clone(), "undo"), t.undo)
                .variant(ButtonVariant::Danger)
                .busy(busy)
                .disabled(stopped)
                .on_click(move |_, window, cx| on_undo(window, cx))
                .into_any_element()
        };

        let long = is_long(&self.prompt);
        let prompt_id: ElementId = (id.clone(), "prompt").into();
        let mut prompt = el(&STYLES, "prompt")
            .tag("blockquote")
            .on(div().id(prompt_id))
            .text(self.prompt.clone());
        prompt = match expanded {
            true => prompt.attr("data-expanded", ""),
            false => prompt.attr("title", self.prompt.clone()),
        };
        let mut selected = el(&STYLES, "selected").child(el(&STYLES, "well").child(prompt));
        if long {
            let (expand, kept) = ((id.clone(), "expand"), kept.clone());
            selected = selected.child(
                el(&STYLES, "expand")
                    .style("display", "inline-flex")
                    .styling(
                        LinkButton::new(expand, if expanded { t.show_less } else { t.show_full })
                            .expanded(expanded)
                            .on_click(move |_, window, cx| {
                                kept.update(cx, |kept, _| kept.expanded = !kept.expanded);
                                window.refresh();
                            }),
                    ),
            );
        }
        let mut dialog = dialog.child(selected);

        if let Some(error) = self.error {
            let files = self.error_files;
            let words: El = match (self.error_kind, files.is_empty()) {
                (Some(kind), false) => {
                    let said = match kind {
                        ErrorKind::Edited => t.newer_edits(()),
                        ErrorKind::Staged => t.staged_edits(()),
                    };
                    let mut title = el(&STYLES, "problemTitle").tag("span");
                    for part in said {
                        title = match part {
                            Part::Words(words) => title.text(words.to_string()),
                            Part::Item(()) => files_in(title, &files, t.file_separator),
                        };
                    }
                    let help = match kind {
                        ErrorKind::Edited => t.keep_edits,
                        ErrorKind::Staged => t.unstage,
                    };
                    El::new()
                        .child(title)
                        .child(el(&STYLES, "problemHelp").tag("span").text(help))
                }
                _ => {
                    let mut words =
                        El::new().child(el(&STYLES, "problemTitle").tag("span").text(error));
                    if !files.is_empty() {
                        words = words.child(files_in(
                            el(&STYLES, "problemHelp").tag("span"),
                            &files,
                            t.file_separator,
                        ));
                    }
                    words
                }
            };
            let mut problem = Problem::new((id.clone(), "problem"), words).banner(true);
            if let Some(review) = self.on_review_edits.clone() {
                problem = problem.action(
                    LinkButton::new((id.clone(), "review"), t.review_edits)
                        .disabled(busy)
                        .on_click(move |_, window, cx| review(window, cx)),
                );
            }
            dialog = dialog.child(problem);
        }

        let trigger = {
            let (trigger_id, label) = ((id.clone(), "stays"), t.what_stays);
            DisclosureTrigger::new(OpenWith(Box::new(move |opening| {
                (
                    lazy(move |_, _| {
                        let mut link =
                            LinkButton::new(trigger_id, label).track_focus(&opening.focus);
                        if let Some(expanded) = opening.expanded {
                            link = link.expanded(expanded);
                        }
                        el(&STYLES, "detailsTrigger")
                            .style("display", "inline-flex")
                            .styling(link)
                    })
                    .into_any_element(),
                    true,
                )
            })))
        };
        let details_id: ElementId = (id.clone(), "details").into();
        let details = el(&STYLES, "details")
            .attr("data-state", if details { "open" } else { "closed" })
            .element(trigger)
            .element(Fold::new().child(el(&STYLES, "fine").tag("p").text(t.stays)))
            .on(div().id((details_id.clone(), "host")))
            .finish(move |host| -> AnyElement {
                Disclosure::new(details_id)
                    .open(details)
                    .on_open_change(move |next, window, cx| {
                        kept.update(cx, |kept, _| kept.details = next);
                        window.refresh();
                    })
                    .child(host)
                    .into_any_element()
            });
        dialog = dialog.child(
            el(&STYLES, "meta")
                .child(El::new().tag("span").text(t.draft))
                .child(details),
        );
        dialog.actions([cancel, undo])
    }
}

#[cfg(test)]
mod tests {
    use super::{blocked, is_long};

    #[test]
    fn a_long_prompt_is_one_of_more_than_a_hundred_and_twenty_characters_or_three_lines() {
        assert!(!is_long("Change the retry limit."));
        assert!(is_long(
            &"Keep the timeout behavior and error messages. ".repeat(8)
        ));
        assert!(is_long(&"x".repeat(121)));
        assert!(!is_long(&"x".repeat(120)));
        assert!(!is_long("a\nb\nc"));
        assert!(is_long("a\nb\nc\nd"));
    }

    #[test]
    fn a_refusal_blocks_undo_only_where_the_edits_can_be_reviewed() {
        // With the way to the edits beside it, undo waits; the host rechecks as it returns.
        assert!(blocked(true, true));
        // A refusal with no way on leaves undo to be pressed again, as the web's does.
        assert!(!blocked(true, false));
        assert!(!blocked(false, true));
    }
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `UndoTurn.test.tsx`, all five. `aria-controls` on the expander is not carried (see the
    //! top of this file), so the case that reads the prompt through it reads the painted words instead.

    use gpui_kit::{IntoElement as _, Role};

    use super::{ErrorKind, UndoTurnDialog};
    use crate::{
        flow_test::{Count, app, keys, named, names, open, press, says},
        part::IntoEl as _,
        you::You,
    };

    #[test]
    fn it_offers_undo_only_when_the_host_supplies_the_action() {
        let mut app = app();
        let undo = Count::default();
        let cx = open(&mut app, {
            let undo = undo.clone();
            move |window, cx| {
                let undo = undo.clone();
                You::new("you")
                    .said("Change the retry limit.")
                    .on_undo(move |_, _| undo.bump())
                    .into_el(window, cx)
                    .into_any_element()
            }
        });
        press(Role::Button, "Undo from here", cx);
        assert_eq!(undo.get(), 1);

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, |window, cx| {
            You::new("you")
                .said("Change the retry limit.")
                .into_el(window, cx)
                .into_any_element()
        });
        assert!(named(Role::Button, "Undo from here", cx).is_none());
    }

    #[test]
    fn it_explains_the_scope_and_waits_for_an_explicit_choice() {
        let mut app = app();
        let (undo, close) = (Count::default(), Count::default());
        let cx = open(&mut app, {
            let (undo, close) = (undo.clone(), close.clone());
            move |_, _| {
                let (undo, close) = (undo.clone(), close.clone());
                UndoTurnDialog::new(
                    "undo",
                    "Change the retry limit.",
                    move |_, _| undo.bump(),
                    move |_, _| close.bump(),
                )
                .into_any_element()
            }
        });
        assert!(named(Role::Dialog, "Undo from here?", cx).is_some());
        assert_eq!(undo.get(), 0);
        press(Role::Button, "Cancel", cx);
        assert_eq!((close.get(), undo.get()), (1, 0));
        press(Role::Button, "Undo from here", cx);
        assert_eq!(undo.get(), 1);
    }

    #[test]
    fn it_keeps_secondary_scope_details_folded_and_lets_the_full_selected_message_be_read() {
        let prompt = "Keep the timeout behavior and error messages. ".repeat(8);
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            UndoTurnDialog::new("undo", prompt.clone(), |_, _| {}, |_, _| {}).into_any_element()
        });
        assert!(!says("Other edits, Git history", cx));
        press(Role::Button, "What stays", cx);
        assert!(says("Other edits, Git history", cx));
        let expand = named(Role::Button, "Show full message", cx).expect("the expander");
        assert_eq!(expand.node.is_expanded(), Some(false));
        press(Role::Button, "Show full message", cx);
        let less = named(Role::Button, "Show less", cx).expect("the expander, open");
        assert_eq!(less.node.is_expanded(), Some(true));
        press(Role::Button, "Show less", cx);
        let more = named(Role::Button, "Show full message", cx).expect("the expander, shut");
        assert_eq!(more.node.is_expanded(), Some(false));
    }

    fn blocks_a_file_conflict(kind: ErrorKind, said: &str) {
        let mut app = app();
        let (undo, review) = (Count::default(), Count::default());
        let cx = open(&mut app, {
            let (undo, review) = (undo.clone(), review.clone());
            move |_, _| {
                let (undo, review) = (undo.clone(), review.clone());
                UndoTurnDialog::new(
                    "undo",
                    "Change retry.ts.",
                    move |_, _| undo.bump(),
                    |_, _| {},
                )
                .error("These files need attention.")
                .error_files(vec!["src/retry.ts".into()])
                .error_kind(kind)
                .on_review_edits(move |_, _| review.bump())
                .into_any_element()
            }
        });
        assert_eq!(names(Role::Alert, cx).len(), 1);
        assert!(says("src/retry.ts", cx));
        assert!(says(said, cx));
        press(Role::Button, "Undo from here", cx);
        assert_eq!(undo.get(), 0);
        press(Role::Button, "Review edits", cx);
        assert_eq!(review.get(), 1);
    }

    #[test]
    fn it_blocks_an_edited_file_conflict_and_opens_its_edits_instead_of_repeating_undo() {
        blocks_a_file_conflict(ErrorKind::Edited, "Keep or move them");
    }

    #[test]
    fn it_blocks_a_staged_file_conflict_and_opens_its_edits_instead_of_repeating_undo() {
        blocks_a_file_conflict(ErrorKind::Staged, "Unstage them");
    }

    #[test]
    fn it_keeps_the_dialog_open_during_undo_and_announces_a_recoverable_refusal() {
        let mut app = app();
        let (undo, close) = (Count::default(), Count::default());
        let cx = open(&mut app, {
            let (undo, close) = (undo.clone(), close.clone());
            move |_, _| {
                let (undo, close) = (undo.clone(), close.clone());
                UndoTurnDialog::new(
                    "undo",
                    "Change the retry limit.",
                    move |_, _| undo.bump(),
                    move |_, _| close.bump(),
                )
                .busy(true)
                .into_any_element()
            }
        });
        press(Role::Button, "Undo from here", cx);
        keys("escape", cx);
        assert_eq!((undo.get(), close.get()), (0, 0));

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, {
            let (undo, close) = (undo.clone(), close.clone());
            move |_, _| {
                let (undo, close) = (undo.clone(), close.clone());
                UndoTurnDialog::new(
                    "undo",
                    "Change the retry limit.",
                    move |_, _| undo.bump(),
                    move |_, _| close.bump(),
                )
                .error("retry.ts changed after this turn. Keep or move those edits before undoing.")
                .into_any_element()
            }
        });
        assert_eq!(names(Role::Alert, cx).len(), 1);
        assert!(says("retry.ts changed", cx));
        press(Role::Button, "Undo from here", cx);
        assert_eq!(undo.get(), 1);
    }
}
