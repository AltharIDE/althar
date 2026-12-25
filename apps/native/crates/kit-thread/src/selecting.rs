//! A conversation whose words can be selected, with what can be done with them over them (`thread/SelectedWords`): the
//! words are the kit's selection ([`althar_kit::text::Selection`]), which whoever holds the conversation keeps, and the
//! sheet is [`SelectedWords`]. Quote puts what an agent said of them in the conversation's composer, Ask starts an
//! aside about them, and Q quotes them from the keyboard.
//!
//! What it wraps is what shows of the conversation: the box that scrolls it. The words are read as the selection
//! settles, never as it scrolls, which only moves the sheet; it goes while they are out of sight.
//!
//! A press in the conversation gives it the focus, as one on a page takes it from the field: the keys are then the
//! selection's, to select all of it, to copy or to quote, and not the composer's.

use std::rc::Rc;

use althar_kit::{
    primitives::WithOverlay,
    text::{Selection, selectable},
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Styled as _, Subscription, Window, canvas, div,
};

use crate::selected_words::{Press, Rect, SelectedWords, Sight, place, quotes, selected};

type OnWords = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What a conversation does with the words selected in it, and the selection.
#[derive(Clone)]
pub struct Selecting {
    selection: Entity<Selection>,
    on_quote: Option<OnWords>,
    on_ask: Option<OnWords>,
}

impl Selecting {
    pub fn new(selection: &Entity<Selection>) -> Selecting {
        Selecting {
            selection: selection.clone(),
            on_quote: None,
            on_ask: None,
        }
    }

    /// Puts the words in the conversation's composer, quoted. Q does too, while they are selected. Without it, no
    /// Quote.
    pub fn on_quote(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Selecting {
        self.on_quote = Some(Rc::new(on));
        self
    }

    /// Starts an aside about them, as the coordinator's conversation does. Without it, no Ask in an aside.
    pub fn on_ask(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Selecting {
        self.on_ask = Some(Rc::new(on));
        self
    }

    /// `shown`, what shows of the conversation, with its words to select: as large as the room it is given.
    pub fn over(self, id: impl Into<ElementId>, shown: impl IntoElement) -> SelectingOver {
        SelectingOver {
            id: id.into(),
            selecting: self,
            shown: shown.into_any_element(),
        }
    }

    /// Does `on` with the words, and lets the selection go.
    fn done(&self, on: &OnWords) -> impl Fn(&str, &mut Window, &mut App) + 'static {
        let (on, selection) = (on.clone(), self.selection.clone());
        move |words, window, cx| {
            on(words, window, cx);
            selection.update(cx, |selection, cx| selection.clear(cx));
        }
    }
}

/// See [`Selecting::over`].
#[derive(IntoElement)]
pub struct SelectingOver {
    id: ElementId,
    selecting: Selecting,
    shown: AnyElement,
}

/// What is kept from one frame to the next.
struct Kept {
    focus: FocusHandle,
    /// What an agent said of the words selected, as they were read once the selection settled.
    words: Option<String>,
    /// Where the sheet stands over them: nowhere while they are out of sight.
    at: Option<(f32, f32)>,
    _settles: Subscription,
}

impl RenderOnce for SelectingOver {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SelectingOver {
            id,
            selecting,
            shown,
        } = self;
        let selection = selecting.selection.clone();
        let kept = window.use_keyed_state((id.clone(), "selecting"), cx, |_, cx| Kept {
            focus: cx.focus_handle(),
            words: None,
            at: None,
            _settles: cx.observe(&selection, |kept: &mut Kept, selection, cx| {
                let selection = selection.read(cx);
                let settled = !selection.is_dragging() && !selection.is_empty();
                kept.words = settled.then(|| selected(selection)).flatten();
                if kept.words.is_none() {
                    kept.at = None;
                }
                cx.notify();
            }),
        });
        let focus = kept.read(cx).focus.clone();
        selection.update(cx, |selection, _| selection.keyed(&focus));
        let offered = selecting.on_quote.is_some() || selecting.on_ask.is_some();
        let (focus, words, at) = {
            let kept = kept.read(cx);
            (kept.focus.clone(), kept.words.clone(), kept.at)
        };
        let words = words.filter(|_| offered);

