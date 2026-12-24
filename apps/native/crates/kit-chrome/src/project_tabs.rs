//! `chrome/ProjectTabs`: the top of the window and its one bar: a tab for the home, then one for each project the
//! person keeps open, so going from one project to another is one press; at the other end, what the screen under it
//! puts there. Each project's tab carries its mark, with the running arc while work runs there, and a violet dot after
//! its name while anything there waits on you; the home's has the dot while anything waits in any project. How many is
//! read out, not shown (the tab's name). Each tab is as wide as its name, giving way together down to its mark; past
//! that the tabs scroll, fading at the side where more are, with a menu of them all. The × shows on the tab pointed at,
//! where its dot was. The + opens one of the other projects, or a new project in a tab of its own; with no other
//! project to open, it opens the new one at once. Althar's settings and own news have tabs beside the home's, pages
//! (ADR-100) after the projects'. On macOS the system draws the traffic lights over the bar's start, so it keeps their
//! space; where the system draws none, the same dots (or the desktop's buttons) are the window's own.
//!
//! Drawn from `ProjectTabs.module.css`. A focused tab moves one place either way with ⌥⇧← and ⌥⇧→
//! (`althar_kit::motion::reorder::Reorder::key`), and a wheel that turns up and down moves the tabs across, as GPUI
//! scrolls a list that only goes sideways. A tab is dragged along the bar to change the order: `Reorder` holds the drag,
//! and the window's moves and release follow it. The × turns up out of a tab's dot (`turning::Cross`, the glyph the
//! close button is given). A tab opened grows in, a closed
//! one fades and the rest close up (`ListMotion`). The fading of
//! the edge where more tabs are (`mask-image`) is drawn as the bar's own colour over it.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _},
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, Logo, ProjectInk, ProjectMark},
    motion::{
        list_motion::{Enter, Options as MotionOptions, list_motion},
        message_motion::Said,
        reorder::Reorder,
    },
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Align, ClickHandler, IconButton, IconButtonSize, Menu, MenuGroup, MenuItem, MenuSeparator,
        Placement, Pressable, Tipped as _, Tooltip,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, RenderOnce, Role, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    StyleRefinement, Styled, Window, canvas, div, point, px,
};
use serde::Deserialize;

use crate::{
    OnPress,
    chrome_button::ChromeButton,
    title_bar::Lights,
    turning::Cross,
    window_buttons::{Side, WindowButtons, WindowControls, dot_controls},
};

static STYLES: Module = Module::new("chrome/ProjectTabs/ProjectTabs.module.css");

/// A project as its tab shows it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTab {
    pub id: SharedString,
    pub name: SharedString,
    /// What its mark is drawn from: what stays when it is renamed, such as its id.
    pub seed: SharedString,
    pub ink: ProjectInk,
    /// Work runs there.
    #[serde(default)]
    pub running: bool,
    /// Calls waiting on you there.
    #[serde(default)]
    pub yours: u32,
    /// It stays where it is, at the end, and nothing is dropped after it: a project still being made.
    #[serde(default)]
    pub fixed: bool,
}

/// A web page in a tab of its own, after the projects' (ADR-100), as a story gives it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTab {
    /// Whose page it is: the task or project it came from.
    pub id: SharedString,
    /// Its page's title, or its address where it has none.
    pub title: SharedString,
    /// It has the window: no other tab does.
    #[serde(default)]
    pub current: bool,
}

/// Althar's own tab: what's new in an update, and what's coming next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AltharTab {
    /// It has the window: no other tab does.
    pub current: bool,
    /// An update the person hasn't looked at yet: a quiet dot, not the violet of what waits on them.
    pub news: bool,
}

/// Althar's settings, while they have a tab of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsTab {
    /// It has the window: no other tab does.
    pub current: bool,
}

/// What a story's JSON gives the bar, beside its handlers and the slots.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectTabsProps {
    pub home: bool,
    pub tabs: Vec<ProjectTab>,
    /// The tab that has the window: a project's id, or none for the home.
    pub current: Option<SharedString>,
    /// Calls waiting on you across every project, on the home's tab.
    pub yours: u32,
    /// The projects without a tab, which the + offers.
    pub others: Vec<ProjectTab>,
    pub settings: Option<SettingsTab>,
    pub althar: Option<AltharTab>,
    pub pages: Vec<PageTab>,
    pub lights: Lights,
    /// With `lights: Drawn`: which buttons, whose manner, at which end.
    pub controls: Option<WindowControls>,
    pub maximized: bool,
}

impl Default for ProjectTabsProps {
    fn default() -> ProjectTabsProps {
        ProjectTabsProps {
            home: true,
            tabs: Vec::new(),
            current: None,
            yours: 0,
            others: Vec::new(),
            settings: None,
            althar: None,
            pages: Vec::new(),
            lights: Lights::Space,
            controls: None,
            maximized: false,
        }
    }
}

/// A tab pressed: a project's id, or none for the home.
pub type OnTab = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
/// A project's tab, by its id.
pub type OnProject = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
/// `id` goes before `before`, or to the end where that is none.
pub type OnReorder = Rc<dyn Fn(SharedString, Option<SharedString>, &mut Window, &mut App)>;

/// Where the tabs scroll to, when more are open than fit: more before, more after; and what was last kept in sight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct More {
    before: bool,
    after: bool,
    list: Option<gpui_kit::Bounds<Pixels>>,
    last: Option<gpui_kit::Bounds<Pixels>>,
    first: Option<gpui_kit::Bounds<Pixels>>,
    current: Option<gpui_kit::Bounds<Pixels>>,
    /// What was last kept in sight: the current tab's key and how many tabs there were.
    seen: Option<(u64, usize)>,
}

