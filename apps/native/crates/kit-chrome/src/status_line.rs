//! `chrome/StatusLine`: the window's status line, a quiet line of words along its foot, as an editor's status bar is,
//! there once a project runs something or the person opens a terminal. Each run by its mark, its name and how it
//! stands; each terminal by its folder, and what runs in it in front where that isn't its shell. A press raises the
//! drawer over the window's lower part, which moves nothing under it; the same press lowers it. Pointed at or focused,
//! each has an X in its mark's place: a run that ended and an idle terminal go at once; a run still running, or a
//! terminal with something running in it, first says that closing it stops it.
//!
//! Also here: [`RunMark`] and [`RunWords`] (a run's mark and how it stands, in words) and [`StatusDrawer`], the drawer
//! the line raises, with its top edge to drag it taller or shorter.
//!
//! The web's `title` of an item (its name, for a long one cut short) is said on its button, where a play finds it,
//! and not shown: GPUI has no tooltip of the page's.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    control::{Pointer, focus_handle},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, IconButton, IconButtonSize, LiveDot, Opener,
        Opening, Placement, Popover, Pressable, Presses, Spinner, SpinnerSize,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, DispatchPhase, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas,
    div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("chrome/StatusLine/StatusLine.module.css");

/// How a run stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunPhase {
    Starting,
    Up,
    Failed,
    Finished,
    Stopped,
}

/// A run or a terminal, as the line lists it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StatusItem {
    Run {
        id: String,
        name: String,
        phase: RunPhase,
        /// Where it answers, once it does.
        url: Option<String>,
        /// The worker it runs on, where it isn't the workspace: said in place of an address.
        on: Option<String>,
        /// How it ended, where it failed: its exit code.
        code: Option<i32>,
    },
    Terminal {
        id: String,
        /// Its folder, by its name.
        name: String,
        /// What runs in it in front, where that isn't its shell: closing it stops that.
        busy: Option<String>,
        /// How its shell ended, where it did, not well.
        code: Option<i32>,
    },
}

impl StatusItem {
    pub fn id(&self) -> &str {
        match self {
            StatusItem::Run { id, .. } | StatusItem::Terminal { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            StatusItem::Run { name, .. } | StatusItem::Terminal { name, .. } => name,
        }
    }
}

/// Closing it stops something still running: it asks first.
pub fn asks_first(item: &StatusItem) -> bool {
    match item {
        StatusItem::Run { phase, .. } => matches!(phase, RunPhase::Starting | RunPhase::Up),
        StatusItem::Terminal { busy, code, .. } => busy.is_some() && code.is_none(),
    }
}

/// Where it answers, as it reads at a glance: localhost:5173.
pub fn address_of(url: &str) -> String {
    let url = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    url.strip_suffix('/').unwrap_or(url).to_string()
}

/// A run's mark: on its way, running, how it ended.
#[derive(IntoElement)]
pub struct RunMark {
    id: ElementId,
    phase: RunPhase,
}

impl RunMark {
    pub fn new(id: impl Into<ElementId>, phase: RunPhase) -> RunMark {
        RunMark {
            id: id.into(),
            phase,
        }
    }
}

fn mark_of(id: &ElementId, phase: RunPhase) -> El {
    // A part: it fades as the item's close shows, which the motion capture lists as the web's does.
    let mark = el(&STYLES, "mark")
        .tag("span")
        .attr("aria-hidden", "true")
        .id(id.clone())
        .on(div().id(id.clone()))
        .finish(|mark| mark.part("mark").into_any_element());
    match phase {
        RunPhase::Starting => {
            mark.element(Spinner::new((id.clone(), "spinner")).size(SpinnerSize::Small))
        }
        RunPhase::Up => mark.element(LiveDot::new((id.clone(), "live"))),
        RunPhase::Failed => mark.child(
            el(&STYLES, "bad")
                .tag("svg")
                .styling(Icon::new(IconName::Close).size(11.)),
        ),
        RunPhase::Finished => mark.child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Check).size(11.)),
        ),
        RunPhase::Stopped => mark.child(
            el(&STYLES, "faint")
                .tag("svg")
                .styling(Icon::new(IconName::Square).size(10.)),
        ),
    }
}

impl RenderOnce for RunMark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        mark_of(&self.id, self.phase)
    }
}

/// How a run stands, in words: on its way, where it answers, how it ended.
fn words_of(phase: RunPhase, url: Option<&str>, on: Option<&str>, code: Option<i32>) -> Option<El> {
    let t = words().kit.chrome.status_line;
    match phase {
        RunPhase::Up => match (on, url) {
            (Some(on), _) => Some(el(&STYLES, "faint").tag("span").text(t.on(on).to_string())),
            (None, Some(url)) => Some(el(&STYLES, "address").tag("span").text(address_of(url))),
            (None, None) => None,
        },
        RunPhase::Failed => Some(
            el(&STYLES, "bad")
                .tag("span")
                .text(t.failed(code.map(f64::from))),
        ),
        other => Some(el(&STYLES, "faint").tag("span").text(match other {
            RunPhase::Starting => t.starting,
            RunPhase::Finished => t.finished,
            _ => t.stopped,
        })),
    }
}

