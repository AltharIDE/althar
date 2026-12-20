//! What the board's cards and rows share (`board/Board/Board.module.css`, "What the cards and rows share", and
//! `board/Board/CardTitle.tsx`): each card and row is an `article` holding one button, its title, whose press target is
//! stretched over the whole of it (`.open::after { position: absolute; inset: 0 }`), so a press anywhere on it opens
//! it, while the buttons of its own (a strip's next step, a corner's Done) sit above that target and take their own
//! presses. The one open beside the board is ringed in ink (`aria-current`).
//!
//! [`Card`] is the `article` (`.card` or `.row`), and [`CardTitle`] the title (`.cardTitle`, with `.open` where it
//! opens the card). The card follows the pointer over the whole of itself for the title's `:hover` and `:active`, as
//! the stretched target does on the web, and the title's focus for its ring:
//!
//! - a card lifts to paper on hover, is ringed in ink while current, gives a little under the pointer while pressed
//!   (`transform: scale(var(--scale-press))` over `--press`), and shows the focus ring 2px outside its edge while its
//!   title has the keyboard's focus (`.card:has(.open:focus-visible)`);
//! - a row washes to `--n-1` on hover, to paper and an inked edge while current, darkens while pressed rather than
//!   shrinking (it is the width of its lane), and rings its own edge while its title has the keyboard's focus.
//!
//! A button of the card's own stops its press from reaching the card (`cx.stop_propagation()`, as `NextStep` does), as
//! the web's sits above the stretched target. The web's title says the whole of itself on hover (`title`), which GPUI
//! has no native tooltip for.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme,
    control::{Pointer, edge, eased, focus_handle, focus_ring, shadows},
    forced::{self, Forced, Kind},
    motion::{press_scale, scaled},
    text::{Tracking, Typed as _},
    theme::colour,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _, px, relative,
};

/// What opens a card: its task, beside the board.
pub type Open = Rc<dyn Fn(&mut Window, &mut App)>;

/// Which of the two shells a card has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// `.card`: a card in a lane, on its own, with its lift.
    Card,
    /// `.row`: a row in a lane's list, the lane's width.
    Row,
}

/// The id of a card's title, the button that opens it: where its focus and its pointer are kept.
pub fn open_id(card: &ElementId) -> ElementId {
    (card.clone(), "open").into()
}

