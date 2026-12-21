//! What the board's cards and rows share (`board/Board/Board.module.css`, "What the cards and rows share", and
//! `board/Board/CardTitle.tsx`): each card and row is an `article` holding one button, its title, whose press target is
//! stretched over the whole of it (`.open::after { position: absolute; inset: 0 }`), so a press anywhere on it opens
//! it, while the buttons of its own (a strip's next step, a corner's Done) sit above that target and take their own
//! presses. The one open beside the board is ringed in ink (`aria-current`).
//!
//! [`card`] is the `article` (`.card` or `.row`), and [`card_title`] the title (`.cardTitle`, with `.open` where it
//! opens the card), each an [`El`] on the board's module, which says how they look in every state: a card lifts to
//! paper on hover, is ringed while current, gives a little while its title is pressed and rings itself while its title
//! has the keyboard's focus; a row washes, darkens rather than shrinks, and rings its own edge.
//!
//! GPUI places an absolute box in its parent, not in the nearest positioned ancestor, so the title's stretched
//! `::after` covers the title alone: the article hears a press anywhere on it and opens the card, and the title stops
//! its own press from reaching the article. The web's title says the whole of itself on hover (`title`), which GPUI
//! has no native tooltip for.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{El, Module, State, el},
    forced::{self, Kind},
    observe::Observe as _,
    primitives::Pressable,
};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Window, div, prelude::FluentBuilder as _,
};

/// The board's own module: what its cards and rows share, its lanes and its columns.
pub static BOARD: Module = Module::new("board/Board/Board.module.css");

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

/// A card or row of the board: an `article`, ringed while `current`, opening its task on a press anywhere on it where
/// it opens. Make it before what it holds (its title, its own buttons), so a `States` cell's forced states reach it as
/// they reach the web's: the article, then its first button, the title.
pub fn card(id: &ElementId, shape: Shape, current: bool, on_open: Option<Open>) -> El {
    let forced = forced::take(Kind::new("article"));
    let host = div()
        .id(id.clone())
        .role(Role::Article)
        .when_some(on_open, |host, open| {
            host.on_click(move |_, window, cx| open(window, cx))
        });
    el(
        &BOARD,
        match shape {
            Shape::Card => "card",
            Shape::Row => "row",
        },
    )
    .tag("article")
    .when(current, |card| card.attr("aria-current", "true"))
    .when(forced.hover, |card| card.state(State::Hover, true))
    .on(host)
    .finish(move |host| {
        host.aria(Aria {
            current: current.then_some(AriaCurrent::True),
            ..Aria::default()
        })
        .observe()
        .into_any_element()
    })
}

/// A card's or row's title: with `on_open`, the button that opens the card; without, its words. At most two lines show.
pub fn card_title(
    card: &ElementId,
    title: SharedString,
    on_open: Option<Open>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Some(open) = on_open else {
        return el(&BOARD, "cardTitle").tag("span").text(title);
    };
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                open(window, cx);
            },
        )),
        ..Pressable::new(
            (card.clone(), "open").into(),
            title.clone(),
            forced::take(Kind::new("button")),
        )
    }
    .build(window, cx);
    el(&BOARD, "cardTitle open")
        .tag("button")
        .attr("type", "button")
        .pointer(pointer)
        .on(root)
        .observed()
        .text(title)
}

/// `Board.tsx`' `BoardList`: a list of rows in a lane (the queue up next, the settled ledger), each child one item,
/// ruled apart.
pub fn board_list(id: &ElementId, rows: impl IntoIterator<Item = gpui_kit::AnyElement>) -> El {
    el(&BOARD, "list")
        .tag("ol")
        .on(div().id(id.clone()).role(Role::List))
        .observed()
        .children(rows.into_iter().enumerate().map(|(at, row)| {
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(format!("row-{at}"))))
                    .role(Role::ListItem))
                .observed()
                .element(row)
        }))
}