/// How a run stands, in words.
#[derive(IntoElement)]
pub struct RunWords {
    item: StatusItem,
}

impl RunWords {
    /// The words of a run `item`; a terminal has none here.
    pub fn new(item: StatusItem) -> RunWords {
        RunWords { item }
    }
}

impl RenderOnce for RunWords {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let words = match &self.item {
            StatusItem::Run {
                phase,
                url,
                on,
                code,
                ..
            } => words_of(*phase, url.as_deref(), on.as_deref(), *code),
            StatusItem::Terminal { .. } => None,
        };
        words.unwrap_or_default()
    }
}

type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnHeight = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type OnPress = Rc<dyn Fn(&mut Window, &mut App)>;

/// The window's status line: `StatusLine::new("status", items).on_press(…).on_dismiss(…).on_new_terminal(…)`.
#[derive(IntoElement)]
pub struct StatusLine {
    id: ElementId,
    items: Vec<StatusItem>,
    chosen: Option<String>,
    on_press: Option<OnId>,
    on_dismiss: Option<OnId>,
    on_new_terminal: Option<OnPress>,
    new_terminal_kbd: Option<SharedString>,
}

impl StatusLine {
    pub fn new(id: impl Into<ElementId>, items: Vec<StatusItem>) -> StatusLine {
        StatusLine {
            id: id.into(),
            items,
            chosen: None,
            on_press: None,
            on_dismiss: None,
            on_new_terminal: None,
            new_terminal_kbd: None,
        }
    }

    /// The one the drawer shows, while it is up.
    pub fn chosen(mut self, chosen: Option<String>) -> StatusLine {
        self.chosen = chosen;
        self
    }

    pub fn on_press(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> StatusLine {
        self.on_press = Some(Rc::new(on));
        self
    }

    /// Closes it: a run stopped or cleared, a terminal closed. Asked first where that stops something.
    pub fn on_dismiss(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> StatusLine {
        self.on_dismiss = Some(Rc::new(on));
        self
    }

    pub fn on_new_terminal(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> StatusLine {
        self.on_new_terminal = Some(Rc::new(on));
        self
    }

    /// The key that opens a terminal, as the system draws it.
    pub fn new_terminal_kbd(mut self, kbd: impl Into<SharedString>) -> StatusLine {
        self.new_terminal_kbd = Some(kbd.into());
        self
    }
}

impl RenderOnce for StatusLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.status_line;
        let id = self.id.clone();
        let mut items = el(&STYLES, "items")
            .id((id.clone(), "items"))
            .on(div().id((id.clone(), "items")).role(Role::List))
            .observed();
        for item in &self.items {
            items = items.element(
                Item {
                    id: (id.clone(), format!("item-{}", item.id())).into(),
                    chosen: self.chosen.as_deref() == Some(item.id()),
                    item: item.clone(),
                    on_press: self.on_press.clone(),
                    on_dismiss: self.on_dismiss.clone(),
                }
                .into_any_element(),
            );
        }
        let new_terminal = self.on_new_terminal.clone();
        let click = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            if let Some(on) = &new_terminal {
                on(window, cx);
            }
        };
        let end = if self.items.is_empty() {
            // Nothing runs yet: the way to start a terminal is in words, where the items would be.
            let mut button = Button::new((id.clone(), "start"), t.new_terminal)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Quiet)
                .icon(IconName::Terminal)
                .on_click(click);
            if let Some(kbd) = self.new_terminal_kbd.clone() {
                button = button.kbd(kbd);
            }
            el(&STYLES, "start")
                // The button's own `display: inline-flex`, which an `El`'s block would take away from it.
                .style("display", "inline-flex")
                .styling(button)
        } else {
            let mut button =
                IconButton::new((id.clone(), "end"), IconName::Terminal, t.new_terminal)
                    .size(IconButtonSize::Small)
                    .tooltip(Some(Placement::Above))
                    .tooltip_align(Align::End)
                    .on_click(click);
            if let Some(kbd) = self.new_terminal_kbd.clone() {
                button = button.kbd(kbd);
            }
            el(&STYLES, "end").styling(button)
        };
        el(&STYLES, "line")
            .tag("footer")
            .id(id.clone())
            .on(div()
                .id(id.clone())
                .role(Role::ContentInfo)
                .aria_label(t.label))
            .observed()
            .child(items)
            .child(end)
    }
}

