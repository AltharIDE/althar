//! One motion scope across a conversation and its composer (the renderer's `MessageMotion.tsx`): a message on its way
//! travels between the composer's queue and the thread, and back as it is taken again. The two lists are drawn by parts
//! that know nothing of each other, so the screen that holds both says what they hold ([`MessageMotion::new`]) and each
//! part asks, as it draws a message, whether it is in one ([`message`]): outside one, a message is only drawn.

use std::cell::RefCell;

use gpui_kit::{
    AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, RenderOnce, SharedString, Stateful, StyleRefinement, Styled,
    Window,
};

use crate::observe::Observe as _;

use super::list_motion::{Item, Lists, Options, Version, list_motion};

thread_local! {
    /// The scopes being drawn, the innermost last.
    static SCOPES: RefCell<Vec<Lists>> = const { RefCell::new(Vec::new()) };
}

/// What holds a conversation and its composer.
#[derive(IntoElement)]
pub struct MessageMotion {
    id: ElementId,
    version: Version,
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
            child: child.into_any_element(),
        }
    }
}

impl RenderOnce for MessageMotion {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lists = list_motion(self.id, self.version, Options::default(), window, cx);
        Scope {
            child: lists.root(self.child).into_any_element(),
            lists,
        }
    }
}

/// `said`, a message's own root as its part finishes it, which moves by `key` where it is drawn in a [`MessageMotion`];
/// `more` says the rest of the item there.
pub fn message(
    key: &SharedString,
    said: Stateful<Div>,
    more: impl FnOnce(Item<Said>) -> Item<Said>,
) -> AnyElement {
    match SCOPES.with(|scopes| scopes.borrow().last().cloned()) {
        Some(lists) => more(lists.item(key.clone(), Said(said))).into_any_element(),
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

/// The scope while what it holds is laid out, prepainted and painted: what it holds is made then.
struct Scope {
    lists: Lists,
    child: AnyElement,
}

impl Scope {
    fn within<R>(&mut self, draw: impl FnOnce(&mut AnyElement) -> R) -> R {
        SCOPES.with(|scopes| scopes.borrow_mut().push(self.lists.clone()));
        let drawn = draw(&mut self.child);
        SCOPES.with(|scopes| scopes.borrow_mut().pop());
        drawn
    }
}

impl Element for Scope {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.within(|child| child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(|child| child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(|child| child.paint(window, cx));
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

    use gpui_kit::{InteractiveElement as _, ParentElement as _, canvas, div, px};

    use super::*;
    use crate::primitives::harness::{after, app, frame, open};

    type Seen = Rc<RefCell<HashMap<SharedString, f32>>>;

    /// A message 20 high, saying where its top is drawn; made as it is laid out, as each part of a conversation is.
    #[derive(IntoElement)]
    struct Row(&'static str, Seen);

    impl RenderOnce for Row {
        fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
            let Row(key, seen) = self;
            let row = div().id(key).h(px(20.)).w(px(100.)).child(
                canvas(
                    move |bounds, _, _| {
                        seen.borrow_mut()
                            .insert(key.into(), f32::from(bounds.top()));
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
        let queued = seen.borrow()["one"];
        *sent.borrow_mut() = true;
        frame(cx);
        let leaving = seen.borrow()["one"];
        assert!(
            (leaving - queued).abs() < 20.,
            "it sets off from the queue: {queued}, {leaving}"
        );
        after(Duration::from_millis(1500), cx);
        frame(cx);
        assert!((seen.borrow()["one"] - (queued - 200.)).abs() < 1.);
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
}
