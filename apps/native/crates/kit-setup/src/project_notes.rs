//! `setup/ProjectNotes`: what a project's agents are told to keep in mind, as the person reads and tends it: each
//! note as Markdown, when it was kept, and on hover a way to change it where it is or to take it away. Changing one
//! opens it as a field in its place: Return keeps it, Escape leaves it as it was. Where there are none, it says what
//! will be here.
//!
//! `EmptyState` (`setup/EmptyState`) is the other half of the area's to port: [`empty`] stands in for it, drawn on
//! its own module as it renders, until it lands.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    fonts::Family,
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, FieldError, Heading, HeadingLevel, IconButton,
        IconButtonSize,
    },
};
use althar_kit_reads::markdown::Markdown;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, TextRun, Window,
    black, canvas, div, font, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// What a press does.
type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// The gap between the list's columns, and under each card.
const GAP: f32 = 12.;

static STYLES: Module = Module::new("setup/ProjectNotes/ProjectNotes.module.css");
static EMPTY: Module = Module::new("setup/EmptyState/EmptyState.module.css");

/// A note kept for a project.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct KeptNote {
    pub id: SharedString,
    pub body: SharedString,
    /// When it was kept, and by whom, as the person reads it.
    #[serde(default)]
    pub kept: Option<SharedString>,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectNotesProps {
    pub notes: Vec<KeptNote>,
    /// The most a note may hold, in characters.
    pub limit: Option<usize>,
    /// Why the last change didn't hold.
    pub error: Option<SharedString>,
    pub heading_level: Option<u8>,
}