/// One run or terminal: its press, its X and, where closing stops something, the ask.
#[derive(IntoElement)]
struct Item {
    id: ElementId,
    item: StatusItem,
    chosen: bool,
    on_press: Option<OnId>,
    on_dismiss: Option<OnId>,
}

impl RenderOnce for Item {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.status_line;
        let (id, item) = (self.id.clone(), self.item.clone());
        let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| false);
        let held = *asking.read(cx);
        let name = item.name().to_string();
        let close = {
            let (asking, item, dismiss) = (asking.clone(), item.clone(), self.on_dismiss.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                if asks_first(&item) {
                    asking.update(cx, |asking, _| *asking = true);
                } else if let Some(dismiss) = &dismiss {
                    dismiss(item.id(), window, cx);
                }
                window.refresh();
            })
        };

        // What the press says, as its words read: the name and how it stands.
        let state = state_words(&item);
        let said: SharedString = match &state {
            Some(state) => format!("{name} {state}").into(),
            None => name.clone().into(),
        };
        let (press_on, press_id) = (self.on_press.clone(), item.id().to_string());
        let on_press: crate::OnPress = Rc::new(move |window, cx| {
            if let Some(on) = &press_on {
                on(&press_id, window, cx);
            }
        });
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(move |_, window, cx| on_press(window, cx))),
            pressed: Some(self.chosen),
            // `title={item.name}`, which a screen reader takes as its description.
            // (A description that is its name's own words says nothing more, as Chromium drops it.)
            description: state.is_some().then(|| name.clone().into()),
            ..Pressable::new((id.clone(), "press").into(), said, Default::default())
        }
        .build(window, cx);
        let on_key = {
            let close = close.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
                    window.prevent_default();
                    cx.stop_propagation();
                    close(window, cx);
                }
            }
        };
        let running = matches!(
            &item,
            StatusItem::Run {
                phase: RunPhase::Up,
                ..
            }
        );
        let mut press = el(&STYLES, "press")
            .tag("button")
            .id((id.clone(), "press"))
            .pointer(pointer)
            .attr("aria-pressed", self.chosen.to_string())
            .attr("title", name.clone())
            .on(root.on_key_down(on_key))
            .finish(|button| button.aria(Aria::default()).observe().into_any_element());
        press = match &item {
            StatusItem::Run { phase, .. } => {
                press.child(mark_of(&(id.clone(), "mark").into(), *phase))
            }
            StatusItem::Terminal { .. } => {
                let mark: ElementId = (id.clone(), "mark").into();
                press.child(
                    el(&STYLES, "mark faint")
                        .tag("svg")
                        .id(mark.clone())
                        .on(div().id(mark))
                        .finish(|mark| mark.part("mark").into_any_element())
                        .element(Icon::new(IconName::Terminal).size(12.)),
                )
            }
        };
        press = press.child(el(&STYLES, "name").tag("span").text(name.clone()));
        press = match &item {
            StatusItem::Run {
                phase,
                url,
                on,
                code,
                ..
            } => press.child(
                el(&STYLES, if running { "state giving" } else { "state" })
                    .tag("span")
                    .when_some(
                        words_of(*phase, url.as_deref(), on.as_deref(), *code),
                        |state, words| state.child(words),
                    ),
            ),
            StatusItem::Terminal {
                busy: _,
                code: Some(code),
                ..
            } => press.child(
                el(&STYLES, "state bad")
                    .tag("span")
                    .text(t.ended(f64::from(*code))),
            ),
            StatusItem::Terminal {
                busy: Some(busy), ..
            } => press.child(
                el(&STYLES, "state giving faint")
                    .tag("span")
                    .text(busy.clone()),
            ),
            StatusItem::Terminal { .. } => press,
        };

        // The X, in the mark's place; with an ask, where closing stops something.
        let close_name: SharedString = t.close(&name).into();
        let (title, why) = match &item {
            StatusItem::Run { .. } => (Some(t.stop_run(&name)), t.stop_run_why.to_string()),
            StatusItem::Terminal { busy, .. } => {
                (None, t.close_terminal_why(busy.as_deref().unwrap_or("")))
            }
        };
        let label: SharedString = match &item {
            StatusItem::Run { .. } => t.stop_run(&name).into(),
            StatusItem::Terminal { .. } => t.close_terminal.into(),
        };
        // A press is the popover's: it asks to open, which is `close` below.
        let x = Dismiss {
            id: (id.clone(), "close").into(),
            name: close_name,
            held,
            focus: None,
        };
        let (keep, stop) = {
            let (shut, dismiss, item) = (asking.clone(), self.on_dismiss.clone(), item.clone());
            let keep = shut.clone();
            (
                Button::new((id.clone(), "keep"), t.keep)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .on_click(move |_, window, cx| {
                        keep.update(cx, |asking, _| *asking = false);
                        window.refresh();
                    }),
                Button::new(
                    (id.clone(), "stop"),
                    match &item {
                        StatusItem::Run { .. } => t.stop,
                        StatusItem::Terminal { .. } => t.close_terminal,
                    },
                )
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Danger)
                .on_click(move |_, window, cx| {
                    shut.update(cx, |asking, _| *asking = false);
                    if let Some(dismiss) = &dismiss {
                        dismiss(item.id(), window, cx);
                    }
                    window.refresh();
                }),
            )
        };
        let ask = el(&STYLES, "ask")
            .when_some(title, |ask, title| {
                ask.child(el(&STYLES, "askTitle").tag("p").text(title))
            })
            .child(el(&STYLES, "askWhy").tag("p").text(why))
            .child(
                el(&STYLES, "askActions")
                    .element(keep.into_any_element())
                    .element(stop.into_any_element()),
            );
        let (shut, open) = (asking.clone(), close.clone());
        let popover = Popover::new((id.clone(), "ask"), x, label)
            .placement(Placement::Above)
            .align(Align::Start)
            .width(280.)
            .open(held)
            .on_open_change(move |now, window, cx| {
                if now {
                    open(window, cx);
                } else {
                    shut.update(cx, |asking, _| *asking = false);
                    window.refresh();
                }
            })
            .child(ask.into_any_element());

        el(
            &STYLES,
            match (self.chosen, held) {
                (true, true) => "item chosen held",
                (true, false) => "item chosen",
                (false, true) => "item held",
                (false, false) => "item",
            },
        )
        .id(id.clone())
        .on(div().id(id.clone()).role(Role::ListItem))
        .observed()
        .child(press)
        .element(popover)
    }
}

