//! The finder, drawn (the renderer's `features/finder/FinderView.tsx`, `OneBox.tsx`, `Parts.tsx` and `SearchNotice.tsx`):
//! the search palette over the window, and, outliving it, the notice of an action that failed. It draws what the model
//! gives ([`Shown`]) and says what the person did as a [`FinderIntent`]; it keeps nothing of its own but the field's text,
//! which the kit's field keeps, and is given again whenever the model's differs.
//!
//! Left out: `morph.ts` and `morph.css`, the box's motion (the box growing open, gliding to each height, the chosen row's
//! name lifting into the field as a chip and carrying into the page; the highlight sliding between rows). The rows are
//! still, as DESIGN.md has them; a key changes the list, and the new list is there at once.
//!
//! Drawn on the kit's `Field`, `Kbd` and `Icon`. The kit's `chrome/Finder` finds tasks alone, with a field of its own,
//! and is not this palette (its sections, scopes, chip and row actions have no place in it): the box, its scrim and its
//! rows are plain GPUI, each marked where the kit's own part takes its place.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::foundations::{Icon, IconName as Glyph};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{Field, Kbd};
use althar_kit_chrome::finder::Layered;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _, px,
};

use super::finder::{End, Fact, FactStyle, Piece, Row, Section, Shown, Status};
use super::model::{IconName, Tone};
use crate::views::style::{self, GAP, colour, theme};

/// What the person did in the box, for the model to hear.
#[derive(Clone, Debug, PartialEq)]
pub enum FinderIntent {
    /// The field's words changed.
    Typed(String),
    /// ↑ ↓ PageUp PageDown: along the rows by this many.
    Move(i32),
    /// Home.
    First,
    /// End.
    Last,
    Enter,
    /// A row pressed.
    Pick(usize),
    /// The pointer moved onto a row.
    Hover(usize),
    /// A press outside the box.
    Close,
    Escape,
    /// Backspace, with the field empty or not.
    Backspace {
        empty: bool,
    },
    /// ←, with the field empty or not.
    Left {
        empty: bool,
    },
    Tab,
    /// →, at the end of the words or not.
    Right {
        at_end: bool,
    },
    /// ⌘K again: the chosen row's actions.
    Actions,
    /// Read again what could not be read (`Try again` of the status).
    ReadAgain,
    /// Rank again, where ranking could not start.
    RankAgain,
    /// `Try again` of a failed action's notice.
    RetryNotice,
    /// `Dismiss` of a failed action's notice.
    DismissNotice,
}

/// What the view tells the model, each intent with the window and app it came in.
pub type On = Rc<dyn Fn(FinderIntent, &mut Window, &mut App)>;

/// What the model gives a view.
pub struct FinderShown<'a> {
    pub shown: &'a Shown,
}

/// The box's width and the room over it, as the renderer's `Box` sets them (`width={660}`).
const WIDTH: f32 = 660.0;
const TOP: f32 = 0.14;
const HEIGHT: f32 = 540.0;

