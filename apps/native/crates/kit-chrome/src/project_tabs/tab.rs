//! One tab: the button that shows it, what waits on you there, and its ×.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{El, State, el},
    forced::{self, Kind},
    foundations::{IconName, ProjectMark},
    observe::{Observe as _, ObservePart as _},
    primitives::{ClickHandler, IconButton, IconButtonSize, Pressable, Tipped as _},
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, SharedString, StyleRefinement, Window,
    div,
};

use crate::{OnPress, turning::Cross};

use super::{ProjectTab, STYLES, plus::Classed};

/// What a tab's button is named: its words, then what is said after them.
pub(super) fn named(name: &str, after: &[String]) -> SharedString {
    let t = words().kit.chrome.project_tabs;
    let mut said = name.to_owned();
    for more in after {
        said.push(' ');
        said.push_str(&t.after(more));
    }
    said.into()
}

pub(super) fn yours_said(n: u32) -> String {
    words().kit.chrome.project_tabs.yours(f64::from(n))
}

/// Something waits on you: a violet dot beside a tab's name (its words are the tab's name).
pub(super) fn dot(n: u32, id: gpui_kit::ElementId) -> Option<El> {
    (n > 0).then(|| yours("yours", id))
}

/// `<span className={s.yours} aria-hidden>`: the dot, named as the web's motion capture names it where it turns into
/// the tab's × (it swells and fades), by its class.
pub(super) fn yours(class: &'static str, id: gpui_kit::ElementId) -> El {
    el(&STYLES, class)
        .tag("span")
        .attr("aria-hidden", "true")
        .id(id.clone())
        .on(div().id(id))
        .finish(|dot| dot.part("yours").into_any_element())
}

/// What a tab's button does where it is pressed or pointed at.
pub(super) struct Select {
    pub id: gpui_kit::ElementId,
    pub name: SharedString,
    pub current: bool,
    pub on_click: Option<ClickHandler>,
    pub on_preview: Option<OnPress>,
    /// `onKeyDown`, where the tab can be moved by key.
    pub on_key: Option<OnKey>,
    /// `onPointerDown`, where the tab can be dragged: the press that may become a drag.
    pub on_down: Option<OnDown>,
}

pub(super) type OnDown = Rc<dyn Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut App)>;

pub(super) type OnKey = Rc<dyn Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App)>;

/// `<button className={s.select}>`: its content is the caller's.
pub(super) fn select(select: Select, window: &mut Window, cx: &mut App) -> El {
    let forced = forced::take(Kind::new("button"));
    let mut slot = Slotted::default();
    if let Some(preview) = select.on_preview.clone() {
        slot.on_hover = Some(Rc::new(move |hovered: &bool, window, cx| {
            if *hovered {
                preview(window, cx);
            }
        }));
    }
    let focus = althar_kit::control::focus_handle(&select.id, window, cx);
    // `onFocus`: reached by keyboard, before it is pressed.
    if let Some(preview) = &select.on_preview {
        let was = window.use_keyed_state((select.id.clone(), "was-focused"), cx, |_, _| false);
        let now = focus.is_focused(window);
        if now != *was.read(cx) {
            was.update(cx, |was, _| *was = now);
            if now {
                preview(window, cx);
            }
        }
    }
    let (root, pointer) = Pressable {
        on_click: select.on_click,
        slot,
        focus: Some(focus),
        ..Pressable::new(select.id.clone(), select.name, forced)
    }
    .build(window, cx);
    let current = select.current;
    let root = match select.on_key {
        Some(on_key) => root.on_key_down(move |event, window, cx| on_key(event, window, cx)),
        None => root,
    };
    let root = match select.on_down {
        Some(on_down) => root
            .on_mouse_down(gpui_kit::MouseButton::Left, move |event, window, cx| {
                on_down(event, window, cx)
            }),
        None => root,
    };
    let mut button = el(&STYLES, "select")
        .tag("button")
        .id(select.id)
        .pointer(pointer)
        .on(root)
        .finish(move |host| {
            host.aria(Aria {
                current: current.then_some(AriaCurrent::Page),
                ..Aria::default()
            })
            .observe()
            .into_any_element()
        });
    if current {
        button = button.attr("aria-current", "page");
    }
    button
}

