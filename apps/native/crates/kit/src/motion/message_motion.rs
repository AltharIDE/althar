//! One motion scope across a conversation and its composer (the renderer's `MessageMotion.tsx`): a message on its way
//! travels between the composer's queue and the thread, and back as it is taken again. The two lists are drawn by parts
//! that know nothing of each other, so the screen that holds both says what they hold ([`MessageMotion::new`]) and each
//! part asks, as it draws a message, whether it is in one ([`message`]): outside one, a message is only drawn.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, Div, ElementId, IntoElement, RenderOnce, SharedString, Stateful,
    StyleRefinement, Styled, Window,
};

use crate::{
    observe::Observe as _,
    primitives::{Provide, provided},
};

use super::list_motion::{Item, Lists, Options, Version, list_motion};

/// The lists of the scope a message is in, given to what it holds ([`provided`]): so a part in it that is drawn alone, or
/// copied, has them as one drawn with it does.
struct Scope(Lists);

/// What holds a conversation and its composer.
#[derive(IntoElement)]
pub struct MessageMotion {
    id: ElementId,
    version: Version,
    options: Options,
    child: AnyElement,
}

impl MessageMotion {
    /// `queued` and `thread`: what each message of the queue and of the thread moves by, in their order. Nothing moves
    /// while both stay as they were: a word typed or streamed, a second ticking.
    pub fn new(
        id: impl Into<ElementId>,
        queued: Vec<SharedString>,
        thread: Vec<SharedString>,
        child: impl IntoElement,
    ) -> MessageMotion {
        MessageMotion {
            id: id.into(),
            version: vec![("queue".into(), queued), ("thread".into(), thread)],
            options: Options::default(),
            child: child.into_any_element(),
        }
    }

    /// What else the messages' places stand on, as [`Options::revision`] has it: a card among them folding to a line.
    pub fn revision(mut self, revision: u64) -> MessageMotion {
        self.options.revision = revision;
        self
    }

    /// What else stands under them, as [`Options::under`] has it: a reply coming in after the last.
    pub fn under(mut self, under: u64) -> MessageMotion {
        self.options.under = under;
        self
    }

    /// The conversation is shown again: its messages come in ([`Options::appear`]).
    pub fn appear(mut self, appear: bool) -> MessageMotion {
        self.options.appear = appear;
        self
    }
}

impl RenderOnce for MessageMotion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = (self.id.clone(), "scope");
        let held = window.use_keyed_state(held, cx, |_, _| None::<Rc<Scope>>);
        let lists = list_motion(self.id, self.version, self.options, window, cx);
        // The same while nothing moves: another would have every message kept from the last frame drawn again.
        let was = held.read(cx).clone();
        let scope = match was.filter(|was| lists.rest_as(&was.0, cx)) {
            Some(was) => was,
            None => {
                let scope = Rc::new(Scope(lists.clone()));
                held.update(cx, |held, _| *held = Some(scope.clone()));
                scope
            }
        };
        Provide::new(scope, lists.root(self.child))
    }
}

/// `said`, a message's own root as its part finishes it, which moves by `key` where it is drawn in a [`MessageMotion`];
/// `more` says the rest of the item there.
pub fn message(
    key: &SharedString,
    said: Stateful<Div>,
    more: impl FnOnce(Item<Said>) -> Item<Said>,
) -> AnyElement {
    match provided::<Scope>() {
        Some(scope) => more(scope.0.item(key.clone(), Said(said))).into_any_element(),
        None => said.observe().into_any_element(),
    }
}

/// A message's root, or any item's: faded as it comes by its own opacity, with no box round it, which would take its place in what
/// holds it.
pub struct Said(pub Stateful<Div>);

impl Styled for Said {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.style()
    }
}

impl IntoElement for Said {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        self.0.observe().into_any_element()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

    use gpui_kit::{AppContext as _, InteractiveElement as _, ParentElement as _, canvas, div, px};

    use super::*;
    use crate::harness::{after, app, frame, open};

    /// Where the top of each is, as the window shows it once it is asked.
    type Seen = Rc<RefCell<HashMap<SharedString, Box<dyn Fn() -> f32>>>>;

    fn top_of(key: &str, seen: &Seen) -> f32 {
        seen.borrow()[key]()
    }

