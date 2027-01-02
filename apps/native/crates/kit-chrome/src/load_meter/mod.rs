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
pub use std::rc::Rc;

use gpui_kit::{
    App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use althar_kit::{
    aria::{Aria, AriaExt},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::device::device,
    observe::Observe,
    primitives::{Align, InitialFocus, OpenWith, Opening, Placement, Popover, Pressable},
};

pub use load::{
    LoadAgents, LoadGlance, LoadPoint, LoadRow, LoadWorker, STEPS, WorkerState, held_steps,
    percent, strained,
};
pub use load_peek::{LoadPeek, LoadPeekProps, OnId, OnPress, level, standing_of};

static STYLES: Module = Module::new("chrome/LoadMeter/LoadMeter.module.css");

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
        }
    }

    /// `<Gauge>`'s tree: its name, and five steps lit as `lit` and `ours` say. The steps ease their `background` as
    /// the module says (`.steps i`, each 35ms after the one before, deeper on a pressed or open `.button`), which the
    /// engine does for an element with an id; the pointer's and `aria-expanded`'s part is the button's, which this
    /// stands under.
    fn tree(self) -> El {
        let steps = steps_of(self.lit, self.ours)
            .into_iter()
            .enumerate()
            .map(|(i, step)| {
                let tick = El::new()
                    .tag("i")
                    .id((self.id.clone(), SharedString::from(i.to_string())));
                match step {
                    Some(Lit::Ours) => tick.attr("data-lit", "ours"),
                    Some(Lit::Rest) => tick.attr("data-lit", "rest"),
                    None => tick,
                }
            });
        // `flex: none` on each part: a meter in a bar never gives up its width, as it was made before the module's.
        el(&STYLES, "gauge")
            .tag("span")
            .style("flex-shrink", "0")
            .when(self.full, |gauge| gauge.class(&STYLES, "full"))
            .child(el(&STYLES, "name").tag("span").text(self.name))
            .child(
                el(&STYLES, "steps")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .children(steps),
            )
    }
}

impl RenderOnce for Gauge {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.tree()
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
    /// `<button className={s.button}>`: the fill, the press's give and the ring are the module's, from the pointer
    /// and `aria-expanded` it follows.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.opening.focus.clone()),
            expanded: self.opening.expanded,
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        let has_popup = self.opening.popup;
        let mut button = el(&STYLES, "button")
            .tag("button")
            .style("flex-shrink", "0")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(Aria {
                    has_popup,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            });
        if let Some(expanded) = self.opening.expanded {
            button = button.attr("aria-expanded", if expanded { "true" } else { "false" });
        }
        button.children(self.gauges.into_iter().map(Gauge::tree))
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
    on_open_change: Option<crate::OnBool>,
    machine: Option<SharedString>,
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
            machine: None,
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

    /// The computer it reads, by its name, where that isn't this one.
    pub fn machine(mut self, name: impl Into<SharedString>) -> LoadMeter {
        self.machine = Some(name.into());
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
    on_change: Option<crate::OnBool>,
    window: &mut Window,
    cx: &mut App,
) -> (bool, crate::OnBool) {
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
        .machine(self.machine.clone())
        .on_worker_rc(closing(self.on_worker))
        .on_open_rc(closing(self.on_open))
        .on_hide_rc(self.on_hide);

        let popover = Popover::new(
            (id.clone(), "popover"),
            trigger,
            t.peek(self.machine.as_deref().unwrap_or(device().This)),
        )
        .placement(Placement::Below)
        .align(Align::End)
        .width(300.)
        .padded(false)
        .initial_focus(InitialFocus::Panel)
        .open(shown)
        .on_open_change(move |open, window, cx| set(open, window, cx))
        .child(peek);
        el(&STYLES, "meter")
            .tag("span")
            .style("flex-shrink", "0")
            .refine(&self.style)
            .element(popover)
    }
}

#[cfg(test)]
mod tests;