/// The bar: `ProjectTabs::new("tabs", props).on_select(…)`.
#[derive(IntoElement)]
pub struct ProjectTabs {
    id: gpui_kit::ElementId,
    props: ProjectTabsProps,
    on_select: Option<OnTab>,
    on_preview: Option<OnTab>,
    on_close: Option<OnProject>,
    on_reorder: Option<OnReorder>,
    on_close_home: Option<OnPress>,
    on_open_home: Option<OnPress>,
    on_open: Option<OnProject>,
    on_new_project: Option<OnPress>,
    on_select_settings: Option<OnPress>,
    on_close_settings: Option<OnPress>,
    on_select_althar: Option<OnPress>,
    on_close_althar: Option<OnPress>,
    on_select_page: Option<OnProject>,
    on_close_page: Option<OnProject>,
    on_close_window: Option<ClickHandler>,
    on_minimize: Option<ClickHandler>,
    on_toggle_maximize: Option<ClickHandler>,
    start: Option<AnyElement>,
    end: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ProjectTabs {
    pub fn new(id: impl Into<gpui_kit::ElementId>, props: ProjectTabsProps) -> ProjectTabs {
        ProjectTabs {
            id: id.into(),
            props,
            on_select: None,
            on_preview: None,
            on_close: None,
            on_reorder: None,
            on_close_home: None,
            on_open_home: None,
            on_open: None,
            on_new_project: None,
            on_select_settings: None,
            on_close_settings: None,
            on_select_althar: None,
            on_close_althar: None,
            on_select_page: None,
            on_close_page: None,
            on_close_window: None,
            on_minimize: None,
            on_toggle_maximize: None,
            start: None,
            end: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// A tab was pressed: a project's id, or none for the home.
    pub fn on_select(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_select = Some(Rc::new(on));
        self
    }

    /// A tab was pointed at or reached by keyboard, before it is pressed: what it shows can be read ahead.
    pub fn on_preview(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_preview = Some(Rc::new(on));
        self
    }

    pub fn on_close(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_close = Some(Rc::new(on));
        self
    }

    /// A project's tab was moved: `id` goes before `before`, or to the end where that is none.
    pub fn on_reorder(
        mut self,
        on: impl Fn(SharedString, Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_reorder = Some(Rc::new(on));
        self
    }

    /// With it, the home's tab has its ×.
    pub fn on_close_home(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectTabs {
        self.on_close_home = Some(Rc::new(on));
        self
    }

    /// With the home dismissed (`home: false`), its mark reopens it.
    pub fn on_open_home(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectTabs {
        self.on_open_home = Some(Rc::new(on));
        self
    }

    /// Gives one of the others a tab. Without it, the + offers none of them.
    pub fn on_open(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Starts a new project, in a tab of its own. Without it or any others to open, there is no +.
    pub fn on_new_project(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectTabs {
        self.on_new_project = Some(Rc::new(on));
        self
    }

    pub fn on_select_settings(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_select_settings = Some(Rc::new(on));
        self
    }

    pub fn on_close_settings(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_close_settings = Some(Rc::new(on));
        self
    }

    pub fn on_select_althar(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectTabs {
        self.on_select_althar = Some(Rc::new(on));
        self
    }

    /// With it, Althar's tab has its ×.
    pub fn on_close_althar(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectTabs {
        self.on_close_althar = Some(Rc::new(on));
        self
    }

    pub fn on_select_page(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_select_page = Some(Rc::new(on));
        self
    }

    pub fn on_close_page(
        mut self,
        on: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_close_page = Some(Rc::new(on));
        self
    }

    /// The window's own buttons, where the system draws none (`lights: Drawn`).
    pub fn on_close_window(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_close_window = Some(Rc::new(on));
        self
    }

    pub fn on_minimize(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_minimize = Some(Rc::new(on));
        self
    }

    pub fn on_toggle_maximize(
        mut self,
        on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> ProjectTabs {
        self.on_toggle_maximize = Some(Rc::new(on));
        self
    }

    /// Before the tabs, after the window's buttons: what they belong to, such as the home the window is on.
    pub fn start(mut self, start: impl IntoElement) -> ProjectTabs {
        self.start = Some(start.into_any_element());
        self
    }

    /// At the far end, one after another: what the screen under the tabs puts in the bar.
    pub fn end(mut self, end: impl IntoElement) -> ProjectTabs {
        self.end.push(end.into_any_element());
        self
    }
}

impl Styled for ProjectTabs {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// What a tab's button is named: its words, then what is said after them.
fn named(name: &str, after: &[String]) -> SharedString {
    let t = words().kit.chrome.project_tabs;
    let mut said = name.to_owned();
    for more in after {
        said.push(' ');
        said.push_str(&t.after(more));
    }
    said.into()
}

fn yours_said(n: u32) -> String {
    words().kit.chrome.project_tabs.yours(f64::from(n))
}

/// Something waits on you: a violet dot beside a tab's name (its words are the tab's name).
fn dot(n: u32, id: gpui_kit::ElementId) -> Option<El> {
    (n > 0).then(|| yours("yours", id))
}

/// `<span className={s.yours} aria-hidden>`: the dot, named as the web's motion capture names it where it turns into
/// the tab's × (it swells and fades), by its class.
fn yours(class: &'static str, id: gpui_kit::ElementId) -> El {
    el(&STYLES, class)
        .tag("span")
        .attr("aria-hidden", "true")
        .id(id.clone())
        .on(div().id(id))
        .finish(|dot| dot.part("yours").into_any_element())
}

/// What a tab's button does where it is pressed or pointed at.
struct Select {
    id: gpui_kit::ElementId,
    name: SharedString,
    current: bool,
    on_click: Option<ClickHandler>,
    on_preview: Option<OnPress>,
    /// `onKeyDown`, where the tab can be moved by key.
    on_key: Option<OnKey>,
    /// `onPointerDown`, where the tab can be dragged: the press that may become a drag.
    on_down: Option<OnDown>,
}

type OnDown = Rc<dyn Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut App)>;

type OnKey = Rc<dyn Fn(&gpui_kit::KeyDownEvent, &mut Window, &mut App)>;

/// `<button className={s.select}>`: its content is the caller's.
fn select(select: Select, window: &mut Window, cx: &mut App) -> El {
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
fn close_button(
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

fn once(on: &Option<OnPress>) -> Option<OnPress> {
    on.clone()
}

impl RenderOnce for ProjectTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.project_tabs;
        let id = self.id.clone();
        let props = self.props;
        let on_settings = props.settings.is_some_and(|settings| settings.current);
        // While the settings' tab, Althar's, or a page's, has the window, neither the home's nor a project's does.
        let elsewhere = on_settings
            || props.althar.is_some_and(|althar| althar.current)
            || props.pages.iter().any(|page| page.current);
        let current: Option<SharedString> = if elsewhere {
            None
        } else {
            props.current.clone()
        };
        let home_current = !elsewhere && props.current.is_none();
        let offered: Vec<ProjectTab> = if self.on_open.is_some() {
            props.others.clone()
        } else {
            Vec::new()
        };

        let state = window.use_keyed_state((id.clone(), "more"), cx, |_, _| More::default());
        let more = *state.read(cx);

        let select_tab = self.on_select.clone();
        let preview_tab = self.on_preview.clone();
        let press = |tab: Option<SharedString>| -> Option<ClickHandler> {
            let on = select_tab.clone()?;
            Some(Rc::new(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on(tab.clone(), window, cx)
                },
            ))
        };
        let preview = |tab: Option<SharedString>| -> Option<OnPress> {
            let on = preview_tab.clone()?;
            Some(Rc::new(move |window: &mut Window, cx: &mut App| {
                on(tab.clone(), window, cx)
            }))
        };
        // `useReorder`'s `onKeyDown`: ⌥⇧ and an arrow moves the focused tab one place, no further than the first place
        // and the last, nor past a project still being made, which stays at the end.
        let reorder = {
            let ids: Vec<SharedString> = props.tabs.iter().map(|tab| tab.id.clone()).collect();
            let movable = props
                .tabs
                .iter()
                .position(|tab| tab.fixed)
                .unwrap_or(ids.len());
            Reorder::new(ids, movable)
        };
        let on_reorder = self.on_reorder.clone();
        // A drag's state: the tab pressed keeps the focus, so Escape reaches it there and puts it back.
        let drag = window.use_keyed_state((id.clone(), "reorder"), cx, |_, _| Reorder::default());
        let dragged = drag.read(cx).dragging().is_some();
        let moved_by_key = |tab: &SharedString| -> Option<OnKey> {
            let (on, reorder, tab) = (on_reorder.clone()?, reorder.clone(), tab.clone());
            let drag = drag.clone();
            Some(Rc::new(
                move |event: &gpui_kit::KeyDownEvent, window: &mut Window, cx: &mut App| {
                    if event.keystroke.key == "escape" && drag.read(cx).dragging().is_some() {
                        drag.update(cx, |drag, _| drag.release(false, false));
                        cx.stop_propagation();
                        window.refresh();
                        return;
                    }
                    let held = event.keystroke.modifiers;
                    let landing = reorder.key(
                        &tab,
                        &event.keystroke.key,
                        held.alt,
                        held.shift,
                        held.control || held.platform,
                    );
                    if let Some(landing) = landing {
                        cx.stop_propagation();
                        on(landing.id, landing.before, window, cx);
                    }
                },
            ))
        };
        let press_on = |on: &Option<OnPress>| -> Option<ClickHandler> {
            let on = once(on)?;
            Some(Rc::new(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| on(window, cx),
            ))
        };

        // The window's own buttons, at one end.
        let controls = props.controls.clone().unwrap_or_else(dot_controls);
        let drawn = props.lights == Lights::Drawn;
        let buttons = |side: Side| -> Option<WindowButtons> {
            let names = match side {
                Side::Start => &controls.start,
                Side::End => &controls.end,
            };
            if !drawn || names.is_empty() {
                return None;
            }
            let mut buttons = WindowButtons::new((
                id.clone(),
                SharedString::from(match side {
                    Side::Start => "buttons-start",
                    Side::End => "buttons-end",
                }),
            ))
            .look(controls.look)
            .tone(controls.tone)
            .buttons(names.clone())
            .side(side)
            .bar_pad(12., 12.)
            .maximized(props.maximized);
            if let Some(on) = self.on_close_window.clone() {
                buttons = buttons.on_close(move |event, window, cx| on(event, window, cx));
            }
            if let Some(on) = self.on_minimize.clone() {
                buttons = buttons.on_minimize(move |event, window, cx| on(event, window, cx));
            }
            if let Some(on) = self.on_toggle_maximize.clone() {
                buttons =
                    buttons.on_toggle_maximize(move |event, window, cx| on(event, window, cx));
            }
            Some(buttons)
        };
        let window_end = buttons(Side::End);

        let mut strip = el(&STYLES, "strip")
            .tag("header")
            .id(id.clone())
            .on(crate::window_drag::drags(
                div().id(id.clone()).role(Role::Banner),
                &id,
                window,
                cx,
            ))
            .observed()
            .attr("data-drag", "")
            .refine(&self.style);
        if drawn {
            if let Some(start) = buttons(Side::Start) {
                strip = strip.element(start);
            }
        } else if props.lights != Lights::None {
            strip = strip.child(
                el(&STYLES, "lights")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .child(El::new().tag("i"))
                    .child(El::new().tag("i"))
                    .child(El::new().tag("i")),
            );
        }
        if let Some(start) = self.start {
            strip = strip.child(el(&STYLES, "start").element(start));
        }

        // The pinned tabs: the home's, the settings' and Althar's.
        let tab_id = |what: &str| -> gpui_kit::ElementId {
            (id.clone(), SharedString::from(what.to_owned())).into()
        };
        // The tabs are over what is at the bar's end where it is too narrow for both, as CSS paints what is positioned
        // after what isn't; the engine paints in the tree's order.
        let mut pinned = el(&STYLES, "pinned")
            .tag("ul")
            .style("z-index", "1")
            .id(tab_id("pinned"))
            .on(div().id(tab_id("pinned")).role(Role::List))
            .observed();
        if props.home {
            let li_id = tab_id("home");
            let name = named(
                t.home,
                &if props.yours > 0 {
                    vec![yours_said(props.yours)]
                } else {
                    Vec::new()
                },
            );
            let mut button = select(
                Select {
                    id: tab_id("home-select"),
                    name,
                    current: home_current,
                    on_click: press(None),
                    on_preview: preview(None),
                    on_key: None,
                    on_down: None,
                },
                window,
                cx,
            )
            .child(
                el(&STYLES, "logo")
                    .tag("svg")
                    .styling(Logo::new().size(15.)),
            )
            .child(el(&STYLES, "name").tag("span").text(t.home));
            if let Some(yours) = dot(props.yours, tab_id("home-yours")) {
                button = button.child(yours);
            }
            let (over, hears) = pointed(&li_id, window, cx);
            let forced_li = forced::take(Kind::new("li")).or(forced::on_control(&li_id));
            let mut li = el(&STYLES, "tab home")
                .tag("li")
                .id(li_id.clone())
                .on(div().id(li_id).role(Role::ListItem).on_hover(hears))
                .observed()
                .child(button);
            if home_current {
                li = li.class(&STYLES, "current");
            }
            if let Some(on) = self.on_close_home.clone() {
                li = li.child(close_button(
                    tab_id("home-close"),
                    t.close(t.home).into(),
                    Some(on),
                    (props.yours > 0).then_some(over || forced_li.hover),
                    dragged,
                    window,
                    cx,
                ));
            }
            pinned = pinned.child(heard_hover(li, over, forced_li));
        }
        if let Some(settings) = props.settings {
            let mut button = select(
                Select {
                    id: tab_id("settings-select"),
                    name: t.settings.into(),
                    current: settings.current,
                    on_click: press_on(&self.on_select_settings),
                    on_preview: None,
                    on_key: None,
                    on_down: None,
                },
                window,
                cx,
            )
            .child(
                el(&STYLES, "logo")
                    .tag("svg")
                    .styling(Icon::new(IconName::Gear).size(15.)),
            )
            .child(el(&STYLES, "name").tag("span").text(t.settings));
            button = button.attr("data-tab", "settings");
            let mut li = el(&STYLES, "tab project")
                .tag("li")
                .id(tab_id("settings"))
                .on(div().id(tab_id("settings")).role(Role::ListItem))
                .observed()
                .child(button);
            if settings.current {
                li = li.class(&STYLES, "current");
            }
            li = li.child(close_button(
                tab_id("settings-close"),
                t.close_settings.into(),
                self.on_close_settings.clone(),
                None,
                dragged,
                window,
                cx,
            ));
            pinned = pinned.child(forced_hover(li, forced::take(Kind::new("li"))));
        }
        if let Some(althar) = props.althar {
            let name = if althar.news {
                t.althar_news(t.althar, t.news).into()
            } else {
                SharedString::from(t.althar)
            };
            let mut button = select(
                Select {
                    id: tab_id("althar-select"),
                    name,
                    current: althar.current,
                    on_click: press_on(&self.on_select_althar),
                    on_preview: None,
                    on_key: None,
                    on_down: None,
                },
                window,
                cx,
            )
            .child(
                el(&STYLES, "logo")
                    .tag("svg")
                    .styling(Icon::new(IconName::News).size(15.)),
            )
            .child(el(&STYLES, "name").tag("span").text(t.althar));
            if althar.news {
                button = button.child(yours("yours news", tab_id("althar-news")));
            }
            let (over, hears) = pointed(&tab_id("althar"), window, cx);
            let forced_li = forced::take(Kind::new("li")).or(forced::on_control(&tab_id("althar")));
            let mut li = el(&STYLES, "tab project")
                .tag("li")
                .id(tab_id("althar"))
                .on(div()
                    .id(tab_id("althar"))
                    .role(Role::ListItem)
                    .on_hover(hears))
                .observed()
                .child(button);
            if althar.current {
                li = li.class(&STYLES, "current");
            }
            if self.on_close_althar.is_some() {
                li = li.child(close_button(
                    tab_id("althar-close"),
                    t.close_althar.into(),
                    self.on_close_althar.clone(),
                    althar.news.then_some(over || forced_li.hover),
                    dragged,
                    window,
                    cx,
                ));
            }
            pinned = pinned.child(heard_hover(li, over, forced_li));
        }

        // What a `States` cell forces on the tabs, asked in the page's order, the pinned ones' first: the forcing
        // counts the parts of a kind as they stand.
        let tab_forces: Vec<forced::Forced> = props
            .tabs
            .iter()
            .map(|_| forced::take(Kind::new("li")))
            .collect();

        // The projects' tabs, which scroll where more are open than fit.
        let scroll = window.use_keyed_state((id.clone(), "scroll"), cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx).clone();
        // A border box is never narrower than its padding, which CSS holds to even under `min-width: 0` and Taffy
        // doesn't: squeezed, the list keeps its `padding-inline`, and what it scrolls ends where the web's does.
        let mut tabs = el(&STYLES, "tabs")
            .tag("ul")
            .style("overflow-x", "scroll")
            .style("min-width", "6px")
            .style("z-index", "1");
        if more.before {
            tabs = tabs.class(&STYLES, "moreBefore");
        }
        if more.after {
            tabs = tabs.class(&STYLES, "moreAfter");
        }
        let count = props.tabs.len();
        let kept = Kept {
            scroll: scroll.clone(),
            key: (
                {
                    use std::hash::{Hash as _, Hasher as _};
                    let mut hasher = std::hash::DefaultHasher::new();
                    current.hash(&mut hasher);
                    hasher.finish()
                },
                count,
            ),
        };
        // A tab dragged along the bar (`useReorder`): the drag's state, and where each tab was last drawn, which a
        // press measures once. The window hears every move and release, so the pointer isn't captured.
        let places = window
            .use_keyed_state((id.clone(), "places"), cx, |_, _| Places::default())
            .read(cx)
            .clone();
        {
            let ids: Vec<SharedString> = props.tabs.iter().map(|tab| tab.id.clone()).collect();
            let movable = props
                .tabs
                .iter()
                .position(|tab| tab.fixed)
                .unwrap_or(ids.len());
            places.borrow_mut().retain(|id, _| ids.contains(id));
            drag.update(cx, |drag, _| drag.set_ids(ids, movable));
        }
        let sorts = self.on_reorder.is_some();
        let dragging = drag.read(cx).dragging().cloned();
        if dragging.is_some() {
            tabs = tabs.class(&STYLES, "sorting");
            // Held at an edge, the tabs scroll under it, the tab going with them.
            {
                let by = drag.read(cx).edge(scroll.bounds());
                if by != 0. {
                    let at = scroll.offset();
                    let most = f32::from(scroll.max_offset().x);
                    let to = (-f32::from(at.x) + by).clamp(0., most.max(0.));
                    scroll.set_offset(point(px(-to), at.y));
                    drag.update(cx, |drag, _| drag.scrolled(to));
                    window.request_animation_frame();
                }
            }
        }
        let taken_up = |tab: &SharedString| -> Option<OnDown> {
            if !sorts {
                return None;
            }
            let (drag, places, scroll, tab) =
                (drag.clone(), places.clone(), scroll.clone(), tab.clone());
            let ids: Vec<SharedString> = props.tabs.iter().map(|tab| tab.id.clone()).collect();
            Some(Rc::new(
                move |event: &gpui_kit::MouseDownEvent, _: &mut Window, cx: &mut App| {
                    let list = scroll.bounds();
                    let items: Option<Vec<gpui_kit::Bounds<Pixels>>> = {
                        let places = places.borrow();
                        ids.iter().map(|id| places.get(id).copied()).collect()
                    };
                    let Some(items) = items else { return };
                    let scrolled = -f32::from(scroll.offset().x);
                    drag.update(cx, |drag, _| {
                        drag.press(&tab, event.position.x.into(), &items, list, scrolled)
                    });
                },
            ))
        };
        // A tab opened grows in, a closed one fades, and the rest close up; dragged, the tabs are the drag's to move.
        // The web's `ListMotion` takes every update, so what stands before the tabs is part of what they are drawn from.
        let lists = {
            let tabs = props.tabs.iter().map(|tab| tab.id.clone()).collect();
            let mut beside: Vec<SharedString> = Vec::new();
            beside.extend(props.home.then(|| "home".into()));
            beside.extend(props.settings.is_some().then(|| "settings".into()));
            beside.extend(props.althar.is_some().then(|| "althar".into()));
            beside.extend(current.clone().map(|id| format!("at-{id}").into()));
            list_motion(
                (id.clone(), "motion"),
                vec![("tabs".into(), tabs), ("beside".into(), beside)],
                MotionOptions {
                    enter: Enter::Grow,
                    still: dragging.is_some(),
                    ..MotionOptions::default()
                },
                window,
                cx,
            )
        };
        let slid = window.use_keyed_state((id.clone(), "slid"), cx, |_, _| Slid::default());
        let was_current = slid.update(cx, |slid, _| {
            slid.filled
                .retain(|key, _| props.tabs.iter().any(|tab| tab.id == *key));
            std::mem::replace(&mut slid.current, current.clone())
        });
        for (at, tab) in props.tabs.iter().enumerate() {
            let is_current = current.as_ref() == Some(&tab.id);
            let mut after = Vec::new();
            if tab.running {
                after.push(t.running.to_owned());
            }
            if tab.yours > 0 {
                after.push(yours_said(tab.yours));
            }
            let mut button = select(
                Select {
                    id: tab_id(&format!("select-{}", tab.id)),
                    name: named(&tab.name, &after),
                    current: is_current,
                    on_click: press(Some(tab.id.clone())).map(|click| {
                        // The click that ends a drag isn't a switch.
                        let drag = drag.clone();
                        Rc::new(
                            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                                if !drag.update(cx, |drag, _| drag.swallows_click()) {
                                    click(event, window, cx)
                                }
                            },
                        ) as ClickHandler
                    }),
                    on_preview: preview(Some(tab.id.clone())),
                    on_key: moved_by_key(&tab.id),
                    on_down: taken_up(&tab.id),
                },
                window,
                cx,
            )
            .child(
                el(&STYLES, "mark").tag("svg").styling(
                    ProjectMark::new(tab.seed.clone(), tab.ink)
                        .size(15.)
                        .running(tab.running),
                ),
            )
            .child(el(&STYLES, "name").tag("span").text(tab.name.clone()));
            if let Some(yours) = dot(tab.yours, tab_id(&format!("yours-{}", tab.id))) {
                button = button.child(yours);
            }
            let li_id = tab_id(&format!("tab-{}", tab.id));
            let (over, hears) = pointed(&li_id, window, cx);
            let forced_li = tab_forces[at].or(forced::on_control(&li_id));
            let mut li = el(&STYLES, "tab project")
                .tag("li")
                .id(tab_id(&format!("tab-{}", tab.id)))
                .on(div()
                    .id(tab_id(&format!("tab-{}", tab.id)))
                    .role(Role::ListItem)
                    .on_hover(hears))
                .attr("data-move", tab.id.clone())
                .finish({
                    let (lists, key, tab) = (lists.clone(), tab.id.clone(), tab.clone());
                    // Moved as a whole, which its own box is not a part of.
                    move |host| {
                        lists
                            .item(key, Said(host))
                            .copy(move |_, _| still(&tab, is_current))
                            .into_any_element()
                    }
                })
                .child(button);
            if is_current {
                li = li.class(&STYLES, "current");
            }
            // See-through as it sets off past others, it has the bar's ground until it is there, as the web's
            // `ListMotion` gives it on its `style`, over its own even where it has the window by now.
            let slides = lists.slides(&tab.id, cx);
            let see_through = !over && was_current.as_ref() != Some(&tab.id);
            let now = althar_kit::motion::now(cx);
            let filled = slid.update(cx, |slid, _| match slides {
                true => {
                    let slide = slid.filled.entry(tab.id.clone()).or_insert(Slide {
                        see_through,
                        there: None,
                    });
                    slide.there = None;
                    slide.see_through
                }
                // Told it has finished in the frame after it is there, as an animation's `finish` is.
                false => match slid.filled.get_mut(&tab.id) {
                    Some(slide) if slide.there.is_none_or(|there| there == now) => {
                        slide.there = Some(now);
                        slide.see_through
                    }
                    _ => {
                        slid.filled.remove(&tab.id);
                        false
                    }
                },
            });
            if filled {
                if !slides {
                    window.request_animation_frame();
                }
                li = li.style("background", "var(--chrome)");
            }
            // `tabShift`: the lifted tab follows the pointer, the others give way.
            if let Some(dragging) = &dragging {
                let lifted = dragging.id == tab.id;
                if lifted {
                    li = li.class(&STYLES, "lifted");
                }
                let by = match lifted {
                    true => dragging.offset,
                    false => dragging.shifts.get(&tab.id).copied().unwrap_or(0.),
                };
                if by != 0. {
                    li = li.style("transform", format!("translateX({by}px)"));
                }
            }
            if sorts {
                li = li.element(placed(places.clone(), tab.id.clone()));
            }
            let close = self.on_close.clone().map(|on| {
                let tab_id = tab.id.clone();
                Rc::new(move |window: &mut Window, cx: &mut App| on(tab_id.clone(), window, cx))
                    as OnPress
            });
            li = li.child(close_button(
                tab_id(&format!("close-{}", tab.id)),
                t.close(&tab.name).into(),
                close,
                (tab.yours > 0).then_some(over || forced_li.hover),
                dragged,
                window,
                cx,
            ));
            if is_current {
                li = li.element(measure(state.clone(), Edge::Current, &kept));
            }
            if at + 1 == count {
                li = li.element(measure(state.clone(), Edge::Last, &kept));
            }
            if at == 0 {
                li = li.element(measure(state.clone(), Edge::First, &kept));
            }
            tabs = tabs.child(heard_hover(li, over, forced_li));
        }
        tabs = tabs.element(measure(state.clone(), Edge::List, &kept));
        if let Some(on_reorder) = self.on_reorder.clone() {
            tabs = tabs.element(follows(drag.clone(), on_reorder));
        }
        // A wheel that turns up and down moves them across, as a trackpad does: `scrollLeft += deltaY`, where
        // more are open than fit. (With `overflow-x` alone the other axis is `auto`, as CSS computes it, so the
        // list no longer goes only sideways and GPUI doesn't turn the wheel for it.)
        let wheel = {
            let scroll = scroll.clone();
            move |event: &gpui_kit::ScrollEvent, window: &mut Window, cx: &mut App| {
                let delta = event.delta.pixel_delta(window.line_height());
                let most = scroll.max_offset().x;
                if delta.y.abs() <= delta.x.abs() || most <= px(0.) {
                    return;
                }
                let at = scroll.offset();
                scroll.set_offset(point((at.x + delta.y).clamp(-most, px(0.)), at.y));
                cx.stop_propagation();
                window.refresh();
            }
        };
        let tabs = tabs
            .on(div()
                .id(tab_id("list"))
                .role(Role::List)
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .on_scroll(wheel))
            .finish(move |host| lists.root(host.observe()).into_any_element());

        let mut nav = el(&STYLES, "nav")
            .tag("nav")
            .id(id.clone())
            .on(div()
                .id((id.clone(), "nav"))
                .role(Role::Navigation)
                .aria_label(t.label))
            .observed()
            .child(pinned)
            .child(tabs);

        if !props.pages.is_empty() {
            let mut pages = el(&STYLES, "pinned pages")
                .tag("ul")
                .id(tab_id("pages"))
                .on(div()
                    .id(tab_id("pages"))
                    .role(Role::List)
                    .aria_label(t.pages))
                .observed()
                .attr("aria-label", t.pages);
            for page in &props.pages {
                let select_page = self.on_select_page.clone().map(|on| {
                    let page_id = page.id.clone();
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        on(page_id.clone(), window, cx)
                    }) as ClickHandler
                });
                let close_page = self.on_close_page.clone().map(|on| {
                    let page_id = page.id.clone();
                    Rc::new(move |window: &mut Window, cx: &mut App| {
                        on(page_id.clone(), window, cx)
                    }) as OnPress
                });
                let button = select(
                    Select {
                        id: tab_id(&format!("page-select-{}", page.id)),
                        name: page.title.clone(),
                        current: page.current,
                        on_click: select_page,
                        on_preview: None,
                        on_key: None,
                        on_down: None,
                    },
                    window,
                    cx,
                )
                .child(
                    el(&STYLES, "logo")
                        .tag("svg")
                        .styling(Icon::new(IconName::Globe).size(15.)),
                )
                .child(el(&STYLES, "name").tag("span").text(page.title.clone()));
                let mut li = el(&STYLES, "tab project")
                    .tag("li")
                    .id(tab_id(&format!("page-{}", page.id)))
                    .on(div()
                        .id(tab_id(&format!("page-{}", page.id)))
                        .role(Role::ListItem))
                    .observed()
                    .child(button);
                if page.current {
                    li = li.class(&STYLES, "current");
                }
                li = li.child(close_button(
                    tab_id(&format!("page-close-{}", page.id)),
                    t.close(&page.title).into(),
                    close_page,
                    None,
                    dragged,
                    window,
                    cx,
                ));
                pages = pages.child(forced_hover(li, forced::take(Kind::new("li"))));
            }
            nav = nav.child(pages);
        }

        // More tabs than fit: a menu of every one.
        if more.before || more.after {
            let mut items = Vec::new();
            for tab in &props.tabs {
                let on = self.on_select.clone();
                let target = tab.id.clone();
                items.push(
                    MenuItem::new(tab.name.clone())
                        .lead(
                            ProjectMark::new(tab.seed.clone(), tab.ink)
                                .size(15.)
                                .running(tab.running),
                        )
                        .on_select(move |_, window, cx| {
                            if let Some(on) = &on {
                                on(Some(target.clone()), window, cx);
                            }
                        }),
                );
            }
            let menu_id = tab_id("all");
            nav = nav.child(plus(
                ChromeButton::new(tab_id("all-button"), IconName::List, t.all).compact(true),
                move |button| {
                    items
                        .into_iter()
                        .fold(
                            Menu::new(menu_id, Trigger(button), t.all)
                                .align(Align::End)
                                .width(260.),
                            |menu, item| menu.child(item),
                        )
                        .into_any_element()
                },
            ));
        }

        // Home dismissed: its mark comes back to reopen it, with the dot while anything waits in any project.
        if let (false, Some(reopen)) = (props.home, self.on_open_home.clone()) {
            {
                let button_id = tab_id("reopen-home");
                let forced = forced::take(Kind::new("button"));
                let (root, pointer) = Pressable {
                    on_click: Some(Rc::new(
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| reopen(window, cx),
                    )),
                    ..Pressable::new(
                        button_id.clone(),
                        named(
                            t.home,
                            &if props.yours > 0 {
                                vec![yours_said(props.yours)]
                            } else {
                                Vec::new()
                            },
                        ),
                        forced,
                    )
                }
                .build(window, cx);
                let mut button = el(&STYLES, "reopenHome")
                    .tag("button")
                    .id(button_id.clone())
                    .pointer(pointer)
                    .on(root)
                    .finish(|host| host.observe().into_any_element())
                    .child(
                        el(&STYLES, "logo")
                            .tag("svg")
                            .styling(Logo::new().size(15.)),
                    );
                if let Some(yours) = dot(props.yours, tab_id("reopen-yours")) {
                    button = button.child(yours);
                }
                nav = nav.element(
                    Tooltip::new((id.clone(), "reopen-tip"), ElOpener(button), t.home)
                        .placement(Placement::Below),
                );
            }
        }

        // The + : with no other project to open, it starts a new one at once.
        if offered.is_empty() {
            if let Some(new) = self.on_new_project.clone() {
                nav = nav.child(plus(
                    ChromeButton::new(tab_id("new"), IconName::Plus, t.new_project)
                        .kbd(althar_kit::foundations::keys::mod_key("N"))
                        .compact(true)
                        .on_click(move |_, window, cx| new(window, cx)),
                    IntoElement::into_any_element,
                ));
            }
        } else {
            let mut group = MenuGroup::new(t.others);
            for other in &offered {
                let on = self.on_open.clone();
                let target = other.id.clone();
                group = group.child(
                    MenuItem::new(other.name.clone())
                        .lead(
                            ProjectMark::new(other.seed.clone(), other.ink)
                                .size(15.)
                                .running(other.running),
                        )
                        .on_select(move |_, window, cx| {
                            if let Some(on) = &on {
                                on(target.clone(), window, cx);
                            }
                        }),
                );
            }
            let new_project = self.on_new_project.clone();
            let menu_id = tab_id("open");
            nav = nav.child(plus(
                ChromeButton::new(tab_id("open-button"), IconName::Plus, t.open).compact(true),
                move |button| {
                    let mut menu = Menu::new(menu_id, Trigger(button), t.open)
                        .align(Align::Start)
                        .width(260.)
                        .child(group);
                    if let Some(new) = new_project {
                        menu = menu.child(MenuSeparator::new()).child(
                            MenuItem::new(t.new_project)
                                .icon(IconName::Plus)
                                .kbd(althar_kit::foundations::keys::mod_key("N"))
                                .on_select(move |_, window, cx| new(window, cx)),
                        );
                    }
                    menu.into_any_element()
                },
            ));
        }
        strip = strip.child(nav);

        if !self.end.is_empty() {
            strip = strip.child(
                self.end
                    .into_iter()
                    .fold(el(&STYLES, "end"), |end, child| end.element(child)),
            );
        }
        if let Some(end) = window_end {
            strip = strip.element(end);
        }

        // Where more tabs are, the edge fades: the bar's own colour over it, as the web's mask lets it through.
        strip
    }
}

/// Which box a [`measure`] reads.
#[derive(Clone, Copy)]
enum Edge {
    List,
    First,
    Last,
    Current,
}

/// Where each project's tab was last drawn, by its id.
type Places =
    Rc<std::cell::RefCell<std::collections::HashMap<SharedString, gpui_kit::Bounds<Pixels>>>>;

/// An absolutely placed, empty box over a tab that says where it is drawn, for a press to measure the tabs by.
fn placed(places: Places, id: SharedString) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, _, _| {
            places.borrow_mut().insert(id.clone(), bounds);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What follows a drag once a tab is pressed, heard from the window wherever the pointer is: its moves, and its
/// release, which gives the new order where the tab moved. (Escape is the pressed tab's own key: it has the focus.)
fn follows(drag: Entity<Reorder>, on_reorder: OnReorder) -> impl IntoElement {
    use althar_kit::motion::reorder::{Moved, Release};
    use gpui_kit::{DispatchPhase, MouseButton, MouseMoveEvent, MouseUpEvent};
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moves = drag.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let held = event.pressed_button == Some(MouseButton::Left);
                let moved = moves.update(cx, |drag, _| drag.moved(event.position.x.into(), held));
                if moved != Moved::Nothing {
                    window.refresh();
                }
            });
            let (lets_go, on) = (drag.clone(), on_reorder.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                // Before the click the release ends reaches the tab, which asks whether it ended a drag.
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                    return;
                }
                let reduced = cx.reduce_motion();
                match lets_go.update(cx, |drag, _| drag.release(true, reduced)) {
                    Release::Nothing | Release::Click => return,
                    Release::Landed(Some(landing)) => on(landing.id, landing.before, window, cx),
                    // The bar asks for no settling (`settle` is 0): the order is given at once.
                    Release::Landed(None) | Release::Settling(_) => {}
                }
                // The tick after: a drag let go off its tab sent it no click to swallow.
                let ticked = lets_go.clone();
                window.on_next_frame(move |_, cx| ticked.update(cx, |drag, _| drag.ticked()));
                window.refresh();
            });
        },
    )
    .absolute()
    .size_0()
}

/// What keeps the tab with the window in sight: the list's scroll, and what it was last kept for.
#[derive(Clone)]
struct Kept {
    scroll: ScrollHandle,
    key: (u64, usize),
}

/// An absolutely placed, empty box over its parent that says where the parent is drawn, so the bar knows whether more
/// tabs are open than fit (`laidOutEnd`), and keeps the tab with the window in sight, clear of the fading edge, by where
/// it is laid out, as the web's effect sets `scrollLeft` when the tab or the number of tabs changes.
fn measure(state: Entity<More>, edge: Edge, kept: &Kept) -> impl IntoElement {
    let kept = kept.clone();
    let probe = canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let before = *state.read(cx);
            let mut now = before;
            match edge {
                Edge::List => now.list = Some(bounds),
                Edge::First => now.first = Some(bounds),
                Edge::Last => now.last = Some(bounds),
                Edge::Current => now.current = Some(bounds),
            }
            if let (Some(list), Some(first), Some(last)) = (now.list, now.first, now.last) {
                // The list's padding (`padding-inline: 3px`) is where its first tab starts; its scroll is how far
                // that has moved.
                let pad = 3.;
                let left: f32 = first.left().into();
                // How far the list is scrolled and what of it shows are its scroller's to say: the box measured
                // inside it goes with what it scrolls.
                let _ = list;
                let view = kept.scroll.bounds();
                let scrolled = -f32::from(kept.scroll.offset().x);
                let end = f32::from(last.right()) - left + pad;
                let width: f32 = view.size.width.into();
                let (tab, tab_width) = now.current.map_or((None, 0.), |tab| {
                    (
                        Some(f32::from(tab.left()) - left + pad),
                        f32::from(tab.size.width),
                    )
                });
                // Once the list itself is drawn, after every tab in it: the tab that has the window now has said
                // where it is, not the one that had it the frame before.
                let all_said = matches!(edge, Edge::List);
                // Judged only then: part way through a frame the first tab is this frame's and the last is still the
                // one before's, which in tabs just put in another order says they run past the list when they don't.
                if all_said {
                    now.after = f32::from(last.right()) > f32::from(view.right()) + 1.;
                    now.before = scrolled > 1.;
                }
                if let (Some(tab), true) = (tab, all_said && now.seen != Some(kept.key)) {
                    let clear = 32.;
                    let from = (tab - clear).max(0.);
                    let to = (end - width).min(tab + tab_width + clear - width);
                    let mut x = scrolled;
                    if x > from {
                        x = from;
                    } else if x < to {
                        x = to;
                    }
                    now.seen = Some(kept.key);
                    if (x - scrolled).abs() > 0.01 {
                        kept.scroll.set_offset(point(px(-x), px(0.)));
                    }
                }
                if all_said && now.current.is_none() {
                    now.seen = Some(kept.key);
                }
            }
            if now != before {
                state.update(cx, |state, _| *state = now);
                window.refresh();
            }
        },
    )
    .absolute()
    .top_0();
    // The list's own, which only says the list is drawn, takes no room: what a box scrolls runs as far as any child
    // of it reaches, so one the size of the list, past its padding, would leave tabs that all fit 6px to scroll.
    match edge {
        Edge::List => probe.left(px(3.)).size_0(),
        _ => probe.left_0().size_full(),
    }
}

