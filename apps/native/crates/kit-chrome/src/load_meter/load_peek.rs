//! `chrome/LoadMeter/LoadPeek`: what the load meter opens to, how hard this computer works at more length. Up to the
//! last two minutes of CPU as a line, with Althar's work's part under it; CPU and memory as figures, each with
//! Althar's part, and swap under memory where the computer has any; its agents beside them; the workspace's workers,
//! where it has any, each where it stands; each piece of Althar's work here, most first, and what the rest of the
//! computer's apps use; and a switch that takes the meter out of the bar. Cobalt is always Althar's work; the rest is
//! ink.
//!
//! The web's `title` on a worker's meters and its standing (the full figure, why it isn't ready) is the browser's own
//! tooltip, which GPUI doesn't draw: the meter's figure is its accessible name all the same.

use std::rc::Rc;

use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Refineable, RenderOnce, Role, SharedString, StatefulInteractiveElement, StyleRefinement,
    Styled, Window, div, prelude::FluentBuilder as _, px, relative,
};
use serde::Deserialize;

use althar_kit::{
    ActiveTheme,
    control::{FOCUS_OFFSET, eased, focus_ring},
    fonts::Family,
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, device::device},
    observe::Observe,
    primitives::{Heading, HeadingLevel, Pressable, Switch},
    text::{Case, Line, Tracking, Type, Typed},
    theme::colour,
};

use super::{
    load::{LoadAgents, LoadGlance, LoadRow, LoadWorker, WorkerState, percent},
    peek_rows::{LoadReadings, TITLE_WEIGHT, tabular},
};

/// A handler given a row's id: a piece of work, or a worker.
pub type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
/// A handler given nothing.
pub type OnPress = Rc<dyn Fn(&mut Window, &mut App)>;

