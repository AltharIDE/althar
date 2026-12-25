//! The finder, drawn (the renderer's `features/finder/FinderView.tsx`, `OneBox.tsx`, `Parts.tsx` and `SearchNotice.tsx`):
//! the search palette over the window, and, outliving it, the notice of an action that failed. It draws what the model
//! gives ([`Shown`]) and says what the person did as a [`FinderIntent`]; it keeps nothing of its own but the field's text,
//! which the kit's field keeps, and is given again whenever the model's differs.
//!
//! It moves as `morph.ts` has it ([`super::morph`]): the chosen row's name lifts into the field as a chip and carries into
//! the page; one highlight slides between the rows. The rows are still: a key changes the list, and the new list is
//! there at once. `morph.ts` also has the box grow open, glide to each height and fade as it closes, but the web's box
//! doesn't: its parts aren't there yet when that is set going (`Parts.tsx`' `Box`, whose dialog mounts after it). So
//! it is here as it is there: open, as tall as what it lists, and gone, at once.
//!
//! Drawn on the kit's `Field`, `Kbd`, `Button` and `Icon`, by the renderer's own modules (`one.module.css` over
//! `search.module.css`). The kit's `chrome/Finder` finds tasks alone, with a field of its own, and is not this palette.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_kit::aria::{Aria, AriaExt as _};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName as Glyph};
use althar_kit::motion::{Transform, moved};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Field, Kbd, Reveal, Revealed, Tabbing as _,
};
use althar_kit::theme::{ActiveTheme as _, colour};
use althar_kit_chrome::finder::Layered;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, HighlightStyle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _, px,
};

use super::finder::{Chip, ChipFrom, End, Fact, FactStyle, Piece, Row, Section, Shown, Status};
use super::model::{IconName, Tone};
use super::morph::{Morph, Part, placed};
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
    /// A row pressed, by its key.
    Pick(String),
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
    /// Whether its box takes the keys as it opens.
    pub takes_keys: bool,
}

/// The box's width and the room over it, as the renderer's `Box` sets them (`width={660}`).
const WIDTH: f32 = 660.0;
const TOP: f32 = 0.12;
const HEIGHT: f32 = 540.0;