/// The palette, and the notice of a failed action: whichever the model says is there.
pub fn finder(shown: &FinderShown<'_>, on: On) -> AnyElement {
    Finder {
        shown: shown.shown.clone(),
        on,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Finder {
    shown: Shown,
    on: On,
}

fn glyph(icon: IconName) -> Glyph {
    match icon {
        IconName::Work => Glyph::Work,
        IconName::Pr => Glyph::Pr,
        IconName::Issues => Glyph::Issues,
        IconName::Quote => Glyph::Quote,
        IconName::Comment => Glyph::Comment,
        IconName::Arrow => Glyph::Arrow,
        IconName::External => Glyph::External,
        IconName::Copy => Glyph::Copy,
        IconName::Stop => Glyph::Stop,
        IconName::Play => Glyph::Play,
        IconName::Check => Glyph::Check,
        IconName::After => Glyph::After,
        IconName::Folder => Glyph::Folder,
        IconName::Plus => Glyph::Plus,
        IconName::Load => Glyph::Load,
        IconName::Mic => Glyph::Mic,
        IconName::List => Glyph::List,
        IconName::Canvas => Glyph::Canvas,
        IconName::Automation => Glyph::Automation,
        IconName::Gear => Glyph::Gear,
        IconName::File => Glyph::File,
        IconName::Session => Glyph::Session,
        IconName::Agents => Glyph::Agents,
        IconName::Plug => Glyph::Plug,
        IconName::Knowledge => Glyph::Knowledge,
        IconName::Pencil => Glyph::Pencil,
        IconName::Branch => Glyph::Branch,
        IconName::Worker => Glyph::Worker,
        IconName::Bell => Glyph::Bell,
        IconName::Image => Glyph::Image,
        IconName::Down => Glyph::Down,
    }
}

/// The words, the matched ones darker: one text, so it is read and wraps as one.
fn marked(pieces: &[Piece]) -> AnyElement {
    let theme = theme();
    let mut said = String::new();
    let mut marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    for piece in pieces {
        let start = said.len();
        let (text, style) = match piece {
            Piece::Plain(text) => (text, None),
            Piece::Hit(text) => (
                text,
                Some(HighlightStyle {
                    color: Some(colour(theme.t_1)),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..HighlightStyle::default()
                }),
            ),
            Piece::Quoted(text) => (text, Some(HighlightStyle::color(colour(theme.t_2)))),
        };
        said.push_str(text);
        marks.extend(style.map(|style| (start..said.len(), style)));
    }
    StyledText::new(said)
        .with_highlights(marks)
        .into_any_element()
}

fn fact(fact: &Fact) -> AnyElement {
    let theme = theme();
    let ink = match fact.style {
        FactStyle::Who | FactStyle::Project => theme.t_2,
        _ => theme.t_3,
    };
    div()
        .text_color(colour(ink))
        // styles: search.module.css (`.mono`, `.num`) once compiled
        .child(SharedString::from(fact.text.clone()))
        .into_any_element()
}

fn stand(stand: &super::model::Stand) -> AnyElement {
    let theme = theme();
    let ink = match stand.tone {
        Tone::Live => theme.live,
        Tone::Signal => theme.signal,
        Tone::Bad => theme.danger,
        Tone::Quiet => theme.t_3,
    };
    div()
        .text_color(colour(ink))
        .child(SharedString::from(stand.word.clone()))
        .into_any_element()
}

/// One row: its icon, its name with what matched darker, quieter facts, where it stands and its key.
fn row_of(index: usize, row: &Row, on: &On) -> AnyElement {
    let theme = theme();
    let (pressed, hovered) = (on.clone(), on.clone());
    let end = row.end.iter().map(|end| match end {
        End::Key(key) => Kbd::new(SharedString::from(key.clone())).into_any_element(),
        End::More => Kbd::new("→").into_any_element(),
    });
    div()
        .id((SharedString::from("finder-row"), index))
        // The renderer's `.row`, `.row[aria-selected=true]`.
        // styles: search.module.css once compiled
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(row.label.clone()))
        .aria_selected(row.selected)
        .flex()
        .flex_col()
        .px(px(GAP))
        .py(px(GAP / 2.))
        .rounded(px(althar_tokens::R_SM))
        .when(row.selected, |one| one.bg(colour(theme.chosen)))
        // A press opens it; focus stays in the field, which owns the keys.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_mouse_move({
            let selected = row.selected;
            move |_, window, cx| {
                if !selected {
                    hovered(FinderIntent::Hover(index), window, cx);
                }
            }
        })
        .on_click(move |_, window, cx| pressed(FinderIntent::Pick(index), window, cx))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP))
                .child(
                    div()
                        .text_color(colour(if row.danger { theme.danger } else { theme.t_2 }))
                        .child(Icon::new(glyph(row.icon)).size(14.)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(GAP))
                        .flex_grow(1.)
                        .text_size(style::text())
                        .text_color(colour(theme.t_1))
                        .child(marked(&row.title))
                        .children(row.facts.iter().map(fact)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(GAP / 2.))
                        .children(row.stand.as_ref().map(stand))
                        .children(end),
                ),
        )
        .children(row.passage.as_ref().map(|passage| {
            let pieces: Vec<Piece> = passage
                .iter()
                .map(|part| {
                    if part.hit {
                        Piece::Hit(part.text.clone())
                    } else {
                        Piece::Plain(part.text.clone())
                    }
                })
                .collect();
            div()
                .pl(px(GAP * 3.))
                .text_color(colour(theme.t_3))
                .child(marked(&pieces))
        }))
        .observe()
        .into_any_element()
}

fn section_of(section: &Section, first: usize, on: &On) -> AnyElement {
    let theme = theme();
    div()
        .id((SharedString::from("finder-section"), first))
        .role(Role::Group)
        .flex()
        .flex_col()
        .children(section.label.as_ref().map(|label| {
            div()
                .px(px(GAP))
                .py(px(GAP / 2.))
                .text_size(px(11.))
                .text_color(colour(theme.t_3))
                .child(SharedString::from(label.clone()))
        }))
        .children(
            section
                .rows
                .iter()
                .enumerate()
                .map(|(at, row)| row_of(first + at, row, on)),
        )
        .observe()
        .into_any_element()
}