        // The sheet, drawn over the page where the words are in the window.
        let sheet = words.clone().zip(at).map(|(words, at)| {
            let mut sheet = SelectedWords::new((id.clone(), "sheet"), at, words);
            if let Some(on) = &selecting.on_quote {
                sheet = sheet.on_quote(selecting.done(on));
            }
            if let Some(on) = &selecting.on_ask {
                sheet = sheet.on_ask(selecting.done(on));
            }
            let room = window.viewport_size();
            div()
                .relative()
                .w(room.width)
                .h(room.height)
                .child(sheet)
                .into_any_element()
        });

        // Where the words are is known once the conversation is laid out: read after it, and followed on the next frame.
        let follow = canvas(
            {
                let kept = kept.clone();
                move |bounds, window, cx| {
                    let to = kept.read(cx).words.as_ref().and_then(|_| {
                        let words = selection.read(cx).bounds()?;
                        let shown = bounds.intersect(&window.content_mask().bounds);
                        let rect = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| Rect {
                            left: f32::from(bounds.left()),
                            top: f32::from(bounds.top()),
                            width: f32::from(bounds.size.width),
                            height: f32::from(bounds.size.height),
                        };
                        let height = f32::from(window.viewport_size().height);
                        place(rect(words), Sight::of(rect(shown), &[], height))
                    });
                    if kept.read(cx).at != to {
                        kept.update(cx, |kept, _| kept.at = to);
                        window.refresh();
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();

        let conversation = div()
            .id(id.clone())
            .track_focus(&focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down({
                let quote = selecting.on_quote.as_ref().map(|on| selecting.done(on));
                let selection = selecting.selection.clone();
                move |event, window, cx| {
                    let stroke = &event.keystroke;
                    let commands = stroke.modifiers.secondary(cx)
                        && stroke.modifiers.number_of_modifiers() == 1;
                    // All of the conversation, drawn or not; a field in it with the keys selects its own.
                    if commands && stroke.key == "a" && focus.is_focused(window) {
                        selection.update(cx, |selection, cx| selection.select_all(cx));
                        window.refresh();
                        cx.stop_propagation();
                        return;
                    }
                    if commands && stroke.key == "c" && !selection.read(cx).is_empty() {
                        selection.update(cx, |selection, cx| selection.copy(cx));
                        window.refresh();
                        cx.stop_propagation();
                        return;
                    }
                    if focus.is_focused(window) && Selection::extended(&selection, event, cx) {
                        window.refresh();
                        cx.stop_propagation();
                        return;
                    }
                    let (Some(quote), Some(words)) = (&quote, &words) else {
                        return;
                    };
                    let held = event.keystroke.modifiers;
                    let press = Press {
                        key: &event.keystroke.key,
                        repeat: event.is_held,
                        default_prevented: window.default_prevented(),
                        meta: held.platform,
                        control: held.control,
                        alt: held.alt,
                        // Something in the conversation has the focus of its own: a field of a question's, say.
                        typing: !focus.is_focused(window),
                        composing: false,
                    };
                    if quotes(press) {
                        cx.stop_propagation();
                        window.prevent_default();
                        quote(words, window, cx);
                    }
                }
            })
            .child(selectable(&selecting.selection, shown))
            .child(follow);
        WithOverlay::new(id.clone(), conversation, sheet, 1)
    }
}

#[cfg(test)]
mod tests {
    //! What `packages/ui/tests/thread/SelectedWords/SelectedWords.test.tsx` does with the browser's selection, with the
    //! pointer and the keys; and what a browser does of its own: a drag past the edge, words copied, and words that
    //! stay selected while more of a message comes in.

    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use althar_kit::text::Selection;
    use althar_kit_reads::markdown::Markdown;
    use gpui_kit::{
        AppContext as _, Bounds, Entity, IntoElement as _, Modifiers, MouseButton,
        ParentElement as _, Pixels, Point, Role, Styled as _, TestAppContext, VisualTestContext,
        div, point, px,
    };

    use super::Selecting;
    use crate::{
        harness::{after, all, app, find, frame, key, node, open, press_on},
        part::{Held, IntoEl as _},
        task_face::TaskFace,
        thread::Thread,
        turn::Turn,
        virtual_blocks::{Block, Blocks, VirtualBlocks},
    };

    /// A conversation in a 300px pane, and what was asked of the words selected in it.
    #[derive(Clone)]
    struct Conversation {
        selection: Entity<Selection>,
        said: Rc<RefCell<String>>,
        quoted: Rc<RefCell<Vec<String>>>,
        asked: Rc<RefCell<Vec<String>>>,
        height: Rc<Cell<f32>>,
    }

    impl Conversation {
        fn new(app: &mut TestAppContext, said: &str) -> Conversation {
            Conversation {
                selection: app.new(|_| Selection::new()),
                said: Rc::new(RefCell::new(said.to_owned())),
                quoted: Rc::default(),
                asked: Rc::default(),
                height: Rc::new(Cell::new(300.)),
            }
        }

        fn selecting(&self) -> Selecting {
            let (quoted, asked) = (self.quoted.clone(), self.asked.clone());
            Selecting::new(&self.selection)
                .on_quote(move |words, _, _| quoted.borrow_mut().push(words.to_owned()))
                .on_ask(move |words, _, _| asked.borrow_mut().push(words.to_owned()))
        }

        fn show<'a>(
            &self,
            streaming: bool,
            app: &'a mut TestAppContext,
        ) -> &'a mut VisualTestContext {
            let this = self.clone();
            open(app, move |window, cx| {
                let words = Markdown::new("words", this.said.borrow().clone()).streaming(streaming);
                let turn = Turn::voice("turn", "Coordinator").held([Held::any(words)]);
                let thread = Thread::new("thread", "Conversation")
                    .held([Held::part(turn, window, cx)])
                    .into_el(window, cx);
                let face = TaskFace::new("face")
                    .selecting(this.selecting())
                    .composer(div().h(px(40.)))
                    .held([Held::El(thread)]);
                div()
                    .w(px(600.))
                    .h(px(this.height.get()))
                    .overflow_hidden()
                    .child(face)
                    .into_any_element()
            })
        }
    }

    /// Where a line of words is painted.
    fn line(words: &str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
        let lines = cx.update(|window, _| althar_kit::observe::painted_text(window));
        (lines.iter().find(|line| line.text.contains(words)))
            .unwrap_or_else(|| {
                panic!(
                    "no {words:?} in {:?}",
                    lines.iter().map(|line| &line.text).collect::<Vec<_>>()
                )
            })
            .bounds
    }

    fn start(line: Bounds<Pixels>) -> Point<Pixels> {
        point(line.left() + px(0.5), line.center().y)
    }

    fn end(line: Bounds<Pixels>) -> Point<Pixels> {
        point(line.right() + px(4.), line.center().y)
    }

    /// Pressed at one place, dragged to another and let go there.
    fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        frame(cx);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        frame(cx);
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        (0..3).for_each(|_| frame(cx));
    }

    const SAID: &str =
        "Three ways:\n\n1. Back off in the client.\n2. Queue them.\n3. Both, after two tries.\n";

    /// Squeezed out of sight as the pointer drags on, as by a panel that opens over it: there is nowhere in it to scroll.
    #[test]
    fn dragging_on_past_a_conversation_no_longer_in_sight_scrolls_nothing() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        let words = line("Queue them", cx);
        cx.simulate_mouse_down(start(words), MouseButton::Left, Modifiers::none());
        frame(cx);
        cx.simulate_mouse_move(end(words), MouseButton::Left, Modifiers::none());
        frame(cx);
        cx.update(|_, cx| assert!(talk.selection.read(cx).is_dragging()));
        talk.height.set(0.);
        let below = point(end(words).x, px(500.));
        for _ in 0..3 {
            cx.simulate_mouse_move(below, MouseButton::Left, Modifiers::none());
            cx.update(|window, _| window.refresh());
            frame(cx);
        }
        cx.update(|_, cx| assert!(talk.selection.read(cx).is_dragging()));
    }