/// `<ChromeButton className={s.plus} />`, alone or as what a `Menu` opens from: the button keeps its width where the
/// tabs give way (`.plus`), inside what `hold` makes of it, which is laid out as the button is.
fn plus(button: ChromeButton, hold: impl FnOnce(ChromeButton) -> AnyElement + 'static) -> El {
    el(&STYLES, "plus").tag("button").styling(Classed {
        class: StyleRefinement::default(),
        part: button,
        declared: |class: &StyleRefinement, style: &mut StyleRefinement| {
            style.flex_basis = class.flex_basis;
            style.flex_grow = class.flex_grow;
            style.flex_shrink = class.flex_shrink;
        },
        hold,
    })
}

/// A button of the kit given one of this module's classes (`className={s.plus}`, `className={s.close}`), drawn
/// inside what holds it.
///
/// The kit's buttons take a class from outside through `Styled` alone, and the box the engine makes of an element
/// with that one class says everything a `<button>` has (a block with no padding and no wash), which over the
/// button's own module would undo it: its glyph off its middle, its wash under the pointer gone. So only what the
/// class declares (`declared`, which names it) is handed on to the button.
struct Classed<Part, Declared, Hold> {
    /// The class's box, as the engine dresses it.
    class: StyleRefinement,
    part: Part,
    /// Copies what the class declares from its box to the button's style.
    declared: Declared,
    hold: Hold,
}

