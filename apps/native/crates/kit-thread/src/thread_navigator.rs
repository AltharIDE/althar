//! `thread/ThreadNavigator`: a quiet tick per message of the conversation, down its edge: point or focus to preview,
//! press to return to it. The ticks nearest the one in view are brighter, and the ones by the pointer widen.
//!
//! What the web asks of its scroller natively comes from the host: the stops themselves
//! ([`navigation::index`] of what a thread drawn in part holds, `VirtualThread::stops`), the one being read
//! ([`navigation::active`] over `VirtualThread::top_of`), whether the thread overflows its view
//! ([`navigation::overflows`]) and the reach of the previews ([`navigation::Reach::of`] of the navigator's own
//! scroll). Pressing a stop calls [`ThreadNavigator::on_go`], which the host answers with
//! `VirtualThread::bring(key, GO_OFFSET)`. A thread drawn whole (the web's DOM branch) has no native counterpart:
//! every thread is drawn in part.
//!
//! Stops whose preview is ready stand in the nav as the card's own elements, no siblings to the stylesheet, so the
//! nearer ticks' widening (`:has(+ .stop:hover)`) is said here, by which stops are pointed at ([`widened`]).

use std::{rc::Rc, time::Duration};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::focus_handle,
    css::{self, El, Module, el},
    forced::{self, Kind},
    observe::Observe as _,
    primitives::{Align, HoverCard, HoverCardProvider, OpenWith, Placement, Pressable},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, Entity, EntityId, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Pixels, RenderOnce, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Window, div, point, px,
};

use crate::part::{IntoEl, lazy};

pub mod navigation;

use navigation::{Reach, ThreadStop, Touched};

static STYLES: Module = Module::new("thread/ThreadNavigator/ThreadNavigator.module.css");

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnKey = Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>;
type OnGo = Rc<dyn Fn(&ThreadStop, &mut Window, &mut App)>;

/// A quiet tick per message of the conversation.
#[derive(Clone, IntoElement)]
pub struct ThreadNavigator {
    id: ElementId,
    stops: Rc<Vec<ThreadStop>>,
    active: Option<SharedString>,
    reach: Option<Reach>,
    overflow: bool,
    label: Option<SharedString>,
    on_go: Option<OnGo>,
}

impl ThreadNavigator {
    pub fn new(id: impl Into<ElementId>, stops: impl Into<Rc<Vec<ThreadStop>>>) -> ThreadNavigator {
        ThreadNavigator {
            id: id.into(),
            stops: stops.into(),
            active: None,
            reach: None,
            overflow: true,
            label: None,
            on_go: None,
        }
    }

    /// The stop being read.
    pub fn active(mut self, active: Option<SharedString>) -> ThreadNavigator {
        self.active = active;
        self
    }

    /// The stops whose preview is ready; those around the navigator's own view where it isn't given.
    pub fn reach(mut self, reach: Reach) -> ThreadNavigator {
        self.reach = Some(reach);
        self
    }

    /// Whether the thread overflows its view: it is left out where it doesn't.
    pub fn overflow(mut self, overflow: bool) -> ThreadNavigator {
        self.overflow = overflow;
        self
    }

    /// The navigation's name, where not the words'.
    pub fn label(mut self, label: impl Into<SharedString>) -> ThreadNavigator {
        self.label = Some(label.into());
        self
    }

    /// A stop pressed: take the view to its message.
    pub fn on_go(
        mut self,
        on: impl Fn(&ThreadStop, &mut Window, &mut App) + 'static,
    ) -> ThreadNavigator {
        self.on_go = Some(Rc::new(on));
        self
    }

    /// Drawn again only as its stops, the one being read or its own view change, or what it hears of them does: the
    /// thread beside it scrolls in most frames, and a long one has a tick for each of hundreds of messages. What pressing a
    /// stop does stays as it was with the same stops.
    pub(crate) fn kept(self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let scroll = self.state(window, cx).read(cx).scroll.clone();
        let from = DrawnFrom {
            stops: self.stops.clone(),
            active: self.active.clone(),
            overflow: self.overflow,
            view: scroll.bounds().size.height,
        };
        css::kept((self.id.clone(), "kept"), from, move |window, cx| {
            self.clone().into_el(window, cx)
        })
    }