fn status_of(status: &Status, on: &On) -> AnyElement {
    let theme = theme();
    let retry = on.clone();
    div()
        .id("finder-status")
        .role(Role::Status)
        .flex()
        .flex_row()
        .gap(px(GAP))
        .px(px(GAP))
        .py(px(GAP / 2.))
        .text_color(colour(theme.t_3))
        .child(SharedString::from(status.text.clone()))
        .when(status.retry, |one| {
            one.child(
                div()
                    .id("finder-status-retry")
                    .role(Role::Button)
                    .text_color(colour(theme.signal))
                    .child(SharedString::from(
                        words().app.projects.finder_view.try_again,
                    ))
                    .on_click(move |_, window, cx| retry(FinderIntent::ReadAgain, window, cx))
                    .observe(),
            )
        })
        .observe()
        .into_any_element()
}

/// A failed action, over the window, with a way to try it again: it outlives the palette.
// kit: foundations/Problem once ported (the renderer's `.notice`, one.module.css)
fn notice_of(message: &str, on: &On) -> AnyElement {
    let theme = theme();
    let (again, dismiss) = (on.clone(), on.clone());
    let text = &words().app.projects.search_notice;
    div()
        .id("finder-notice")
        .role(Role::Alert)
        .absolute()
        .bottom(px(GAP * 3.))
        .left_0()
        .w_full()
        .flex()
        .justify_center()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP))
                .px(px(GAP * 2.))
                .py(px(GAP))
                .rounded(px(althar_tokens::R_LG))
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line))
                .text_size(style::text())
                .text_color(colour(theme.danger))
                .child(SharedString::from(message.to_owned()))
                .child(
                    div()
                        .id("finder-notice-retry")
                        .role(Role::Button)
                        .text_color(colour(theme.t_1))
                        .child(text.try_again)
                        .on_click(move |_, window, cx| again(FinderIntent::RetryNotice, window, cx))
                        .observe(),
                )
                .child(
                    div()
                        .id("finder-notice-dismiss")
                        .role(Role::Button)
                        .text_color(colour(theme.t_2))
                        .child(text.dismiss)
                        .on_click(move |_, window, cx| {
                            dismiss(FinderIntent::DismissNotice, window, cx)
                        })
                        .observe(),
                ),
        )
        .observe()
        .into_any_element()
}