/// `<IconButton icon="close" size="small" className={s.close}>`: the tab's ×.
///
/// `turns`, where the tab has a dot too (`.tab:has(.yours) .close svg`): whether the tab is pointed at, so the ×
/// turns up out of the dot, as it does where the keyboard reaches it.
pub(super) fn close_button(
    id: gpui_kit::ElementId,
    label: SharedString,
    on_click: Option<OnPress>,
    turns: Option<bool>,
    dragging: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    // A tab being dragged has the pointer (the web's `setPointerCapture`): no × it passes over says its name.
    let mut button = IconButton::new(id.clone(), IconName::Close, label)
        .size(IconButtonSize::Small)
        .tooltip_shut(dragging);
    // A `States` cell's forced focus is the keyboard's: `.close:focus-visible` and `.tab:has(.close:focus-visible)`.
    let known: gpui_kit::ElementId = (id.clone(), "close").into();
    let forced_focus = (button.forced().or(forced::on_control(&known))).focus_visible;
    if let Some(on_click) = on_click {
        // Over the tab's own button, which it doesn't also press.
        button = button.on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx)
        });
    }
    let tip: gpui_kit::ElementId = (id.clone(), "tip").into();
    // The focus its tooltip gives it, by the same name: `.close:focus-visible` shows the × the keyboard reached,
    // and `.tab:has(.close:focus-visible)` turns the tab's dot into it.
    let focus = althar_kit::control::focus_handle(&(tip.clone(), "button").into(), window, cx);
    let reached = focus.is_focused(window) && althar_kit::control::focus_shows(window);
    // The × shown by its own CSS (`.tab:hover .close`), which a story's forced hover reaches the engine by.
    let lit = Rc::new(Cell::new(false));
    if let Some(pointed) = turns {
        let cross = Cross::new((id.clone(), "glyph"), pointed || reached || forced_focus);
        button = button.glyph(cross.lit(lit.clone()));
    }
    // `.close:focus-visible { outline-offset: -2px }`: its ring inside it, clear of the tab's edge.
    let button = button
        .dressed(|button| button.style("outline-offset", "-2px"))
        .tipped(tip, window, cx);
    // Its own module's `.button .small .default` are the IconButton's; this one's `.close` is the tab's: where it
    // is placed, its size, and that it shows only on the tab pointed at or where the keyboard has it.
    el(&STYLES, "close")
        .tag("button")
        .id(known)
        .state(State::Focus, reached || forced_focus)
        .state(State::FocusVisible, reached || forced_focus)
        .styling_told(
            move |opacity| lit.set(opacity > 0.),
            Classed {
                class: StyleRefinement::default(),
                part: button,
                declared: move |class: &StyleRefinement, style: &mut StyleRefinement| {
                    style.position = class.position;
                    style.inset = class.inset.clone();
                    style.margin = class.margin.clone();
                    style.size = class.size.clone();
                    style.opacity = class.opacity;
                },
                hold: IntoElement::into_any_element,
            },
        )
}

/// Whether the pointer is on a tab, kept across frames, and what its `<li>` hears to keep it: where the tab has a
/// dot and a ×, the × turns up out of the dot while it is (`.tab:hover:has(.yours) .close svg`), which is drawn here.
pub(super) fn pointed(
    li: &gpui_kit::ElementId,
    window: &mut Window,
    cx: &mut App,
) -> (bool, impl Fn(&bool, &mut Window, &mut App) + 'static) {
    let over = window.use_keyed_state((li.clone(), "pointed"), cx, |_, _| false);
    let now = *over.read(cx);
    (
        now,
        move |hovered: &bool, window: &mut Window, cx: &mut App| {
            // A press a script made leaves no `:hover`, on the tab that slides under it either.
            let hovered = *hovered && !althar_kit::control::unfelt();
            if over.update(cx, |over, _| std::mem::replace(over, hovered)) != hovered {
                window.refresh();
            }
        },
    )
}

/// A tab as it was, for the copy that fades where it stood once it's closed.
pub(super) fn still(tab: &ProjectTab, current: bool) -> AnyElement {
    let mut li = el(&STYLES, "tab project").tag("li").child(
        el(&STYLES, "select")
            .tag("button")
            .child(
                el(&STYLES, "mark").tag("svg").styling(
                    ProjectMark::new(tab.seed.clone(), tab.ink)
                        .size(15.)
                        .running(tab.running),
                ),
            )
            .child(
                el(&STYLES, "name")
                    .attr("dir", "auto")
                    .tag("span")
                    .text(tab.name.clone()),
            ),
    );
    if current {
        li = li.class(&STYLES, "current");
    }
    li.into_any_element()
}

/// A tab that hears the pointer itself ([`pointed`]): it says whether it is under it, so the engine doesn't follow it
/// too, which would hear it twice on one element.
pub(super) fn heard_hover(tab: El, over: bool, forced: forced::Forced) -> El {
    tab.pointer(althar_kit::control::Pointer {
        hovered: over || forced.hover,
        ..Default::default()
    })
}
