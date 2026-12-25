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

mod dragging;
mod fitting;
mod fixed;
mod plus;
mod sliding;
mod tab;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, Logo, ProjectInk, ProjectMark},
    motion::{
        list_motion::{Enter, Options as MotionOptions, list_motion},
        message_motion::Said,
        reorder::Reorder,
    },
    observe::Observe as _,
    primitives::ClickHandler,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, InteractiveElement as _, IntoElement, Pixels, RenderOnce, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window,
    div, point, px,
};
use serde::Deserialize;

use crate::{
    OnPress,
    chrome_button::ChromeButton,
    title_bar::Lights,
    window_buttons::{Side, WindowButtons, WindowControls, dot_controls},
};

use dragging::{Places, follows, placed};
use fitting::{Edge, Kept, More, measure};
use fixed::Fixed;
pub(crate) use plus::Trigger;
use plus::{every, open_another, plus, reopen_home};
use sliding::Slid;
use tab::{
    OnDown, OnKey, Select, close_button, dot, heard_hover, named, pointed, select, still, yours,
    yours_said,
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
    arrives: bool,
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
            arrives: false,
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

    /// The strip comes to a window that had none, as the first project's does when setting up ends: its tab grows in,
    /// as one added to the web's strip, which is there before it.
    pub fn arrives(mut self, arrives: bool) -> ProjectTabs {
        self.arrives = arrives;
        self
    }
}

impl Styled for ProjectTabs {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ProjectTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.project_tabs;
        let id = self.id.clone();
        let arrives = self.arrives;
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
        // With none open nothing says where the last one stands: what it said before it was closed isn't so.
        let more = match props.tabs.is_empty() {
            true => More::default(),
            false => *state.read(cx),
        };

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
            let on = on.clone()?;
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
        // What the home's is named, and the mark that reopens it: Home, and how many wait on the person in any project.
        let home_said = {
            let waits = (props.yours > 0).then(|| yours_said(props.yours));
            named(t.home, waits.as_slice())
        };
        if props.home {
            let home = Fixed {
                id: tab_id("home"),
                class: "home",
                glyph: Logo::new().size(15.),
                name: t.home.into(),
                said: home_said.clone(),
                current: home_current,
                dot: dot(props.yours, tab_id("home-yours")),
                on_click: press(None),
                on_preview: preview(None),
                close: self
                    .on_close_home
                    .map(|on| (t.close(t.home).into(), Some(on))),
            };
            pinned = pinned.child(home.draw(dragged, window, cx));
        }
        if let Some(settings) = props.settings {
            let settings = Fixed {
                id: tab_id("settings"),
                class: "project",
                glyph: Icon::new(IconName::Gear).size(15.),
                name: t.settings.into(),
                said: t.settings.into(),
                current: settings.current,
                dot: None,
                on_click: press_on(&self.on_select_settings),
                on_preview: None,
                close: Some((t.close_settings.into(), self.on_close_settings)),
            };
            pinned = pinned.child(settings.draw(dragged, window, cx));
        }
        if let Some(althar) = props.althar {
            let said = match althar.news {
                true => t.althar_news(t.althar, t.news).into(),
                false => t.althar.into(),
            };
            let althar = Fixed {
                id: tab_id("althar"),
                class: "project",
                glyph: Icon::new(IconName::News).size(15.),
                name: t.althar.into(),
                said,
                current: althar.current,
                dot: (althar.news).then(|| yours("yours news", tab_id("althar-news"))),
                on_click: press_on(&self.on_select_althar),
                on_preview: None,
                close: self
                    .on_close_althar
                    .map(|on| (t.close_althar.into(), Some(on))),
            };
            pinned = pinned.child(althar.draw(dragged, window, cx));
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
                    appear: arrives,
                    ..MotionOptions::default()
                },
                window,
                cx,
            )
        };
        let slid = window.use_keyed_state((id.clone(), "slid"), cx, |_, _| Slid::default());
        let was_current = slid.update(cx, |slid, _| slid.drawn(&props.tabs, current.clone()));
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
            .child(
                el(&STYLES, "name")
                    .attr("dir", "auto")
                    .tag("span")
                    .text(tab.name.clone()),
            );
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
            let filled = slid.update(cx, |slid, _| slid.filled(&tab.id, slides, see_through, now));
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
                let tab = Fixed {
                    id: tab_id(&format!("page-{}", page.id)),
                    class: "project",
                    glyph: Icon::new(IconName::Globe).size(15.),
                    name: page.title.clone(),
                    said: page.title.clone(),
                    current: page.current,
                    dot: None,
                    on_click: select_page,
                    on_preview: None,
                    close: Some((t.close(&page.title).into(), close_page)),
                };
                pages = pages.child(tab.draw(dragged, window, cx));
            }
            nav = nav.child(pages);
        }

        // More tabs than fit: a menu of every one.
        if more.before || more.after {
            nav = nav.child(every(tab_id("all"), &props.tabs, self.on_select.clone()));
        }

        // Home dismissed: its mark comes back to reopen it, with the dot while anything waits in any project.
        if let (false, Some(reopen)) = (props.home, self.on_open_home) {
            let waits = dot(props.yours, tab_id("reopen-yours"));
            nav = nav.element(reopen_home(
                tab_id("reopen-home"),
                home_said,
                waits,
                reopen,
                window,
                cx,
            ));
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
            nav = nav.child(open_another(
                tab_id("open"),
                &offered,
                self.on_open,
                self.on_new_project,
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
