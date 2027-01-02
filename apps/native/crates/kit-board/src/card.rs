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
//! `::after` covers the title alone: the article hears a press of the pointer anywhere on it and opens the card, the
//! title the keyboard's, and a button of the card's own says it took its press ([`own_press`]) so the card doesn't
//! open too. The web's title says the whole of itself on hover (`title`), which GPUI has no native tooltip for.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    control::{press_began_on, press_ended_on},
    css::{El, Module, State, el},
    forced::{self, Kind},
    motion::list_motion::{HeldPress, Lists},
    observe::Observe as _,
    primitives::{Pressable, provided},
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Hsla, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Window,
    div, prelude::FluentBuilder as _,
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

thread_local! {
    /// Whether a button of a card's own took the press now going up through it.
    static OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the last press on a card began on the card, and not on a button of its own.
    static BEGAN: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Said by a button of a card's own (a strip's next step, a corner's Done) as it takes a press, so the card doesn't
/// open too: the press goes on up, so whatever else hears it (the button's own release of `:active`) still does,
/// where stopping it would leave the button held. It says so of this press alone: one from the keyboard goes up to no
/// card, and the next press of one is its own.
pub fn own_press(cx: &mut App) {
    OWN.with(|own| own.set(true));
    cx.defer(|_| OWN.with(|own| own.set(false)));
}

/// A card or row of the board: an `article`, ringed while `current`, opening its task on a press anywhere on it where
/// it opens. Make it before what it holds (its title, its own buttons), so a `States` cell's forced states reach it as
/// they reach the web's: the article, then its first button, the title.
pub fn card(id: &ElementId, shape: Shape, current: bool, on_open: Option<Open>) -> El {
    moving_card(id, shape, current, on_open, None)
}

/// [`card`], keyed `moves` among the board's lists where it is on a board that moves them (`data-move`).
pub(crate) fn moving_card(
    id: &ElementId,
    shape: Shape,
    current: bool,
    on_open: Option<Open>,
    moves: Option<Moves>,
) -> El {
    let lists = moves.and_then(|moves| Some((provided::<Lists>()?, moves)));
    let forced = forced::take(Kind::new("article"));
    let held = provided::<HeldPress>();
    let title = title_id(id);
    let host = div()
        .id(id.clone())
        .role(Role::Article)
        .when_some(on_open, |host, open| {
            let opens = open.clone();
            let down = held.clone();
            let own = title.clone();
            let its = move |on: Option<ElementId>| on.is_none_or(|on| on == title);
            host.on_click(move |_, window, cx| {
                if let Some(lists) = &held {
                    lists.heard(cx);
                }
                let whole = BEGAN.get() && press_ended_on().is_none_or(|on| on == own);
                if !OWN.with(|own| own.replace(false)) && whole {
                    open(window, cx)
                }
            })
            // A press on it, not on a button of its own, opens it though it sets off for another lane while held.
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                BEGAN.set(its(press_began_on()));
                if BEGAN.get()
                    && let Some(lists) = &down
                {
                    lists.press(event.position, opens.clone(), cx);
                }
            })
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
        let host = host
            .aria(Aria {
                current: current.then_some(AriaCurrent::True),
                ..Aria::default()
            })
            .observe();
        match lists {
            None => host.into_any_element(),
            Some((lists, moves)) => {
                let item = lists.item(moves.key, div().child(host));
                let item = match moves.behind {
                    Some(behind) => item.backdrop(behind),
                    None => item,
                };
                match moves.copy {
                    Some(copy) => item.copy(move |window, cx| copy(window, cx)),
                    None => item,
                }
                .into_any_element()
            }
        }
    })
}

/// What draws a card again, pressing nothing, to fade where it stood once it's gone.
pub(crate) type StillCopy = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// A card's key among the board's, and its still copy for when it goes.
pub(crate) struct Moves {
    pub key: SharedString,
    /// What is behind it, where it is see-through: it is filled with that as it goes over the others.
    pub behind: Option<Hsla>,
    pub copy: Option<StillCopy>,
}

fn title_id(card: &ElementId) -> ElementId {
    (card.clone(), "open").into()
}