    fn state(&self, window: &mut Window, cx: &mut App) -> Entity<Kept> {
        window.use_keyed_state((self.id.clone(), "navigator"), cx, |_, _| Kept::default())
    }
}

/// What the navigator is drawn from, but for what it keeps itself.
struct DrawnFrom {
    stops: Rc<Vec<ThreadStop>>,
    active: Option<SharedString>,
    overflow: bool,
    /// How tall its own view is, which says whose previews are ready.
    view: Pixels,
}

impl PartialEq for DrawnFrom {
    fn eq(&self, other: &DrawnFrom) -> bool {
        Rc::ptr_eq(&self.stops, &other.stops)
            && self.active == other.active
            && self.overflow == other.overflow
            && self.view == other.view
    }
}

impl RenderOnce for ThreadNavigator {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

/// What the navigator keeps: what is being done to its stops, and a count that tells a stale timer from a fresh one.
#[derive(Default)]
struct Kept {
    touched: Touched,
    /// The stops pointed at, or that the keys are on, by their place.
    pointed: Vec<usize>,
    /// Its own scroll, and the stop last brought into its view, with how tall that was.
    scroll: ScrollHandle,
    kept_in_view: (Option<SharedString>, f32),
    epoch: u64,
}

/// How wide a tick near one pointed at is drawn, and how bright: none for one further away, or for that one, whose own
/// rule says it.
fn widened(at: usize, pointed: &[usize]) -> Option<&'static str> {
    match pointed.iter().map(|one| one.abs_diff(at)).min()? {
        1 => Some("0.8"),
        2 => Some("0.6"),
        3 => Some("0.4"),
        _ => None,
    }
}