/// A card or row of the board: an `article`, with what it holds as children, its title ([`CardTitle`]) among them.
///
/// Make it before what it holds (its title, its own buttons), so a `States` cell's forced states reach it as they
/// reach the web's: the article, then its first button, the title.
#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    shape: Shape,
    current: bool,
    on_open: Option<Open>,
    /// What a `States` cell forces on the article (`:hover`) and on its title (`:focus-visible`, `:active`).
    forced: Forced,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Card {
    /// A card or row that doesn't open: its title is its words.
    pub fn new(id: impl Into<ElementId>, shape: Shape) -> Card {
        Card {
            id: id.into(),
            shape,
            current: false,
            on_open: None,
            forced: forced::take(Kind::new("article")),
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A card or row that opens its task, wherever it is pressed: give its title `CardTitle::new(…).opens(card_id)`.
    pub fn opens(
        id: impl Into<ElementId>,
        shape: Shape,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Card {
        let mut card = Card::new(id, shape);
        let title = forced::take(Kind::new("button"));
        card.forced = Forced {
            hover: card.forced.hover,
            ..title
        };
        card.on_open = Some(Rc::new(on_open));
        card
    }

    /// [`Card::opens`] where it may not open: a consumer whose `onOpen` is optional.
    pub fn opening(id: impl Into<ElementId>, shape: Shape, on_open: Option<Open>) -> Card {
        match on_open {
            Some(on_open) => Card::opens(id, shape, move |window, cx| on_open(window, cx)),
            None => Card::new(id, shape),
        }
    }

    /// Open beside the board (`aria-current="true"`).
    pub fn current(mut self, current: bool) -> Card {
        self.current = current;
        self
    }

    pub fn id(&self) -> &ElementId {
        &self.id
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Card {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let open = open_id(&self.id);
        let focus = focus_handle(&open, window, cx);
        let pointer = Pointer::read(&open, &focus, self.forced, window, cx);
        let opens = self.on_open.is_some();
        let hovered = pointer.hovered || self.forced.hover;
        let held = opens && pointer.held;
        let ring = opens && pointer.focus_visible;

        let mut card = div()
            .id(self.id.clone())
            .role(Role::Article)
            .relative()
            .flex()
            .flex_col()
            .when(opens, |card| card.cursor_pointer());
        card = Pointer::track(&open, card, window, cx);
        if let Some(on_open) = self.on_open {
            // The stretched target's press, by the pointer; the keyboard's is the title's own.
            card = card.on_click(move |event, window, cx| {
                if !event.is_keyboard() {
                    on_open(window, cx);
                }
            });
        }
        let aria = althar_kit::aria::Aria {
            current: self
                .current
                .then_some(althar_kit::aria::AriaCurrent::True),
            ..Default::default()
        };

        match self.shape {
            Shape::Card => {
                // `.card`, `:hover`, `[aria-current='true']`: n-1 lifting to paper, its hairline darkening, or ringed
                // in ink while it is the one open.
                let lifted = hovered || self.current;
                let ground = eased(
                    (self.id.clone(), "ground"),
                    colour(match lifted {
                        true => theme.paper,
                        false => theme.n_1,
                    }),
                    window,
                    cx,
                );
                let (width, line) = match (self.current, hovered) {
                    (true, _) => (1.5, theme.ink_fill),
                    (false, true) => (1., theme.line_3),
                    (false, false) => (1., theme.line_2),
                };
                let line = eased((self.id.clone(), "edge"), colour(line), window, cx);
                let mut lift = vec![edge(width, line)];
                lift.extend(shadows(theme.lift_card));
                card = card
                    .gap(px(6.))
                    .pt(px(13.))
                    .px(px(14.))
                    .pb(px(12.))
                    .rounded(px(12.))
                    .bg(ground)
                    .shadow(lift);
                card.style().refine(&self.style);
                let scale = press_scale((self.id.clone(), "press"), held, window, cx);
                let card = card
                    .children(self.children)
                    .when(ring, |card| card.child(focus_ring(12., 2., cx)));
                scaled(
                    althar_kit::aria::AriaExt::aria(card, aria).observe(),
                    scale,
                )
                .into_any_element()
            }
            Shape::Row => {
                // `.row`, `:hover`, `[aria-current='true']`, `:has(.open:active)`: clear, n-1 under the pointer, paper
                // with an inked edge while open, the pressed paper while pressed.
                let ground = match (held, self.current, hovered) {
                    (true, _, _) => theme.pressed_paper,
                    (false, true, _) => theme.paper,
                    (false, false, true) => theme.n_1,
                    (false, false, false) => tokens::Rgba::TRANSPARENT,
                };
                let ground = eased((self.id.clone(), "ground"), colour(ground), window, cx);
                card = card
                    .gap(px(5.))
                    .py(px(12.))
                    .px(px(10.))
                    .rounded(px(10.))
                    .bg(ground)
                    .when(self.current, |row| {
                        row.shadow(vec![edge(1.5, colour(theme.ink_fill))])
                    });
                card.style().refine(&self.style);
                let row = card
                    .children(self.children)
                    .when(ring, |row| row.child(focus_ring(10., 0., cx)));
                althar_kit::aria::AriaExt::aria(row, aria)
                    .observe()
                    .into_any_element()
            }
        }
    }
}

use althar_kit::observe::Observe as _;

/// `.cardTitle`: a card's or row's title, two lines at most. With [`CardTitle::opens`] it is the button that opens the
/// card (`.open`), whose press target the card stretches over the whole of itself; without, it is the words.
#[derive(IntoElement)]
pub struct CardTitle {
    title: SharedString,
    /// The card it opens, and what opens it.
    opens: Option<(ElementId, Open)>,
    style: StyleRefinement,
}

impl CardTitle {
    pub fn new(title: impl Into<SharedString>) -> CardTitle {
        CardTitle {
            title: title.into(),
            opens: None,
            style: StyleRefinement::default(),
        }
    }

    /// The button that opens the card `card` (the id given to [`Card::opens`]): the keyboard's way to open it.
    pub fn opens(
        mut self,
        card: &ElementId,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CardTitle {
        self.opens = Some((card.clone(), Rc::new(on_open)));
        self
    }

    /// [`CardTitle::opens`] where it may not open.
    pub fn opening(self, card: &ElementId, on_open: Option<Open>) -> CardTitle {
        match on_open {
            Some(on_open) => self.opens(card, move |window, cx| on_open(window, cx)),
            None => self,
        }
    }
}

impl Styled for CardTitle {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// `.cardTitle`'s type: 13.5px on 1.36, at 550, tracked in.
pub fn title_type<E: Styled>(part: E, cx: &App) -> E {
    part.text_size(px(13.5))
        .line_height(relative(1.36))
        .font_weight(FontWeight(550.))
        .tracking(Tracking::Em(-0.012))
        .text_color(colour(cx.theme().tokens.t_1))
}

impl RenderOnce for CardTitle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = self.title.clone();
        let mut part = title_type(div(), cx).line_clamp(2).min_w(px(0.));
        part.style().refine(&self.style);
        let Some((card, on_open)) = self.opens else {
            return part.child(title).into_any_element();
        };
        let open = open_id(&card);
        let focus = focus_handle(&open, window, cx);
        div()
            .id(open)
            .role(Role::Button)
            .aria_label(title.clone())
            .track_focus(&focus.tab_stop(true))
            // Enter or Space on the focused title, as a button's: the pointer's press is the card's.
            .on_click(move |event, window, cx| {
                if event.is_keyboard() {
                    on_open(window, cx);
                }
            })
            .child(part.child(title))
            .observe()
            .into_any_element()
    }
}
