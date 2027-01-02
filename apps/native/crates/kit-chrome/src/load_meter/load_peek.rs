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

use gpui_kit::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, div, prelude::FluentBuilder as _,
    px,
};
use serde::Deserialize;

use althar_kit::{
    css::{El, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, device::device},
    observe::Observe,
    primitives::{Heading, HeadingLevel, LoadReadings, Pressable, Switch, load_peek::PEEK},
    text::Case,
};

use super::load::{LoadAgents, LoadGlance, LoadRow, LoadWorker, WorkerState, percent};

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

/// How hard this computer works, at length: `LoadPeek::new("peek", load)`.
#[derive(IntoElement)]
pub struct LoadPeek {
    id: ElementId,
    props: LoadPeekProps,
    on_open: Option<OnId>,
    on_worker: Option<OnId>,
    on_hide: Option<OnPress>,
    machine: Option<SharedString>,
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
            machine: None,
            style: StyleRefinement::default(),
        }
    }

    /// The computer it reads, where it isn't this one.
    pub fn machine(mut self, machine: Option<SharedString>) -> LoadPeek {
        self.machine = machine;
        self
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

/// A heading's tag, as its level says.
fn tag_of(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "h1",
        HeadingLevel::H2 => "h2",
        HeadingLevel::H3 => "h3",
        HeadingLevel::H4 => "h4",
        HeadingLevel::H5 => "h5",
        HeadingLevel::H6 => "h6",
    }
}

/// `.share`: a row, a button (`.way`, its background eased under the pointer) where it is a way in, else words alone.
fn share(
    id: ElementId,
    name: SharedString,
    on: Option<crate::OnPress>,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Some(on) = on else {
        return el(&PEEK, "share");
    };
    let (root, pointer) = Pressable {
        on_click: Some(Rc::new(move |_, window, cx| on(window, cx))),
        ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
    }
    .build(window, cx);
    el(&PEEK, "share way")
        .tag("button")
        .id(id)
        .pointer(pointer)
        .on(root)
        .finish(|host| host.observe().into_any_element())
}

/// A title cut with an ellipsis where it is longer than its room (`.title`'s `text-overflow`): drawn by GPUI, which ends
/// the cut text where Chromium's box for it ends, as the engine's own cut doesn't for this box.
fn cut(text: String) -> impl IntoElement {
    div()
        .min_w(px(0.))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(text)
}

/// A piece of Althar's work: its mark, its title and where it runs, and its CPU over the memory it holds.
fn row_content(row: &LoadRow) -> Vec<El> {
    let t = &althar_words::words().kit.chrome.load_peek;
    let mut content = Vec::new();
    if let Some(brand) = row.mark {
        content.push(
            el(&PEEK, "mark")
                .tag("svg")
                .styling(BrandMark::new(brand).size(13.)),
        );
    }
    content.push(
        el(&PEEK, "words")
            .tag("span")
            .child(
                el(&PEEK, "title")
                    .tag("span")
                    .element(cut(row.title.clone())),
            )
            .child(el(&PEEK, "meta").tag("span").text(meta_of(row))),
    );
    content.push(
        el(&PEEK, "figures")
            .tag("span")
            .child(
                el(&PEEK, "figure")
                    .tag("span")
                    .text(t.percent(f64::from(percent(row.cpu)))),
            )
            .child(el(&PEEK, "held").tag("span").text(row.memory.clone())),
    );
    content
}

/// A small meter, its share filled: a worker's CPU or memory, its number in its name.
fn meter(id: ElementId, name: String, short: &'static str, share: f32) -> El {
    let fill = el(&PEEK, "meterFill")
        .tag("i")
        .style("width", format!("{:.4}%", share.clamp(0., 1.) * 100.))
        .when(share >= 0.9, |fill| fill.class(&PEEK, "meterHigh"));
    el(&PEEK, "meter")
        .tag("span")
        .attr("title", name.clone())
        .on(div()
            .id(id)
            .role(Role::Image)
            .aria_label(SharedString::from(name.clone()))
            .aria_description(SharedString::from(name)))
        .observed()
        .child(el(&PEEK, "meterName").tag("span").text(short))
        .child(el(&PEEK, "meterTrack").tag("span").child(fill))
}

