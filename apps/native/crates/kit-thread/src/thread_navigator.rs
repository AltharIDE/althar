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
//! Stops whose preview is ready stand in the nav as the card's own elements, so the nearer ticks' widening
//! (`:has(+ .stop:hover)`) reaches only those among them that are plain ticks.

use std::{rc::Rc, time::Duration};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    observe::Observe as _,
    control::focus_handle,
    primitives::{Align, HoverCard, HoverCardProvider, OpenWith, Placement, Pressable},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div,
};

use crate::part::{IntoEl, lazy};

pub mod navigation;

use navigation::{Reach, ThreadStop, Touched};

static STYLES: Module = Module::new("thread/ThreadNavigator/ThreadNavigator.module.css");

type OnGo = Rc<dyn Fn(&ThreadStop, &mut Window, &mut App)>;

/// A quiet tick per message of the conversation.
#[derive(IntoElement)]
pub struct ThreadNavigator {
    id: ElementId,
    stops: Vec<ThreadStop>,
    active: Option<SharedString>,
    reach: Option<Reach>,
    overflow: bool,
    label: Option<SharedString>,
    on_go: Option<OnGo>,
}

impl ThreadNavigator {
    pub fn new(id: impl Into<ElementId>, stops: Vec<ThreadStop>) -> ThreadNavigator {
        ThreadNavigator {
            id: id.into(),
            stops,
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

    /// The stops whose preview is ready around the navigator's view; every stop's where it isn't given.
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
    epoch: u64,
}

/// A stop's tick, as the button it is.
#[allow(clippy::too_many_arguments)]
fn tick(
    id: ElementId,
    label: SharedString,
    distance: usize,
    current: bool,
    focus: FocusHandle,
    opening: Option<(Option<bool>, Option<SharedString>)>,
    on_key: Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)>,
    on_press: Rc<dyn Fn(&mut Window, &mut App)>,
    on_click: Rc<dyn Fn(&mut Window, &mut App)>,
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
    let mut stop = el(&STYLES, "stop")
        .tag("button")
        .attr("data-distance", distance.to_string())
        .id(id)
        .pointer(pointer)
        .on(root)
        .finish(|stop| stop.observe().into_any_element());
    if current {
        stop = stop.attr("aria-current", "location");
    }
    stop.child(el(&STYLES, "tick").tag("span").attr("aria-hidden", "true"))
}

impl IntoEl for ThreadNavigator {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.thread_navigator;
        if !navigation::shown(self.overflow, self.stops.len()) {
            return El::new();
        }
        let id = self.id;
        let count = self.stops.len();
        let kept: Entity<Kept> = window.use_keyed_state((id.clone(), "navigator"), cx, |_, _| Kept::default());
        let button_id = |at: usize| -> ElementId { (id.clone(), format!("stop-{at}")).into() };
        let handles: Rc<Vec<FocusHandle>> = Rc::new(
            (0..count)
                .map(|at| focus_handle(&button_id(at), window, cx))
                .collect(),
        );
        // The stop the keys are on stays so after they leave, as the web's `focused` does.
        if let Some(at) = handles.iter().position(|handle| handle.is_focused(window))
            && kept.read(cx).touched.focused.as_ref() != Some(&self.stops[at].id)
        {
            let stop = self.stops[at].id.clone();
            kept.update(cx, |kept, _| kept.touched.focused = Some(stop));
        }
        let touched = kept.read(cx).touched.clone();
        let reach = self.reach.unwrap_or_else(|| Reach::all(count));
        let active_at = self
            .active
            .as_ref()
            .and_then(|active| self.stops.iter().position(|stop| &stop.id == active));
        let label: SharedString = self.label.unwrap_or_else(|| t.label.into());
        let on_go = self.on_go;
        let stops = Rc::new(self.stops);

        let mut nav = el(&STYLES, "navigator")
            .tag("nav")
            .attr("aria-label", label.clone())
            .on(div()
                .id((id.clone(), "nav"))
                .role(Role::Navigation)
                .aria_label(label))
            .observed();
        for (at, stop) in stops.iter().enumerate() {
            let ready = navigation::ready(at, stop, count, reach, &touched);
            let button = button_id(at);
            let name: SharedString = t.jump((at + 1) as f64, &stop.prompt).into();
            let distance = navigation::distance(at, active_at);
            let current = self.active.as_ref() == Some(&stop.id);
            let focus = handles[at].clone();
            let on_key: Rc<dyn Fn(&KeyDownEvent, &mut Window, &mut App)> = {
                let handles = handles.clone();
                Rc::new(move |event, window, cx| {
                    if event.is_held {
                        return;
                    }
                    if let Some(to) =
                        navigation::key_target(&event.keystroke.key, at, handles.len())
                    {
                        window.focus(&handles[to], cx);
                        cx.stop_propagation();
                    }
                })
            };
            let on_press: Rc<dyn Fn(&mut Window, &mut App)> = {
                let (kept, id) = (kept.clone(), stop.id.clone());
                Rc::new(move |_, cx| {
                    kept.update(cx, |kept, _| kept.touched.press = Some((id.clone(), ready)));
                })
            };
            let on_click: Rc<dyn Fn(&mut Window, &mut App)> = {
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
                nav = nav.child(tick(
                    button, name, distance, current, focus, None, on_key, on_press, on_click,
                    window, cx,
                ));
                continue;
            }
            let opener = OpenWith(Box::new({
                let focus = focus.clone();
                move |opening| {
                    (
                        lazy(move |window, cx| {
                            tick(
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
                let mut card = El::new().child(el(&STYLES, "prompt").tag("span").text(stop.prompt.clone()));
                if !stop.reply.is_empty() {
                    card = card.child(el(&STYLES, "reply").tag("span").text(stop.reply.clone()));
                }
                card
            };
            let said: SharedString = format!("{} {}", stop.prompt, stop.reply).trim().to_owned().into();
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
            nav = nav.element(
                HoverCard::new((id.clone(), format!("preview-{at}")), opener, card, said)
                    .focus(&focus)
                    .placement(Placement::Left)
                    .align(Align::Center)
                    .width(320.)
                    .on_open_change(shown),
            );
        }
        nav.finish(move |nav| {
            HoverCardProvider::new((id, "previews"))
                .delay(Duration::from_millis(100))
                .child(nav)
                .into_any_element()
        })
    }
}