impl<Part, Declared, Hold> Styled for Classed<Part, Declared, Hold> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.class
    }
}

impl<
    Part: Styled + 'static,
    Declared: Fn(&StyleRefinement, &mut StyleRefinement) + 'static,
    Hold: FnOnce(Part) -> AnyElement + 'static,
> IntoElement for Classed<Part, Declared, Hold>
{
    type Element = AnyElement;

    fn into_element(mut self) -> AnyElement {
        (self.declared)(&self.class, self.part.style());
        (self.hold)(self.part)
    }
}

/// An `El` as what a tooltip opens from.
struct ElOpener(El);

impl althar_kit::primitives::Opener for ElOpener {
    fn opening(self, opening: althar_kit::primitives::Opening) -> (AnyElement, bool) {
        let _ = opening;
        (self.0.into_any_element(), true)
    }
}

/// A menu's trigger, which says what it opened as the web's `aria-expanded` does.
pub(crate) struct Trigger(pub(crate) ChromeButton);

impl althar_kit::primitives::Presses for Trigger {}

impl althar_kit::primitives::Opener for Trigger {
    fn opening(self, opening: althar_kit::primitives::Opening) -> (AnyElement, bool) {
        let button = match opening.expanded {
            Some(expanded) => self.0.expanded(expanded),
            None => self.0,
        };
        button.opening(opening)
    }
}