impl RenderOnce for Finder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = self.shown;
        let on = self.on;
        let viewport = window.viewport_size();
        let notice = shown.notice.as_ref().map(|message| notice_of(message, &on));
        let layer = div()
            .id("finder-layer")
            .relative()
            .w(viewport.width)
            .h(viewport.height);
        if shown.closed {
            return match notice {
                Some(notice) => deferred(
                    anchored()
                        .position(point(px(0.), px(0.)))
                        .child(layer.child(notice)),
                )
                .with_priority(althar_tokens::Z_DIALOG as usize)
                .into_any_element(),
                None => div().into_any_element(),
            };
        }
        let theme = theme();
        let box_id: ElementId = "finder".into();
        let field_id: ElementId = (box_id.clone(), "search").into();
        // The field keeps what is typed; where the model's words differ (a chip took the first character, a row's actions
        // were left), it is given them.
        let line = Field::state(field_id.clone(), window, cx);
        if line.read(cx).value().as_ref() != shown.field.as_str() {
            let value = shown.field.clone();
            line.update(cx, |line, cx| line.set_value(value, window, cx));
        }
        let typed = line.read(cx).value().to_string();
        let focus: Rc<Cell<bool>> = window
            .use_keyed_state((box_id.clone(), "focus"), cx, |_, _| {
                Rc::new(Cell::new(true))
            })
            .read(cx)
            .clone();
        let typing = on.clone();
        let field = Field::new(field_id)
            .combobox()
            .aria_label(shown.placeholder.clone())
            .placeholder(shown.placeholder.clone())
            .focus_when(focus)
            .on_change(move |text, window, cx| {
                typing(FinderIntent::Typed(text.to_string()), window, cx)
            })
            // The kit's field is a box; here it is the bare input of the renderer's `.field`.
            .h(px(22.))
            .px(px(0.))
            .rounded(px(0.))
            .shadow(Vec::new());
        let keys = {
            let (on, empty) = (on.clone(), typed.is_empty());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                let command = (key.modifiers.platform || key.modifiers.control)
                    && key.key.eq_ignore_ascii_case("k");
                if key.modifiers.modified() && !command {
                    return;
                }
                let intent = match key.key.as_str() {
                    _ if command => FinderIntent::Actions,
                    "down" => FinderIntent::Move(1),
                    "up" => FinderIntent::Move(-1),
                    "pagedown" => FinderIntent::Move(8),
                    "pageup" => FinderIntent::Move(-8),
                    "home" => FinderIntent::First,
                    "end" => FinderIntent::Last,
                    "enter" => FinderIntent::Enter,
                    "escape" => FinderIntent::Escape,
                    "tab" => FinderIntent::Tab,
                    // The kit's field doesn't say where its caret is: → counts as at the end of the words.
                    "right" => FinderIntent::Right { at_end: true },
                    // Only with nothing in the field, which has the key's other work to do.
                    "backspace" if empty => FinderIntent::Backspace { empty },
                    "left" if empty => FinderIntent::Left { empty },
                    _ => return,
                };
                on(intent, window, cx);
                window.prevent_default();
                cx.stop_propagation();
                window.refresh();
            }
        };
        let mut first = 0;
        let sections: Vec<AnyElement> = shown
            .sections
            .iter()
            .map(|section| {
                let one = section_of(section, first, &on);
                first += section.rows.len();
                one
            })
            .collect();
        let chip = shown.chip.as_ref().map(|chip| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP / 2.))
                .px(px(GAP))
                .rounded(px(althar_tokens::R_SM))
                .bg(colour(theme.chip))
                .text_color(colour(if chip.asking { theme.signal } else { theme.t_1 }))
                .child(Icon::new(glyph(chip.icon)).size(12.))
                .child(SharedString::from(chip.text.clone()))
        });
        let hint = shown.hint.as_ref().map(|(text, key)| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(GAP / 2.))
                .text_color(colour(theme.t_3))
                .child(SharedString::from(text.clone()))
                .child(Kbd::new(SharedString::from(key.clone())))
        });
        let again = on.clone();
        let ranking = shown.ranking_failed.then(|| {
            div()
                .id("finder-ranking-failed")
                .role(Role::Status)
                .flex()
                .flex_row()
                .gap(px(GAP))
                .px(px(GAP))
                .text_color(colour(theme.t_3))
                .child(words().app.projects.one_box.not_started)
                .child(
                    div()
                        .id("finder-rank-again")
                        .role(Role::Button)
                        .text_color(colour(theme.signal))
                        .child(words().app.projects.one_box.try_again)
                        .on_click(move |_, window, cx| again(FinderIntent::RankAgain, window, cx))
                        .observe(),
                )
                .observe()
        });
        let closing = on.clone();
        let dialog =
            div()
                .id("finder-dialog")
                .role(Role::Dialog)
                .aria_label(shown.label)
                .capture_key_down(keys)
                .flex()
                .flex_col()
                .w(px(WIDTH))
                .max_h(px(HEIGHT))
                // The renderer's `.box`, `.inner`.
                // styles: search.module.css, one.module.css once compiled
                .rounded(px(althar_tokens::R_LG))
                .bg(colour(theme.paper))
                .border_1()
                .border_color(colour(theme.line))
                .text_size(style::text())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(GAP))
                        .px(px(GAP * 2.))
                        .py(px(GAP))
                        .children(chip)
                        .child(div().flex_grow(1.).child(field))
                        .children(hint),
                )
                .child(
                    div()
                        .id("finder-results")
                        .role(Role::ListBox)
                        .aria_label(shown.results_label)
                        .flex()
                        .flex_col()
                        .flex_grow(1.)
                        .overflow_y_scroll()
                        .px(px(GAP / 2.))
                        .pb(px(GAP / 2.))
                        .children(shown.status.as_ref().map(|status| status_of(status, &on)))
                        .children(ranking)
                        .children(shown.quiet.map(|quiet| {
                            div().px(px(GAP)).text_color(colour(theme.t_3)).child(quiet)
                        }))
                        .children(sections)
                        .observe(),
                )
                .observe();
        // The scrim and the box, over the window, at its own origin: a modal.
        // kit: chrome/SearchDialog once ported
        let scrim = div()
            .id("finder-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(colour(theme.scrim))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                closing(FinderIntent::Close, window, cx)
            });
        let layer = layer
            .occlude()
            .child(scrim)
            .child(
                div()
                    .absolute()
                    .top(viewport.height * TOP)
                    .left_0()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(dialog),
            )
            .children(notice);
        let layer = Layered(layer.into_any_element());
        deferred(anchored().position(point(px(0.), px(0.))).child(layer))
            .with_priority(althar_tokens::Z_DIALOG as usize)
            .into_any_element()
    }
}