/// A card's or row's title: with `on_open`, the button that opens the card; without, its words. At most two lines show; the whole
/// title is said where the pointer rests.
pub fn card_title(
    card: &ElementId,
    title: SharedString,
    on_open: Option<Open>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Some(open) = on_open else {
        return el(&BOARD, "cardTitle")
            .attr("dir", "auto")
            .tag("span")
            .attr("title", title.clone())
            .text(title);
    };
    let (root, pointer) = Pressable {
        // A press of the pointer goes on up to the article, which opens the card; the keyboard's is the title's own.
        on_click: Some(Rc::new(
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                if event.is_keyboard() {
                    own_press(cx);
                    open(window, cx);
                }
            },
        )),
        ..Pressable::new(
            title_id(card),
            title.clone(),
            forced::take(Kind::new("button")),
        )
    }
    .build(window, cx);
    el(&BOARD, "cardTitle open")
        .attr("dir", "auto")
        .tag("button")
        .attr("type", "button")
        .attr("title", title.clone())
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

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use althar_kit::{
        motion::list_motion::{Options, list_motion},
        primitives::Button,
    };
    use gpui_kit::{
        App, IntoElement, Modifiers, MouseButton, ParentElement as _, RenderOnce, Styled as _,
        Window, div, point, px,
    };

    use super::{Open, Shape, card, card_title};
    use crate::harness::{after, app, frame, open};

    /// A card with a button of its own, made as it is laid out, as the board's are.
    #[derive(IntoElement)]
    struct Work(Open);

    impl RenderOnce for Work {
        fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
            let id = "card".into();
            let work = card(&id, Shape::Card, false, Some(self.0.clone()));
            let title = card_title(&id, "Fix login".into(), Some(self.0), window, cx);
            let stop = Button::new("stop", "Stop").on_click(|_, _, cx| super::own_press(cx));
            work.child(title).element(stop)
        }
    }

    /// A card pressed as it sets off for another lane opens, as one that stays does: once, where the button comes up
    /// where the card stood.
    #[test]
    fn a_card_that_changes_lanes_while_it_is_held_down_opens() {
        let opened = Rc::new(Cell::new(0));
        let lane = Rc::new(Cell::new(0));
        let mut app = app();
        let (o, l) = (opened.clone(), lane.clone());
        let cx = open(&mut app, move |window, cx| {
            let at = l.get();
            let version = ["next", "running"].iter().enumerate();
            let version = version.map(|(lane, name)| {
                let keys = match lane == at {
                    true => vec!["one".into()],
                    false => Vec::new(),
                };
                ((*name).into(), keys)
            });
            let lists = list_motion("lists", version.collect(), Options::default(), window, cx);
            let o = o.clone();
            let opens: Open = Rc::new(move |_, _| o.set(o.get() + 1));
            let lanes = [0, 1].map(|lane| {
                let column = div().w(px(200.)).h(px(100.));
                match lane == at {
                    true => column.child(lists.item("one", div().child(Work(opens.clone())))),
                    false => column,
                }
            });
            lists.root(div().flex().children(lanes)).into_any_element()
        });
        frame(cx);
        let on = point(px(60.), px(40.));
        let none = Modifiers::none();
        cx.simulate_click(on, none);
        assert_eq!(opened.get(), 1, "one that stays, once");

        // From it to a button of its own, or back, it is a press of neither.
        let stop = cx.update(|window, _| {
            let nodes = althar_kit::observe::nodes(window);
            let stop = nodes.iter().find(|one| one.node.label() == Some("Stop"));
            stop.expect("its button").bounds.center()
        });
        for (from, to) in [(on, stop), (stop, on)] {
            cx.simulate_mouse_down(from, MouseButton::Left, none);
            cx.simulate_mouse_up(to, MouseButton::Left, none);
            assert_eq!(opened.get(), 1, "from {from:?} to {to:?}");
        }

        cx.simulate_mouse_down(on, MouseButton::Left, none);
        lane.set(1);
        frame(cx);
        after(Duration::from_millis(60), cx);
        cx.simulate_mouse_up(on, MouseButton::Left, none);
        assert_eq!(opened.get(), 2, "one that set off");

        // Let go of away from where it stood, it is given up.
        after(Duration::from_secs(1), cx);
        cx.simulate_mouse_down(point(px(260.), px(40.)), MouseButton::Left, none);
        lane.set(0);
        frame(cx);
        cx.simulate_mouse_up(point(px(700.), px(400.)), MouseButton::Left, none);
        assert_eq!(opened.get(), 2, "one let go of elsewhere");

        // Pressed on its way, where it shows, as it passes under the pointer.
        after(Duration::from_secs(1), cx);
        lane.set(1);
        frame(cx);
        after(Duration::from_millis(60), cx);
        let on = point(px(150.), px(40.));
        cx.simulate_mouse_down(on, MouseButton::Left, none);
        after(Duration::from_millis(100), cx);
        cx.simulate_mouse_up(on, MouseButton::Left, none);
        assert_eq!(opened.get(), 3, "one on its way");
    }
}
