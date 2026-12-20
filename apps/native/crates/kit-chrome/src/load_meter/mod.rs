//! `chrome/LoadMeter`: how hard this computer works, in the window's bar. CPU and memory as two short meters of five
//! steps, Althar's work's part of each lit in cobalt, the rest in ink. A step lights only once the load is well past it
//! and goes out only once it is well under, so the bar holds still through the small changes a figure would twitch at.
//! A full CPU draws its meter in full ink; so does memory macOS is short of, since the steps can't say it. A click
//! opens the peek ([`LoadPeek`]), which closes as one of its rows opens its work.
//!
//! Motion, as `LoadMeter.module.css` has it: the button's fill eases over `--fast` under the pointer and while it's
//! open, and it gives to `--scale-press` while held; a step that lights or goes out eases over `--enter`, each 35ms
//! after the one before, so a change reads as a sweep; on a pressed or open button the unlit steps deepen all at once
//! over `--fast`. With less motion every change is at once.

pub mod load;
pub mod load_peek;
pub mod peek_rows;

use std::{rc::Rc, time::Duration};

use althar_tokens as tokens;
use gpui_kit::{
    App, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, Refineable, RenderOnce,
    Role, SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window,
    base::{Interpolate, Transition, transition},
    div,
    prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt},
    control::{FOCUS_OFFSET, Pointer, eased, focus_ring},
    fonts::Family,
    forced::{self, Forced, Kind},
    foundations::device::device,
    motion::{press_scale, scaled},
    observe::Observe,
    primitives::{Align, InitialFocus, OpenWith, Opening, Placement, Popover},
    text::{Line, Tracking, Type, Typed},
    theme::colour,
};

pub use load::{
    LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadWorker, STEPS, WorkerState, held_steps,
    percent, strained,
};
pub use load_peek::{LoadPeek, LoadPeekProps, OnId, OnPress, level, standing_of};
pub use peek_rows::{Agents, Figure, LoadReadings, SplitBar, Trace, tabular};

/// A colour as CSS eases one: in sRGB, premultiplied by its alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Premultiplied([f32; 4]);

impl From<Hsla> for Premultiplied {
    fn from(colour: Hsla) -> Premultiplied {
        let gpui_kit::Rgba { r, g, b, a } = colour.to_rgb();
        Premultiplied([r * a, g * a, b * a, a])
    }
}

impl From<Premultiplied> for Hsla {
    fn from(Premultiplied([r, g, b, a]): Premultiplied) -> Hsla {
        if a == 0. {
            return gpui_kit::transparent_black();
        }
        gpui_kit::Rgba {
            r: r / a,
            g: g / a,
            b: b / a,
            a,
        }
        .into()
    }
}

impl Interpolate for Premultiplied {
    fn interpolate(&self, target: &Premultiplied, progress: f32) -> Premultiplied {
        let mut mixed = self.0;
        for (channel, to) in mixed.iter_mut().zip(target.0) {
            *channel += (to - *channel) * progress;
        }
        Premultiplied(mixed)
    }
}

/// `target`, eased to over `duration` on `easing` after `delay`, as `transition: background <duration> <easing>
/// <delay>` eases a colour; at once the first time, and always with less motion.
pub fn eased_after(
    id: impl Into<ElementId>,
    target: Hsla,
    duration: Duration,
    easing: tokens::Easing,
    delay: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let policy = Transition::new(duration)
        .delay(delay)
        .ease(move |progress| easing.sample(progress));
    transition(
        (id.into(), "eased-after"),
        Premultiplied::from(target),
        policy,
        window,
        cx,
    )
    .into()
}

/// `.name`: `font: 500 9.5px/1 var(--font-label)`, spaced 0.06em.
const NAME: Type = Type::new(500., 9.5, Line::Times(1.), Family::Mono);

/// How many of a meter's steps are lit, and whose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lit {
    /// Althar's work's part: cobalt.
    Ours,
    /// The rest of the computer: ink.
    Rest,
}