/// What follows a terminal's or a run's name on its press, as words: how it stands.
fn state_words(item: &StatusItem) -> Option<String> {
    let t = words().kit.chrome.status_line;
    match item {
        StatusItem::Run {
            phase,
            url,
            on,
            code,
            ..
        } => match phase {
            RunPhase::Up => match (on, url) {
                (Some(on), _) => Some(t.on(on)),
                (None, Some(url)) => Some(address_of(url)),
                (None, None) => None,
            },
            RunPhase::Failed => Some(t.failed(code.map(f64::from))),
            RunPhase::Starting => Some(t.starting.to_string()),
            RunPhase::Finished => Some(t.finished.to_string()),
            RunPhase::Stopped => Some(t.stopped.to_string()),
        },
        StatusItem::Terminal {
            code: Some(code), ..
        } => Some(t.ended(f64::from(*code))),
        StatusItem::Terminal {
            busy: Some(busy), ..
        } => Some(busy.clone()),
        StatusItem::Terminal { .. } => None,
    }
}

/// How short the drawer may be.
const LEAST: f32 = 160.;

/// The drawer the status line raises: over the window's lower part, floating, so nothing under it moves; its top edge
/// drags it taller or shorter.
#[derive(IntoElement)]
pub struct StatusDrawer {
    id: ElementId,
    title: AnyElement,
    actions: Option<AnyElement>,
    children: Vec<AnyElement>,
    height: f32,
    max: f32,
    on_height: Option<OnHeight>,
    on_lower: Option<OnPress>,
    label: SharedString,
}

impl StatusDrawer {
    /// A drawer `height` tall and at most `max`, named `label`, its head saying `title`.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        title: impl IntoElement,
        height: f32,
        max: f32,
    ) -> StatusDrawer {
        StatusDrawer {
            id: id.into(),
            title: title.into_any_element(),
            actions: None,
            children: Vec::new(),
            height,
            max,
            on_height: None,
            on_lower: None,
            label: label.into(),
        }
    }

    /// Its ways, at the end of its head.
    pub fn actions(mut self, actions: impl IntoElement) -> StatusDrawer {
        self.actions = Some(actions.into_any_element());
        self
    }

    pub fn on_height(mut self, on: impl Fn(f32, &mut Window, &mut App) + 'static) -> StatusDrawer {
        self.on_height = Some(Rc::new(on));
        self
    }

    /// Lowers it: Escape, outside a terminal, which takes Escape itself.
    pub fn on_lower(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> StatusDrawer {
        self.on_lower = Some(Rc::new(on));
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> StatusDrawer {
        self.children.push(child.into_any_element());
        self
    }
}

/// The height the drawer shows: between the least and the most.
pub fn shown_height(height: f32, max: f32) -> f32 {
    height.min(max).max(LEAST)
}

impl RenderOnce for StatusDrawer {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = shown_height(self.height, self.max);
        let id = self.id.clone();
        let lower = self.on_lower.clone();
        let edge = HeightEdge {
            id: (id.clone(), "edge").into(),
            value: shown,
            max: self.max,
            on_change: self.on_height.clone(),
            label: self.label.clone(),
        }
        .render_edge(window, cx);
        el(&STYLES, "drawer")
            .tag("section")
            .id(id.clone())
            .style("height", format!("{shown}px"))
            .on(div()
                .id(id.clone())
                .role(Role::Region)
                .aria_label(self.label.clone())
                .on_key_down(move |event, window, cx| {
                    if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() {
                        return;
                    }
                    if let Some(lower) = &lower {
                        window.prevent_default();
                        lower(window, cx);
                    }
                }))
            .observed()
            .child(edge)
            .child(
                el(&STYLES, "head")
                    .child(el(&STYLES, "title").element(self.title))
                    .when_some(self.actions, |head, actions| {
                        head.child(el(&STYLES, "actions").element(actions))
                    }),
            )
            .child(
                el(&STYLES, "body").children(
                    self.children
                        .into_iter()
                        .map(|child| El::new().element(child)),
                ),
            )
    }
}