    /// A message 20 high, saying where its top is drawn; made as it is laid out, as each part of a conversation is.
    #[derive(IntoElement)]
    struct Row(&'static str, Seen);

    impl RenderOnce for Row {
        fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
            let Row(key, seen) = self;
            let row = div().id(key).h(px(20.)).w(px(100.)).child(
                canvas(
                    move |bounds, window, _| {
                        let carried = window.carrying();
                        let top = move || {
                            let shown = (carried.as_ref()).map_or(bounds, |by| by.shows(bounds));
                            f32::from(shown.top())
                        };
                        seen.borrow_mut().insert(key.into(), Box::new(top));
                    },
                    |_, _, _, _| {},
                )
                .size_full(),
            );
            message(&key.into(), row, |item| item)
        }
    }

    #[test]
    fn a_message_sent_from_the_queue_travels_into_the_thread() {
        let (seen, sent) = (Seen::default(), Rc::new(RefCell::new(false)));
        let mut app = app();
        let cx = open(&mut app, {
            let (seen, sent) = (seen.clone(), sent.clone());
            move |_, _| {
                let sent = *sent.borrow();
                let keys = |on: bool| if on { vec!["one".into()] } else { Vec::new() };
                let said = Row("one", seen.clone());
                let (thread, queue) = (div().h(px(200.)), div().h(px(40.)));
                let (thread, queue) = match sent {
                    true => (thread.child(said), queue),
                    false => (thread, queue.child(said)),
                };
                let both = div().w(px(300.)).child(thread).child(queue);
                MessageMotion::new("motion", keys(!sent), keys(sent), both).into_any_element()
            }
        });
        after(Duration::from_millis(400), cx);
        let queued = top_of("one", &seen);
        *sent.borrow_mut() = true;
        frame(cx);
        let leaving = top_of("one", &seen);
        assert!(
            (leaving - queued).abs() < 20.,
            "it sets off from the queue: {queued}, {leaving}"
        );
        after(Duration::from_millis(1500), cx);
        frame(cx);
        assert!((top_of("one", &seen) - (queued - 200.)).abs() < 1.);
    }

    #[test]
    fn a_message_outside_a_conversation_is_only_drawn() {
        let seen = Seen::default();
        let mut app = app();
        open(&mut app, {
            let seen = seen.clone();
            move |_, _| Row("one", seen.clone()).into_any_element()
        });
        assert!(seen.borrow().contains_key("one"));
    }

    /// A message in a part that is drawn alone, what holds it copied, moves by the same lists.
    #[test]
    fn a_part_drawn_alone_is_in_the_scope_still() {
        let mut app = app();
        let (word, scoped) = (app.new(|_| 0), Rc::new(RefCell::new(Vec::new())));
        let (read, said) = (word.clone(), scoped.clone());
        let cx = open(&mut app, move |_, _| {
            let (read, said) = (read.clone(), said.clone());
            let part = crate::css::kept("part", (), move |_, cx| {
                read.read(cx);
                said.borrow_mut().push(provided::<Scope>().is_some());
                div()
            });
            MessageMotion::new("motion", vec![], vec![], part).into_any_element()
        });
        scoped.borrow_mut().clear();
        word.update(cx, |_, cx| cx.notify());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let scoped = scoped.borrow();
        assert!(
            !scoped.is_empty() && scoped.iter().all(|within| *within),
            "{scoped:?}"
        );
    }
    /// What a kept message reads of the scope is no reason to draw it again while nothing moves.
    #[test]
    fn the_scope_is_the_same_one_until_a_message_comes() {
        let mut app = app();
        let (thread, given) = (
            Rc::new(RefCell::new(vec![SharedString::from("one")])),
            Rc::new(RefCell::new(Vec::<Rc<Scope>>::new())),
        );
        let (held, said) = (thread.clone(), given.clone());
        let cx = open(&mut app, move |_, _| {
            let said = said.clone();
            let part = crate::css::kept("part", (), move |_, _| {
                (said.borrow_mut()).push(provided::<Scope>().expect("a scope"));
                div()
            });
            MessageMotion::new("motion", vec![], held.borrow().clone(), part).into_any_element()
        });
        after(Duration::from_millis(400), cx);
        frame(cx);
        let last_two = || {
            let given = given.borrow();
            let [.., one, two] = &given[..] else {
                panic!("drawn twice");
            };
            Rc::ptr_eq(one, two)
        };
        assert!(last_two(), "nothing moved");
        thread.borrow_mut().push("two".into());
        frame(cx);
        assert!(!last_two(), "a message came");
        after(Duration::from_millis(1500), cx);
        frame(cx);
        frame(cx);
        assert!(last_two(), "it has come");
    }
}