/// Each step of a meter, lit as `lit` and `ours` say: Althar's part first, then the rest.
pub fn steps_of(lit: u32, ours: u32) -> [Option<Lit>; STEPS as usize] {
    std::array::from_fn(|i| {
        let i = i as u32;
        if i < ours.min(lit) {
            Some(Lit::Ours)
        } else if i < lit {
            Some(Lit::Rest)
        } else {
            None
        }
    })
}

/// One meter: its short name and five steps, Althar's part lit in cobalt, the rest in ink; in full ink when `full`. The
/// plan gauge draws with it too.
#[derive(IntoElement)]
pub struct Gauge {
    id: ElementId,
    name: SharedString,
    lit: u32,
    ours: u32,
    full: bool,
    /// On a pressed or open button's darker fill: its name a step darker, its unlit steps a shade deeper.
    deep: bool,
}

impl Gauge {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        lit: u32,
        ours: u32,
        full: bool,
    ) -> Gauge {
        Gauge {
            id: id.into(),
            name: name.into(),
            lit,
            ours,
            full,
            deep: false,
        }
    }

    /// On the button's darker fill, while it is pressed or open.
    pub fn deep(mut self, deep: bool) -> Gauge {
        self.deep = deep;
        self
    }
}

impl RenderOnce for Gauge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let steps = steps_of(self.lit, self.ours);
        let mut row = div().flex().gap(px(2.));
        for (i, step) in steps.into_iter().enumerate() {
            let (target, policy) = match step {
                Some(Lit::Ours) => (theme.live, None),
                Some(Lit::Rest) if self.full => (theme.ink_fill, None),
                Some(Lit::Rest) => (theme.t_3, None),
                // `.button:active .steps i:not([data-lit])`: all at once with the press, over `--fast`.
                None if self.deep => (theme.n_5, Some((tokens::FAST, tokens::EASE))),
                None => (theme.track, None),
            };
            let (duration, easing, delay) = match policy {
                Some((duration, easing)) => (duration, easing, Duration::ZERO),
                // `.steps i { transition: background var(--enter) var(--ease-out) }`, 35ms after the one before.
                None => (
                    tokens::ENTER,
                    tokens::EASE_OUT,
                    Duration::from_millis(35 * i as u64),
                ),
            };
            let background = eased_after(
                (self.id.clone(), SharedString::from(i.to_string())),
                colour(target),
                duration,
                easing,
                delay,
                window,
                cx,
            );
            row = row.child(
                div()
                    .flex_none()
                    .w(px(4.))
                    .h(px(9.))
                    .rounded(px(1.))
                    .bg(background),
            );
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .child(
                div()
                    .type_style(NAME)
                    .tracking(Tracking::Em(0.06))
                    .text_color(colour(if self.deep { theme.t_2 } else { theme.t_3 }))
                    .child(self.name),
            )
            .child(row)
    }
}

/// One of the bar's meter buttons (`.button`): its fill eased under the pointer and while open, given to
/// `--scale-press` while held, its ring for the keyboard. What it opens says it's open, and has its focus.
#[derive(IntoElement)]
pub struct MeterButton {
    id: ElementId,
    label: SharedString,
    opening: Opening,
    forced: Forced,
    gauges: Vec<Gauge>,
}

impl MeterButton {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        opening: Opening,
        forced: Forced,
        gauges: Vec<Gauge>,
    ) -> MeterButton {
        MeterButton {
            id: id.into(),
            label: label.into(),
            opening,
            forced,
            gauges,
        }
    }
}