/// A stop's tick, as the button it is.
#[allow(clippy::too_many_arguments)]
fn tick(
    (at, kept): (usize, Entity<Kept>),
    (was_pointed, wide): (bool, Option<&'static str>),
    navigator: EntityId,
    id: ElementId,
    label: SharedString,
    distance: usize,
    current: bool,
    focus: FocusHandle,
    opening: Option<(Option<bool>, Option<SharedString>)>,
    on_key: OnKey,
    on_press: Then,
    on_click: Then,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let forced = forced::take(Kind::new("button").attr("aria-label", &label));
    let mut pressable = Pressable::new(id.clone(), label, forced);
    pressable.focus = Some(focus);
    if let Some((expanded, description)) = opening {
        pressable.expanded = expanded;
        pressable.description = description;
    }
    pressable.slot.on_key_down = Some(on_key);
    pressable.slot.on_press = Some(Rc::new(move |_, window, cx| on_press(window, cx)));
    pressable.on_click = Some(Rc::new(move |_, window, cx| on_click(window, cx)));
    let (root, pointer) = pressable.build(window, cx);
    // The navigator is drawn again as one comes to be pointed at, and with it those around that one: said to it, and not
    // read of it here, so a change of anything else it keeps draws no stop.
    let pointed = pointer.hovered || pointer.focus_visible;
    if pointed != was_pointed {
        kept.update(cx, |kept, _| {
            kept.pointed.retain(|one| *one != at);
            if pointed {
                kept.pointed.push(at);
            }
        });
        window.on_next_frame(move |_, cx| cx.notify(navigator));
    }
    let mut mark = el(&STYLES, "tick").tag("span").attr("aria-hidden", "true");
    if let Some(by) = wide {
        mark = (mark.style("transform", format!("scaleX({by})"))).style("opacity", by);
    }
    let mut stop = el(&STYLES, "stop")
        .tag("button")
        .attr("data-distance", distance.to_string())
        .id(id)
        .pointer(pointer)
        .on(root)
        .finish(move |stop| {
            stop.aria(Aria {
                current: current.then_some(gpui_kit::accesskit::AriaCurrent::Location),
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        });
    if current {
        stop = stop.attr("aria-current", "location");
    }
    stop.child(mark)
}

/// What a stop is drawn from, but for what the navigator keeps.
#[derive(Clone)]
struct StopFrom {
    stops: Rc<Vec<ThreadStop>>,
    at: usize,
    ready: bool,
    distance: usize,
    current: bool,
    /// Whether the pointer or the keys were on it as the navigator was last drawn, and how wide those near it have it.
    pointed: (bool, Option<&'static str>),
}

impl PartialEq for StopFrom {
    fn eq(&self, other: &StopFrom) -> bool {
        Rc::ptr_eq(&self.stops, &other.stops)
            && (self.at, self.ready, self.distance) == (other.at, other.ready, other.distance)
            && (self.current, self.pointed) == (other.current, other.pointed)
    }
}

/// By its message, not its place: one indexed above it, as the thread loads what is earlier, leaves the keys where they are.
fn button_id(id: &ElementId, stop: &ThreadStop) -> ElementId {
    (id.clone(), SharedString::from(format!("stop-{}", stop.id))).into()
}

/// A stop, in the preview it opens where that is ready.
fn stop_of(
    id: &ElementId,
    from: &StopFrom,
    (kept, navigator): (&Entity<Kept>, &EntityId),
    handles: &Rc<Vec<FocusHandle>>,
    on_go: &Option<OnGo>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let StopFrom {
        stops,
        at,
        ready,
        distance,
        current,
        pointed,
    } = from.clone();
    let stop = &stops[at];
    let button = button_id(id, stop);
    let name: SharedString = words()
        .kit
        .thread
        .thread_navigator
        .jump((at + 1) as f64, &stop.prompt)
        .into();
    #[cfg(test)]
    window_tests::drawn(&name, ready);
    let focus = handles[at].clone();
    let on_key: OnKey = {
        let handles = handles.clone();
        Rc::new(move |event, window, cx| {
            if let Some(to) = navigation::key_target(&event.keystroke.key, at, handles.len()) {
                window.focus(&handles[to], cx);
                cx.stop_propagation();
            }
        })
    };
    let on_press: Then = {
        let (kept, id) = (kept.clone(), stop.id.clone());
        Rc::new(move |_, cx| {
            kept.update(cx, |kept, _| kept.touched.press = Some((id.clone(), ready)));
        })
    };
    let on_click: Then = {
        let (kept, stops, on_go) = (kept.clone(), stops.clone(), on_go.clone());
        Rc::new(move |window, cx| {
            kept.update(cx, |kept, _| kept.touched.press = None);
            if let Some(on_go) = &on_go {
                on_go(&stops[at], window, cx);
            }
            window.refresh();
        })
    };
    if !ready {
        return tick(
            (at, kept.clone()),
            pointed,
            *navigator,
            button,
            name,
            distance,
            current,
            focus,
            None,
            on_key,
            on_press,
            on_click,
            window,
            cx,
        )
        .into_any_element();
    }
    let opener = OpenWith(Box::new({
        let (focus, kept, navigator) = (focus.clone(), kept.clone(), *navigator);
        move |opening| {
            (
                lazy(move |window, cx| {
                    tick(
                        (at, kept),
                        pointed,
                        navigator,
                        button,
                        name,
                        distance,
                        current,
                        focus,
                        Some((opening.expanded, opening.description)),
                        on_key,
                        on_press,
                        on_click,
                        window,
                        cx,
                    )
                })
                .into_any_element(),
                true,
            )
        }
    }));
    let card = {
        // `.card`'s own column.
        let mut card = (El::new().style("display", "flex"))
            .style("flex-direction", "column")
            .style("gap", "6px")
            .child(el(&STYLES, "prompt").tag("span").text(stop.prompt.clone()));
        if !stop.reply.is_empty() {
            card = card.child(el(&STYLES, "reply").tag("span").text(stop.reply.clone()));
        }
        card
    };
    let said: SharedString = format!("{} {}", stop.prompt, stop.reply)
        .trim()
        .to_owned()
        .into();
    let shown = {
        let (kept, stop) = (kept.clone(), stop.id.clone());
        move |open: bool, window: &mut Window, cx: &mut App| {
            let epoch = kept.update(cx, |kept, _| {
                kept.epoch += 1;
                if open && !kept.touched.showing.contains(&stop) {
                    kept.touched.showing.push(stop.clone());
                }
                kept.epoch
            });
            if !open {
                // It stays ready a moment, so it shuts as it does anywhere.
                let (kept, stop) = (kept.downgrade(), stop.clone());
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(navigation::SHUTTING_MS))
                            .await;
                        cx.update(|window, cx| {
                            if let Some(kept) = kept.upgrade() {
                                kept.update(cx, |kept, _| {
                                    if kept.epoch == epoch {
                                        kept.touched.showing.retain(|one| *one != stop);
                                    }
                                });
                            }
                            window.refresh();
                        })
                        .ok();
                    })
                    .detach();
            }
            window.refresh();
        }
    };
    HoverCard::new(
        (
            id.clone(),
            SharedString::from(format!("preview-{}", stop.id)),
        ),
        opener,
        card,
        said,
    )
    .focus(&focus)
    .placement(Placement::Left)
    .align(Align::Center)
    .width(320.)
    .max_width(320.)
    .on_open_change(shown)
    .into_any_element()
}

impl IntoEl for ThreadNavigator {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.thread_navigator;
        if !navigation::shown(self.overflow, self.stops.len()) {
            return El::new();
        }
        let kept = self.state(window, cx);
        let id = self.id;
        let count = self.stops.len();
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            (self.stops.iter())
                .map(|stop| focus_handle(&button_id(&id, stop), window, cx))
                .collect(),
        );
        // The stop the keys are on stays so after they leave, as the web's `focused` does.
        if let Some(at) = handles.iter().position(|handle| handle.is_focused(window))
            && kept.read(cx).touched.focused.as_ref() != Some(&self.stops[at].id)
        {
            let stop = self.stops[at].id.clone();
            kept.update(cx, |kept, _| kept.touched.focused = Some(stop));
        }
        // What draws it, for a stop to have drawn again.
        let navigator = window.current_view();
        let touched = kept.read(cx).touched.clone();
        let pointed = kept.read(cx).pointed.clone();
        let active_at = self
            .active
            .as_ref()
            .and_then(|active| self.stops.iter().position(|stop| &stop.id == active));
        // The one being read stays in the navigator's own view, as either changes: a window made shorter.
        let scroll = kept.read(cx).scroll.clone();
        let (tall, view) = (
            count as f32 * navigation::STOP,
            f32::from(scroll.bounds().size.height),
        );
        let standing = (self.active.clone(), view);
        if kept.read(cx).kept_in_view != standing && view > 0. {
            let top = active_at.unwrap_or_default() as f32 * navigation::STOP;
            let at = -f32::from(scroll.offset().y);
            if let Some(to) = navigation::keep_in_view(top, navigation::STOP, at, view) {
                scroll.set_offset(point(px(0.), px(-to)));
            }
            kept.update(cx, |kept, _| kept.kept_in_view = standing);
        }
        let reach = self
            .reach
            .unwrap_or_else(|| Reach::of(-f32::from(scroll.offset().y), view, tall, count));
        let label: SharedString = self.label.unwrap_or_else(|| t.label.into());
        let on_go = self.on_go;
        let stops = self.stops;

        let mut nav = el(&STYLES, "navigator")
            .tag("nav")
            .attr("aria-label", label.clone())
            .on(div()
                .id((id.clone(), "nav"))
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .role(Role::Navigation)
                .aria_label(label));
        for (at, stop) in stops.iter().enumerate() {
            let from = StopFrom {
                stops: stops.clone(),
                at,
                ready: navigation::ready(at, stop, count, reach, &touched),
                distance: navigation::distance(at, active_at),
                current: self.active.as_ref() == Some(&stop.id),
                pointed: (pointed.contains(&at), widened(at, &pointed)),
            };
            let (id, kept) = (id.clone(), kept.clone());
            let (handles, on_go) = (handles.clone(), on_go.clone());
            let key = SharedString::from(format!("kept-{}", stop.id));
            nav = nav.element(css::kept(
                (id.clone(), key),
                from.clone(),
                move |window, cx| {
                    stop_of(
                        &id,
                        &from,
                        (&kept, &navigator),
                        &handles,
                        &on_go,
                        window,
                        cx,
                    )
                },
            ));
        }
        nav.finish(move |nav| {
            HoverCardProvider::new((id, "previews"))
                .delay(Duration::from_millis(100))
                .child(nav.observe())
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::widened;

    #[test]
    fn the_three_stops_either_side_of_one_pointed_at_widen_by_how_near_they_are() {
        let by = |pointed: &[usize]| -> Vec<Option<&str>> {
            (0..6).map(|at| widened(at, pointed)).collect()
        };
        assert_eq!(by(&[]), [None; 6]);
        assert_eq!(
            by(&[1]),
            [
                Some("0.8"),
                None,
                Some("0.8"),
                Some("0.6"),
                Some("0.4"),
                None
            ]
        );
        // Between two, the nearer one's.
        assert_eq!(widened(2, &[0, 3]), Some("0.8"));
    }
}

#[cfg(test)]
mod window_tests {
    //! The cases of the web's `ThreadNavigator.test.tsx`, six, at the navigator itself: the host (`Thread`, its
    //! scroller, `VirtualThread`) gives it its stops, the one being read and its reach, as `ThreadNavigator`'s builder
    //! says, and answers `on_go`. Skipped of them, as the browser's or the host's: the scroller's `scrollTop` and the
    //! `getBoundingClientRect` of the prompts, jsdom's `scrollHeight` and `clientHeight` mocks, and `requestAnimationFrame`:
    //! "jumps within its own scroller" is read here as `on_go` and `aria-current`; "takes the person to a message whose
    //! stop they pressed out of reach" as the stop's staying as it was while pressed, then `on_go`; "leaves short
    //! conversations and empty chats clear" as the navigator's own `overflow` and its stops.

    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
        rc::Rc,
    };

    use gpui_kit::{IntoElement as _, Modifiers, MouseButton, Role, VisualTestContext};

    use super::{
        ThreadNavigator,
        navigation::{Reach, ThreadStop},
    };
    use crate::flow_test::{Count, after, app, frame, keys, named, names, nodes, open, says};

    fn stop(at: usize, prompt: &str, reply: &str) -> ThreadStop {
        ThreadStop {
            id: format!("stop-{at}-{prompt}").into(),
            key: format!("key-{at}").into(),
            prompt: prompt.to_owned().into(),
            reply: reply.to_owned().into(),
        }
    }

    type Stops = Rc<RefCell<Vec<ThreadStop>>>;

    fn conversation(reply: &str, earlier: bool) -> Vec<ThreadStop> {
        let mut stops = Vec::new();
        if earlier {
            stops.push(stop(0, "Earlier question", "Earlier answer"));
        }
        stops.push(stop(1, "First question", reply));
        stops.push(stop(2, "Second question", "Second answer"));
        stops
    }

    fn long(count: usize) -> Vec<ThreadStop> {
        (0..count)
            .map(|at| {
                stop(
                    at,
                    &format!("Question {}", at + 1),
                    &format!("Answer {}", at + 1),
                )
            })
            .collect()
    }

    /// The stops of the window's navigator, as the host last gave them.
    fn navigator<'a>(
        app: &'a mut gpui_kit::TestAppContext,
        stops: &Stops,
        active: &Rc<RefCell<Option<String>>>,
        reach: &Rc<Cell<Option<Reach>>>,
        go: &Count,
    ) -> &'a mut VisualTestContext {
        let (stops, active, reach, go) = (stops.clone(), active.clone(), reach.clone(), go.clone());
        open(app, move |_, _| {
            let go = go.clone();
            let mut nav = ThreadNavigator::new("nav", stops.borrow().clone())
                .active(active.borrow().clone().map(Into::into))
                .on_go(move |_, _, _| go.bump());
            if let Some(reach) = reach.get() {
                nav = nav.reach(reach);
            }
            nav.into_any_element()
        })
    }

    /// Gives the stop the focus as a press does, and takes the pointer away, so what shows is the focus's.
    fn focus(at: usize, cx: &mut VisualTestContext) {
        let name = stops_of(cx).into_iter().nth(at).expect("the stop");
        let to = named(Role::Button, &name, cx)
            .expect("the stop")
            .bounds
            .center();
        crate::flow_test::click(to, cx);
        cx.simulate_mouse_move(
            gpui_kit::point(gpui_kit::px(900.), gpui_kit::px(700.)),
            None,
            Modifiers::none(),
        );
        frame(cx);
        after(std::time::Duration::from_millis(400), cx);
    }

    fn stops_of(cx: &mut VisualTestContext) -> Vec<String> {
        names(Role::Button, cx)
            .into_iter()
            .filter(|name| name.starts_with("Go to message"))
            .collect()
    }

    thread_local! {
        static READY: RefCell<HashMap<String, bool>> = RefCell::default();
    }

    /// What a stop was last drawn as: with its preview ready, or its tick alone. Nothing it shows or says tells them
    /// apart, as nothing of the web's does but Radix's `data-state` on its trigger.
    pub(super) fn drawn(name: &str, ready: bool) {
        READY.with_borrow_mut(|stops| stops.insert(name.to_owned(), ready));
    }

    /// Whether a stop's preview was ready as the navigator was last drawn.
    fn ready(name: &str, cx: &mut VisualTestContext) -> bool {
        assert!(
            named(Role::Button, name, cx).is_some(),
            "a stop named {name:?}"
        );
        READY.with_borrow(|stops| stops[name])
    }

    #[test]
    fn it_previews_a_message_and_its_answer_on_keyboard_focus_and_dismisses_on_escape() {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(conversation("First answer", false)));
        let cx = navigator(
            &mut app,
            &stops,
            &Rc::default(),
            &Rc::default(),
            &Count::default(),
        );
        assert_eq!(stops_of(cx).len(), 2);
        focus(0, cx);
        keys("end", cx);
        after(std::time::Duration::from_millis(400), cx);
        assert!(says("Second answer", cx), "End goes to the last stop");
        keys("home", cx);
        after(std::time::Duration::from_millis(400), cx);
        assert!(says("First question", cx));
        assert!(says("First answer", cx));
        assert!(!says("Second answer", cx));
        keys("escape", cx);
        after(std::time::Duration::from_millis(600), cx);
        assert!(!says("First answer", cx));
    }

    #[test]
    fn it_updates_streaming_previews_and_indexes_earlier_messages_only_when_opened() {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(conversation("First answer", false)));
        let cx = navigator(
            &mut app,
            &stops,
            &Rc::default(),
            &Rc::default(),
            &Count::default(),
        );
        // By the keys, which show its preview, as a press doesn't.
        focus(0, cx);
        keys("end", cx);
        keys("home", cx);
        *stops.borrow_mut() = conversation("The completed answer", true);
        frame(cx);
        assert_eq!(stops_of(cx).len(), 3);
        // The focus stays on the stop it was on, which is the second now.
        assert!(named(Role::Button, "Go to message 2: First question", cx).is_some());
        after(std::time::Duration::from_millis(400), cx);
        assert!(says("The completed answer", cx));
        *stops.borrow_mut() = conversation("Another update", false);
        frame(cx);
        assert_eq!(stops_of(cx).len(), 2);
        assert!(
            !stops_of(cx)
                .iter()
                .any(|name| name.contains("Earlier question"))
        );
    }

    #[test]
    fn it_jumps_to_the_message_pressed_and_follows_which_message_is_being_read() {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(conversation("First answer", false)));
        let (active, go) = (Rc::new(RefCell::new(None::<String>)), Count::default());
        *active.borrow_mut() = Some(stops.borrow()[0].id.to_string());
        let cx = navigator(&mut app, &stops, &active, &Rc::default(), &go);
        let current = |name: &str, cx: &mut VisualTestContext| {
            nodes(cx).into_iter().any(|node| {
                node.node.label() == Some(name)
                    && node.said.as_ref().is_some_and(|said| {
                        said.attrs
                            .iter()
                            .any(|(key, value)| key == "aria-current" && value == "location")
                    })
            })
        };
        assert!(current("Go to message 1: First question", cx));
        assert!(!current("Go to message 2: Second question", cx));
        let second =
            named(Role::Button, "Go to message 2: Second question", cx).expect("the second");
        crate::flow_test::click(second.bounds.center(), cx);
        assert_eq!(go.get(), 1);
        *active.borrow_mut() = Some(stops.borrow()[1].id.to_string());
        frame(cx);
        assert!(current("Go to message 2: Second question", cx));
        *active.borrow_mut() = Some(stops.borrow()[0].id.to_string());
        frame(cx);
        assert!(current("Go to message 1: First question", cx));
    }

    /// The message being read has its stop in view in a window made shorter, too.
    #[test]
    fn the_stop_being_read_stays_in_view_as_the_window_gets_shorter() {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(long(60)));
        let active = Rc::new(RefCell::new(Some(stops.borrow()[25].id.to_string())));
        let cx = navigator(&mut app, &stops, &active, &Rc::default(), &Count::default());
        let mut stands = |height: f32| {
            cx.simulate_resize(gpui_kit::size(gpui_kit::px(1000.), gpui_kit::px(height)));
            frame(cx);
            frame(cx);
            let nav =
                named(Role::Navigation, "Conversation navigation", cx).expect("the navigator");
            let stop = named(Role::Button, "Go to message 26: Question 26", cx).expect("its stop");
            let (nav, stop) = (nav.bounds, stop.bounds);
            assert!(
                stop.top() >= nav.top() && stop.bottom() <= nav.bottom(),
                "{stop:?} in {nav:?}, a window {height} tall"
            );
            nav.size.height
        };
        let tall = stands(800.);
        assert!(stands(300.) < tall);
    }

    #[test]
    fn it_readies_the_previews_of_the_messages_its_view_can_reach_and_of_one_the_keys_come_to_from_afar()
     {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(long(100)));
        let reach = Rc::new(Cell::new(Some(Reach::of(0., 400., 1500., 100))));
        let cx = navigator(&mut app, &stops, &Rc::default(), &reach, &Count::default());
        let all = stops_of(cx);
        assert_eq!(all.len(), 100);
        assert!(ready(&all[10], cx));
        assert!(!ready(&all[60], cx));
        assert!(ready(&all[99], cx));
        // The keys come to a stop out of reach: it keeps the focus, and shows its preview as any stop does.
        focus(10, cx);
        keys("end", cx);
        for _ in 0..4 {
            keys("up", cx);
        }
        frame(cx);
        after(std::time::Duration::from_millis(400), cx);
        assert!(ready(&all[95], cx));
        assert!(says("Answer 96", cx));
        // Scrolled to, the stops in view are ready.
        reach.set(Some(Reach::of(900., 400., 1500., 100)));
        frame(cx);
        assert!(ready("Go to message 61: Question 61", cx));
    }

    #[test]
    fn it_takes_the_person_to_a_message_whose_stop_they_pressed_out_of_reach_drawing_the_stop_as_it_was_until_the_press_is_over()
     {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(long(100)));
        let reach = Rc::new(Cell::new(Some(Reach::of(0., 400., 1500., 100))));
        let go = Count::default();
        let cx = navigator(&mut app, &stops, &Rc::default(), &reach, &go);
        let name = "Go to message 61: Question 61";
        assert!(!ready(name, cx));
        // Pressed, it takes the focus, as a button does, and the view scrolls to it: both would ready its preview.
        let at = named(Role::Button, name, cx)
            .expect("the stop")
            .bounds
            .center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        frame(cx);
        reach.set(Some(Reach::of(900., 400., 1500., 100)));
        frame(cx);
        // Released, the click lands on the tick the press began on: still there, as it was.
        assert!(!ready(name, cx));
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        frame(cx);
        assert_eq!(go.get(), 1);
        // Then its preview is ready, and the focus stays on it: it shows, as on any stop focused.
        after(std::time::Duration::from_millis(400), cx);
        assert!(ready(name, cx));
        assert!(says("Answer 61", cx));
    }

    #[test]
    fn it_leaves_short_conversations_and_empty_chats_clear() {
        let mut app = app();
        let stops: Stops = Rc::new(RefCell::new(conversation("First answer", false)));
        let cx = open(&mut app, {
            let stops = stops.clone();
            move |_, _| {
                ThreadNavigator::new("nav", stops.borrow().clone())
                    .overflow(false)
                    .into_any_element()
            }
        });
        assert!(named(Role::Navigation, "Conversation navigation", cx).is_none());
        *stops.borrow_mut() = Vec::new();
        frame(cx);
        assert!(named(Role::Navigation, "Conversation navigation", cx).is_none());

        let mut app = crate::flow_test::app();
        let cx = open(&mut app, |_, _| {
            ThreadNavigator::new("nav", Vec::new()).into_any_element()
        });
        assert!(named(Role::Navigation, "Conversation navigation", cx).is_none());
    }
}