/// What a drag of the drawer's edge holds: where the pointer went down, and the height then.
#[derive(Clone, Copy)]
struct Drag {
    y: gpui_kit::Pixels,
    height: f32,
}

/// The drawer's top edge, to drag it taller or shorter; ↑ ↓ move it a step.
struct HeightEdge {
    id: ElementId,
    value: f32,
    max: f32,
    on_change: Option<OnHeight>,
    label: SharedString,
}

impl HeightEdge {
    fn clamp(&self, height: f32) -> f32 {
        height.min(self.max.max(LEAST)).max(LEAST).round()
    }

    fn render_edge(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id.clone();
        let drag = window.use_keyed_state((id.clone(), "drag"), cx, |_, _| None::<Drag>);
        let focus = focus_handle(&id, window, cx).tab_stop(true);
        let forced = forced::take(Kind::new("div").role("separator"));
        let pointer = Pointer::read(&id, &focus, forced, window, cx);
        let (least, most) = (LEAST, self.max.max(LEAST));
        let value = self.clamp(self.value);
        let (max, on_change) = (self.max, self.on_change.clone());
        let clamp = move |height: f32| height.min(max.max(LEAST)).max(LEAST).round();

        let key = {
            let on_change = on_change.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let by = match event.keystroke.key.as_str() {
                    "up" => 24.,
                    "down" => -24.,
                    _ => return,
                };
                window.prevent_default();
                cx.stop_propagation();
                if let Some(on) = &on_change {
                    on(clamp(value + by), window, cx);
                }
            }
        };
        let down = {
            let drag = drag.clone();
            move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                drag.update(cx, |drag, _| {
                    *drag = Some(Drag {
                        y: event.position.y,
                        height: value,
                    })
                });
                window.refresh();
            }
        };
        // While it is dragged, the pointer anywhere moves it and letting go anywhere ends it, as under pointer capture.
        let follow = {
            let (moving, ending, on_change) = (drag.clone(), drag.clone(), on_change.clone());
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let (moving, on_change) = (moving.clone(), on_change.clone());
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let Some(from) = *moving.read(cx) else {
                            return;
                        };
                        if event.pressed_button != Some(MouseButton::Left) {
                            moving.update(cx, |drag, _| *drag = None);
                            return;
                        }
                        let to = clamp(from.height + f32::from(from.y - event.position.y));
                        if let Some(on) = &on_change {
                            on(to, window, cx);
                        }
                    });
                    let ending = ending.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                            ending.update(cx, |drag, _| *drag = None);
                        }
                    });
                },
            )
            .absolute()
            .size_full()
        };
        let mut host = div()
            .id(id.clone())
            .role(Role::Splitter)
            .aria_orientation(gpui_kit::accesskit::Orientation::Horizontal)
            .aria_label(self.label.clone())
            .track_focus(&focus)
            .on_key_down(key)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                down(event, window, cx)
            });
        host = Pointer::track(&id, host, window, cx);
        let dragging = drag.read(cx).is_some();
        // `aria-valuenow`, `-valuemin` and `-valuemax`, as attributes: Chromium's tree doesn't carry them for a
        // separator, so neither does this one's (`ResizeHandle`).
        let number = |value: f32| SharedString::from(format!("{value}"));
        el(&STYLES, "edge")
            .attr("aria-valuenow", number(value))
            .attr("aria-valuemin", number(least))
            .attr("aria-valuemax", number(most))
            .id(id)
            .pointer(pointer)
            .attr("data-dragging", dragging.to_string())
            .on(host)
            .observed()
            .element(follow)
    }
}