impl RenderOnce for MeterButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let id = self.id;
        let focus = self.opening.focus.clone();
        let pointer = Pointer::read(&id, &focus, self.forced, window, cx);
        let open = self.opening.expanded.unwrap_or(false);
        let deep = pointer.held || open;
        let target = if deep {
            colour(theme.line_2)
        } else if pointer.hovered {
            colour(theme.line)
        } else {
            colour(tokens::Rgba::TRANSPARENT)
        };
        let background = eased((id.clone(), "background"), target, window, cx);
        let scale = press_scale(id.clone(), pointer.held, window, cx);
        let mut root = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(self.label)
            .cursor_pointer()
            .track_focus(&focus)
            .when_some(self.opening.expanded, |root, expanded| {
                root.aria_expanded(expanded)
            });
        root = Pointer::track(&id, root, window, cx);
        let button = root
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(26.))
            .px(px(7.))
            .rounded(px(tokens::R))
            .bg(background)
            .children(self.gauges.into_iter().map(|gauge| gauge.deep(deep)))
            .when(pointer.focus_visible, |button| {
                button.child(focus_ring(tokens::R, FOCUS_OFFSET, cx))
            })
            .aria(Aria {
                has_popup: self.opening.popup,
                ..Aria::default()
            })
            .observe();
        scaled(button, scale)
    }
}

/// What a story's JSON gives the meter, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadMeterProps {
    pub load: LoadGlance,
    /// This computer's agents, as the peek shows them beside CPU and memory.
    #[serde(default)]
    pub agents: Option<LoadAgents>,
    /// The workspace's workers, as the peek lists them under its readings.
    #[serde(default)]
    pub workers: Option<Vec<LoadWorker>>,
    /// How many readings the peek's trace has room for.
    #[serde(default)]
    pub slots: Option<usize>,
    #[serde(default)]
    pub heading_level: Option<u8>,
    /// Whether the peek is open, when the consumer holds it.
    #[serde(default)]
    pub open: Option<bool>,
    #[serde(default)]
    pub default_open: bool,
}

/// The steps each meter lights, held from one frame to the next.
#[derive(Clone, Copy, Default)]
struct Held {
    cpu: Option<u32>,
    work: Option<u32>,
    memory: Option<u32>,
    work_memory: Option<u32>,
}

/// How hard this computer works, in the bar: `LoadMeter::new("load", load)`.
#[derive(IntoElement)]
pub struct LoadMeter {
    id: ElementId,
    props: LoadMeterProps,
    on_worker: Option<OnId>,
    on_open: Option<OnId>,
    on_hide: Option<OnPress>,
    on_open_change: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    /// What the gallery forces on its button, taken as it is made.
    forced: Forced,
    style: StyleRefinement,
}