    #[test]
    fn it_quotes_the_words_and_lets_the_selection_go() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        assert!(find(Role::Button, "Quote", cx).is_none());
        let words = line("Queue them", cx);
        drag(start(words), end(words), cx);
        let quote = node(Role::Button, "Quote", cx);
        // Over the words, in the middle of them.
        assert!(
            quote.bounds.bottom() < words.top() + px(1.),
            "{:?} over {words:?}",
            quote.bounds
        );
        press_on(&quote, cx);
        assert_eq!(*talk.quoted.borrow(), ["Queue them."]);
        assert!(cx.update(|_, cx| talk.selection.read(cx).is_empty()));
        assert!(find(Role::Button, "Quote", cx).is_none());
    }

    #[test]
    fn it_asks_in_an_aside_about_them() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        let words = line("Queue them", cx);
        drag(start(words), end(words), cx);
        let ask = node(Role::Button, "Ask in an aside", cx);
        press_on(&ask, cx);
        assert_eq!(*talk.asked.borrow(), ["Queue them."]);
        assert!(talk.quoted.borrow().is_empty());
    }

    #[test]
    fn it_quotes_with_q_and_with_nothing_selected_does_nothing() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        let words = line("Queue them", cx);
        cx.simulate_click(words.center(), Modifiers::none());
        key("q", cx);
        assert!(talk.quoted.borrow().is_empty());
        drag(start(words), end(words), cx);
        key("ctrl-q", cx);
        assert!(talk.quoted.borrow().is_empty());
        key("q", cx);
        key("q", cx);
        assert_eq!(*talk.quoted.borrow(), ["Queue them."]);
    }

    #[test]
    fn it_copies_the_words_from_the_keyboard() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        let (first, last) = (line("Queue them", cx), line("Both", cx));
        drag(start(first), end(last), cx);
        key("secondary-c", cx);
        let copied = cx
            .update(|_, cx| cx.read_from_clipboard())
            .and_then(|item| item.text());
        assert_eq!(
            copied.as_deref(),
            Some("Queue them.\nBoth, after two tries.")
        );
        // Copied, they stay selected.
        assert!(find(Role::Button, "Quote", cx).is_some());
    }

    fn selected(talk: &Conversation, cx: &mut VisualTestContext) -> String {
        cx.update(|_, cx| talk.selection.read(cx).text())
    }

    fn press(at: Point<Pixels>, modifiers: Modifiers, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(at, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(at, MouseButton::Left, modifiers);
        (0..3).for_each(|_| frame(cx));
    }

    #[test]
    fn a_press_with_shift_selects_from_where_it_was_pressed_before() {
        let mut app = app();
        let talk = Conversation::new(&mut app, SAID);
        let cx = talk.show(false, &mut app);
        let (first, last) = (line("Queue them", cx), line("Both", cx));
        press(start(first), Modifiers::none(), cx);
        assert_eq!(selected(&talk, cx), "");
        press(end(last), Modifiers::shift(), cx);
        assert_eq!(selected(&talk, cx), "Queue them.\nBoth, after two tries.");
        // Once more, nearer: from the same place.
        press(end(first), Modifiers::shift(), cx);
        assert_eq!(selected(&talk, cx), "Queue them.");
        // A plain one lets it go.
        press(end(last), Modifiers::none(), cx);
        assert_eq!(selected(&talk, cx), "");
    }

    #[test]
    fn shift_with_the_arrows_extends_what_is_selected_and_nothing_where_nothing_is() {
        let mut app = app();
        let talk = Conversation::new(&mut app, "One two three.\n\nFour five six.");
        let cx = talk.show(false, &mut app);
        let first = line("One two", cx);
        // On a page, with nothing selected, the keys select nothing.
        press(start(first), Modifiers::none(), cx);
        key("shift-right", cx);
        assert_eq!(selected(&talk, cx), "");
        press(start(first), Modifiers::none(), cx);
        cx.simulate_mouse_down(start(first), MouseButton::Left, Modifiers::none());
        frame(cx);
        let over = cx.update(|_, _| first.left() + first.size.width * 0.25);
        cx.simulate_mouse_move(
            point(over, first.center().y),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            point(over, first.center().y),
            MouseButton::Left,
            Modifiers::none(),
        );
        (0..3).for_each(|_| frame(cx));
        let dragged = selected(&talk, cx);
        assert!("One two three.".starts_with(&dragged) && !dragged.is_empty());
        key("shift-right", cx);
        assert_eq!(selected(&talk, cx).len(), dragged.len() + 1);
        key("shift-left", cx);
        assert_eq!(selected(&talk, cx), dragged);
        let (word, end) = match cfg!(target_os = "macos") {
            true => ("shift-alt-right", "shift-cmd-right"),
            false => ("shift-ctrl-right", "shift-end"),
        };
        key(end, cx);
        assert_eq!(selected(&talk, cx), "One two three.");
        key(word, cx);
        assert_eq!(selected(&talk, cx), "One two three.\n\nFour");
        key("shift-down", cx);
        assert_eq!(selected(&talk, cx), "One two three.\n\nFour five six.");
        key("shift-up", cx);
        assert!(selected(&talk, cx).len() <= "One two three.".len());
    }

    /// `count` paragraphs, the first `line 1`.
    fn paragraphs(count: usize) -> String {
        (1..=count)
            .map(|at| format!("line {at} of it\n\n"))
            .collect()
    }

    /// Held past the bottom edge, the thread scrolls and the selection goes on into what comes; let go, it stops.
    #[test]
    fn it_goes_on_selecting_as_the_pointer_is_held_past_the_edge() {
        let mut app = app();
        let talk = Conversation::new(&mut app, &paragraphs(60));
        let cx = talk.show(false, &mut app);
        past_the_edge(&talk, "line 60", cx);
    }

    /// Drags from a line in sight up past the top, then lets go: every line from there to where the pointer was held.
    fn past_the_edge(talk: &Conversation, last: &str, cx: &mut VisualTestContext) {
        // The thread opens at its bottom.
        let from = line(last, cx);
        cx.simulate_mouse_down(end(from), MouseButton::Left, Modifiers::none());
        frame(cx);
        cx.simulate_mouse_move(
            point(from.left(), px(-30.)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        (0..20).for_each(|_| after(Duration::from_millis(16), cx));
        cx.simulate_mouse_up(
            point(from.left(), px(-30.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        (0..3).for_each(|_| frame(cx));
        let text = cx.update(|_, cx| talk.selection.read(cx).text());
        // A blank line parts its paragraphs.
        let lines: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
        // More than the 300px pane ever shows at once, with none left out on the way.
        assert!(lines.len() > 12, "{lines:?}");
        assert!(lines.last().unwrap().starts_with(last), "{lines:?}");
        let numbers: Vec<usize> = (lines[1..].iter())
            .map(|line| line.split(' ').nth(1).unwrap().parse().unwrap())
            .collect();
        assert!(
            numbers.windows(2).all(|two| two[1] == two[0] + 1),
            "{numbers:?}"
        );
        // Let go, it neither scrolls nor selects any further.
        (0..5).for_each(|_| after(Duration::from_millis(16), cx));
        assert_eq!(cx.update(|_, cx| talk.selection.read(cx).text()), text);
    }

    /// From the thread's last message to its first, with those between never drawn: copied, they are there too.
    #[test]
    fn what_is_selected_across_messages_never_drawn_is_copied_with_them() {
        let mut app = app();
        let talk = Conversation::new(&mut app, "");
        let blocks = Blocks::new();
        blocks.set(
            (1..=200)
                .map(|at| Block {
                    key: format!("b{at}").into(),
                    ..Block::default()
                })
                .collect(),
        );
        let (this, shown) = (talk.clone(), blocks.clone());
        let cx = open(&mut app, move |_, _| {
            let drawn = VirtualBlocks::new(&shown, |at, window, cx| {
                let words = Markdown::new(("words", at), format!("line {} of it", at + 1));
                let turn = Turn::voice(("turn", at), "").held([Held::any(words)]);
                vec![Held::part(turn, window, cx)]
            });
            let face = TaskFace::new("face")
                .selecting(this.selecting())
                .blocks(&shown, drawn);
            div().w(px(600.)).h(px(300.)).child(face).into_any_element()
        });
        let last = line("line 199", cx);
        press(end(last), Modifiers::none(), cx);
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: last.center(),
            delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(1_000_000.))),
            ..Default::default()
        });
        (0..3).for_each(|_| frame(cx));
        let first = line("line 2 of", cx);
        press(start(first), Modifiers::shift(), cx);
        key("secondary-c", cx);
        frame(cx);
        let copied = (cx.update(|_, cx| cx.read_from_clipboard()))
            .and_then(|item| item.text())
            .expect("its words");
        let numbers: Vec<usize> = (copied.lines())
            .filter_map(|line| line.strip_prefix("line ")?.split(' ').next()?.parse().ok())
            .collect();
        assert_eq!(numbers, (2..=199).collect::<Vec<_>>());
        // The thread stays where it was read.
        assert!(!blocks.follows());
    }

    /// The same of a thread drawn in part, whose blocks come and go as it scrolls.
    #[test]
    fn it_goes_on_selecting_past_the_edge_of_a_thread_drawn_in_part() {
        let mut app = app();
        let talk = Conversation::new(&mut app, "");
        let blocks = Blocks::new();
        blocks.set(
            (1..=200)
                .map(|at| Block {
                    key: format!("b{at}").into(),
                    ..Block::default()
                })
                .collect(),
        );
        let this = talk.clone();
        let cx = open(&mut app, move |_, _| {
            let drawn = VirtualBlocks::new(&blocks, |at, window, cx| {
                let words = Markdown::new(("words", at), format!("line {} of it", at + 1));
                let turn = Turn::voice(("turn", at), "").held([Held::any(words)]);
                vec![Held::part(turn, window, cx)]
            });
            let face = TaskFace::new("face")
                .selecting(this.selecting())
                .blocks(&blocks, drawn);
            div().w(px(600.)).h(px(300.)).child(face).into_any_element()
        });
        let from = line("line 200", cx);
        cx.simulate_mouse_down(end(from), MouseButton::Left, Modifiers::none());
        frame(cx);
        cx.simulate_mouse_move(
            point(from.left(), px(-30.)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        (0..120).for_each(|_| after(Duration::from_millis(16), cx));
        cx.simulate_mouse_up(
            point(from.left(), px(-30.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        (0..3).for_each(|_| frame(cx));
        let text = cx.update(|_, cx| talk.selection.read(cx).text());
        let numbers: Vec<usize> = (text.lines())
            .filter_map(|line| line.strip_prefix("line ")?.split(' ').next()?.parse().ok())
            .collect();
        assert!(numbers.len() > 25, "{numbers:?}");
        assert!(
            numbers.windows(2).all(|two| two[1] == two[0] + 1),
            "{numbers:?}"
        );
        assert_eq!(numbers.last(), Some(&200));
    }

    /// Words selected in a message still being written stay the same words as more of it comes, and are quoted as such.
    #[test]
    fn it_keeps_the_words_as_more_of_the_message_comes_in() {
        let mut app = app();
        let talk = Conversation::new(&mut app, "One thing first.\n\nThen **another** thing");
        let cx = talk.show(true, &mut app);
        (0..60).for_each(|_| after(Duration::from_millis(50), cx));
        let words = line("One thing", cx);
        drag(start(words), end(words), cx);
        assert_eq!(
            cx.update(|_, cx| talk.selection.read(cx).text()),
            "One thing first."
        );
        for more in [
            " which goes on",
            ".\n\n- and a list",
            "\n- of two\n\nThe end.",
        ] {
            talk.said.borrow_mut().push_str(more);
            (0..40).for_each(|_| after(Duration::from_millis(50), cx));
            assert_eq!(
                cx.update(|_, cx| talk.selection.read(cx).text()),
                "One thing first."
            );
        }
        key("q", cx);
        assert_eq!(*talk.quoted.borrow(), ["One thing first."]);
    }

    /// The same in the paragraph being written, while the pointer is still selecting it.
    #[test]
    fn it_selects_the_paragraph_being_written_as_it_is() {
        let mut app = app();
        let talk = Conversation::new(&mut app, "A paragraph");
        let cx = talk.show(true, &mut app);
        (0..40).for_each(|_| after(Duration::from_millis(50), cx));
        let words = line("A paragraph", cx);
        cx.simulate_mouse_down(start(words), MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(end(words), Some(MouseButton::Left), Modifiers::none());
        frame(cx);
        talk.said.borrow_mut().push_str(" still being written.");
        (0..40).for_each(|_| after(Duration::from_millis(50), cx));
        // What was selected stays; what came after it isn't, until the pointer moves.
        assert_eq!(
            cx.update(|_, cx| talk.selection.read(cx).text()),
            "A paragraph"
        );
        let whole = line("being written", cx);
        cx.simulate_mouse_move(end(whole), Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(end(whole), MouseButton::Left, Modifiers::none());
        (0..3).for_each(|_| frame(cx));
        key("q", cx);
        assert_eq!(*talk.quoted.borrow(), ["A paragraph still being written."]);
    }

    /// Scrolled, the sheet follows the words, stays under the top of what shows while they start above it, and goes
    /// while they are out of sight.
    #[test]
    fn it_follows_the_words_as_the_conversation_scrolls() {
        let mut app = app();
        let talk = Conversation::new(&mut app, &paragraphs(60));
        let cx = talk.show(false, &mut app);
        let words = line("line 60", cx);
        drag(start(words), end(words), cx);
        let at = node(Role::Button, "Quote", cx).bounds.top();
        let wheel = |by: f32, cx: &mut VisualTestContext| {
            cx.simulate_event(gpui_kit::ScrollEvent {
                position: point(px(300.), px(120.)),
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(by))),
                ..Default::default()
            });
            (0..3).for_each(|_| frame(cx));
        };
        wheel(20., cx);
        assert_eq!(node(Role::Button, "Quote", cx).bounds.top(), at + px(20.));
        wheel(900., cx);
        assert!(all(Role::Button, "Quote", cx).is_empty());
        wheel(-900., cx);
        assert_eq!(node(Role::Button, "Quote", cx).bounds.top(), at + px(20.));
    }
}