/// The X of an item, which opens the ask where closing stops something, and has the focus again as that goes.
#[derive(IntoElement)]
struct Dismiss {
    id: ElementId,
    name: SharedString,
    held: bool,
    focus: Option<FocusHandle>,
}

impl Presses for Dismiss {}

impl Opener for Dismiss {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.focus = Some(opening.focus);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for Dismiss {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: self.focus,
            expanded: Some(self.held),
            description: Some(self.name.clone()),
            ..Pressable::new(self.id.clone(), self.name.clone(), Default::default())
        }
        .build(window, cx);
        el(&STYLES, "close")
            .tag("button")
            .attr("title", self.name)
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|button| {
                button
                    .aria(Aria {
                        has_popup: Some(HasPopup::Dialog),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Close).size(10.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use gpui_kit::Modifiers;

    use super::*;
    use crate::offline::harness;

    fn run(id: &str, name: &str, phase: RunPhase) -> StatusItem {
        StatusItem::Run {
            id: id.into(),
            name: name.into(),
            phase,
            url: None,
            on: None,
            code: None,
        }
    }

    fn run_of(
        id: &str,
        name: &str,
        phase: RunPhase,
        url: Option<&str>,
        on: Option<&str>,
        code: Option<i32>,
    ) -> StatusItem {
        StatusItem::Run {
            id: id.into(),
            name: name.into(),
            phase,
            url: url.map(str::to_string),
            on: on.map(str::to_string),
            code,
        }
    }

    fn terminal(id: &str, name: &str, busy: Option<&str>, code: Option<i32>) -> StatusItem {
        StatusItem::Terminal {
            id: id.into(),
            name: name.into(),
            busy: busy.map(str::to_string),
            code,
        }
    }

    fn items() -> Vec<StatusItem> {
        vec![
            run_of(
                "ios",
                "iOS simulator",
                RunPhase::Failed,
                None,
                None,
                Some(1),
            ),
            run_of(
                "sb",
                "Storybook",
                RunPhase::Up,
                Some("http://localhost:6006/"),
                None,
                None,
            ),
            terminal("t1", "althar", None, None),
            terminal("t2", "althar 2", Some("bun"), None),
        ]
    }

    /// What the consumer hears.
    #[derive(Default)]
    struct Heard {
        pressed: Vec<String>,
        dismissed: Vec<String>,
        new_terminal: usize,
    }

    fn line(
        items: Vec<StatusItem>,
        chosen: Option<&str>,
        heard: &Rc<RefCell<Heard>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let (heard, chosen) = (heard.clone(), chosen.map(str::to_string));
        move |_, _| {
            let (pressed, dismissed, fresh) = (heard.clone(), heard.clone(), heard.clone());
            StatusLine::new("status", items.clone())
                .chosen(chosen.clone())
                .new_terminal_kbd("⌃`")
                .on_press(move |id, _, _| pressed.borrow_mut().pressed.push(id.into()))
                .on_dismiss(move |id, _, _| dismissed.borrow_mut().dismissed.push(id.into()))
                .on_new_terminal(move |_, _| fresh.borrow_mut().new_terminal += 1)
                .into_any_element()
        }
    }

    fn names(cx: &mut gpui_kit::VisualTestContext, role: Role) -> Vec<String> {
        harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == role)
            .filter_map(|n| n.node.label().map(str::to_string))
            .collect()
    }

    fn click(cx: &mut gpui_kit::VisualTestContext, name: &str) {
        let button = harness::node(cx, Role::Button, name);
        harness::click(harness::middle(&button), cx);
    }

    /// It says how each run stands and what runs in a terminal.
    #[test]
    fn says_how_each_run_stands_and_what_runs_in_a_terminal() {
        let (heard, mut app) = (Rc::default(), harness::app());
        let cx = harness::open(&mut app, line(items(), None, &heard));
        let pressing: Vec<String> = names(cx, Role::Button)
            .into_iter()
            .filter(|name| !name.starts_with("Close") && !name.starts_with("New"))
            .collect();
        assert_eq!(
            pressing,
            [
                "iOS simulator Exited 1",
                "Storybook localhost:6006",
                "althar",
                "althar 2 bun"
            ]
        );
        let listed = harness::nodes(cx)
            .iter()
            .filter(|n| n.node.role() == Role::ListItem)
            .count();
        assert_eq!(listed, 4);
    }

    /// A press raises the drawer on what is pressed, and the end opens a terminal.
    #[test]
    fn a_press_raises_the_drawer_and_the_end_opens_a_terminal() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let cx = harness::open(&mut app, line(items(), None, &heard));
        click(cx, "Storybook localhost:6006");
        assert_eq!(heard.borrow().pressed, ["sb"]);
        click(cx, "New terminal");
        assert_eq!(heard.borrow().new_terminal, 1);
    }

    /// A run that ended and an idle terminal close at once, by their X or Delete.
    #[test]
    fn closes_what_ended_and_an_idle_terminal_at_once() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let cx = harness::open(&mut app, line(items(), None, &heard));
        click(cx, "Close iOS simulator");
        assert_eq!(heard.borrow().dismissed, ["ios"]);
        // Pressed, so focused: Delete closes it, other keys leave it alone.
        click(cx, "althar");
        harness::keys("a", cx);
        assert_eq!(heard.borrow().dismissed, ["ios"]);
        harness::keys("delete", cx);
        assert_eq!(heard.borrow().dismissed, ["ios", "t1"]);
        assert!(names(cx, Role::Dialog).is_empty());
    }