impl LoadMeter {
    pub fn new(id: impl Into<ElementId>, load: LoadGlance) -> LoadMeter {
        LoadMeter::from_props(
            id,
            LoadMeterProps {
                load,
                agents: None,
                workers: None,
                slots: None,
                heading_level: None,
                open: None,
                default_open: false,
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: LoadMeterProps) -> LoadMeter {
        LoadMeter {
            id: id.into(),
            props,
            on_worker: None,
            on_open: None,
            on_hide: None,
            on_open_change: None,
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    pub fn agents(mut self, agents: Option<LoadAgents>) -> LoadMeter {
        self.props.agents = agents;
        self
    }

    pub fn workers(mut self, workers: Option<Vec<LoadWorker>>) -> LoadMeter {
        self.props.workers = workers;
        self
    }

    pub fn slots(mut self, slots: usize) -> LoadMeter {
        self.props.slots = Some(slots);
        self
    }

    pub fn heading_level(mut self, rank: u8) -> LoadMeter {
        self.props.heading_level = Some(rank);
        self
    }

    /// Open as the consumer says, from now on.
    pub fn open(mut self, open: bool) -> LoadMeter {
        self.props.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: bool) -> LoadMeter {
        self.props.default_open = open;
        self
    }

    /// Opens a worker from its row in the peek, by its id.
    pub fn on_worker(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadMeter {
        self.on_worker = Some(Rc::new(on));
        self
    }

    /// Opens a piece of work from its row in the peek, by its id. Without it, the rows say, but aren't ways in.
    pub fn on_open(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadMeter {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Takes the meter out of the bar, from the peek. Without it, the peek has no switch.
    pub fn on_hide(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LoadMeter {
        self.on_hide = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> LoadMeter {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl Styled for LoadMeter {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Whether an overlay is open, where its consumer doesn't hold it (`useControlled`), kept under `id`; and the change
/// that sets it, told to the consumer.
pub(crate) fn controlled(
    id: &ElementId,
    open: Option<bool>,
    default_open: bool,
    on_change: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    window: &mut Window,
    cx: &mut App,
) -> (bool, Rc<dyn Fn(bool, &mut Window, &mut App)>) {
    let own = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| default_open);
    let shown = open.unwrap_or(*own.read(cx));
    let held = open.is_some();
    let set = Rc::new(move |next: bool, window: &mut Window, cx: &mut App| {
        if !held && *own.read(cx) != next {
            own.update(cx, |own, _| *own = next);
            window.refresh();
        }
        if let Some(on) = &on_change {
            on(next, window, cx);
        }
    });
    (shown, set)
}

impl RenderOnce for LoadMeter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let words = &althar_words::words().kit.chrome;
        let id = self.id;
        let props = self.props;
        let load = props.load;
        let (shown, set) = controlled(
            &id,
            props.open,
            props.default_open,
            self.on_open_change.clone(),
            window,
            cx,
        );

        // `useSteps`: each meter's steps, held still near the edge of a step from one frame to the next.
        let kept = window.use_keyed_state((id.clone(), "steps"), cx, |_, _| Held::default());
        let was = *kept.read(cx);
        let now = Held {
            cpu: Some(held_steps(load.cpu, STEPS, was.cpu)),
            work: Some(held_steps(load.work.unwrap_or(0.), STEPS, was.work)),
            memory: Some(held_steps(load.memory, STEPS, was.memory)),
            work_memory: Some(held_steps(
                load.work_memory.unwrap_or(0.),
                STEPS,
                was.work_memory,
            )),
        };
        if (now.cpu, now.work, now.memory, now.work_memory)
            != (was.cpu, was.work, was.memory, was.work_memory)
        {
            kept.update(cx, |kept, _| *kept = now);
        }
        let (cpu, work, memory, work_memory) = (
            now.cpu.unwrap_or(0),
            now.work.unwrap_or(0),
            now.memory.unwrap_or(0),
            now.work_memory.unwrap_or(0),
        );

        let t = &words.load_meter;
        let label: SharedString = t
            .label(
                f64::from(percent(load.cpu)),
                f64::from(percent(load.memory)),
            )
            .into();
        let gauges = vec![
            Gauge::new((id.clone(), "cpu"), t.cpu_short, cpu, work, cpu == STEPS),
            Gauge::new(
                (id.clone(), "memory"),
                t.memory_short,
                memory,
                work_memory,
                strained(load.pressure),
            ),
        ];
        let (button_id, forced) = ((id.clone(), "button"), self.forced);
        let trigger = OpenWith(Box::new(move |opening| {
            (
                MeterButton::new(button_id, label, opening, forced, gauges).into_any_element(),
                true,
            )
        }));

        // A row that opens its work closes the peek first.
        let closing = |on: Option<OnId>| {
            on.map(|on| {
                let set = set.clone();
                Rc::new(move |row: &str, window: &mut Window, cx: &mut App| {
                    set(false, window, cx);
                    on(row, window, cx);
                }) as OnId
            })
        };
        let peek = LoadPeek::from_props(
            (id.clone(), "peek"),
            LoadPeekProps {
                load: load.clone(),
                agents: props.agents,
                workers: props.workers,
                slots: props.slots,
                heading_level: props.heading_level,
            },
        )
        .on_worker_rc(closing(self.on_worker))
        .on_open_rc(closing(self.on_open))
        .on_hide_rc(self.on_hide);

        let popover = Popover::new((id.clone(), "popover"), trigger, t.peek(device().This))
            .placement(Placement::Below)
            .align(Align::End)
            .width(300.)
            .padded(false)
            .initial_focus(InitialFocus::Panel)
            .open(shown)
            .on_open_change(move |open, window, cx| set(open, window, cx))
            .child(peek);
        let mut meter = div().flex().flex_none().items_center().child(popover);
        meter.style().refine(&self.style);
        meter
    }
}

#[cfg(test)]
mod tests;