/// Whether the pointer is on a tab, kept across frames, and what its `<li>` hears to keep it: where the tab has a
/// dot and a ×, the × turns up out of the dot while it is (`.tab:hover:has(.yours) .close svg`), which is drawn here.
fn pointed(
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

/// A tab on its way to its place: whether it was see-through as it set off, and when it was first drawn there.
struct Slide {
    see_through: bool,
    there: Option<std::time::Instant>,
}

/// The tabs on their way to their places, and the tab that had the window as they were last drawn.
#[derive(Default)]
struct Slid {
    filled: std::collections::HashMap<SharedString, Slide>,
    current: Option<SharedString>,
}

/// A tab as it was, for the copy that fades where it stood once it's closed.
fn still(tab: &ProjectTab, current: bool) -> AnyElement {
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
            .child(el(&STYLES, "name").tag("span").text(tab.name.clone())),
    );
    if current {
        li = li.class(&STYLES, "current");
    }
    li.into_any_element()
}

/// A tab that hears the pointer itself ([`pointed`]): it says whether it is under it, so the engine doesn't follow it
/// too, which would hear it twice on one element.
fn heard_hover(tab: El, over: bool, forced: forced::Forced) -> El {
    tab.pointer(althar_kit::control::Pointer {
        hovered: over || forced.hover,
        ..Default::default()
    })
}