/// How tall the editor's field is for `words` in a box `width` wide, as the web's `scrollHeight + 2`: its lines
/// wrapped, two at least, in the field's line and padding.
fn field_height(words: &str, width: f32, window: &mut Window) -> f32 {
    let size = px(FIELD_FONT);
    let run = TextRun {
        len: words.len(),
        font: font(Family::Sans.name()),
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let lines = window
        .text_system()
        .shape_text(words.to_owned().into(), size, &[run], Some(px(width)), None)
        .map_or(0, |lines| {
            lines
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum()
        });
    (lines.max(2) as f32 * FIELD_FONT * 1.5 + FIELD_PAD).round() + 2.
}

/// How near the limit a note is before it says how much is left.
const NEAR: i64 = 40;
/// `.field`'s type and, over and under its lines, its padding.
const FIELD_FONT: f32 = 13.5;
const FIELD_PAD: f32 = 14.;
/// What a card and its field's padding and border take off a column's width, and leave to the words.
const FIELD_SIDES: f32 = 50.;

/// A note as it is kept: the room round it cut, and each run of room inside it one space.
pub fn said(draft: &str) -> String {
    draft.split_whitespace().collect::<Vec<_>>().join(" ")
}

type Edited = Rc<dyn Fn(&SharedString, &SharedString, &mut Window, &mut App)>;
type Named = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// A project's notes, read and tended.
#[derive(IntoElement)]
pub struct ProjectNotes {
    id: ElementId,
    props: ProjectNotesProps,
    on_edit: Option<Edited>,
    /// What the person said of notes that didn't hold, by id.
    unsent: Vec<(SharedString, SharedString)>,
    on_put_back: Option<Named>,
    on_remove: Option<Named>,
    style: StyleRefinement,
}

impl ProjectNotes {
    pub fn new(id: impl Into<ElementId>, props: ProjectNotesProps) -> ProjectNotes {
        ProjectNotes {
            id: id.into(),
            props,
            on_edit: None,
            unsent: Vec::new(),
            on_put_back: None,
            on_remove: None,
            style: StyleRefinement::default(),
        }
    }

    /// Changes a note's words; without it, a note is only read or taken away.
    pub fn on_edit(
        mut self,
        on: impl Fn(&SharedString, &SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectNotes {
        self.on_edit = Some(Rc::new(on));
        self
    }

    pub fn on_remove(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectNotes {
        self.on_remove = Some(Rc::new(on));
        self
    }
}

impl ProjectNotes {
    /// What the person said of notes that didn't hold, by id: each is open to change, on those words, until it is said
    /// again or put back.
    pub fn unsent(
        mut self,
        said: impl IntoIterator<Item = (SharedString, SharedString)>,
    ) -> ProjectNotes {
        self.unsent = said.into_iter().collect();
        self
    }

    /// One open to change is put back as it was.
    pub fn on_put_back(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectNotes {
        self.on_put_back = Some(Rc::new(on));
        self
    }
}

impl Styled for ProjectNotes {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

/// The heading rank a number names.
fn level_of(rank: Option<u8>) -> HeadingLevel {
    match rank {
        Some(1) => HeadingLevel::H1,
        Some(2) => HeadingLevel::H2,
        Some(4) => HeadingLevel::H4,
        Some(5) => HeadingLevel::H5,
        Some(6) => HeadingLevel::H6,
        _ => HeadingLevel::H3,
    }
}

/// `EmptyState`, as a card: a mark, what will be here and how it gets here. A stand-in (the module's doc).
fn empty(
    id: &ElementId,
    icon: IconName,
    title: &'static str,
    line: &'static str,
    level: HeadingLevel,
    focus: &FocusHandle,
) -> AnyElement {
    el(&EMPTY, "empty card")
        .tag("section")
        .on(div()
            .id(sub(id, "none"))
            .role(Role::Region)
            .aria_label(title)
            .track_focus(focus))
        .observed()
        .child(
            el(&EMPTY, "glyph")
                .tag("span")
                .glyph(Icon::new(icon).size(17.)),
        )
        .child(
            el(&EMPTY, "words")
                .child(el(&EMPTY, "title").styling(Heading::new(
                    sub(id, "none-title"),
                    level,
                    title,
                )))
                .child(el(&EMPTY, "line").tag("p").text(line)),
        )
        .into_any_element()
}

/// Where focus goes once the notes are next drawn: to the × that took a removed note's place (or to what says
/// there are none), or back to the pencil of the note that was being changed.
#[derive(Clone, PartialEq, Eq)]
enum Refocus {
    Removed(usize),
    Edited(SharedString),
}

/// The notes being changed, and where focus goes as one is done.
#[derive(Default)]
struct Editing {
    open: Vec<Open>,
    /// How many were ever opened: each has a field of its own, which begins with its words alone.
    opened: usize,
    refocus: Option<Refocus>,
}

/// What a note being changed keeps while its field is open.
struct Open {
    note: SharedString,
    draft: SharedString,
    /// The field takes the focus as it is first drawn.
    asked: bool,
    /// Which opening it is.
    nth: usize,
}

impl Editing {
    fn opens(&mut self, note: SharedString, draft: SharedString) {
        self.opened += 1;
        self.open.push(Open {
            note,
            draft,
            asked: false,
            nth: self.opened,
        });
    }

    fn of(&self, note: &SharedString) -> Option<&Open> {
        self.open.iter().find(|open| open.note == *note)
    }
}

/// How many columns of at least 280px, 12px apart, a list this wide holds.
fn columns_in(width: f32) -> usize {
    (((width + GAP) / (280. + GAP)).floor() as usize).max(1)
}

impl RenderOnce for ProjectNotes {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.project_notes;
        let id = self.id;
        let props = self.props;
        let editing =
            window.use_keyed_state((id.clone(), "editing"), cx, |_, _| Editing::default());
        // What didn't hold is open again on its words, but for a note the person has open already.
        let unsent = self.unsent;
        editing.update(cx, |editing, _| {
            for (note, words) in &unsent {
                if editing.of(note).is_none() {
                    editing.opens(note.clone(), words.clone());
                }
            }
        });
        let (on_edit, on_put_back, on_remove) = (self.on_edit, self.on_put_back, self.on_remove);
        let limit = props.limit;
        let none_focus = focus_handle(&sub(&id, "none"), window, cx);
        let removes: Vec<FocusHandle> = props
            .notes
            .iter()
            .map(|note| focus_handle(&sub(&id, format!("remove-{}", note.id)), window, cx))
            .collect();
        let edits: Vec<FocusHandle> = props
            .notes
            .iter()
            .map(|note| focus_handle(&sub(&id, format!("edit-{}", note.id)), window, cx))
            .collect();
        if let Some(refocus) = editing.update(cx, |editing, _| editing.refocus.take()) {
            let to = match refocus {
                Refocus::Removed(at) => removes
                    .get(at.min(removes.len().saturating_sub(1)))
                    .unwrap_or(&none_focus),
                Refocus::Edited(note) => props
                    .notes
                    .iter()
                    .position(|one| one.id == note)
                    .and_then(|at| edits.get(at))
                    .unwrap_or(&none_focus),
            };
            to.focus(window, cx);
        }

        let body: AnyElement = if props.notes.is_empty() {
            empty(
                &id,
                IconName::Quote,
                t.none,
                t.none_line,
                level_of(props.heading_level),
                &none_focus,
            )
        } else {
            // How wide a card is, as last drawn: a field's height waits on it.
            let across = window
                .use_keyed_state((id.clone(), "across"), cx, |_, _| {
                    Rc::<Cell<Option<f32>>>::default()
                })
                .read(cx)
                .clone();
            let width = across.get().map(|width| {
                let count = columns_in(width);
                (width - GAP * (count - 1) as f32) / count as f32
            });
            let rows: Vec<El> = props
                .notes
                .iter()
                .enumerate()
                .map(|(index, note)| {
                    let row = el(&STYLES, "note")
                        .tag("li")
                        .on(div()
                            .id(sub(&id, format!("note-{}", note.id)))
                            .role(Role::ListItem))
                        .observed();
                    let note_id = sub(&id, format!("of-{}", note.id));
                    let open = (editing.read(cx).of(&note.id))
                        .map(|open| (open.draft.clone(), open.asked, open.nth));
                    let given = (unsent.iter())
                        .find(|(id, _)| *id == note.id)
                        .map(|(_, words)| words.clone());
                    match (&on_edit, open) {
                        (Some(on_edit), Some((draft, asked, nth))) => {
                            let kept = said(&draft);
                            let left =
                                limit.map(|limit| limit as i64 - kept.chars().count() as i64);
                            let focus = Rc::new(Cell::new(false));
                            if !asked {
                                editing.update(cx, |editing, _| {
                                    for open in &mut editing.open {
                                        open.asked |= open.note == note.id;
                                    }
                                });
                                // One given back came by itself: it takes focus only where nothing else has it, or its
                                // own pencil does, which it is in place of.
                                let idle = window.focused(cx).is_none_or(|at| at == edits[index]);
                                focus.set(given.is_none() || idle);
                            }
                            let done = {
                                let (editing, of) = (editing.clone(), note.id.clone());
                                Rc::new(move |window: &mut Window, cx: &mut App| {
                                    editing.update(cx, |editing, _| {
                                        editing.open.retain(|open| open.note != of);
                                        editing.refocus = Some(Refocus::Edited(of.clone()));
                                    });
                                    window.refresh();
                                })
                            };
                            let save: Do = {
                                let (editing, on_edit, done) =
                                    (editing.clone(), on_edit.clone(), done.clone());
                                let (was, of) = (note.body.clone(), note.id.clone());
                                let again = given.is_some();
                                Rc::new(move |window, cx| {
                                    let kept = (editing.read(cx).of(&of))
                                        .map(|open| said(&open.draft))
                                        .unwrap_or_default();
                                    if kept.is_empty() {
                                        return;
                                    }
                                    if again || kept != *was {
                                        on_edit(&of, &kept.into(), window, cx);
                                    }
                                    done(window, cx);
                                })
                            };
                            let (typed, entered) = (editing.clone(), save.clone());
                            let of = note.id.clone();
                            let mut field =
                                Field::area(sub(&note_id, format!("field-{nth}"))).fixed();
                            if let Some(limit) = limit {
                                field = field.max_length(limit);
                            }
                            let field = field
                                .aria_label(t.field)
                                .rows(2)
                                .default_value(given.unwrap_or(note.body.clone()).to_string())
                                .focus_when(focus)
                                .on_change(move |value, window, cx| {
                                    // Return keeps the note: the area takes it as a new line before any key
                                    // listener hears it, so the line it makes is what says so.
                                    let returned = value.contains('\n');
                                    let value: SharedString = match returned {
                                        true => value.replace('\n', "").into(),
                                        false => value.clone(),
                                    };
                                    typed.update(cx, |editing, _| {
                                        for open in &mut editing.open {
                                            if open.note == of {
                                                open.draft = value.clone();
                                            }
                                        }
                                    });
                                    if returned {
                                        entered(window, cx);
                                    }
                                    window.refresh();
                                });
                            let tall = field_height(
                                &draft,
                                width.map_or(302., |width| width - FIELD_SIDES),
                                window,
                            );
                            let put_back: Do = {
                                let (on_put_back, of) = (on_put_back.clone(), note.id.clone());
                                Rc::new(move |window, cx| {
                                    if let Some(on_put_back) = &on_put_back {
                                        on_put_back(&of, window, cx);
                                    }
                                    done(window, cx);
                                })
                            };
                            let escape = put_back.clone();
                            let (cancel, keep) = (put_back, save);
                            row.child(
                                el(&STYLES, "editor")
                                    // Escape leaves it as it was.
                                    .on_div(div().on_key_down(move |event, window, cx| {
                                        if event.keystroke.key == "escape" {
                                            cx.stop_propagation();
                                            escape(window, cx);
                                        }
                                    }))
                                    .child(
                                        el(&STYLES, "field")
                                            .style("height", format!("{tall}px"))
                                            .styling(field),
                                    )
                                    .child(
                                        el(&STYLES, "editorFoot")
                                            .when_some(
                                                left.filter(|left| *left <= NEAR),
                                                |foot, left| {
                                                    foot.child(
                                                        el(&STYLES, "left")
                                                            .tag("span")
                                                            .text(t.left(left.max(0) as f64)),
                                                    )
                                                },
                                            )
                                            .child(
                                                el(&STYLES, "buttons")
                                                    .tag("span")
                                                    .element(
                                                        Button::new(
                                                            sub(&note_id, "cancel"),
                                                            t.cancel,
                                                        )
                                                        .size(ButtonSize::Small)
                                                        .variant(ButtonVariant::Quiet)
                                                        .on_click(move |_, window, cx| {
                                                            cancel(window, cx)
                                                        }),
                                                    )
                                                    .element(
                                                        Button::new(sub(&note_id, "save"), t.save)
                                                            .size(ButtonSize::Small)
                                                            .variant(ButtonVariant::Ink)
                                                            .disabled(kept.is_empty())
                                                            .on_click(move |_, window, cx| {
                                                                keep(window, cx)
                                                            }),
                                                    ),
                                            ),
                                    ),
                            )
                        }
                        _ => {
                            let actions = el(&STYLES, "actions")
                                .tag("span")
                                .when(on_edit.is_some(), |actions| {
                                    let (editing, of, body) =
                                        (editing.clone(), note.id.clone(), note.body.clone());
                                    let given: Vec<SharedString> =
                                        unsent.iter().map(|(note, _)| note.clone()).collect();
                                    actions.element(
                                        IconButton::new(
                                            sub(&note_id, "edit"),
                                            IconName::Pencil,
                                            t.edit(&note.body),
                                        )
                                        .size(IconButtonSize::Small)
                                        .track_focus(&edits[index])
                                        .on_click(
                                            move |_, window, cx| {
                                                editing.update(cx, |editing, _| {
                                                    // One at a time, but for those given back.
                                                    editing
                                                        .open
                                                        .retain(|open| given.contains(&open.note));
                                                    editing.opens(of.clone(), body.clone());
                                                    editing.refocus = None;
                                                });
                                                window.refresh();
                                            },
                                        ),
                                    )
                                })
                                .element({
                                    let (on_remove, of) = (on_remove.clone(), note.id.clone());
                                    let editing = editing.clone();
                                    IconButton::new(
                                        sub(&note_id, "remove"),
                                        IconName::Close,
                                        t.remove(&note.body),
                                    )
                                    .size(IconButtonSize::Small)
                                    .track_focus(&removes[index])
                                    .on_click(
                                        move |_, window, cx| {
                                            editing.update(cx, |editing, _| {
                                                editing.refocus = Some(Refocus::Removed(index))
                                            });
                                            if let Some(on_remove) = &on_remove {
                                                on_remove(&of, window, cx);
                                            }
                                            window.refresh();
                                        },
                                    )
                                });
                            row.child(
                                el(&STYLES, "body").holding().styling(Markdown::new(
                                    sub(&note_id, "body"),
                                    note.body.clone(),
                                )),
                            )
                            .child(
                                el(&STYLES, "foot")
                                    .when_some(note.kept.clone(), |foot, kept| {
                                        foot.child(el(&STYLES, "kept").tag("p").text(kept))
                                    })
                                    .child(actions),
                            )
                        }
                    }
                })
                .collect();
            el(&STYLES, "list")
                .tag("ul")
                .on(div().id(sub(&id, "list")).role(Role::List))
                .observed()
                .style("position", "relative")
                .children(rows)
                .element({
                    canvas(
                        move |bounds, window, _| {
                            let width = f32::from(bounds.size.width);
                            if across.replace(Some(width)) != Some(width) {
                                window.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0()
                })
                .into_any_element()
        };
        el(&STYLES, "notes")
            .on(div().id(id.clone()))
            .refine(&self.style)
            .element(body)
            .when_some(props.error, |notes, error| {
                notes.element(FieldError::new(sub(&id, "error"), error))
            })
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement as _, Role, TestAppContext, VisualTestContext};

    use super::{KeptNote, ProjectNotes, ProjectNotesProps, said};
    use crate::harness::{app, click, frame, keys, nodes, open};

    const DRAFTS: &str = "Issue drafts need an approval card, on every tracker.";
    const SETUP: &str = "Dependency setup runs outside the sandbox.";

    fn note(id: &str, body: &str) -> KeptNote {
        KeptNote {
            id: id.to_owned().into(),
            body: body.to_owned().into(),
            kept: None,
        }
    }

    type Log = Rc<RefCell<Vec<(String, String)>>>;

    #[test]
    fn what_did_not_hold_is_open_again_until_it_is_said_or_put_back() {
        let (edited, put_back) = (Log::default(), Rc::new(RefCell::new(Vec::new())));
        let unsent = Rc::new(RefCell::new(vec![
            ("note_1".into(), "Drafts, on Jira too.".into()),
            ("note_2".into(), "Setup is sandboxed.".into()),
        ]));
        let mut app = app();
        let cx = open(&mut app, {
            let (edited, put_back) = (edited.clone(), put_back.clone());
            move |_, _| {
                let (edited, put_back) = (edited.clone(), put_back.clone());
                let (said, let_go) = (unsent.clone(), unsent.clone());
                let props = ProjectNotesProps {
                    notes: vec![note("note_1", DRAFTS), note("note_2", SETUP)],
                    limit: Some(80),
                    ..ProjectNotesProps::default()
                };
                ProjectNotes::new("notes", props)
                    .unsent(unsent.borrow().clone())
                    .on_edit(move |id, body, _, _| {
                        said.borrow_mut().retain(|(note, _)| note != id);
                        edited.borrow_mut().push((id.to_string(), body.to_string()));
                    })
                    .on_put_back(move |id, _, _| {
                        let_go.borrow_mut().retain(|(note, _)| note != id);
                        put_back.borrow_mut().push(id.to_string());
                    })
                    .into_any_element()
            }
        });
        assert_eq!(fields(cx).len(), 2);
        press(cx, "Save");
        assert_eq!(
            *edited.borrow(),
            [("note_1".to_owned(), "Drafts, on Jira too.".to_owned())]
        );
        assert_eq!(fields(cx).len(), 1);
        press(cx, "Cancel");
        assert_eq!(*put_back.borrow(), ["note_2"]);
        assert!(fields(cx).is_empty());
    }

    /// Refused before a frame was drawn without its field, a note opens on its words alone, and Return says them again.
    #[test]
    fn one_refused_at_once_opens_on_what_was_said_without_its_return() {
        let (edited, unsent) = (Log::default(), Rc::new(RefCell::new(Vec::new())));
        let mut app = app();
        let cx = open(&mut app, {
            let edited = edited.clone();
            move |_, _| {
                let (edited, refused) = (edited.clone(), unsent.clone());
                let props = ProjectNotesProps {
                    notes: vec![note("note_1", DRAFTS)],
                    limit: Some(80),
                    ..ProjectNotesProps::default()
                };
                ProjectNotes::new("notes", props)
                    .unsent(unsent.borrow().clone())
                    .on_edit(move |id, body, _, _| {
                        *refused.borrow_mut() = vec![(id.clone(), body.clone())];
                        edited.borrow_mut().push((id.to_string(), body.to_string()));
                    })
                    .into_any_element()
            }
        });
        press(cx, "Edit “Issue drafts");
        // Said twice: each is refused, and the note is open again on the words alone.
        for nth in 1..=2 {
            keys("end", cx);
            keys("backspace", cx);
            keys("enter", cx);
            frame(cx);
            frame(cx);
            let words = &DRAFTS[..DRAFTS.len() - nth];
            assert_eq!(edited.borrow().len(), nth);
            assert_eq!(edited.borrow()[nth - 1].1, words);
            assert_eq!(fields(cx).remove(0).node.value().as_deref(), Some(words));
        }
    }

    /// The notes kept by what holds them, as the web's `Kept` keeps them: one changed or taken out is so when next
    /// drawn. A test app whose fields take keys.
    fn kept<'a>(
        app: &'a mut TestAppContext,
        removed: &Log,
        edited: &Log,
    ) -> &'a mut VisualTestContext {
        let notes = Rc::new(RefCell::new(vec![
            note("note_1", DRAFTS),
            note("note_2", SETUP),
        ]));
        let (removed, edited) = (removed.clone(), edited.clone());
        open(app, move |_, _| {
            let (removed, edited) = (removed.clone(), edited.clone());
            let (changing, taking) = (notes.clone(), notes.clone());
            let props = ProjectNotesProps {
                notes: notes.borrow().clone(),
                limit: Some(80),
                ..ProjectNotesProps::default()
            };
            ProjectNotes::new("notes", props)
                .on_edit(move |id, body, _, _| {
                    for note in changing.borrow_mut().iter_mut() {
                        if note.id == *id {
                            note.body = body.clone();
                        }
                    }
                    edited.borrow_mut().push((id.to_string(), body.to_string()));
                })
                .on_remove(move |id, _, _| {
                    taking.borrow_mut().retain(|note| note.id != *id);
                    removed.borrow_mut().push((id.to_string(), String::new()));
                })
                .into_any_element()
        })
    }

    fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn button(cx: &mut VisualTestContext, name: &str) -> Node {
        of_role(cx, Role::Button)
            .into_iter()
            .find(|node| node.node.label().is_some_and(|said| said.starts_with(name)))
            .unwrap_or_else(|| panic!("no button whose name starts {name:?}"))
    }

    /// The fields open, by their role: a note's is an area.
    fn fields(cx: &mut VisualTestContext) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| matches!(node.node.role(), Role::TextInput | Role::MultilineTextInput))
            .collect()
    }

    fn press(cx: &mut VisualTestContext, name: &str) {
        let at = button(cx, name).bounds.center();
        click(at, cx);
        // What it opens, and where the focus goes after it, is so as it is next drawn.
        frame(cx);
        frame(cx);
    }

    fn painted(cx: &mut VisualTestContext) -> String {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
    }

    #[test]
    fn a_note_is_kept_with_its_room_cut() {
        assert_eq!(
            said("  Refunds   share\nthe budget. "),
            "Refunds share the budget."
        );
        assert_eq!(said("   "), "");
    }

    #[test]
    fn take_one_out_by_its_x_and_give_focus_to_the_next_then_to_what_says_none_is_left() {
        let removed = Log::default();
        let mut app = app();
        let cx = kept(&mut app, &removed, &Default::default());
        press(cx, &format!("Remove “{DRAFTS}”"));
        assert_eq!(removed.borrow().len(), 1);
        assert_eq!(removed.borrow()[0].0, "note_1");
        // The next note's × has the focus: Return, let go, presses it.
        assert!(button(cx, &format!("Remove “{SETUP}”")).visible);
        keys("enter", cx);
        frame(cx);
        frame(cx);
        assert_eq!(removed.borrow().len(), 2);
        assert_eq!(removed.borrow()[1].0, "note_2");
        assert!(of_role(cx, Role::List).is_empty());
        let none = of_role(cx, Role::Region);
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].node.label(), Some("No notes yet"));
        assert!(cx.update(|window, cx| window.focused(cx).is_some()));
    }

    #[test]
    fn say_one_in_other_words_where_it_is_enter_keeps_them_on_one_line_escape_puts_them_back_and_focus_goes_back_to_its_pencil()
     {
        let edited = Log::default();
        let mut app = app();
        let cx = kept(&mut app, &Default::default(), &edited);
        press(cx, &format!("Edit “{SETUP}”"));
        let field = fields(cx);
        assert_eq!(field.len(), 1);
        assert_eq!(field[0].node.label(), Some("Note"));
        // The field has the focus: what is typed goes in it, after what it held.
        keys("down down down end backspace", cx);
        cx.simulate_input(",   always. ");
        frame(cx);
        keys("enter", cx);
        frame(cx);
        frame(cx);
        assert_eq!(
            *edited.borrow(),
            [(
                "note_2".to_owned(),
                "Dependency setup runs outside the sandbox, always.".to_owned()
            )]
        );
        // The focus is back on its pencil: Return, let go, opens it again, and Escape shuts it.
        assert!(fields(cx).is_empty());
        assert!(
            button(
                cx,
                "Edit “Dependency setup runs outside the sandbox, always.”"
            )
            .visible
        );
        keys("enter", cx);
        frame(cx);
        assert_eq!(fields(cx).len(), 1);
        keys("escape", cx);
        frame(cx);
        // Escape puts back what was typed; the same words again change nothing.
        press(cx, "Edit “Issue drafts");
        cx.simulate_input("Gone.");
        frame(cx);
        keys("escape", cx);
        frame(cx);
        assert!(fields(cx).is_empty());
        assert!(painted(cx).contains(DRAFTS));
        press(cx, "Edit “Issue drafts");
        keys("enter", cx);
        frame(cx);
        assert_eq!(edited.borrow().len(), 1);
    }

    /// The web tests' one note, being said in other words.
    fn editing<'a>(
        app: &'a mut TestAppContext,
        limit: Option<usize>,
        edited: &Log,
    ) -> &'a mut VisualTestContext {
        let edited = edited.clone();
        let cx = open(app, move |_, _| {
            let edited = edited.clone();
            let props = ProjectNotesProps {
                notes: vec![note("note_1", SETUP)],
                limit,
                ..ProjectNotesProps::default()
            };
            ProjectNotes::new("notes", props)
                .on_edit(move |id, body, _, _| {
                    edited.borrow_mut().push((id.to_string(), body.to_string()))
                })
                .on_remove(|_, _, _| {})
                .into_any_element()
        });
        press(cx, &format!("Edit “{SETUP}”"));
        cx
    }

    /// What the open field holds, emptied and typed over.
    fn over(cx: &mut VisualTestContext, words: &str) {
        keys("ctrl-a backspace", cx);
        cx.simulate_input(words);
        frame(cx);
        frame(cx);
    }

    #[test]
    fn takes_any_length_without_a_limit_and_says_nothing_of_what_is_left() {
        let mut app = app();
        let cx = editing(&mut app, None, &Log::default());
        let long = "a".repeat(600);
        over(cx, &long);
        assert_eq!(fields(cx)[0].node.value(), Some(long.as_str()));
        assert!(!painted(cx).contains("left"));
    }

    #[test]
    fn keeps_nothing_when_enter_is_pressed_on_an_emptied_field_and_stays_open() {
        let edited = Log::default();
        let mut app = app();
        let cx = editing(&mut app, None, &edited);
        over(cx, "   ");
        keys("enter", cx);
        frame(cx);
        assert!(edited.borrow().is_empty());
        assert_eq!(fields(cx).len(), 1);
    }

    #[test]
    fn says_when_one_character_is_left() {
        let mut app = app();
        let cx = editing(&mut app, Some(SETUP.chars().count() + 1), &Log::default());
        assert!(painted(cx).contains("1 character left"));
    }

    #[test]
    fn sets_code_in_a_note_as_code() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let props = ProjectNotesProps {
                notes: vec![note("n", "Run `bun install` outside the sandbox.")],
                ..ProjectNotesProps::default()
            };
            ProjectNotes::new("notes", props)
                .on_remove(|_, _, _| {})
                .into_any_element()
        });
        let said = painted(cx);
        assert!(said.contains("bun install"), "{said}");
        assert!(!said.contains('`'), "{said}");
    }
}