/// The palette, and the notice of a failed action: whichever the model says is there.
pub fn finder(shown: &FinderShown<'_>, on: On) -> AnyElement {
    Finder {
        shown: shown.shown.clone(),
        takes_keys: shown.takes_keys,
        on,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Finder {
    shown: Shown,
    takes_keys: bool,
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

/// Adds `text` to a line said so far, its white space one space, as the page sets a line's words: what was said in
/// several lines is one here.
fn in_a_line(said: &mut String, text: &str) {
    for one in text.chars() {
        match one {
            ' ' | '\t' | '\n' | '\r' | '\u{c}' if said.is_empty() || said.ends_with(' ') => {}
            ' ' | '\t' | '\n' | '\r' | '\u{c}' => said.push(' '),
            one => said.push(one),
        }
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
        in_a_line(&mut said, text);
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
fn row_of(index: usize, row: &Row, on: &On, morph: &Morph, cx: &App) -> El {
    let (pressed, hovered, selected) = (on.clone(), on.clone(), row.selected);
    let key = row.key.clone();
    let reveal = morph.reveal.clone();
    let end = row.end.iter().map(|end| match end {
        End::Key(key) => El::new().element(Kbd::new(SharedString::from(key.clone()))),
        // Said on the chosen row, its room kept on every one.
        End::More => el(&ONE, "more")
            .tag("span")
            .id((SharedString::from("finder-more"), index))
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
            .attr("dir", "auto")
            .tag("span")
            .element(marked(&pieces, cx))
    });
    let one = el(&PARTS, "row")
        .attr("aria-selected", if selected { "true" } else { "false" })
        .when(row.danger, |one| one.class(&PARTS, "danger"))
        .when(row.top, |one| one.class(&ONE, "top"))
        // `.box [role='option']`, whose ground is the one highlight that slides under it.
        .style("position", "relative")
        .style("min-height", if row.top { "44px" } else { "38px" })
        .style("padding", "7px 12px")
        .style("background", "transparent")
        .attr("role", "option")
        .on(div()
            // Known by what it is, not by its place: one that takes another's place under a press isn't opened by it.
            .id((ElementId::from("finder-row"), row.key.clone()))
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
            .on_click(move |_, window, cx| {
                pressed(FinderIntent::Pick(key.clone()), window, cx);
            }))
        .finish(move |row| {
            let row = row
                .aria(Aria {
                    active: selected,
                    ..Aria::default()
                })
                .observe();
            Revealed::new(row, selected, &reveal).into_any_element()
        })
        .when(selected, |one| {
            one.element(placed(&morph.places, Part::Selected))
        });
    let landed = morph.landed(&ChipFrom::Row(row.key.clone()), cx);
    one.child(
        el(&PARTS, "icon")
            .tag("span")
            .glyph(Icon::new(glyph(row.icon)).size(14.)),
    )
    .child(
        el(&PARTS, "main")
            .tag("span")
            .child(
                el(&PARTS, "title")
                    .attr("dir", "auto")
                    .tag("span")
                    .when(row.top, |title| {
                        title.style("font-size", "14px").style("font-weight", "500")
                    })
                    .when(landed < 1., |title| {
                        title.style("opacity", landed.to_string())
                    })
                    .element(marked(&row.title, cx))
                    .style("position", "relative")
                    .element(placed(&morph.places, Part::Row(row.key.clone(), row.top))),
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

fn section_of(section: &Section, first: usize, on: &On, morph: &Morph, cx: &App) -> El {
    El::new()
        .on(div()
            .id((ElementId::from("finder-section"), section.key.clone()))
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
            (section.rows.iter().enumerate())
                .map(|(at, row)| row_of(first + at, row, on, morph, cx)),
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

/// What the box is narrowed to, or what it acts on, before the words. A copy in flight is drawn with its pill apart
/// (`pill`), as much of it as shows.
fn chip_of(chip: &Chip, places: Option<&Morph>, pill: Option<f32>) -> El {
    let words = El::new()
        .tag("span")
        .text(chip.text.clone())
        .when_some(places, |words, morph| {
            words
                .style("position", "relative")
                .element(placed(&morph.places, Part::ChipText))
        });
    el(&ONE, "chip")
        .tag("span")
        .when(chip.asking, |one| one.class(&ONE, "asking"))
        .style("position", "relative")
        .when_some(places, |one, morph| {
            one.element(placed(&morph.places, Part::Chip))
        })
        .when_some(pill, |one, pill| {
            let ground = match chip.asking {
                true => "var(--signal-paper)",
                false => "var(--chip)",
            };
            one.style("background", "transparent").child(
                El::new()
                    .tag("span")
                    .style("position", "absolute")
                    .style("inset", "0")
                    .style("border-radius", "6px")
                    .style("background", ground)
                    .style("opacity", pill.to_string()),
            )
        })
        .glyph(Icon::new(glyph(chip.icon)).size(12.))
        .child(words)
}

/// The box: the field, and what it lists.
fn box_of(
    (shown, takes_keys): (&Shown, bool),
    on: &On,
    morph: &Morph,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let viewport = window.viewport_size();
    let mut first = 0;
    let sections: Vec<El> = (shown.sections.iter())
        .map(|section| {
            let one = section_of(section, first, on, morph, cx);
            first += section.rows.len();
            one
        })
        .collect();
    let landed = morph.landed(&ChipFrom::Hint, cx);
    let hint = shown.hint.as_ref().map(|(text, key)| {
        let words = El::new().tag("span").text(text.clone());
        el(&ONE, "hint")
            .tag("span")
            .child(
                words
                    .when(landed < 1., |words| {
                        words.style("opacity", landed.to_string())
                    })
                    .style("position", "relative")
                    .element(placed(&morph.places, Part::Hint)),
            )
            .element(Kbd::new(SharedString::from(key.clone())))
    });
    let ranking = shown.ranking_failed.then(|| {
        let text = &words().app.projects.one_box;
        let again = Some((text.try_again, FinderIntent::RankAgain));
        said("finder-ranking-failed", text.not_started.into(), again, on)
    });
    let results = el(&ONE, "results")
        .on(div()
            .id("finder-results")
            .role(Role::ListBox)
            .aria_label(shown.results_label)
            .overflow_y_scroll()
            .track_scroll(morph.reveal.scroll()))
        .observed()
        .child(
            el(&ONE, "within")
                .element(morph.glide())
                .children(shown.status.as_ref().map(|status| status_of(status, on)))
                .children(ranking)
                .children(
                    shown
                        .quiet
                        .map(|quiet| el(&ONE, "quiet").tag("p").text(quiet)),
                )
                .children(sections),
        );
    let chip = shown.chip.as_ref().map(|chip| {
        let (opacity, scale) = morph.chip(cx);
        let chip = chip_of(chip, Some(morph), None);
        let arriving = Transform {
            opacity,
            scale,
            ..Transform::NONE
        };
        // `transform-origin: left center`.
        moved(div().min_w_0().child(chip), arriving).origin(point(0., 0.5))
    });
    let field = morph.beside(Typing {
        takes_keys,
        words: shown.field.clone(),
        placeholder: shown.placeholder.clone(),
        on: on.clone(),
        ended: morph.ended.clone(),
    });
    // `.box .field`, bare: the words first.
    let bar = el(&PARTS, "field")
        .style("min-height", "54px")
        .style("padding", "0 14px 0 18px")
        .style("border-bottom", "0")
        .style("box-shadow", "none")
        .when_some(chip, |bar, chip| bar.element(chip))
        .child(
            El::new()
                .style("flex", "1")
                .style("min-width", "0")
                .element(field),
        )
        .children(hint);
    let height = (viewport.height * 0.74).min(px(HEIGHT));
    let inner = el(&PARTS, "inner")
        .style("max-height", format!("{}px", f32::from(height)))
        .child(bar)
        .child(results);
    let dialog = el(&PARTS, "dialog")
        .class(&PARTS, "fit")
        .class(&ONE, "box")
        .style("position", "relative")
        .style("top", "0")
        .style("margin-inline", "0")
        .style(
            "width",
            format!("{}px", f32::from((viewport.width - px(32.)).min(px(WIDTH)))),
        );
    let tabs = on.clone();
    let host = div()
        .id("finder-dialog")
        .role(Role::Dialog)
        .aria_label(shown.label)
        .occlude()
        .capture_key_down(keys_of(
            shown.field.is_empty(),
            on,
            &morph.reveal,
            &morph.ended,
        ))
        // Tab asks the coordinator with the words, and Tab again goes back to searching.
        .on_tab(
            move |back, window, cx| {
                if !back {
                    tabs(FinderIntent::Tab, window, cx);
                }
            },
            cx,
        );
    // Nothing of the page under it is read while it is open.
    let covers = Aria {
        covers: true,
        ..Aria::default()
    };
    (dialog.on(host))
        .finish(move |dialog| dialog.aria(covers).observe().into_any_element())
        // `<Dialog.Title>`, in Radix's `VisuallyHidden`: read, and not drawn.
        .element(
            div()
                .id("finder-title")
                .absolute()
                .size_0()
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(shown.label),
        )
        .child(inner)
        .into_any_element()
}

/// Whether the field's caret is at the end of its words, as the field drawn last says.
#[derive(Clone, Default)]
pub struct Ended(Rc<RefCell<Option<Says>>>);

type Says = Box<dyn Fn(&App) -> bool>;

impl Ended {
    fn follow(&self, says: impl Fn(&App) -> bool + 'static) {
        *self.0.borrow_mut() = Some(Box::new(says));
    }

    fn is_at_end(&self, cx: &App) -> bool {
        self.0.borrow().as_ref().is_none_or(|says| says(cx))
    }
}

/// The field, a component of its own: it gives its words to the field it draws, whose state GPUI keeps by where it is.
#[derive(IntoElement)]
struct Typing {
    takes_keys: bool,
    words: String,
    placeholder: String,
    on: On,
    /// Told where its caret is.
    ended: Ended,
}

impl RenderOnce for Typing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = "finder-search";
        // The field keeps what is typed; where the model's words aren't what it last said (a chip took the first
        // character, a row's actions were opened or left), it is given them. What is typed is said a moment later, so
        // what it holds may be ahead of the model's words: that is no difference.
        let said = window
            .use_keyed_state("finder-said", cx, |_, _| {
                Rc::new(RefCell::new(String::new()))
            })
            .read(cx)
            .clone();
        if *said.borrow() != self.words {
            said.replace(self.words.clone());
            let line = Field::state(id, window, cx);
            line.update(cx, |line, cx| line.set_value(self.words, window, cx));
        }
        let line = Field::state(id, window, cx);
        self.ended.follow(move |cx| {
            let line = line.read(cx);
            line.selected_range().start == line.value().len()
        });
        let focus: Rc<Cell<bool>> = window
            .use_keyed_state("finder-focus", cx, |_, _| Rc::new(Cell::new(true)))
            .read(cx)
            .clone();
        // Not taken where it isn't to: as if it had been already.
        focus.set(focus.get() && self.takes_keys);
        let typing = self.on;
        Field::new(id)
            .spell_check(false)
            .combobox()
            .aria_label(self.placeholder.clone())
            .placeholder(self.placeholder)
            .focus_when(focus)
            .on_change(move |text, window, cx| {
                said.replace(text.to_string());
                typing(FinderIntent::Typed(text.to_string()), window, cx)
            })
            // The kit's field is a box; here it is the bare input of the renderer's `.field`.
            .h(px(52.))
            .px(px(0.))
            .rounded(px(0.))
            .border_0()
            .bg(gpui_kit::transparent_black())
            .text_size(px(15.))
            .shadow(Vec::new())
    }
}

/// The box's keys, before its field has them; `empty` with nothing in it.
fn keys_of(
    empty: bool,
    on: &On,
    reveal: &Reveal,
    ended: &Ended,
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let (on, reveal, ended) = (on.clone(), reveal.clone(), ended.clone());
    move |event, window, cx| {
        let key = &event.keystroke;
        let command =
            (key.modifiers.platform || key.modifiers.control) && key.key.eq_ignore_ascii_case("k");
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
            // Before the end of the words, → moves the caret.
            "right" if ended.is_at_end(cx) => FinderIntent::Right { at_end: true },
            // Only with nothing in the field, which has the key's other work to do.
            "backspace" if empty => FinderIntent::Backspace { empty },
            "left" if empty => FinderIntent::Left { empty },
            _ => return,
        };
        if matches!(
            intent,
            FinderIntent::Move(_) | FinderIntent::First | FinderIntent::Last
        ) {
            reveal.ask();
        }
        on(intent, window, cx);
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl RenderOnce for Finder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = self.shown;
        let (on, takes_keys) = (self.on, self.takes_keys);
        let viewport = window.viewport_size();
        let morph = window
            .use_keyed_state("finder-morph", cx, |_, _| {
                Rc::new(RefCell::new(Morph::default()))
            })
            .read(cx)
            .clone();
        morph.borrow_mut().step(&shown, window, cx);
        let morph = morph.borrow();
        if morph.moves(cx) {
            window.request_animation_frame();
        }
        let notice = shown.notice.as_ref().map(|message| notice_of(message, &on));
        let open = !shown.closed;
        let drawn = open.then(|| {
            div()
                .absolute()
                .top(viewport.height * TOP)
                .left_0()
                .w_full()
                .flex()
                .justify_center()
                .child(box_of((&shown, takes_keys), &on, &morph, window, cx))
        });
        let flying = morph.flying(
            |chip, pill| chip_of(chip, None, Some(pill)).into_any_element(),
            cx,
        );
        let ink = colour(cx.theme().tokens.t_1);
        let carrying = morph.carrying(
            |words, size| {
                div()
                    .whitespace_nowrap()
                    .text_size(px(size))
                    .text_color(ink)
                    .child(SharedString::from(words.to_owned()))
                    .into_any_element()
            },
            cx,
        );
        if !open && notice.is_none() && carrying.is_none() {
            return div().into_any_element();
        }
        // The scrim and the box, over the window, at its own origin: a modal while it is open.
        let scrim = open.then(|| {
            let closing = on.clone();
            div()
                .id("finder-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(colour(cx.theme().tokens.scrim))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    closing(FinderIntent::Close, window, cx)
                })
        });
        let layer = div()
            .id("finder-layer")
            .relative()
            .w(viewport.width)
            .h(viewport.height)
            .when(open, |layer| layer.occlude())
            .children(scrim)
            .children(drawn)
            // Over the box, which is in a layer of its own.
            .children(
                flying
                    .into_iter()
                    .chain(carrying)
                    .map(|copy| deferred(copy).with_priority(althar_tokens::Z_DIALOG as usize + 2)),
            )
            .children(notice);
        let layer = match open {
            true => Layered(layer.into_any_element()).into_any_element(),
            false => layer.into_any_element(),
        };
        deferred(anchored().position(point(px(0.), px(0.))).child(layer))
            .with_priority(althar_tokens::Z_DIALOG as usize)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui_kit::{
        AppContext as _, Context, IntoElement, Modifiers, MouseButton, Render, TestAppContext,
        VisualTestContext, Window, point, px, size,
    };

    use super::super::finder::{Piece, Row, Section, Shown};
    use super::super::model::IconName;
    use super::{FinderIntent, FinderShown, On, finder, in_a_line};

    /// The finder over a list of these rows.
    struct Listing {
        rows: Vec<&'static str>,
        on: On,
    }

    impl Render for Listing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Listing>) -> impl IntoElement {
            let rows = (self.rows.iter())
                .map(|title| Row {
                    key: format!("task:{title}"),
                    label: (*title).to_owned(),
                    icon: IconName::Work,
                    title: vec![Piece::Plain((*title).to_owned())],
                    facts: Vec::new(),
                    stand: None,
                    end: Vec::new(),
                    passage: None,
                    danger: false,
                    top: false,
                    selected: false,
                })
                .collect();
            let shown = Shown {
                label: "Finder",
                results_label: "Results",
                field: String::new(),
                placeholder: String::new(),
                chip: None,
                hint: None,
                status: None,
                ranking_failed: false,
                quiet: None,
                sections: vec![Section {
                    key: "tasks".to_owned(),
                    label: None,
                    rows,
                }],
                selected: None,
                acting: false,
                closed: false,
                went: None,
                notice: None,
            };
            let shown = FinderShown {
                shown: &shown,
                takes_keys: true,
            };
            finder(&shown, self.on.clone())
        }
    }

    /// Results come as they are found, a second apart while the index fills in: a press that began on a row opens that row
    /// or nothing, never the one that took its place meanwhile, as the web's, whose rows are known by what they are.
    #[gpui_kit::test]
    fn a_press_opens_the_row_it_began_on_or_none(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::styles::register();
            gpui_kit::base::init(cx);
            althar_kit::Theme::set(althar_kit::Appearance::Light, cx);
        });
        let picked: Rc<RefCell<Vec<FinderIntent>>> = Rc::default();
        let hears = picked.clone();
        let on: On = Rc::new(move |intent, _, _| {
            if matches!(intent, FinderIntent::Pick(_)) {
                hears.borrow_mut().push(intent);
            }
        });
        let mut listing = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let view = cx.new(|_| Listing {
                rows: vec!["Stop the task", "Open the task"],
                on,
            });
            listing = Some(view.clone());
            gpui_kit::base::Root::new(view, window, cx)
        });
        let listing = listing.expect("the finder");
        cx.simulate_resize(size(px(900.), px(700.)));
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        };
        draw(cx);
        // Where a press opens the second row.
        let mut seen = Vec::new();
        for y in (90..400).step_by(4) {
            let at = point(px(450.), px(y as f32));
            cx.simulate_click(at, Modifiers::none());
            seen.extend(picked.take().pop().map(|intent| (at, intent)));
        }
        let (_, first) = seen.first().expect("a row that opens").clone();
        let (at, _) = seen
            .iter()
            .find(|(_, intent)| *intent != first)
            .expect("the second row")
            .clone();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        listing.update(cx, |listing, cx| {
            listing.rows.insert(0, "Another");
            cx.notify();
        });
        draw(cx);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        assert!(picked.borrow().is_empty(), "{:?}", picked.borrow());
        // Where the list stood still, it opens.
        cx.simulate_click(at, Modifiers::none());
        assert_eq!(picked.borrow().len(), 1);
    }

    /// A message of several paragraphs is a line in the results, its matched words where they are.
    #[test]
    fn what_was_said_in_lines_is_one_line() {
        let mut said = String::new();
        in_a_line(&mut said, "## 改了什么\n\n");
        in_a_line(&mut said, "支付");
        in_a_line(&mut said, "  fails \t here");
        assert_eq!(said, "## 改了什么 支付 fails here");
    }
}