/// A tab as a `States` cell forces it: `.tab:hover`'s rules are what the pointer over it draws.
fn forced_hover(tab: El, forced: forced::Forced) -> El {
    if forced.hover {
        tab.pointer(althar_kit::control::Pointer {
            hovered: true,
            ..Default::default()
        })
    } else {
        tab
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::{Cell, RefCell},
        time::Duration,
    };

    use althar_kit::foundations::ProjectInk;
    use gpui_kit::{Role, TestAppContext, VisualTestContext};

    use super::*;
    use crate::offline::harness;

    fn tab(id: &str, name: &str, running: bool, yours: u32) -> ProjectTab {
        ProjectTab {
            id: id.to_owned().into(),
            name: name.to_owned().into(),
            seed: id.to_owned().into(),
            ink: ProjectInk::Teal,
            running,
            yours,
            fixed: false,
        }
    }

    fn open() -> Vec<ProjectTab> {
        vec![
            tab("kestrel", "Kestrel", true, 0),
            tab("halyard", "Halyard", true, 0),
        ]
    }

    fn props(current: Option<&str>) -> ProjectTabsProps {
        ProjectTabsProps {
            tabs: open(),
            current: current.map(|id| id.to_owned().into()),
            lights: Lights::Drawn,
            ..ProjectTabsProps::default()
        }
    }

    fn four() -> Vec<ProjectTab> {
        vec![
            tab("kestrel", "Kestrel", false, 0),
            tab("halyard", "Halyard", false, 0),
            tab("tessera", "Tessera", false, 0),
            tab("ferrous", "Ferrous", false, 0),
        ]
    }

    type Moves = Rc<RefCell<Vec<(String, Option<String>)>>>;

    /// The bar over `tabs`, a tab's place changing as `on_reorder` says, as a consumer keeps it; what it was told.
    fn bar(tabs: Vec<ProjectTab>, app: &mut TestAppContext) -> (Moves, &mut VisualTestContext) {
        let moves: Moves = Rc::new(RefCell::new(Vec::new()));
        let order = Rc::new(RefCell::new(tabs));
        let told = moves.clone();
        let cx = harness::open(app, move |_, _| {
            let (told, kept) = (told.clone(), order.clone());
            ProjectTabs::new(
                "tabs",
                ProjectTabsProps {
                    tabs: order.borrow().clone(),
                    current: Some("kestrel".into()),
                    ..ProjectTabsProps::default()
                },
            )
            .on_select(|_, _, _| {})
            .on_reorder(move |id, before, window, _| {
                told.borrow_mut()
                    .push((id.to_string(), before.as_ref().map(|id| id.to_string())));
                let mut tabs = kept.borrow_mut();
                let Some(from) = tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let moved = tabs.remove(from);
                let to = before
                    .and_then(|before| tabs.iter().position(|tab| tab.id == before))
                    .unwrap_or(tabs.len());
                tabs.insert(to, moved);
                window.refresh();
            })
            .into_any_element()
        });
        (moves, cx)
    }

    /// The projects' tabs by name, in the order they stand.
    fn order(cx: &mut VisualTestContext) -> Vec<String> {
        harness::nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .filter(|name| {
                ["Kestrel", "Halyard", "Tessera", "Ferrous", "Draft"].contains(&name.as_str())
            })
            .collect()
    }

    /// Puts focus on a tab, as the keyboard reaches it, and presses `keys` there.
    fn key(name: &str, keys: &str, cx: &mut VisualTestContext) {
        let tab = harness::node(cx, Role::Button, name);
        harness::click(harness::middle(&tab), cx);
        harness::keys(keys, cx);
    }

    /// Moves the focused tab one place either way with ⌥⇧← and ⌥⇧→.
    #[test]
    fn moves_the_focused_tab_one_place_either_way_by_key() {
        let mut app = harness::app();
        let (moves, cx) = bar(four(), &mut app);
        let last = |moves: &Moves| moves.borrow().last().cloned();
        key("Halyard", "alt-shift-right", cx);
        assert_eq!(
            last(&moves),
            Some(("halyard".into(), Some("ferrous".into())))
        );
        assert_eq!(order(cx), ["Kestrel", "Tessera", "Halyard", "Ferrous"]);
        key("Halyard", "alt-shift-right", cx);
        assert_eq!(last(&moves), Some(("halyard".into(), None)));
        assert_eq!(order(cx), ["Kestrel", "Tessera", "Ferrous", "Halyard"]);
        key("Halyard", "alt-shift-left", cx);
        assert_eq!(
            last(&moves),
            Some(("halyard".into(), Some("ferrous".into())))
        );
        assert_eq!(order(cx), ["Kestrel", "Tessera", "Halyard", "Ferrous"]);
    }

    /// A see-through tab that passes others has the bar's ground while it slides, and none once it is there.
    #[test]
    fn a_see_through_tab_has_the_bars_ground_as_it_slides() {
        let mut app = harness::app();
        let (_, cx) = bar(four(), &mut app);
        let grounds = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let chrome = Some(althar_kit::theme::colour(
                    althar_kit::theme::ActiveTheme::theme(cx).tokens.chrome,
                ));
                let scale = window.scale_factor();
                (window.painted_quads().iter())
                    .filter(|quad| quad.background.as_solid() == chrome)
                    .filter(|quad| quad.bounds.size.height.as_f32() / scale == 28.)
                    .count()
            })
        };
        assert_eq!(grounds(cx), 0);
        key("Halyard", "alt-shift-right", cx);
        for _ in 0..10 {
            harness::after(Duration::from_millis(16), cx);
        }
        assert!(grounds(cx) > 0);
        for _ in 0..60 {
            harness::after(Duration::from_millis(16), cx);
        }
        assert_eq!(grounds(cx), 0);
    }

    /// Goes no further than the first place and the last, nor past a project still being made.
    #[test]
    fn a_key_moves_no_further_than_the_ends_nor_past_one_being_made() {
        let mut app = harness::app();
        let mut tabs = four();
        tabs.push(ProjectTab {
            fixed: true,
            ..tab("draft", "Draft", false, 0)
        });
        let (moves, cx) = bar(tabs, &mut app);
        key("Kestrel", "alt-shift-left", cx);
        key("Ferrous", "alt-shift-right", cx);
        key("Draft", "alt-shift-left", cx);
        assert!(moves.borrow().is_empty());
        assert_eq!(
            order(cx),
            ["Kestrel", "Halyard", "Tessera", "Ferrous", "Draft"]
        );
    }

    /// Leaves the arrows alone without ⇧, without ⌥, with ⌘ too and with ⌃ too; and other keys alone.
    #[test]
    fn other_keys_move_nothing() {
        let mut app = harness::app();
        let (moves, cx) = bar(four(), &mut app);
        for keys in [
            "alt-right",
            "shift-right",
            "cmd-alt-shift-right",
            "ctrl-alt-shift-right",
            "alt-shift-down",
        ] {
            key("Halyard", keys, cx);
        }
        assert!(moves.borrow().is_empty());
    }

    /// Keeps every tab where it is without a way to reorder them.
    #[test]
    fn no_way_to_reorder_keeps_every_tab_where_it_is() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            ProjectTabs::new(
                "tabs",
                ProjectTabsProps {
                    tabs: four(),
                    current: Some("kestrel".into()),
                    ..ProjectTabsProps::default()
                },
            )
            .on_select(|_, _, _| {})
            .into_any_element()
        });
        key("Halyard", "alt-shift-right", cx);
        assert_eq!(order(cx), ["Kestrel", "Halyard", "Tessera", "Ferrous"]);
    }

    type Selects = Rc<RefCell<Vec<Option<String>>>>;

    /// The bar over four tabs and `more`, the order kept as `on_reorder` says where `sorts`; what it was told to move
    /// and to switch to.
    fn sorting(
        more: Vec<ProjectTab>,
        sorts: bool,
        app: &mut TestAppContext,
    ) -> (Moves, Selects, &mut VisualTestContext) {
        let moves: Moves = Rc::new(RefCell::new(Vec::new()));
        let selects: Selects = Rc::new(RefCell::new(Vec::new()));
        let mut tabs = four();
        tabs.extend(more);
        let order = Rc::new(RefCell::new(tabs));
        let (told, picked) = (moves.clone(), selects.clone());
        let cx = harness::open(app, move |_, _| {
            let (told, picked, kept) = (told.clone(), picked.clone(), order.clone());
            let bar = ProjectTabs::new(
                "tabs",
                ProjectTabsProps {
                    tabs: order.borrow().clone(),
                    current: Some("kestrel".into()),
                    lights: Lights::None,
                    ..ProjectTabsProps::default()
                },
            )
            .on_select(move |tab, _, _| picked.borrow_mut().push(tab.map(|id| id.to_string())));
            if !sorts {
                return bar.into_any_element();
            }
            bar.on_reorder(move |id, before, window, _| {
                told.borrow_mut()
                    .push((id.to_string(), before.as_ref().map(|id| id.to_string())));
                let mut tabs = kept.borrow_mut();
                let Some(from) = tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let moved = tabs.remove(from);
                let to = before
                    .and_then(|before| tabs.iter().position(|tab| tab.id == before))
                    .unwrap_or(tabs.len());
                tabs.insert(to, moved);
                window.refresh();
            })
            .into_any_element()
        });
        (moves, selects, cx)
    }

    /// Where a tab's button is drawn.
    fn at(name: &str, cx: &mut VisualTestContext) -> gpui_kit::Bounds<Pixels> {
        harness::node(cx, Role::Button, name).bounds
    }

    fn down(x: Pixels, y: Pixels, cx: &mut VisualTestContext) {
        cx.simulate_mouse_down(point(x, y), gpui_kit::MouseButton::Left, Default::default());
        harness::frame(cx);
    }

    /// The pointer moved to `x`, its button `held` or not.
    fn moved(x: Pixels, y: Pixels, held: bool, cx: &mut VisualTestContext) {
        let button = held.then_some(gpui_kit::MouseButton::Left);
        cx.simulate_mouse_move(point(x, y), button, Default::default());
        harness::frame(cx);
    }

    fn up(x: Pixels, y: Pixels, cx: &mut VisualTestContext) {
        cx.simulate_mouse_up(point(x, y), gpui_kit::MouseButton::Left, Default::default());
        harness::frame(cx);
    }

    const FOUR: [&str; 4] = ["Kestrel", "Halyard", "Tessera", "Ferrous"];

    /// Lifts the tab with the pointer, the others giving way, and lands it where it is let go.
    #[test]
    fn a_dragged_tab_follows_the_pointer_and_lands_where_it_is_let_go() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let (kestrel, halyard, tessera, ferrous) = (
            at("Kestrel", cx),
            at("Halyard", cx),
            at("Tessera", cx),
            at("Ferrous", cx),
        );
        let (x, y) = (kestrel.center().x, kestrel.center().y);
        // Its leading edge passes the middles of Halyard and Tessera: they give way by a tab, Ferrous stays.
        let by = tessera.center().x - kestrel.right() + px(4.);
        let step = halyard.left() - kestrel.left();
        down(x, y, cx);
        moved(x + by, y, true, cx);
        // It follows at once, and they give way smoothly (`.sorting .project:not(.lifted)`).
        assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
        assert!(at("Halyard", cx).left() > halyard.left() - step);
        harness::after(althar_tokens::FAST * 2, cx);
        assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
        harness::after(std::time::Duration::from_millis(500), cx);
        assert_eq!(at("Halyard", cx).left(), halyard.left() - step);
        assert_eq!(at("Tessera", cx).left(), tessera.left() - step);
        assert_eq!(at("Ferrous", cx).left(), ferrous.left());
        up(x + by, y, cx);
        assert_eq!(
            *moves.borrow(),
            [("kestrel".to_owned(), Some("ferrous".to_owned()))]
        );
        assert_eq!(order(cx), ["Halyard", "Tessera", "Kestrel", "Ferrous"]);
        // Nothing is left moved.
        assert_eq!(at("Halyard", cx).left(), kestrel.left());
    }

    /// Says no ×'s name while a tab is dragged, though the pointer rests on one.
    #[test]
    fn a_dragged_tab_opens_no_tooltip_of_the_close_buttons_it_is_over() {
        let mut app = harness::app();
        let (_, _, cx) = sorting(Vec::new(), true, &mut app);
        let tips = |cx: &mut VisualTestContext| {
            (harness::nodes(cx).iter())
                .filter(|node| node.node.role() == Role::Tooltip)
                .count()
        };
        let long = std::time::Duration::from_millis(1500);
        let (kestrel, close) = (at("Kestrel", cx), at("Close Halyard", cx).center());
        // Pointed at with nothing held, it says it.
        moved(close.x, close.y, false, cx);
        harness::after(long, cx);
        assert_eq!(tips(cx), 1);
        // Left, it waits for the pointer's next move, which says it isn't on its way to the tip.
        moved(px(5.), px(300.), false, cx);
        moved(px(6.), px(300.), false, cx);
        harness::after(long, cx);
        harness::after(long, cx);
        assert_eq!(tips(cx), 0);
        // Kestrel dragged a little: the pointer over its own ×, which goes with it.
        let y = kestrel.center().y;
        down(kestrel.center().x, y, cx);
        moved(kestrel.center().x + px(20.), y, true, cx);
        let close = at("Close Kestrel", cx).center();
        moved(close.x, close.y, true, cx);
        harness::after(long, cx);
        moved(close.x + px(1.), close.y, true, cx);
        assert_eq!(tips(cx), 0);
        // Let go before a tip's delay has passed: none opens for where the pointer was, until it moves.
        harness::after(std::time::Duration::from_millis(100), cx);
        up(close.x + px(1.), close.y, cx);
        harness::after(long, cx);
        harness::after(long, cx);
        assert_eq!(tips(cx), 0);
        let close = at("Close Kestrel", cx).center();
        moved(close.x, close.y, false, cx);
        harness::after(long, cx);
        assert_eq!(tips(cx), 1);
    }

    /// Moves a tab back towards the start, the ones it passes giving way the other way.
    #[test]
    fn a_tab_dragged_back_lands_before_what_it_passed() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let (halyard, ferrous) = (at("Halyard", cx), at("Ferrous", cx));
        let (x, y) = (ferrous.center().x, ferrous.center().y);
        let by = halyard.center().x - ferrous.left() - px(4.);
        down(x, y, cx);
        moved(x + by, y, true, cx);
        up(x + by, y, cx);
        assert_eq!(
            *moves.borrow(),
            [("ferrous".to_owned(), Some("halyard".to_owned()))]
        );
        assert_eq!(order(cx), ["Kestrel", "Ferrous", "Halyard", "Tessera"]);
    }

    /// Goes no further than the first place and the last, however far the pointer goes.
    #[test]
    fn a_dragged_tab_goes_no_further_than_the_ends() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let (kestrel, tessera, ferrous) = (at("Kestrel", cx), at("Tessera", cx), at("Ferrous", cx));
        let (x, y) = (tessera.center().x, tessera.center().y);
        down(x, y, cx);
        moved(px(-500.), y, true, cx);
        assert_eq!(at("Tessera", cx).left(), kestrel.left());
        moved(px(2000.), y, true, cx);
        // In the last place, and no further.
        let landed = at("Tessera", cx);
        assert!(landed.left() > tessera.left() && landed.right() <= ferrous.right());
        up(px(2000.), y, cx);
        // To the end: before nothing.
        assert_eq!(*moves.borrow(), [("tessera".to_owned(), None)]);
        assert_eq!(order(cx), ["Kestrel", "Halyard", "Ferrous", "Tessera"]);
    }

    /// Lets go where it was taken from without moving anything.
    #[test]
    fn a_tab_let_go_where_it_was_moves_nothing() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let halyard = at("Halyard", cx);
        let (x, y) = (halyard.center().x, halyard.center().y);
        down(x, y, cx);
        moved(x + px(20.), y, true, cx);
        assert_eq!(at("Halyard", cx).left(), halyard.left() + px(20.));
        up(x + px(20.), y, cx);
        assert!(moves.borrow().is_empty());
        assert_eq!(order(cx), FOUR);
    }

    /// Takes a press that doesn't move as a click, which switches to the tab.
    #[test]
    fn a_press_that_does_not_move_is_a_click() {
        let mut app = harness::app();
        let (moves, selects, cx) = sorting(Vec::new(), true, &mut app);
        let tessera = at("Tessera", cx);
        let (x, y) = (tessera.center().x, tessera.center().y);
        down(x, y, cx);
        // Less than a few pixels: still a press.
        moved(x + px(2.), y, true, cx);
        assert_eq!(at("Tessera", cx).left(), tessera.left());
        up(x + px(2.), y, cx);
        assert_eq!(*selects.borrow(), [Some("tessera".to_owned())]);
        assert!(moves.borrow().is_empty());
    }

    /// Doesn't take the click that ends a drag as a switch, though the next one is.
    #[test]
    fn the_click_that_ends_a_drag_is_not_a_switch() {
        let mut app = harness::app();
        let (_, selects, cx) = sorting(Vec::new(), true, &mut app);
        let kestrel = at("Kestrel", cx);
        let (x, y) = (kestrel.center().x, kestrel.center().y);
        down(x, y, cx);
        moved(x + px(20.), y, true, cx);
        up(x + px(20.), y, cx);
        assert!(selects.borrow().is_empty());
        harness::frame(cx);
        harness::click(point(x, y), cx);
        assert_eq!(*selects.borrow(), [Some("kestrel".to_owned())]);
    }

    /// Puts the tab back on Escape, and the release after it moves nothing; another key does nothing to the drag.
    #[test]
    fn escape_puts_a_dragged_tab_back() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let (kestrel, tessera) = (at("Kestrel", cx), at("Tessera", cx));
        let (x, y) = (kestrel.center().x, kestrel.center().y);
        let by = tessera.center().x - kestrel.right() + px(4.);
        down(x, y, cx);
        moved(x + by, y, true, cx);
        harness::keys("enter", cx);
        assert_eq!(at("Kestrel", cx).left(), kestrel.left() + by);
        harness::keys("escape", cx);
        assert_eq!(at("Kestrel", cx).left(), kestrel.left());
        up(x + by, y, cx);
        assert!(moves.borrow().is_empty());
        assert_eq!(order(cx), FOUR);
    }

    /// Takes a move with no button down as hover after a missed release, moving nothing.
    #[test]
    fn a_move_with_no_button_down_ends_a_missed_press() {
        let mut app = harness::app();
        let (moves, _, cx) = sorting(Vec::new(), true, &mut app);
        let kestrel = at("Kestrel", cx);
        let (x, y) = (kestrel.center().x, kestrel.center().y);
        down(x, y, cx);
        moved(x + px(250.), y, false, cx);
        moved(x + px(280.), y, false, cx);
        assert_eq!(at("Kestrel", cx).left(), kestrel.left());
        up(x + px(280.), y, cx);
        assert!(moves.borrow().is_empty());
    }

    /// Keeps every tab where it is without a way to reorder them.
    #[test]
    fn nothing_drags_without_a_way_to_reorder() {
        let mut app = harness::app();
        let (_, _, cx) = sorting(Vec::new(), false, &mut app);
        let kestrel = at("Kestrel", cx);
        let (x, y) = (kestrel.center().x, kestrel.center().y);
        down(x, y, cx);
        moved(x + px(250.), y, true, cx);
        assert_eq!(at("Kestrel", cx).left(), kestrel.left());
        up(x + px(250.), y, cx);
        assert_eq!(order(cx), FOUR);
    }

    /// Keeps a project still being made at the end: it doesn't move, and nothing lands after it.
    #[test]
    fn a_project_still_being_made_stays_at_the_end() {
        let mut app = harness::app();
        let draft = ProjectTab {
            fixed: true,
            ..tab("draft", "Draft", false, 0)
        };
        let (moves, _, cx) = sorting(vec![draft], true, &mut app);
        let (kestrel, tessera, ferrous, draft) = (
            at("Kestrel", cx),
            at("Tessera", cx),
            at("Ferrous", cx),
            at("Draft", cx),
        );
        let y = kestrel.center().y;
        down(draft.center().x, y, cx);
        moved(kestrel.center().x, y, true, cx);
        assert_eq!(at("Draft", cx).left(), draft.left());
        up(kestrel.center().x, y, cx);
        // Ferrous, dragged onto the new one, stops at the last place before it: where it is.
        down(ferrous.center().x, y, cx);
        moved(draft.center().x, y, true, cx);
        assert_eq!(at("Ferrous", cx).left(), ferrous.left());
        assert_eq!(at("Draft", cx).left(), draft.left());
        up(draft.center().x, y, cx);
        // Tessera, dragged as far, lands in that last place, before the new one.
        down(tessera.center().x, y, cx);
        moved(draft.center().x, y, true, cx);
        let landed = at("Tessera", cx);
        assert!(landed.left() > tessera.left() && landed.right() <= ferrous.right());
        up(draft.center().x, y, cx);
        assert_eq!(
            *moves.borrow(),
            [("tessera".to_owned(), Some("draft".to_owned()))]
        );
        assert_eq!(
            order(cx),
            ["Kestrel", "Halyard", "Ferrous", "Tessera", "Draft"]
        );
    }

    /// The bar in a window `width` wide, with nothing to reorder.
    fn narrow(
        tabs: Vec<ProjectTab>,
        width: f32,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        narrow_on(tabs, width, Rc::new(RefCell::new("kestrel".to_owned())))
    }

    /// The same, the tab with the window being whichever `current` names as it is drawn.
    fn narrow_on(
        tabs: Vec<ProjectTab>,
        width: f32,
        current: Rc<RefCell<String>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        move |_, _| {
            div()
                .w(px(width))
                .child(
                    ProjectTabs::new(
                        "tabs",
                        ProjectTabsProps {
                            tabs: tabs.clone(),
                            current: Some(current.borrow().clone().into()),
                            lights: Lights::None,
                            ..ProjectTabsProps::default()
                        },
                    )
                    .on_select(|_, _, _| {}),
                )
                .into_any_element()
        }
    }

    /// Keeps the tab with the window in sight where more are open than fit, and offers every open project in a menu
    /// once they scroll.
    #[test]
    fn keeps_the_tab_with_the_window_in_sight() {
        let mut app = harness::app();
        let mut many = four();
        many.push(tab("ledger", "Ledger", false, 0));
        many.push(tab("infra", "Infra", false, 0));
        let current = Rc::new(RefCell::new("kestrel".to_owned()));
        let cx = harness::open(&mut app, narrow_on(many, 300., current.clone()));
        harness::frame(cx);
        let list = |cx: &mut VisualTestContext| {
            harness::nodes(cx)
                .into_iter()
                .rfind(|node| node.node.role() == Role::List)
                .expect("the projects' tabs are a list")
                .bounds
        };
        let shown = list(cx);
        assert!(at("Kestrel", cx).left() >= shown.left());
        assert!(at("Infra", cx).left() >= shown.right());
        // More than fit: every open project is in a menu.
        harness::node(cx, Role::Button, "All open projects");
        *current.borrow_mut() = "infra".to_owned();
        cx.update(|window, _| window.refresh());
        harness::frame(cx);
        harness::frame(cx);
        harness::frame(cx);
        let shown = list(cx);
        let infra = at("Infra", cx);
        assert!(infra.left() >= shown.left() && infra.right() <= shown.right());
        *current.borrow_mut() = "kestrel".to_owned();
        cx.update(|window, _| window.refresh());
        harness::frame(cx);
        harness::frame(cx);
        harness::frame(cx);
        let shown = list(cx);
        let kestrel = at("Kestrel", cx);
        assert!(kestrel.left() >= shown.left() && kestrel.right() <= shown.right());
    }

    /// Tabs give way by how wide their names are, not by how wide they may be: one whose name is cut at the most a tab
    /// takes keeps that while the others shrink, as CSS shrinks a flex item from its unclamped base size.
    #[test]
    fn a_tab_with_a_long_name_keeps_the_most_it_may_take_as_the_others_give_way() {
        let mut app = harness::app();
        let mut many = four();
        let long = "A project with a name far longer than any tab would ever show of it";
        many.push(tab("long", long, false, 0));
        let cx = harness::open(&mut app, narrow(many, 560.));
        harness::frame(cx);
        let width = |name: &str, cx: &mut VisualTestContext| f32::from(at(name, cx).size.width);
        let halyard = width("Halyard", cx);
        assert_eq!(width(long, cx), 200., "Halyard is {halyard} wide");
    }

    /// Tabs that all fit offer no menu of them.
    #[test]
    fn tabs_that_all_fit_offer_no_menu() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, narrow(four(), 900.));
        harness::frame(cx);
        assert!(
            harness::nodes(cx)
                .iter()
                .all(|node| node.node.label() != Some("All open projects"))
        );
    }

    /// Where a tab starts, across the window.
    fn left(name: &str, cx: &mut VisualTestContext) -> f32 {
        harness::node(cx, Role::Button, name).bounds.left().into()
    }

    /// A wheel turned by `(x, y)` over the tabs.
    fn wheel(x: f32, y: f32, cx: &mut VisualTestContext) {
        let list = harness::nodes(cx)
            .into_iter()
            .rfind(|node| node.node.role() == Role::List)
            .expect("the projects' tabs are a list");
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: list.bounds.center(),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(x), px(y))),
            ..Default::default()
        });
        harness::frame(cx);
    }

    /// Moves them across with a wheel that turns up and down, where more are open than fit.
    #[test]
    fn a_wheel_that_turns_up_and_down_moves_the_tabs_across() {
        let mut app = harness::app();
        let mut many = four();
        many.push(tab("ledger", "Ledger", false, 0));
        many.push(tab("infra", "Infra", false, 0));
        let cx = harness::open(&mut app, narrow(many, 300.));
        let before = left("Halyard", cx);
        // Down: the tabs go 40 px towards the start, as `scrollLeft += deltaY`.
        wheel(0., -40., cx);
        assert_eq!(left("Halyard", cx), before - 40.);
    }

    /// Leaves the wheel alone while every tab fits.
    #[test]
    fn leaves_the_wheel_alone_while_every_tab_fits() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, narrow(four(), 900.));
        harness::frame(cx);
        let before = left("Halyard", cx);
        wheel(0., -40., cx);
        assert_eq!(left("Halyard", cx), before);
    }

    /// Offers every open project in a menu once they scroll, and hands on the one chosen there.
    #[test]
    fn offers_every_open_project_in_a_menu_once_they_scroll() {
        let mut app = harness::app();
        let mut many = four();
        many.push(tab("ledger", "Ledger", false, 0));
        many.push(tab("infra", "Infra", false, 0));
        let chosen = Rc::new(RefCell::new(Vec::new()));
        let cx = harness::open(&mut app, {
            let chosen = chosen.clone();
            move |_, _| {
                let chosen = chosen.clone();
                div()
                    .w(px(300.))
                    .child(
                        ProjectTabs::new(
                            "tabs",
                            ProjectTabsProps {
                                tabs: many.clone(),
                                current: Some("kestrel".into()),
                                lights: Lights::None,
                                ..ProjectTabsProps::default()
                            },
                        )
                        .on_select(move |tab, _, _| {
                            chosen.borrow_mut().push(tab.map(|tab| tab.to_string()))
                        }),
                    )
                    .into_any_element()
            }
        });
        harness::frame(cx);
        let all = harness::node(cx, Role::Button, "All open projects");
        harness::click(all.bounds.center(), cx);
        harness::frame(cx);
        let items: Vec<String> = harness::nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::MenuItem)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect();
        assert_eq!(
            items,
            [
                "Kestrel", "Halyard", "Tessera", "Ferrous", "Ledger", "Infra"
            ]
        );
        let ledger = harness::node(cx, Role::MenuItem, "Ledger");
        harness::click(ledger.bounds.center(), cx);
        assert_eq!(*chosen.borrow(), vec![Some("ledger".to_owned())]);
    }

    /// Splits the window's buttons between its ends where the desktop does: one first, the other after what the bar
    /// holds at its end.
    #[test]
    fn splits_the_windows_buttons_between_its_ends_where_the_desktop_does() {
        use crate::window_buttons::{WindowButtonName, WindowButtonsLook, WindowControls};
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            ProjectTabs::new(
                "tabs",
                ProjectTabsProps {
                    tabs: Vec::new(),
                    current: None,
                    lights: Lights::Drawn,
                    controls: Some(WindowControls {
                        look: WindowButtonsLook::Kde,
                        tone: None,
                        start: vec![WindowButtonName::Close],
                        end: vec![WindowButtonName::Maximize],
                    }),
                    ..ProjectTabsProps::default()
                },
            )
            .on_select(|_, _, _| {})
            .on_close(|_, _, _| {})
            .end(althar_kit::primitives::Button::new("gear", "Gear"))
            .into_any_element()
        });
        let names: Vec<String> = harness::nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect();
        assert_eq!(names.first().map(String::as_str), Some("Close the window"));
        assert_eq!(names[names.len() - 2..], ["Gear", "Maximize the window"]);
    }

    /// Draws the window's own buttons where the system draws none, and hands each press on.
    #[test]
    fn draws_the_windows_own_buttons_and_hands_each_press_on() {
        let pressed = Rc::new(Cell::new((0, 0, 0)));
        let mut app = harness::app();
        let seen = pressed.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let (close, minimize, maximize) = (seen.clone(), seen.clone(), seen.clone());
            ProjectTabs::new("tabs", props(Some("kestrel")))
                .on_select(|_, _, _| {})
                .on_close(|_, _, _| {})
                .on_close_window(move |_, _, _| {
                    let at = close.get();
                    close.set((at.0 + 1, at.1, at.2));
                })
                .on_minimize(move |_, _, _| {
                    let at = minimize.get();
                    minimize.set((at.0, at.1 + 1, at.2));
                })
                .on_toggle_maximize(move |_, _, _| {
                    let at = maximize.get();
                    maximize.set((at.0, at.1, at.2 + 1));
                })
                .into_any_element()
        });
        for name in [
            "Close the window",
            "Minimize the window",
            "Maximize the window",
        ] {
            let button = harness::node(cx, Role::Button, name);
            harness::click(harness::middle(&button), cx);
        }
        assert_eq!(pressed.get(), (1, 1, 1));
    }

    /// Keeps only the system's place where macOS draws the lights: no button before the tabs.
    #[test]
    fn keeps_only_the_systems_place_where_macos_draws_the_lights() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            let mut shown = props(Some("kestrel"));
            shown.lights = Lights::Space;
            ProjectTabs::new("tabs", shown).into_any_element()
        });
        let names: Vec<String> = harness::nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect();
        assert!(
            names.iter().all(|name| !name.ends_with("the window")),
            "{names:?}"
        );
    }

    /// What the tabs belong to is before them, after the window's buttons.
    #[test]
    fn puts_what_the_tabs_belong_to_before_them() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ProjectTabs::new("tabs", props(Some("kestrel")))
                .start(
                    div()
                        .id("studio")
                        .role(Role::Button)
                        .aria_label("studio")
                        .child("studio")
                        .observe(),
                )
                .into_any_element()
        });
        let studio = harness::node(cx, Role::Button, "studio");
        let home = harness::node(cx, Role::Button, "Home");
        let lights = harness::node(cx, Role::Button, "Close the window");
        assert!(lights.bounds.origin.x < studio.bounds.origin.x);
        assert!(studio.bounds.origin.x < home.bounds.origin.x);
    }

    /// Its place before the tabs, given but empty, stands with the bar's gap after it, less its own margin.
    #[test]
    fn keeps_the_place_before_the_tabs_while_it_is_empty() {
        let home_at = |empty: bool| {
            let mut app = harness::app();
            let cx = harness::open(&mut app, move |_, _| {
                let bar = ProjectTabs::new("tabs", props(Some("kestrel")));
                match empty {
                    true => bar.start(gpui_kit::Empty).into_any_element(),
                    false => bar.into_any_element(),
                }
            });
            f32::from(harness::node(cx, Role::Button, "Home").bounds.origin.x)
        };
        assert_eq!(home_at(true) - home_at(false), 12.);
    }

    /// A tab is named by its words, and then what is said after them; the one with the window says so.
    #[test]
    fn names_a_tab_by_its_words_and_what_waits_there() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            let mut shown = props(Some("kestrel"));
            shown.tabs[1].yours = 2;
            shown.yours = 2;
            ProjectTabs::new("tabs", shown).into_any_element()
        });
        let names: Vec<String> = harness::nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect();
        assert!(
            names.contains(&"Home , 2 calls wait on you".to_owned()),
            "{names:?}"
        );
        assert!(names.contains(&"Kestrel , work running".to_owned()));
        assert!(names.contains(&"Halyard , work running , 2 calls wait on you".to_owned()));
        assert!(names.contains(&"Close Kestrel".to_owned()));
    }

    /// The settings' tab is beside the home's and has the window alone while it does; pressing it and its × are handed on.
    #[test]
    fn settings_tab_has_the_window_alone_and_hands_on_its_press_and_close() {
        let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let mut app = harness::app();
        let seen = log.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let (select, close) = (seen.clone(), seen.clone());
            let mut shown = props(Some("kestrel"));
            shown.settings = Some(SettingsTab { current: false });
            ProjectTabs::new("tabs", shown)
                .on_select_settings(move |_, _| select.borrow_mut().push("select"))
                .on_close_settings(move |_, _| close.borrow_mut().push("close"))
                .into_any_element()
        });
        let settings = harness::node(cx, Role::Button, "Settings");
        harness::click(harness::middle(&settings), cx);
        let close = harness::node(cx, Role::Button, "Close Settings");
        harness::click(harness::middle(&close), cx);
        assert_eq!(*log.borrow(), vec!["select", "close"]);
    }

    /// A tab pointed at is told before it is pressed, so what it shows can be read ahead; the home's with no id.
    #[test]
    fn says_a_tab_is_pointed_at_before_it_is_pressed() {
        let log = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
        let pressed = Rc::new(Cell::new(0));
        let mut app = harness::app();
        let (seen, presses) = (log.clone(), pressed.clone());
        let cx = harness::open(&mut app, move |_, _| {
            let (seen, presses) = (seen.clone(), presses.clone());
            ProjectTabs::new("tabs", props(None))
                .on_preview(move |tab, _, _| seen.borrow_mut().push(tab.map(|id| id.to_string())))
                .on_select(move |_, _, _| presses.set(presses.get() + 1))
                .into_any_element()
        });
        let kestrel = harness::node(cx, Role::Button, "Kestrel , work running");
        cx.simulate_mouse_move(
            harness::middle(&kestrel),
            None,
            gpui_kit::Modifiers::default(),
        );
        let home = harness::node(cx, Role::Button, "Home");
        cx.simulate_mouse_move(harness::middle(&home), None, gpui_kit::Modifiers::default());
        assert_eq!(
            *log.borrow(),
            vec![Some("kestrel".to_owned()), None],
            "pointed at, in order"
        );
        assert_eq!(pressed.get(), 0);
    }

    /// The tab with the window says so; pressing a tab hands its id on.
    #[test]
    fn marks_the_tab_with_the_window_and_hands_a_press_on() {
        let log = Rc::new(RefCell::new(Vec::<Option<String>>::new()));
        let mut app = harness::app();
        let seen = log.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            ProjectTabs::new("tabs", props(Some("kestrel")))
                .on_select(move |tab, _, _| seen.borrow_mut().push(tab.map(|id| id.to_string())))
                .into_any_element()
        });
        let current = harness::nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == Role::Button)
            .filter(|node| node.node.aria_current().is_some())
            .filter_map(|node| node.node.label().map(str::to_owned))
            .collect::<Vec<_>>();
        assert_eq!(current, vec!["Kestrel , work running".to_owned()]);
        let halyard = harness::node(cx, Role::Button, "Halyard , work running");
        harness::click(harness::middle(&halyard), cx);
        assert_eq!(*log.borrow(), vec![Some("halyard".to_owned())]);
    }
}
