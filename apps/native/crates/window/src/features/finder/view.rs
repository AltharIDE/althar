//! The finder, drawn (the renderer's `features/finder/FinderView.tsx`, `OneBox.tsx`, `Parts.tsx` and `SearchNotice.tsx`):
//! the search palette over the window, and, outliving it, the notice of an action that failed. It draws what the model
//! gives ([`Shown`]) and says what the person did as a [`FinderIntent`]; it keeps nothing of its own but the field's text,
//! which the kit's field keeps, and is given again whenever the model's differs.
//!
//! Left out: `morph.ts` and `morph.css`, the box's motion (the box growing open, gliding to each height, the chosen row's
//! name lifting into the field as a chip and carrying into the page; the highlight sliding between rows). The rows are
//! still, as DESIGN.md has them; a key changes the list, and the new list is there at once.
//!
//! Drawn on the kit's `Field`, `Kbd`, `Button` and `Icon`, by the renderer's own modules (`one.module.css` over
//! `search.module.css`). The kit's `chrome/Finder` finds tasks alone, with a field of its own, and is not this palette.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName as Glyph};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, Field, Kbd, Tabbing as _};
use althar_kit::theme::{ActiveTheme as _, colour};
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
use crate::styles;

static ONE: Module = styles::module("renderer/features/finder/one.module.css");
static PARTS: Module = styles::module("renderer/features/finder/search.module.css");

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
const TOP: f32 = 0.12;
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
fn marked(pieces: &[Piece], cx: &App) -> StyledText {
    let theme = cx.theme().tokens;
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
    StyledText::new(said).with_highlights(marks)
}

fn fact(fact: &Fact) -> El {
    let one = el(
        &PARTS,
        match fact.style {
            FactStyle::Who => "who",
            FactStyle::Project => "project",
            FactStyle::Mono => "mono",
            FactStyle::Num => "num",
            FactStyle::Plain => return El::new().tag("span").text(fact.text.clone()),
        },
    );
    one.tag("span").text(fact.text.clone())
}

fn stand(stand: &super::model::Stand) -> El {
    let state = el(&PARTS, "state").tag("span");
    let state = match stand.tone {
        Tone::Live => state.class(&PARTS, "live"),
        Tone::Signal => state.class(&PARTS, "signal"),
        Tone::Bad => state.class(&PARTS, "bad"),
        Tone::Quiet => state,
    };
    state.text(stand.word.clone())
}

/// One row: its icon, its name with what matched darker, quieter facts, where it stands and its key.
fn row_of(index: usize, row: &Row, on: &On, cx: &App) -> El {
    let (pressed, hovered, selected) = (on.clone(), on.clone(), row.selected);
    let end = row.end.iter().map(|end| match end {
        End::Key(key) => El::new().element(Kbd::new(SharedString::from(key.clone()))),
        // Said on the chosen row, its room kept on every one.
        End::More => el(&ONE, "more")
            .tag("span")
            .style("opacity", if selected { "1" } else { "0" })
            .element(Kbd::new("→")),
    });
    let passage = row.passage.as_ref().map(|passage| {
        let pieces: Vec<Piece> = (passage.iter())
            .map(|part| match part.hit {
                true => Piece::Hit(part.text.clone()),
                false => Piece::Plain(part.text.clone()),
            })
            .collect();
        el(&PARTS, "passage")
            .tag("span")
            .element(marked(&pieces, cx))
    });
    el(&PARTS, "row")
        .attr("role", "option")
        .attr("aria-selected", if selected { "true" } else { "false" })
        .when(row.danger, |one| one.class(&PARTS, "danger"))
        .when(row.top, |one| one.class(&ONE, "top"))
        // `.box [role='option']`; the one highlight under the chosen row is its own ground here, as nothing slides.
        .style("min-height", if row.top { "44px" } else { "38px" })
        .style("padding", "7px 12px")
        .style(
            "background",
            if selected {
                "var(--hover-paper)"
            } else {
                "transparent"
            },
        )
        .on(div()
            .id((SharedString::from("finder-row"), index))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(row.label.clone()))
            .aria_selected(selected)
            // A press opens it; focus stays in the field, which owns the keys.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_move(move |_, window, cx| {
                if !selected {
                    hovered(FinderIntent::Hover(index), window, cx);
                }
            })
            .on_click(move |_, window, cx| pressed(FinderIntent::Pick(index), window, cx)))
        .observed()
        .child(
            el(&PARTS, "icon")
                .tag("span")
                .element(Icon::new(glyph(row.icon)).size(14.)),
        )
        .child(
            el(&PARTS, "main")
                .tag("span")
                .child(
                    el(&PARTS, "title")
                        .tag("span")
                        .when(row.top, |title| {
                            title.style("font-size", "14px").style("font-weight", "500")
                        })
                        .element(marked(&row.title, cx)),
                )
                .child(
                    el(&PARTS, "facts")
                        .tag("span")
                        .children(row.facts.iter().map(fact)),
                ),
        )
        .child(
            el(&PARTS, "end")
                .tag("span")
                .children(row.stand.as_ref().map(stand))
                .children(end),
        )
        .children(passage)
}