/// A worker, on one line: its name, its CPU and memory where it reports them, and where it stands. Never one task
/// under it: it runs as many as its number.
fn worker_content(id: &ElementId, worker: &LoadWorker) -> Vec<El> {
    let t = &althar_words::words().kit.chrome.load_peek;
    let off = worker.state == WorkerState::Offline;
    let troubled = matches!(worker.state, WorkerState::Full | WorkerState::Unready);
    vec![
        el(&PEEK, "mark markLine")
            .tag("svg")
            .styling(Icon::new(IconName::Worker).size(13.)),
        el(&PEEK, "words line").tag("span").child(
            el(&PEEK, "title")
                .tag("span")
                .when(off, |title| title.class(&PEEK, "away"))
                .element(cut(worker.name.clone())),
        ),
        el(&PEEK, "usage")
            .tag("span")
            .when_some(worker.cpu.filter(|_| !off), |usage, cpu| {
                usage.child(meter(
                    (id.clone(), "cpu").into(),
                    t.worker_cpu(f64::from(percent(cpu))),
                    t.worker_cpu_short,
                    cpu,
                ))
            })
            .when_some(worker.memory.filter(|_| !off), |usage, memory| {
                usage.child(meter(
                    (id.clone(), "memory").into(),
                    t.worker_memory(f64::from(percent(memory))),
                    t.worker_memory_short,
                    memory,
                ))
            })
            .child(
                el(&PEEK, "figure standing")
                    .tag("span")
                    .when(off, |standing| standing.class(&PEEK, "away"))
                    .when(troubled, |standing| standing.class(&PEEK, "troubled"))
                    .attr("title", worker.why.clone().unwrap_or_default())
                    .text(standing_of(worker)),
            ),
    ]
}

/// `section.rows`: rows reaching the peek's edges, under its eyebrow heading.
fn section(
    id: ElementId,
    level: HeadingLevel,
    heading: &str,
    end: Option<&str>,
    body: Vec<El>,
) -> El {
    el(&PEEK, "rows")
        .tag("section")
        .child(
            el(&PEEK, "rowsHead")
                .tag("span")
                .child(
                    el(&PEEK, "eyebrow")
                        .tag(tag_of(level))
                        .styling(Heading::new(
                            (id, "heading"),
                            level,
                            Case::Upper.of(heading),
                        )),
                )
                .when_some(end, |head, end| {
                    head.child(el(&PEEK, "eyebrow").tag("span").text(Case::Upper.of(end)))
                }),
        )
        .children(body)
}

/// `ul.list`: rows a pixel apart, each a list item.
fn list(id: ElementId, items: Vec<El>) -> El {
    el(&PEEK, "list")
        .tag("ul")
        .on(div().id(id.clone()).role(Role::List))
        .observed()
        .children(items.into_iter().enumerate().map(|(i, item)| {
            El::new()
                .tag("li")
                .on(div()
                    .id((id.clone(), SharedString::from(i.to_string())))
                    .role(Role::ListItem))
                .observed()
                .child(item)
        }))
}

impl RenderOnce for LoadPeek {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &althar_words::words().kit.chrome.load_peek;
        let id = self.id;
        let props = self.props;
        let level = level(props.heading_level.unwrap_or(2));
        let machine = self.machine.as_deref().unwrap_or(device().This);
        let load = props.load;
        let workers = props.workers.unwrap_or_default();

        let workers_section = (!workers.is_empty()).then(|| {
            let rows = workers
                .iter()
                .map(|worker| {
                    let row_id: ElementId =
                        (id.clone(), SharedString::from(worker.id.clone())).into();
                    let on = self.on_worker.clone().map(|on| {
                        let worker = worker.id.clone();
                        Rc::new(move |window: &mut Window, cx: &mut App| on(&worker, window, cx))
                            as Rc<dyn Fn(&mut Window, &mut App)>
                    });
                    share(row_id.clone(), worker_name(worker), on, window, cx)
                        .children(worker_content(&row_id, worker))
                })
                .collect();
            section(
                (id.clone(), "workers").into(),
                level.below(),
                t.workers,
                None,
                vec![list((id.clone(), "worker-list").into(), rows)],
            )
        });

        let rows_section = load.rows.as_ref().map(|rows| {
            let body = if rows.is_empty() {
                el(&PEEK, "none").tag("p").text(t.nothing_runs)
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
                        share(row_id, row_name(row), on, window, cx).children(row_content(row))
                    })
                    .collect();
                list((id.clone(), "rows-list").into(), items)
            };
            let other = el(&PEEK, "other")
                .tag("span")
                .child(El::new().tag("span").text(t.other_apps))
                .child(
                    el(&PEEK, "figure")
                        .tag("span")
                        .text(t.percent(f64::from(percent(load.cpu - load.work.unwrap_or(0.))))),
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
                vec![body, other],
            )
        });

        let foot = self.on_hide.map(|on_hide| {
            el(&PEEK, "foot")
                .child(
                    el(&PEEK, "footWords")
                        .tag("span")
                        .child(el(&PEEK, "footTitle").tag("span").text(t.show))
                        .child(el(&PEEK, "footNote").tag("span").text(t.show_note)),
                )
                .element(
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

        el(&PEEK, "peek")
            .refine(&self.style)
            .child(
                el(&PEEK, "head").tag("span").child(
                    el(&PEEK, "heading")
                        .tag(tag_of(level))
                        .styling(Heading::new((id.clone(), "heading"), level, machine)),
                ),
            )
            .element(
                LoadReadings::new((id.clone(), "readings"), load.clone())
                    .agents(props.agents)
                    .slots(props.slots),
            )
            .children(workers_section)
            .children(rows_section)
            .children(foot)
    }
}