/// A heading's rank as a story gives it, 1 to 6.
pub fn level(rank: u8) -> HeadingLevel {
    match rank {
        0 | 1 => HeadingLevel::H1,
        2 => HeadingLevel::H2,
        3 => HeadingLevel::H3,
        4 => HeadingLevel::H4,
        5 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

/// What a story's JSON gives the peek, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadPeekProps {
    pub load: LoadGlance,
    /// Its agents, as they stand; without them, CPU and memory alone.
    #[serde(default)]
    pub agents: Option<LoadAgents>,
    /// The workspace's workers, each where it stands; none listed where it has none.
    #[serde(default)]
    pub workers: Option<Vec<LoadWorker>>,
    /// How many readings the trace has room for; it fills from the right, at now. As many as there are, unless given.
    #[serde(default)]
    pub slots: Option<usize>,
    #[serde(default)]
    pub heading_level: Option<u8>,
}

/// `.eyebrow`: `font: 500 10.5px/1 var(--font-label)`, spaced and in capitals, quiet.
const EYEBROW: Type = Type::new(500., 10.5, Line::Times(1.), Family::Mono);

/// How hard this computer works, at length: `LoadPeek::new("peek", load)`.
#[derive(IntoElement)]
pub struct LoadPeek {
    id: ElementId,
    props: LoadPeekProps,
    on_open: Option<OnId>,
    on_worker: Option<OnId>,
    on_hide: Option<OnPress>,
    /// Each row's button made while a `States` cell forces its parts, taken as it is made.
    style: StyleRefinement,
}

impl LoadPeek {
    pub fn new(id: impl Into<ElementId>, load: LoadGlance) -> LoadPeek {
        LoadPeek::from_props(
            id,
            LoadPeekProps {
                load,
                agents: None,
                workers: None,
                slots: None,
                heading_level: None,
            },
        )
    }

    pub fn from_props(id: impl Into<ElementId>, props: LoadPeekProps) -> LoadPeek {
        LoadPeek {
            id: id.into(),
            props,
            on_open: None,
            on_worker: None,
            on_hide: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn agents(mut self, agents: Option<LoadAgents>) -> LoadPeek {
        self.props.agents = agents;
        self
    }

    pub fn workers(mut self, workers: Option<Vec<LoadWorker>>) -> LoadPeek {
        self.props.workers = workers;
        self
    }

    pub fn slots(mut self, slots: Option<usize>) -> LoadPeek {
        self.props.slots = slots;
        self
    }

    pub fn heading_level(mut self, rank: u8) -> LoadPeek {
        self.props.heading_level = Some(rank);
        self
    }

    /// Opens a piece of work from its row, by its id. Without it, the rows say, but aren't ways in.
    pub fn on_open(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_open = Some(Rc::new(on));
        self
    }

    pub(crate) fn on_open_rc(mut self, on: Option<OnId>) -> LoadPeek {
        self.on_open = on;
        self
    }

    /// Opens a worker from its row, by its id, where it is in Settings. Without it, the rows say, but aren't ways in.
    pub fn on_worker(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_worker = Some(Rc::new(on));
        self
    }

    pub(crate) fn on_worker_rc(mut self, on: Option<OnId>) -> LoadPeek {
        self.on_worker = on;
        self
    }

    /// Takes the meter out of the bar. Without it, there is no switch.
    pub fn on_hide(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> LoadPeek {
        self.on_hide = Some(Rc::new(on));
        self
    }

    pub(crate) fn on_hide_rc(mut self, on: Option<OnPress>) -> LoadPeek {
        self.on_hide = on;
        self
    }
}

impl Styled for LoadPeek {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Where a worker stands, in a few words at its row's end: offline and since when, full, free, or its agents of its
/// number; with an update waiting, in place of Free, else beside where it stands.
pub fn standing_of(worker: &LoadWorker) -> String {
    let t = &althar_words::words().kit.chrome.load_peek;
    let standing = standing_now(worker);
    if worker.update_next != Some(true) {
        return standing;
    }
    if standing == t.worker_state.free {
        t.worker_update_next.to_string()
    } else {
        t.worker_standing_then(&standing, t.worker_update_next)
    }
}

fn standing_now(worker: &LoadWorker) -> String {
    let t = &althar_words::words().kit.chrome.load_peek;
    let state = &t.worker_state;
    let named = |state_: WorkerState| -> &'static str {
        match state_ {
            WorkerState::Working => state.working,
            WorkerState::Free => state.free,
            WorkerState::Unready => state.unready,
            WorkerState::Full => state.full,
            WorkerState::Offline => state.offline,
            WorkerState::Updating => state.updating,
        }
    };
    match worker.state {
        WorkerState::Offline => match &worker.away {
            Some(away) => t.worker_away(away),
            None => state.offline.to_string(),
        },
        WorkerState::Full | WorkerState::Updating | WorkerState::Unready => {
            named(worker.state).to_string()
        }
        _ => match worker.agents {
            None => named(worker.state).to_string(),
            Some(agents) if agents.running == 0 && worker.state == WorkerState::Free => {
                named(worker.state).to_string()
            }
            Some(agents) => t.worker_agents(f64::from(agents.running), f64::from(agents.at_once)),
        },
    }
}

/// A row's words as a screen reader reads its button: what it holds, in order.
fn row_name(row: &LoadRow) -> SharedString {
    let t = &althar_words::words().kit.chrome.load_peek;
    format!(
        "{} {} {} {}",
        row.title,
        meta_of(row),
        t.percent(f64::from(percent(row.cpu))),
        row.memory
    )
    .into()
}

fn meta_of(row: &LoadRow) -> String {
    let t = &althar_words::words().kit.chrome.load_peek;
    let processes = t.processes(f64::from(row.processes));
    [
        row.project.as_deref(),
        row.agent.as_deref(),
        Some(processes.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// The figures a worker's row says, as its name reads them: its meters' and where it stands.
fn worker_name(worker: &LoadWorker) -> SharedString {
    let t = &althar_words::words().kit.chrome.load_peek;
    let mut parts = vec![worker.name.clone()];
    if worker.state != WorkerState::Offline {
        if let Some(cpu) = worker.cpu {
            parts.push(t.worker_cpu(f64::from(percent(cpu))));
        }
        if let Some(memory) = worker.memory {
            parts.push(t.worker_memory(f64::from(percent(memory))));
        }
    }
    parts.push(standing_of(worker));
    parts.join(" ").into()
}

/// `.share`'s look: a row, `13px 1fr auto` with 8px between, 6px in, rounded.
fn shared<E: ParentElement + Styled>(part: E, content: Vec<AnyElement>) -> E {
    let mut part = part;
    part = part
        .relative()
        .flex()
        .items_start()
        .gap(px(8.))
        .w_full()
        .p(px(6.))
        .rounded(px(6.))
        .text_left();
    part.extend(content);
    part
}

/// A row: a button where it is a way in, its background eased under the pointer (`.way`), else words alone.
fn share(
    id: ElementId,
    name: SharedString,
    on: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    content: Vec<AnyElement>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(on) = on else {
        return shared(div(), content).into_any_element();
    };
    let theme = cx.theme().tokens;
    let forced = forced::take(Kind::new("button"));
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
        ..Pressable::new(id.clone(), name, forced)
    }
    .build(window, cx);
    let none = colour(tokens::Rgba::TRANSPARENT);
    let background = eased(
        (id, "background"),
        if pointer.hovered {
            colour(theme.hover_paper)
        } else {
            none
        },
        window,
        cx,
    );
    shared(root, content)
        .bg(background)
        .when(pointer.focus_visible, |button| {
            button.child(focus_ring(6., FOCUS_OFFSET, cx))
        })
        .observe()
        .into_any_element()
}

/// `.mark`: a row's mark, 13px, 2px down to sit on its title's line, quiet.
fn mark_slot(mark: Option<AnyElement>) -> AnyElement {
    div()
        .flex_none()
        .w(px(13.))
        .when_some(mark, |slot, mark| slot.child(mark))
        .into_any_element()
}

/// A piece of Althar's work: its mark, its title and where it runs, and its CPU over the memory it holds.
fn row_content(row: &LoadRow, cx: &App) -> Vec<AnyElement> {
    let t = &althar_words::words().kit.chrome.load_peek;
    let theme = cx.theme().tokens;
    let mark = row.mark.map(|brand| {
        BrandMark::new(brand)
            .size(13.)
            .mt(px(2.))
            .text_color(colour(theme.t_3))
            .into_any_element()
    });
    let cut = |part: gpui_kit::Div| part.overflow_hidden().text_ellipsis().whitespace_nowrap();
    vec![
        mark_slot(mark),
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(1.))
            .min_w(px(0.))
            .child(
                cut(div()
                    .text_size(px(12.5))
                    .font_weight(TITLE_WEIGHT)
                    .text_color(colour(theme.t_1)))
                .child(row.title.clone()),
            )
            .child(cut(div().text_size(px(11.)).text_color(colour(theme.t_3))).child(meta_of(row)))
            .into_any_element(),
        div()
            .flex_none()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(1.))
            .child(
                tabular(
                    div()
                        .text_size(px(12.))
                        .text_color(colour(theme.t_1))
                        .whitespace_nowrap(),
                )
                .child(t.percent(f64::from(percent(row.cpu)))),
            )
            .child(
                tabular(
                    div()
                        .text_size(px(11.))
                        .text_color(colour(theme.t_3))
                        .whitespace_nowrap(),
                )
                .child(row.memory.clone()),
            )
            .into_any_element(),
    ]
}

/// A small meter, its share filled: a worker's CPU or memory, its number in its name.
fn meter(id: ElementId, name: String, short: &'static str, share: f32, cx: &App) -> AnyElement {
    let theme = cx.theme().tokens;
    let fill = if share >= 0.9 {
        theme.danger
    } else {
        theme.t_3
    };
    div()
        .id(id)
        .role(Role::Image)
        .aria_label(SharedString::from(name.clone()))
        .aria_description(SharedString::from(name))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(10.))
                .text_color(colour(theme.t_3))
                .child(short),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .w(px(28.))
                .h(px(4.))
                .rounded(px(99.))
                .bg(colour(theme.chip))
                .overflow_hidden()
                .child(
                    div()
                        .flex_none()
                        .h_full()
                        .w(relative(share.clamp(0., 1.)))
                        .rounded(px(99.))
                        .bg(colour(fill)),
                ),
        )
        .observe()
        .into_any_element()
}

/// A worker, on one line: its name, its CPU and memory where it reports them, and where it stands. Never one task
/// under it: it runs as many as its number.
fn worker_content(id: &ElementId, worker: &LoadWorker, cx: &App) -> Vec<AnyElement> {
    let t = &althar_words::words().kit.chrome.load_peek;
    let theme = cx.theme().tokens;
    let off = worker.state == WorkerState::Offline;
    let troubled = matches!(worker.state, WorkerState::Full | WorkerState::Unready);
    let standing_ink = if off {
        theme.t_3
    } else if troubled {
        theme.danger
    } else {
        theme.t_2
    };
    vec![
        div()
            .flex_none()
            .self_center()
            .w(px(13.))
            .child(
                Icon::new(IconName::Worker)
                    .size(13.)
                    .text_color(colour(theme.t_3)),
            )
            .into_any_element(),
        div()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .child(
                div()
                    .flex_initial()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(12.5))
                    .font_weight(TITLE_WEIGHT)
                    .text_color(colour(if off { theme.t_3 } else { theme.t_1 }))
                    .child(worker.name.clone()),
            )
            .into_any_element(),
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .when_some(worker.cpu.filter(|_| !off), |usage, cpu| {
                usage.child(meter(
                    (id.clone(), "cpu").into(),
                    t.worker_cpu(f64::from(percent(cpu))),
                    t.worker_cpu_short,
                    cpu,
                    cx,
                ))
            })
            .when_some(worker.memory.filter(|_| !off), |usage, memory| {
                usage.child(meter(
                    (id.clone(), "memory").into(),
                    t.worker_memory(f64::from(percent(memory))),
                    t.worker_memory_short,
                    memory,
                    cx,
                ))
            })
            .child(
                tabular(
                    div()
                        .min_w(px(34.))
                        .mt(px(1.))
                        .text_right()
                        .text_size(px(12.))
                        .whitespace_nowrap()
                        .text_color(colour(standing_ink)),
                )
                .child(standing_of(worker)),
            )
            .into_any_element(),
    ]
}

/// `.rows`: a section of rows reaching the peek's edges, under its eyebrow heading.
fn section(
    id: ElementId,
    level: HeadingLevel,
    heading: &str,
    end: Option<&str>,
    body: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme().tokens;
    let eyebrow = |part: gpui_kit::Div| {
        part.type_style(EYEBROW)
            .tracking(Tracking::Em(0.06))
            .text_color(colour(theme.t_3))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .mx(px(-6.))
        .child(
            eyebrow(div())
                .flex()
                .items_baseline()
                .justify_between()
                .px(px(6.))
                .child(
                    Heading::new((id.clone(), "heading"), level, Case::Upper.of(heading))
                        .m_0()
                        .text_size(px(10.5))
                        .font_weight(FontWeight(500.)),
                )
                .when_some(end, |head, end| {
                    head.child(div().child(Case::Upper.of(end)))
                }),
        )
        .children(body)
        .into_any_element()
}

/// `ul.list`: rows a pixel apart, each a list item.
fn list(id: ElementId, items: Vec<AnyElement>) -> AnyElement {
    div()
        .id(id.clone())
        .role(Role::List)
        .flex()
        .flex_col()
        .gap(px(1.))
        .children(items.into_iter().enumerate().map(|(i, item)| {
            div()
                .id((id.clone(), SharedString::from(i.to_string())))
                .role(Role::ListItem)
                .child(item)
                .observe()
                .into_any_element()
        }))
        .observe()
        .into_any_element()
}

impl RenderOnce for LoadPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &althar_words::words().kit.chrome.load_peek;
        let theme = cx.theme().tokens;
        let id = self.id;
        let props = self.props;
        let level = level(props.heading_level.unwrap_or(2));
        let machine = device().This;
        let load = props.load;
        let workers = props.workers.unwrap_or_default();

        let workers_section = (!workers.is_empty()).then(|| {
            let rows = workers
                .iter()
                .map(|worker| {
                    let row_id: ElementId =
                        (id.clone(), SharedString::from(worker.id.clone())).into();
                    let content = worker_content(&row_id, worker, cx);
                    let on = self.on_worker.clone().map(|on| {
                        let worker = worker.id.clone();
                        Rc::new(move |window: &mut Window, cx: &mut App| on(&worker, window, cx))
                            as Rc<dyn Fn(&mut Window, &mut App)>
                    });
                    share(row_id, worker_name(worker), on, content, window, cx)
                })
                .collect();
            section(
                (id.clone(), "workers").into(),
                level.below(),
                t.workers,
                None,
                vec![list((id.clone(), "worker-list").into(), rows)],
                cx,
            )
        });

        let rows_section = load.rows.as_ref().map(|rows| {
            let body = if rows.is_empty() {
                div()
                    .px(px(6.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(colour(theme.t_3))
                    .child(t.nothing_runs)
                    .into_any_element()
            } else {
                let items = rows
                    .iter()
                    .map(|row| {
                        let row_id: ElementId =
                            (id.clone(), SharedString::from(row.id.clone())).into();
                        let on = self
                            .on_open
                            .clone()
                            .filter(|_| row.opens != Some(false))
                            .map(|on| {
                                let row = row.id.clone();
                                Rc::new(move |window: &mut Window, cx: &mut App| {
                                    on(&row, window, cx)
                                })
                                    as Rc<dyn Fn(&mut Window, &mut App)>
                            });
                        share(row_id, row_name(row), on, row_content(row, cx), window, cx)
                    })
                    .collect();
                list((id.clone(), "rows-list").into(), items)
            };
            let other = div()
                .flex()
                .justify_between()
                .px(px(6.))
                .pt(px(6.))
                .border_t_1()
                .border_color(colour(theme.line))
                .text_size(px(12.))
                .text_color(colour(theme.t_3))
                .child(t.other_apps)
                .child(
                    tabular(div().whitespace_nowrap())
                        .child(t.percent(f64::from(percent(load.cpu - load.work.unwrap_or(0.))))),
                );
            let heading = if workers.is_empty() {
                t.running.to_string()
            } else {
                t.running_on(machine)
            };
            section(
                (id.clone(), "running").into(),
                level.below(),
                &heading,
                Some(t.cpu),
                vec![body, other.into_any_element()],
                cx,
            )
        });

        let foot = self.on_hide.map(|on_hide| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .mt(px(-4.))
                .pt(px(10.))
                .pb(px(8.))
                .border_t_1()
                .border_color(colour(theme.line))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(colour(theme.t_1))
                                .child(t.show),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(colour(theme.t_3))
                                .child(t.show_note),
                        ),
                )
                .child(
                    Switch::new((id.clone(), "show"), true)
                        .label(t.show)
                        .described_by(t.show_note)
                        .on_change(move |on, window, cx| {
                            if !on {
                                on_hide(window, cx);
                            }
                        }),
                )
        });

        let mut peek = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(4.))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(px(12.))
                    .mb(px(-4.))
                    .child(
                        Heading::new((id.clone(), "heading"), level, machine)
                            .m_0()
                            .text_size(px(13.))
                            .font_weight(FontWeight(600.))
                            .text_color(colour(theme.t_1)),
                    ),
            )
            .child(
                LoadReadings::new((id.clone(), "readings"), load.clone())
                    .agents(props.agents)
                    .slots(props.slots),
            )
            .children(workers_section)
            .children(rows_section)
            .children(foot);
        peek.style().refine(&self.style);
        peek
    }
}