fn section_of(section: &Section, first: usize, on: &On, cx: &App) -> El {
    El::new()
        .on(div()
            .id((SharedString::from("finder-section"), first))
            .role(Role::Group))
        .observed()
        .children(section.label.as_ref().map(|label| {
            // `.box [data-label]`, the first of its group (`.label:first-child`).
            el(&PARTS, "label")
                .attr("aria-hidden", "true")
                .style("padding", "6px 12px 6px")
                .style("font", "500 12px/1 var(--font)")
                .style("letter-spacing", "0")
                .style("text-transform", "none")
                .text(label.clone())
        }))
        .children(
            (section.rows.iter().enumerate()).map(|(at, row)| row_of(first + at, row, on, cx)),
        )
}

/// Words, and what does it again.
fn said(
    id: &'static str,
    words: String,
    again: Option<(&'static str, FinderIntent)>,
    on: &On,
) -> El {
    el(&ONE, "quiet")
        .on(div().id(id).role(Role::Status))
        .observed()
        .style("display", "flex")
        .style("align-items", "center")
        .style("gap", "8px")
        .text(words)
        .children(again.map(|(label, intent)| {
            let on = on.clone();
            El::new().element(
                Button::new((id, 0usize), label)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| on(intent.clone(), window, cx)),
            )
        }))
}

fn status_of(status: &Status, on: &On) -> El {
    let again = words().app.projects.finder_view.try_again;
    let again = (status.retry).then_some((again, FinderIntent::ReadAgain));
    said("finder-status", status.text.clone(), again, on)
}

/// A failed action, over the window, with a way to try it again: it outlives the palette.
fn notice_of(message: &str, on: &On) -> El {
    let text = &words().app.projects.search_notice;
    let button = |id: &'static str, label: &'static str, intent: FinderIntent| {
        let on = on.clone();
        El::new().element(
            Button::new(id, label)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| on(intent.clone(), window, cx)),
        )
    };
    el(&ONE, "notice")
        .style("position", "absolute")
        .on(div().id("finder-notice").role(Role::Alert))
        .observed()
        .child(
            El::new()
                .tag("span")
                .style("flex", "1")
                .text(message.to_owned()),
        )
        .child(button(
            "finder-notice-retry",
            text.try_again,
            FinderIntent::RetryNotice,
        ))
        .child(button(
            "finder-notice-dismiss",
            text.dismiss,
            FinderIntent::DismissNotice,
        ))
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
            .h(px(52.))
            .px(px(0.))
            .rounded(px(0.))
            .border_0()
            .bg(gpui_kit::transparent_black())
            .text_size(px(15.))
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
        let sections: Vec<El> = (shown.sections.iter())
            .map(|section| {
                let one = section_of(section, first, &on, cx);
                first += section.rows.len();
                one
            })
            .collect();
        let chip = shown.chip.as_ref().map(|chip| {
            el(&ONE, "chip")
                .tag("span")
                .when(chip.asking, |one| one.class(&ONE, "asking"))
                .child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(glyph(chip.icon)).size(12.)),
                )
                .child(El::new().tag("span").text(chip.text.clone()))
        });
        let hint = shown.hint.as_ref().map(|(text, key)| {
            el(&ONE, "hint")
                .tag("span")
                .child(El::new().tag("span").text(text.clone()))
                .element(Kbd::new(SharedString::from(key.clone())))
        });
        let ranking = shown.ranking_failed.then(|| {
            let text = &words().app.projects.one_box;
            let again = Some((text.try_again, FinderIntent::RankAgain));
            said("finder-ranking-failed", text.not_started.into(), again, &on)
        });
        let (closing, tabs) = (on.clone(), on.clone());
        let results = el(&ONE, "results")
            .on(div()
                .id("finder-results")
                .role(Role::ListBox)
                .aria_label(shown.results_label)
                .overflow_y_scroll())
            .observed()
            .child(
                el(&ONE, "within")
                    .children(shown.status.as_ref().map(|status| status_of(status, &on)))
                    .children(ranking)
                    .children(
                        shown
                            .quiet
                            .map(|quiet| el(&ONE, "quiet").tag("p").text(quiet)),
                    )
                    .children(sections),
            );
        // `.box .field`, bare: the words first.
        let bar = el(&PARTS, "field")
            .style("min-height", "54px")
            .style("padding", "0 14px 0 18px")
            .style("border-bottom", "0")
            .style("box-shadow", "none")
            .children(chip)
            .child(
                El::new()
                    .style("flex", "1")
                    .style("min-width", "0")
                    .element(field),
            )
            .children(hint);
        let height = (viewport.height * 0.74).min(px(HEIGHT));
        let dialog = el(&PARTS, "dialog")
            .class(&PARTS, "fit")
            .class(&ONE, "box")
            .style("position", "relative")
            .style("top", "0")
            .style("margin-inline", "0")
            .style(
                "width",
                format!("{}px", f32::from((viewport.width - px(32.)).min(px(WIDTH)))),
            )
            .on(div()
                .id("finder-dialog")
                .role(Role::Dialog)
                .aria_label(shown.label)
                .occlude()
                .capture_key_down(keys)
                // Tab asks the coordinator with the words, and Tab again goes back to searching.
                .on_tab(
                    move |back, window, cx| {
                        if !back {
                            tabs(FinderIntent::Tab, window, cx);
                            window.refresh();
                        }
                    },
                    cx,
                ))
            .observed()
            .child(
                el(&PARTS, "inner")
                    .style("max-height", format!("{}px", f32::from(height)))
                    .child(bar)
                    .child(results),
            );
        // The scrim and the box, over the window, at its own origin: a modal.
        let scrim = div()
            .id("finder-scrim")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(colour(cx.theme().tokens.scrim))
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