    /// The ask left by Escape, the X that opened it has the focus: Enter asks again.
    #[test]
    fn the_ask_gives_the_focus_back_to_the_x() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let cx = harness::open(&mut app, line(items(), None, &heard));
        click(cx, "Close Storybook");
        for (key, asked) in [("escape", false), ("enter", true)] {
            harness::after(althar_tokens::ENTER, cx);
            harness::keys(key, cx);
            harness::after(althar_tokens::ENTER, cx);
            assert_eq!(!names(cx, Role::Dialog).is_empty(), asked, "{key}");
        }
    }

    /// It asks before closing stops something, and closes it only once told to.
    #[test]
    fn asks_before_closing_stops_something() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let cx = harness::open(&mut app, line(items(), None, &heard));
        click(cx, "Close Storybook");
        harness::after(althar_tokens::ENTER, cx);
        assert_eq!(names(cx, Role::Dialog), ["Stop Storybook?"]);
        let said = harness::texts(cx);
        assert!(
            said.join(" ")
                .contains("It’s still running. Closing it stops it."),
            "{said:?}"
        );
        click(cx, "Keep");
        harness::shut(cx);
        assert!(heard.borrow().dismissed.is_empty());
        assert!(names(cx, Role::Dialog).is_empty());

        click(cx, "Close althar 2");
        harness::after(althar_tokens::ENTER, cx);
        assert_eq!(names(cx, Role::Dialog), ["Close terminal"]);
        let said = harness::texts(cx);
        assert!(
            said.join(" ")
                .contains("bun is still running in it. Closing the terminal stops it."),
            "{said:?}"
        );
        click(cx, "Close terminal");
        assert_eq!(heard.borrow().dismissed, ["t2"]);
    }

    /// It asks first only where closing stops something.
    #[test]
    fn asks_first_only_where_closing_stops_something() {
        let asked: Vec<bool> = items().iter().map(asks_first).collect();
        assert_eq!(asked, [false, true, false, true]);
        assert!(asks_first(&run("x", "x", RunPhase::Starting)));
        assert!(!asks_first(&terminal("x", "x", Some("vim"), Some(130))));
    }

    /// It says each phase, and a failure with or without its exit code.
    #[test]
    fn says_each_phase_and_a_failure_with_or_without_its_code() {
        let said = |item: StatusItem| {
            let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
            let cx = harness::open(&mut app, line(vec![item], None, &heard));
            names(cx, Role::Button).first().cloned().unwrap_or_default()
        };
        assert_eq!(said(run("a", "A", RunPhase::Starting)), "A Starting…");
        assert_eq!(said(run("a", "A", RunPhase::Finished)), "A Finished");
        assert_eq!(said(run("a", "A", RunPhase::Stopped)), "A Stopped");
        assert_eq!(said(run("a", "A", RunPhase::Failed)), "A Failed");
        assert_eq!(said(run("a", "A", RunPhase::Up)), "A");
        assert_eq!(said(terminal("t", "T", None, Some(2))), "T Exited 2");
    }

    /// An item on a worker says where it runs in place of an address.
    #[test]
    fn a_run_on_a_worker_says_where() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let item = run_of(
            "web",
            "bun run dev",
            RunPhase::Up,
            Some("althar-preview://proc_1.proj_1/"),
            Some("Linux worker 3f9a2c"),
            None,
        );
        let cx = harness::open(&mut app, line(vec![item], None, &heard));
        assert!(
            names(cx, Role::Button)
                .iter()
                .any(|name| name == "bun run dev on Linux worker 3f9a2c")
        );
    }

    /// The address as it reads at a glance.
    #[test]
    fn the_address_reads_at_a_glance() {
        assert_eq!(address_of("http://localhost:6006/"), "localhost:6006");
        assert_eq!(address_of("https://example.com/a/"), "example.com/a");
    }

    /// Nothing runs: the way to start a terminal is in words.
    #[test]
    fn with_nothing_running_the_way_in_is_in_words() {
        let (heard, mut app) = (Rc::<RefCell<Heard>>::default(), harness::app());
        let cx = harness::open(&mut app, line(Vec::new(), None, &heard));
        assert!(harness::texts(cx).iter().any(|t| t == "New terminal"));
        click(cx, "New terminal ⌃`");
        assert_eq!(heard.borrow().new_terminal, 1);
    }

    fn drawer(
        height: f32,
        max: f32,
        heights: &Rc<RefCell<Vec<f32>>>,
        lowered: &Rc<Cell<usize>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let (heights, lowered) = (heights.clone(), lowered.clone());
        move |_, _| {
            let (heights, lowered) = (heights.clone(), lowered.clone());
            div()
                .relative()
                .w(gpui_kit::px(900.))
                .h(gpui_kit::px(700.))
                .flex()
                .flex_col()
                .justify_end()
                // The status line's bar, which the drawer rises from (`bottom: calc(100% + 6px)`).
                .child(
                    div().relative().h(gpui_kit::px(28.)).child(
                        StatusDrawer::new("drawer", "Drawer", "Storybook", height, max)
                            .on_height(move |to, _, _| heights.borrow_mut().push(to))
                            .on_lower(move |_, _| lowered.set(lowered.get() + 1))
                            .child(div().child("output")),
                    ),
                )
                .into_any_element()
        }
    }

    /// It keeps its height between the least and the most.
    #[test]
    fn keeps_its_height_between_the_least_and_the_most() {
        assert_eq!(shown_height(50., 400.), 160.);
        assert_eq!(shown_height(900., 300.), 300.);
        assert_eq!(shown_height(300., 600.), 300.);
        let (heights, lowered, mut app) = (Rc::default(), Rc::default(), harness::app());
        let cx = harness::open(&mut app, drawer(50., 400., &heights, &lowered));
        let region = harness::node(cx, Role::Region, "Drawer");
        assert_eq!(f32::from(region.bounds.size.height), 160.);
        assert!(harness::texts(cx).iter().any(|t| t == "Storybook"));
    }

    /// It lowers on Escape, and leaves other keys alone; its edge moves a step by the arrows.
    #[test]
    fn lowers_on_escape_and_its_edge_moves_by_the_arrows() {
        let (heights, lowered, mut app) = (Rc::default(), Rc::default(), harness::app());
        let cx = harness::open(&mut app, drawer(300., 600., &heights, &lowered));
        let edge = harness::node(cx, Role::Splitter, "Drawer");
        assert_eq!(
            f32::from(harness::node(cx, Role::Region, "Drawer").bounds.size.height),
            300.
        );
        // A press on the edge focuses it; it is the drawer's, so its keys are heard there.
        cx.simulate_mouse_down(
            harness::middle(&edge),
            gpui_kit::MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_up(
            harness::middle(&edge),
            gpui_kit::MouseButton::Left,
            Modifiers::none(),
        );
        harness::frame(cx);
        harness::keys("enter", cx);
        assert!(heights.borrow().is_empty());
        harness::keys("up", cx);
        harness::keys("down", cx);
        assert_eq!(*heights.borrow(), [324., 276.]);
        harness::keys("a", cx);
        assert_eq!(lowered.get(), 0);
        harness::keys("escape", cx);
        assert_eq!(lowered.get(), 1);
    }

    /// A drag of the edge moves it by how far the pointer went, up taller, and ends where the button goes up.
    #[test]
    fn a_drag_of_the_edge_moves_it() {
        let (heights, lowered, mut app) = (Rc::default(), Rc::default(), harness::app());
        let cx = harness::open(&mut app, drawer(300., 600., &heights, &lowered));
        let edge = harness::node(cx, Role::Splitter, "Drawer");
        let from = harness::middle(&edge);
        // A move before any press is nothing.
        cx.simulate_mouse_move(from, None, Modifiers::none());
        harness::frame(cx);
        assert!(heights.borrow().is_empty());
        cx.simulate_mouse_down(from, gpui_kit::MouseButton::Left, Modifiers::none());
        harness::frame(cx);
        cx.simulate_mouse_move(
            gpui_kit::point(from.x, from.y - gpui_kit::px(50.)),
            Some(gpui_kit::MouseButton::Left),
            Modifiers::none(),
        );
        harness::frame(cx);
        assert_eq!(heights.borrow().last(), Some(&350.));
        cx.simulate_mouse_up(
            gpui_kit::point(from.x, from.y - gpui_kit::px(50.)),
            gpui_kit::MouseButton::Left,
            Modifiers::none(),
        );
        harness::frame(cx);
        let made = heights.borrow().len();
        cx.simulate_mouse_move(
            gpui_kit::point(from.x, from.y - gpui_kit::px(100.)),
            Some(gpui_kit::MouseButton::Left),
            Modifiers::none(),
        );
        harness::frame(cx);
        assert_eq!(heights.borrow().len(), made);
    }
}
