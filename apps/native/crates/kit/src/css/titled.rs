//! An element's `title`: a few plain words by the pointer once it has rested on the element, as a browser shows them.
//! Of one element inside another, the inner's.

use std::{
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gpui_kit::{
    AnyElement, AnyTooltip, App, AppContext as _, Bounds, Context, Element, ElementId, EntityId,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, IntoElement, KeyDownEvent,
    LayoutId, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point, Refineable as _,
    Render, ScrollEvent, SharedString, Styled as _, Task, Window, WindowId, div, point, px,
};

use crate::{
    ActiveTheme as _,
    fonts::Family,
    noted::noted,
    text::{Line, Type, Typed as _},
    theme::colour,
};

/// How long the pointer rests before the words show, and how long they stay, as Chromium has both.
const AFTER: Duration = Duration::from_millis(500);
const FOR: Duration = Duration::from_secs(10);
/// How far under the pointer they stand, clear of its arrow.
const UNDER: f32 = 18.;
/// How wide they are at the most, before they wrap.
const WIDEST: f32 = 400.;
/// The room on either side of them.
const PAD: f32 = 7.;

static LEFT_OUT: AtomicBool = AtomicBool::new(false);

/// Leaves every title out, or shows them again: a browser's stand outside its page, so the web's captures have none.
pub fn leave_out(left_out: bool) {
    LEFT_OUT.store(left_out, Ordering::Relaxed);
}

/// Whether `title` is shown: it says something, and titles aren't left out.
pub(super) fn shows(title: Option<&SharedString>) -> bool {
    title.is_some_and(|title| !title.trim().is_empty()) && !LEFT_OUT.load(Ordering::Relaxed)
}

/// The element a window's pointer rests on, and its words as they show.
#[derive(Default)]
struct Resting {
    on: Option<ElementId>,
    /// Whether an element inside has taken the move being heard.
    taken: bool,
    shown: Option<(gpui_kit::Entity<Words>, Point<Pixels>)>,
    /// The part of the window the element is drawn in: it alone is drawn again as they show and go.
    part: Option<EntityId>,
    /// Shows them, then puts them away.
    waits: Option<Task<()>>,
}

#[derive(Default)]
struct Titles(HashMap<WindowId, Resting>);

fn resting<R>(window: &Window, cx: &mut App, with: impl FnOnce(&mut Resting) -> R) -> R {
    let id = window.window_handle().window_id();
    noted::<Titles, _>(cx, |titles| with(titles.0.entry(id).or_default()))
}

/// Puts the words away; the pointer has to leave the element and come back for them.
fn put_away(window: &Window, cx: &mut App) {
    let (waits, shown, part) = resting(window, cx, |resting| {
        (resting.waits.take(), resting.shown.take(), resting.part)
    });
    drop(waits);
    if let (Some(_), Some(part)) = (shown, part) {
        cx.notify(part);
    }
}

struct Words(SharedString);

/// How wide the widest line of `words` is in `kind`, none of them wrapped.
fn widest_line(words: &str, kind: Type, window: &Window) -> Pixels {
    let mut text = window.text_style();
    text.refine(div().type_style(kind).text_style());
    let size = text.font_size.to_pixels(window.rem_size());
    (words.lines())
        .map(|line| {
            let run = text.to_run(line.len());
            (window.text_system())
                .shape_line(line.to_owned().into(), size, &[run], None)
                .width
        })
        .fold(px(0.), Pixels::max)
}

impl Render for Words {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.theme().tokens;
        let kind = Type::new(400., 11.5, Line::Times(1.4), Family::Sans);
        // GPUI lays a tooltip out as narrow as it goes, which would wrap the words at each letter: they say how wide
        // they are, up to the widest.
        let wide = widest_line(&self.0, kind, window).ceil() + px(2. * (PAD + 1.));
        div()
            .w(wide.min(px(WIDEST)))
            .px(px(PAD))
            .py(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(colour(tokens.line_2))
            .bg(colour(tokens.float))
            .shadow_md()
            .type_style(kind)
            .text_color(colour(tokens.t_1))
            .child(self.0.clone())
    }
}

/// `child`, with the words of its `title`.
pub(super) struct Titled {
    child: AnyElement,
    key: ElementId,
    title: SharedString,
}

impl Titled {
    /// `child` as it is where titles are left out, or `title` says nothing.
    pub(super) fn of(
        child: AnyElement,
        key: Option<ElementId>,
        title: &SharedString,
    ) -> AnyElement {
        if !shows(Some(title)) {
            return child;
        }
        Titled {
            child,
            key: key
                .unwrap_or_else(|| ElementId::from(SharedString::from(format!("title-{title}")))),
            title: title.clone(),
        }
        .into_any_element()
    }
}

/// `child`, drawn of GPUI's own elements, with a `title`: an [`El`](super::El) says its own by `.attr("title", …)`.
pub fn titled(child: impl IntoElement, key: ElementId, title: &SharedString) -> AnyElement {
    Titled::of(child.into_any_element(), Some(key), title)
}

impl Element for Titled {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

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
        (self.child.request_layout(window, cx), ())
    }

    fn again(&mut self, _: &mut Self::RequestLayoutState, _: Self::PrepaintState) -> bool {
        self.child.again()
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.child.prepaint(window, cx);
        // Over what is in it, which would keep the pointer to itself (a button), and lets it through.
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let shown = resting(window, cx, |resting| {
            let ours = resting.on.as_ref() == Some(&self.key);
            resting.shown.clone().filter(|_| ours)
        });
        // Not read with the page: a browser's aren't on it.
        #[cfg(feature = "test-support")]
        let read = window.keeps_painted_text();
        #[cfg(not(feature = "test-support"))]
        let read = false;
        if !read && let Some((view, at)) = shown {
            let key = self.key.clone();
            window.set_tooltip(AnyTooltip {
                view: view.into(),
                mouse_position: at + point(px(0.), px(UNDER)),
                check_visible_and_update: Rc::new(move |_, window, cx| {
                    resting(window, cx, |resting| {
                        resting.on.as_ref() == Some(&key) && resting.shown.is_some()
                    })
                }),
            });
        }
        hitbox
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (hitbox, key, title) = (hitbox.clone(), self.key.clone(), self.title.clone());
        let part = window.current_view();
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
            if phase.capture() {
                return resting(window, cx, |resting| resting.taken = false);
            }
            let hovered = hitbox.is_hovered(window);
            let (ours, taken) = resting(window, cx, |resting| {
                (resting.on.as_ref() == Some(&key), resting.taken)
            });
            // What is drawn last hears first: an element inside another before it.
            if !hovered || taken {
                if ours {
                    put_away(window, cx);
                    resting(window, cx, |resting| resting.on = None);
                }
                return;
            }
            if !ours {
                put_away(window, cx);
            }
            resting(window, cx, |resting| {
                (resting.taken, resting.on, resting.part) = (true, Some(key.clone()), Some(part));
            });
            if !ours {
                rest(title.clone(), part, window, cx);
            }
        });
        window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
            if phase.capture() {
                put_away(window, cx);
            }
        });
        window.on_mouse_event(|_: &ScrollEvent, phase, window, cx| {
            if phase.capture() {
                put_away(window, cx);
            }
        });
        window.on_key_event(|_: &KeyDownEvent, phase, window, cx| {
            if phase.capture() {
                put_away(window, cx);
            }
        });
        self.child.paint(window, cx);
    }
}

/// Shows `title` once the pointer has rested, and puts it away in time.
fn rest(title: SharedString, part: EntityId, window: &mut Window, cx: &mut App) {
    let waits = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(AFTER).await;
        let shown = cx.update(|window, cx| {
            let words = cx.new(|_| Words(title));
            let at = window.mouse_position();
            resting(window, cx, |resting| resting.shown = Some((words, at)));
            cx.notify(part);
        });
        if shown.is_err() {
            return;
        }
        cx.background_executor().timer(FOR).await;
        cx.update(|window, cx| {
            resting(window, cx, |resting| resting.shown = None);
            cx.notify(part);
        })
        .ok();
    });
    resting(window, cx, |resting| resting.waits = Some(waits));
}

/// The words shown in a window now, for a test.
#[cfg(feature = "test-support")]
pub fn said(window: &Window, cx: &mut App) -> Option<SharedString> {
    let shown = resting(window, cx, |resting| resting.shown.clone())?;
    Some(shown.0.read(cx).0.clone())
}
