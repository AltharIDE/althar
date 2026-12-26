//! `composer/Behind`: what goes on behind a task, outside its conversation, as one chip on the composer's top edge: why
//! it waits, what it left running, and what it listens to. Each part says only its name, and the rest opens in one
//! popover: who holds the places it waits for, each thing running with where it answers, and each source with when it
//! last heard from it. Held back for now, its wait says so and until when, and offers to start it anyway.
//!
//! The chip is the popover's own trigger, as [`Running`](crate::running::Running)'s pill is. The chevron turns over
//! while it is open on the web (`transform: rotate(180deg)`), which the CSS engine doesn't draw: the pill's own
//! chevron draws it turning.

use std::{rc::Rc, time::Duration};

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{Brand, BrandMark, Icon, IconName},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        ActionButton, ActionSize, InitialFocus, LinkButton, LiveDot, OpenWith, Placement, Popover,
        Pressable, VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::running::{Chevron, RunningList, RunningProcess};

static STYLES: Module = Module::new("composer/Behind/Behind.module.css");

/// A source the task listens to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ListenSource {
    pub id: SharedString,
    /// The service's mark. Without one, a generic glyph.
    pub mark: Option<Brand>,
    /// What it is: PR 1206, KES-431.
    pub label: SharedString,
    /// Where it lives: the repository, the team.
    #[serde(rename = "where")]
    pub place: Option<SharedString>,
    /// What it is listening for.
    pub what: Option<SharedString>,
    /// When it last heard something.
    pub last: Option<SharedString>,
}

/// What `key` is: a string or a number, which changes with each arrival.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum HeardKey {
    Number(f64),
    Text(String),
}

/// Something that just arrived.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    /// Changes with each arrival, so the same words can arrive twice.
    pub key: HeardKey,
    pub text: SharedString,
}

/// A task that holds a place the waiting one waits for.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BehindHolder {
    pub id: SharedString,
    /// The task, by its title.
    pub title: SharedString,
    /// What it left running, by name, where only that keeps the place; without it, its agent is at work.
    pub kept_by: Option<Vec<String>>,
    /// Its servers can be stopped from here, to free the place.
    pub stoppable: bool,
}

/// Why it waits.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BehindWait {
    /// Where it stands in its line: 2nd in Up next.
    pub place: Option<SharedString>,
    /// Held back for now, and until what frees it: until memory frees up.
    pub held: Option<SharedString>,
    pub holders: Vec<BehindHolder>,
}

/// What a story's JSON gives the chip, beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BehindProps {
    /// Why it waits, where it waits for a place.
    pub wait: Option<BehindWait>,
    /// What it left running, and what ran and ended.
    pub processes: Vec<RunningProcess>,
    /// What it listens to.
    pub sources: Vec<ListenSource>,
    /// Something just arrived from one.
    pub heard: Option<Heard>,
    pub open: Option<bool>,
    pub default_open: bool,
    /// How long an arrival shows on the chip, in ms. Infinity keeps it.
    pub arrival_for: f64,
}

impl Default for BehindProps {
    fn default() -> BehindProps {
        BehindProps {
            wait: None,
            processes: Vec::new(),
            sources: Vec::new(),
            heard: None,
            open: None,
            default_open: false,
            arrival_for: 4200.,
        }
    }
}

type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnNone = Rc<dyn Fn(&mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// What the chip keeps for itself: the arrival it shows, which it showed last, and whether what finished is unfolded.
#[derive(Default)]
struct Kept {
    showing: Option<Heard>,
    last: Option<HeardKey>,
    unfolded: bool,
}

/// An exit that went wrong, as far as it is known.
fn bad(p: &RunningProcess) -> bool {
    matches!(p.exited, Some(Some(code)) if code != 0.)
}

fn called(p: &RunningProcess) -> SharedString {
    p.name
        .clone()
        .or_else(|| p.label.clone())
        .unwrap_or_else(|| p.command.clone())
}

/// A source's mark, or a generic glyph where it has none.
fn source_glyph(mark: Option<Brand>, size: f32) -> AnyElement {
    match mark {
        Some(brand) => BrandMark::new(brand).size(size).into_any_element(),
        None => Icon::new(IconName::Globe).size(size).into_any_element(),
    }
}

/// What goes on behind a task ([module docs](self)).
#[derive(IntoElement)]
pub struct Behind {
    id: ElementId,
    props: BehindProps,
    on_stop_held: Option<OnId>,
    sources: Option<fn(f64) -> String>,
    on_front: Option<OnNone>,
    on_start_anyway: Option<OnNone>,
    on_stop: Option<OnId>,
    on_dismiss: Option<OnId>,
    on_output: Option<OnId>,
    on_open_url: Option<OnId>,
    on_stop_listening: Option<OnId>,
    on_open_change: Option<OnOpenChange>,
    forced: Forced,
}

impl Behind {
    pub fn new(id: impl Into<ElementId>, props: BehindProps) -> Behind {
        Behind {
            id: id.into(),
            props,
            on_stop_held: None,
            sources: None,
            on_front: None,
            on_start_anyway: None,
            on_stop: None,
            on_dismiss: None,
            on_output: None,
            on_open_url: None,
            on_stop_listening: None,
            on_open_change: None,
            forced: forced::take(Kind::new("button")),
        }
    }

    /// Stop what a holder left running, freeing its place.
    pub fn on_stop_held(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Behind {
        self.on_stop_held = Some(Rc::new(on));
        self
    }

    /// What it listens to, counted, in the consumer's words.
    pub fn sources(mut self, counted: fn(f64) -> String) -> Behind {
        self.sources = Some(counted);
        self
    }

    /// Put the task at the front of its line; absent where it is first, or not in one.
    pub fn on_front(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Behind {
        self.on_front = Some(Rc::new(on));
        self
    }

    /// Start it now, as the person's own start, which never waits: offered while it is held back.
    pub fn on_start_anyway(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Behind {
        self.on_start_anyway = Some(Rc::new(on));
        self
    }

    pub fn on_stop(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Behind {
        self.on_stop = Some(Rc::new(on));
        self
    }

    pub fn on_dismiss(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Behind {
        self.on_dismiss = Some(Rc::new(on));
        self
    }

    pub fn on_output(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Behind {
        self.on_output = Some(Rc::new(on));
        self
    }

    pub fn on_open_url(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Behind {
        self.on_open_url = Some(Rc::new(on));
        self
    }

    pub fn on_stop_listening(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> Behind {
        self.on_stop_listening = Some(Rc::new(on));
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Behind {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Behind {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.behind;
        let r = &words().kit.composer.running;
        let id = self.id.clone();
        let p = self.props;

        // What an arrival shows, for how long.
        let kept = window.use_keyed_state((id.clone(), "kept"), cx, |_, _| Kept::default());
        if let Some(heard) = &p.heard
            && kept.read(cx).last.as_ref() != Some(&heard.key)
        {
            kept.update(cx, |kept, _| {
                kept.last = Some(heard.key.clone());
                kept.showing = Some(heard.clone());
            });
            if p.arrival_for.is_finite() {
                let (key, kept) = (heard.key.clone(), kept.downgrade());
                let after = Duration::from_secs_f64(p.arrival_for.max(0.) / 1000.);
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(after).await;
                    let _ = kept.update(cx, |kept, cx| {
                        if kept.last.as_ref() == Some(&key) {
                            kept.showing = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        let (showing, unfolded) = {
            let kept = kept.read(cx);
            (kept.showing.clone(), kept.unfolded)
        };

        let live: Vec<&RunningProcess> =
            p.processes.iter().filter(|x| x.exited.is_none()).collect();
        let failed: Vec<&RunningProcess> = p.processes.iter().filter(|x| bad(x)).collect();
        let fine: Vec<&RunningProcess> = p
            .processes
            .iter()
            .filter(|x| x.exited.is_some() && !bad(x))
            .collect();
        let ran = !live.is_empty() || !failed.is_empty();
        // Only what finished well, and nothing else to say: a quiet count, the way to its output.
        let quiet = !ran && !fine.is_empty() && p.wait.is_none() && p.sources.is_empty();
        let folded = !unfolded && (!live.is_empty() || !failed.is_empty());
        let heard_now = if p.sources.is_empty() { None } else { showing };
        let empty = p.wait.is_none() && !ran && !quiet && p.sources.is_empty();
        // Opened by whoever holds it, it closes as it goes, with nothing behind the task.
        if empty {
            if let (Some(true), Some(on)) = (p.open, self.on_open_change.clone()) {
                window.defer(cx, move |window, cx| on(false, window, cx));
            }
            // Out of the row it stands in, whose gap it would take, as nothing is there on the web.
            return gpui_kit::Styled::absolute(div()).into_any_element();
        }

        let one = (live.len() == 1).then(|| live[0]);
        let mut marks: Vec<Option<Brand>> = Vec::new();
        for source in &p.sources {
            if !marks.contains(&source.mark) {
                marks.push(source.mark);
            }
        }
        let ran_words: String = if quiet {
            t.finished(fine.len() as f64)
        } else if !live.is_empty() {
            match one {
                Some(one) => called(one).to_string(),
                None => t.running(live.len() as f64),
            }
        } else if failed.len() == 1 {
            t.exited_one(&called(failed[0]), failed[0].exited.flatten())
        } else {
            t.failed(failed.len() as f64)
        };
        let source_words: String = match p.sources.as_slice() {
            [only] => only.label.to_string(),
            _ => self
                .sources
                .unwrap_or(|n| words().kit.composer.behind.sources(n))(
                p.sources.len() as f64
            ),
        };
        let held = p.wait.as_ref().and_then(|w| w.held.clone());
        let wait_words = if held.is_none() { t.waiting } else { t.held };
        let anyway = held.as_ref().and(self.on_start_anyway.clone());

        // The chip says it whole to a screen reader, however much of it the width shows.
        let mut said: Vec<String> = Vec::new();
        if let Some(wait) = &p.wait {
            let mut parts = vec![wait_words.to_string()];
            parts.extend(held.iter().map(|h| h.to_string()));
            parts.extend(wait.place.iter().map(|x| x.to_string()));
            said.push(t.in_a_row(&parts.iter().map(String::as_str).collect::<Vec<_>>()));
        }
        if ran {
            let mut parts = vec![ran_words.clone()];
            parts.extend(one.and_then(|o| o.url.as_ref()).map(|u| u.to_string()));
            if !live.is_empty() && !failed.is_empty() {
                parts.push(t.failed(failed.len() as f64));
            }
            said.push(t.in_a_row(&parts.iter().map(String::as_str).collect::<Vec<_>>()));
        }
        if quiet {
            said.push(ran_words.clone());
        }
        if !p.sources.is_empty() {
            said.push(t.listening_to(t.listening, &source_words));
        }
        let said = said.join(" · ");

        let trigger = OpenWith(Box::new({
            let id = id.clone();
            let forced = self.forced;
            let (wait, processes, sources) =
                (p.wait.clone(), p.processes.clone(), p.sources.clone());
            let (heard_now, ran_words, source_words) =
                (heard_now.clone(), ran_words.clone(), source_words.clone());
            let one = one.cloned();
            let (live_n, failed_n) = (live.len(), failed.len());
            move |opening| {
                let expanded = opening.expanded.unwrap_or(false);
                (
                    Chip {
                        id: (id, "chip").into(),
                        said: said.into(),
                        wait,
                        processes,
                        sources,
                        heard_now,
                        ran,
                        quiet,
                        live_n,
                        failed_n,
                        one,
                        ran_words,
                        source_words,
                        marks,
                        expanded,
                        opening_focus: opening.focus,
                        popup: opening.popup,
                        forced,
                    }
                    .into_any_element(),
                    true,
                )
            }
        }));

        // The sections stand side by side under the panel, as `.section + .section` reads them: in one element that
        // takes no box of its own.
        let mut sections = El::new().style("display", "contents");
        let mut popover = Popover::new(id.clone(), trigger, t.title)
            .placement(Placement::Above)
            .width(420.)
            .padded(false)
            .initial_focus(InitialFocus::Panel)
            .default_open(p.default_open)
            .p(px(5.));
        if let Some(open) = p.open {
            popover = popover.open(open);
        }
        if let Some(on) = self.on_open_change.clone() {
            popover = popover.on_open_change(move |open, window, cx| on(open, window, cx));
        }

        // Who holds the places it waits for.
        if let Some(wait) = &p.wait {
            let mut section = el(&STYLES, "section")
                .tag("section")
                .on(div()
                    .id((id.clone(), "wait"))
                    .role(Role::Region)
                    .aria_label(wait_words))
                .observed()
                .child(
                    wait.place.iter().fold(
                        el(&STYLES, "head")
                            .attr("aria-hidden", "true")
                            .child(El::new().tag("span").text(wait_words)),
                        |head, place| {
                            head.child(el(&STYLES, "headAside").tag("span").text(place.clone()))
                        },
                    ),
                );
            if let Some(held) = &held {
                let mut said = held.to_string();
                if let Some(first) = said.get(..1) {
                    said = first.to_uppercase() + &said[1..];
                }
                section = section.child(el(&STYLES, "heldLine").tag("p").text(said));
            }
            if !wait.holders.is_empty() {
                section = section.child(
                    el(&STYLES, "list")
                        .tag("ul")
                        .on(div().id((id.clone(), "holders")).role(Role::List))
                        .observed()
                        .children(wait.holders.iter().map(|holder| {
                            let row_id: ElementId = (id.clone(), holder.id.clone()).into();
                            let kept_by = holder.kept_by.clone();
                            let mut main = el(&STYLES, "holderMain").tag("span").child(
                                el(&STYLES, "holderTitle")
                                    .tag("span")
                                    .attr("title", holder.title.clone())
                                    .text(holder.title.clone()),
                            );
                            if let Some(names) = &kept_by {
                                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                                main = main.child(
                                    el(&STYLES, "holderMeta")
                                        .tag("span")
                                        .text(t.kept_by(&names)),
                                );
                            }
                            let mut li = el(&STYLES, "holder")
                                .tag("li")
                                .on(div().id(row_id.clone()).role(Role::ListItem))
                                .observed()
                                .child(el(&STYLES, "holderGlyph").tag("span").element(
                                    if kept_by.is_none() {
                                        LiveDot::new((row_id.clone(), "dot")).into_any_element()
                                    } else {
                                        Icon::new(IconName::Terminal).size(11.).into_any_element()
                                    },
                                ))
                                .child(main);
                            if let (Some(_), true, Some(on)) =
                                (&kept_by, holder.stoppable, self.on_stop_held.clone())
                            {
                                let hid = holder.id.clone();
                                li = li.element(
                                    ActionButton::new((row_id.clone(), "stop"), t.stop_kept)
                                        .size(ActionSize::Small)
                                        .aria_label(t.stop_kept_label(&holder.title))
                                        .on_click(move |_, window, cx| on(&hid, window, cx)),
                                );
                            }
                            li
                        })),
                );
            }
            if self.on_front.is_some() || anyway.is_some() {
                let mut foot = el(&STYLES, "foot");
                if let Some(on) = anyway.clone() {
                    foot = foot.element(
                        LinkButton::new((id.clone(), "anyway"), t.start_anyway)
                            .on_click(move |_, window, cx| on(window, cx)),
                    );
                }
                if let Some(on) = self.on_front.clone() {
                    foot = foot.element(
                        LinkButton::new((id.clone(), "front"), t.front)
                            .on_click(move |_, window, cx| on(window, cx)),
                    );
                }
                section = section.child(foot);
            }
            sections = sections.child(section);
        }

        // What it left running, each with where it answers.
        if !p.processes.is_empty() {
            let title = if live.is_empty() { r.ran } else { r.title };
            let shown: Vec<RunningProcess> = if folded {
                live.iter().chain(&failed).map(|x| (*x).clone()).collect()
            } else {
                live.iter()
                    .chain(&failed)
                    .chain(&fine)
                    .map(|x| (*x).clone())
                    .collect()
            };
            let mut list = RunningList::new((id.clone(), "running"), shown);
            if let Some(on) = self.on_stop.clone() {
                list = list.on_stop(move |id, window, cx| on(id, window, cx));
            }
            if let Some(on) = self.on_dismiss.clone() {
                list = list.on_dismiss(move |id, window, cx| on(id, window, cx));
            }
            if let Some(on) = self.on_output.clone() {
                list = list.on_output(move |id, window, cx| on(id, window, cx));
            }
            if let Some(on) = self.on_open_url.clone() {
                list = list.on_open_url(move |id, window, cx| on(id, window, cx));
            }
            let mut section = el(&STYLES, "section")
                .tag("section")
                .on(div()
                    .id((id.clone(), "ran"))
                    .role(Role::Region)
                    .aria_label(title))
                .observed()
                .child(el(&STYLES, "head").attr("aria-hidden", "true").text(title))
                .element(list);
            if !fine.is_empty() {
                let mut foot = el(&STYLES, "foot");
                if !live.is_empty() || !failed.is_empty() {
                    let toggle = kept.clone();
                    foot = foot.element(
                        LinkButton::new(
                            (id.clone(), "fold"),
                            if unfolded {
                                t.hide.to_string()
                            } else {
                                format!("{} · {}", t.finished(fine.len() as f64), t.show)
                            },
                        )
                        .on_click(move |_, window, cx| {
                            toggle.update(cx, |kept, cx| {
                                kept.unfolded = !kept.unfolded;
                                cx.notify();
                            });
                            window.refresh();
                        }),
                    );
                }
                if let Some(on) = self.on_dismiss.clone() {
                    let ids: Vec<SharedString> = fine.iter().map(|x| x.id.clone()).collect();
                    foot = foot.element(
                        LinkButton::new((id.clone(), "clear"), t.clear_finished).on_click(
                            move |_, window, cx| {
                                for id in &ids {
                                    on(id, window, cx);
                                }
                            },
                        ),
                    );
                }
                section = section.child(foot);
            }
            sections = sections.child(section);
        }

        // What it listens to.
        if !p.sources.is_empty() {
            let section = el(&STYLES, "section")
                .tag("section")
                .on(div()
                    .id((id.clone(), "listening"))
                    .role(Role::Region)
                    .aria_label(t.listening))
                .observed()
                .child(
                    el(&STYLES, "head")
                        .attr("aria-hidden", "true")
                        .text(t.listening),
                )
                .child(
                    el(&STYLES, "list")
                        .tag("ul")
                        .on(div().id((id.clone(), "sources")).role(Role::List))
                        .observed()
                        .children(p.sources.iter().map(|x| {
                            let row_id: ElementId = (id.clone(), x.id.clone()).into();
                            let mut title =
                                el(&STYLES, "rowTitle").tag("span").text(x.label.clone());
                            if let Some(place) = x.place.as_ref().filter(|p| !p.is_empty()) {
                                title = title
                                    .child(el(&STYLES, "rowWhere").tag("span").text(place.clone()));
                            }
                            let mut meta = String::new();
                            meta.extend(x.what.as_deref());
                            if x.what.as_deref().is_some_and(|w| !w.is_empty())
                                && x.last.as_deref().is_some_and(|l| !l.is_empty())
                            {
                                meta.push_str(" · ");
                            }
                            meta.extend(x.last.as_deref());
                            let mut li = el(&STYLES, "row")
                                .tag("li")
                                .on(div().id(row_id.clone()).role(Role::ListItem))
                                .observed()
                                .child(
                                    el(&STYLES, "rowGlyph")
                                        .tag("span")
                                        .element(source_glyph(x.mark, 13.)),
                                )
                                .child(
                                    el(&STYLES, "rowMain")
                                        .tag("span")
                                        .child(title)
                                        .child(el(&STYLES, "rowMeta").tag("span").text(meta)),
                                );
                            if let Some(on) = self.on_stop_listening.clone() {
                                let sid = x.id.clone();
                                li = li.element(
                                    ActionButton::new((row_id.clone(), "stop"), t.stop_listening)
                                        .size(ActionSize::Small)
                                        .aria_label(t.stop_listening_label(&x.label))
                                        .on_click(move |_, window, cx| on(&sid, window, cx)),
                                );
                            }
                            li
                        })),
                );
            sections = sections.child(section);
        }

        popover = popover.child(sections);
        // The chip is `.behind`'s own child, as the web's trigger is: its `max-width: 100%` is of the edge's width, so
        // a long name gives way rather than the chip running past the composer.
        let mut behind = el(&STYLES, "behind")
            .on(div().id((id.clone(), "behind")))
            .finish(|behind| behind.part("behind").into_any_element())
            .element(popover);
        let said = heard_now.map(|h| h.text).unwrap_or_default();
        let live = El::new()
            .tag("span")
            .live((id, "heard"))
            .map(|live| match said.is_empty() {
                true => live,
                false => live.element(VisuallyHidden::new(said)),
            });
        behind = behind.child(live);
        behind.into_any_element()
    }
}

/// The chip: `.chip`, its parts, and the chevron.
#[derive(IntoElement)]
struct Chip {
    id: ElementId,
    said: SharedString,
    wait: Option<BehindWait>,
    processes: Vec<RunningProcess>,
    sources: Vec<ListenSource>,
    heard_now: Option<Heard>,
    ran: bool,
    quiet: bool,
    live_n: usize,
    failed_n: usize,
    one: Option<RunningProcess>,
    ran_words: String,
    source_words: String,
    marks: Vec<Option<Brand>>,
    expanded: bool,
    opening_focus: gpui_kit::FocusHandle,
    popup: Option<HasPopup>,
    forced: Forced,
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.behind;
        let (root, pointer) = Pressable {
            focus: Some(self.opening_focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.said, self.forced)
        }
        .build(window, cx);
        let (popup, id) = (self.popup, self.id);
        let _ = &self.processes;
        let held = self.wait.as_ref().is_some_and(|w| w.held.is_some());

        let mut chip = el(&STYLES, "chip")
            .tag("button")
            .attr("type", "button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(id.clone())
            .pointer(pointer)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            });
        if self.heard_now.is_some() && !self.sources.is_empty() {
            chip = chip.class(&STYLES, "heard");
        }

        if let Some(wait) = &self.wait {
            let glyph = if held {
                el(&STYLES, "glyph heldGlyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Load).size(12.))
            } else {
                el(&STYLES, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Clock).size(12.))
            };
            let mut part = el(&STYLES, "part").tag("span").child(glyph).child(
                el(&STYLES, "waiting")
                    .tag("span")
                    .text(if held { t.held } else { t.waiting }),
            );
            if let Some(place) = &wait.place {
                part = part.child(el(&STYLES, "aside extra").tag("span").text(place.clone()));
            }
            chip = chip.child(part);
        }
        if self.ran {
            let live = self.live_n > 0;
            let mut part = el(&STYLES, "part ran").tag("span").child(if live {
                El::new().element(LiveDot::new((id.clone(), "dot")))
            } else {
                el(&STYLES, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Terminal).size(11.))
            });
            let mut name = El::new().class(&STYLES, "name").tag("span");
            if !live {
                name = name.class(&STYLES, "bad");
            }
            if let Some(one) = &self.one {
                name = name.attr("title", one.command.clone());
            }
            part = part.child(name.text(self.ran_words.clone()));
            if let Some(url) = self.one.as_ref().and_then(|one| one.url.as_ref()) {
                part = part.child(
                    el(&STYLES, "aside extra")
                        .tag("span")
                        .text(format!("· {url}")),
                );
            }
            if live && self.failed_n > 0 {
                part = part.child(el(&STYLES, "badDot").tag("span"));
            }
            chip = chip.child(part);
        }
        if self.quiet {
            chip = chip.child(
                el(&STYLES, "part")
                    .tag("span")
                    .child(
                        el(&STYLES, "glyph")
                            .tag("svg")
                            .styling(Icon::new(IconName::Terminal).size(11.)),
                    )
                    .child(
                        el(&STYLES, "aside")
                            .tag("span")
                            .text(self.ran_words.clone()),
                    ),
            );
        }
        if !self.sources.is_empty() {
            let mut part = el(&STYLES, "part").tag("span");
            match &self.heard_now {
                Some(heard) => {
                    part =
                        part.class(&STYLES, "said")
                            .child(El::new().element(
                                LiveDot::new((id.clone(), "ping")).ping(true).urgent(true),
                            ))
                            .child(
                                el(&STYLES, "name arrived")
                                    .tag("span")
                                    .on(div().id((id.clone(), "arrived")))
                                    // Comes in as it is first drawn (`@keyframes in`), named as the web names it.
                                    .finish(|name| name.part("name").into_any_element())
                                    .text(heard.text.clone()),
                            );
                }
                None => {
                    part = part
                        .child(
                            self.marks
                                .iter()
                                .fold(el(&STYLES, "marks").tag("span"), |marks, mark| {
                                    marks.element(source_glyph(*mark, 11.))
                                }),
                        )
                        .child(
                            el(&STYLES, "name")
                                .tag("span")
                                .text(self.source_words.clone()),
                        );
                }
            }
            chip = chip.child(part);
        }
        // `.chip[aria-expanded='true'] .chev { transform: rotate(180deg) }`, which the engine doesn't draw.
        chip.child(el(&STYLES, "chev").tag("svg").styling(Chevron::new(
            (id, "chev"),
            self.expanded,
            9.,
        )))
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/Behind/Behind.test.tsx`: the run chip on the composer's edge, held open by whoever
    //! holds the edge: one thing open there at a time.

    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{accesskit::Role, div};

    use super::*;
    use crate::harness::{app, click, frame, lines, open, with_role};

    fn site() -> RunningProcess {
        RunningProcess {
            id: "site".into(),
            name: Some("Site dev server".into()),
            command: "bun run dev".into(),
            url: Some("localhost:5173".into()),
            since: Some("41m".into()),
            ..RunningProcess::default()
        }
    }

    fn chip(cx: &mut gpui_kit::VisualTestContext) -> Option<althar_kit::observe::Node> {
        with_role(Role::Button, cx).into_iter().find(|node| {
            node.node
                .label()
                .is_some_and(|l| l.contains("Site dev server"))
        })
    }

    fn dialog_open(cx: &mut gpui_kit::VisualTestContext) -> bool {
        with_role(Role::Dialog, cx)
            .iter()
            .any(|node| node.node.label() == Some("Behind this task"))
    }

    #[test]
    fn closes_as_it_goes_with_nothing_behind_the_task_so_back_again_its_first_press_opens_it() {
        let processes: Rc<RefCell<Vec<RunningProcess>>> = Rc::new(RefCell::new(vec![site()]));
        let mut app = app();
        let cx = open(&mut app, {
            let processes = processes.clone();
            move |window, cx| {
                // The edge as the app holds it: what is open there, outside the chip.
                let held = window.use_keyed_state("edge", cx, |_, _| false);
                let set = held.clone();
                let state = if *held.read(cx) { "open" } else { "folded" };
                div()
                    .child(
                        Behind::new(
                            "behind",
                            BehindProps {
                                processes: processes.borrow().clone(),
                                open: Some(*held.read(cx)),
                                ..BehindProps::default()
                            },
                        )
                        .on_open_change(move |next, window, cx| {
                            set.update(cx, |held, _| *held = next);
                            window.refresh();
                        }),
                    )
                    .child(state)
                    .into_any_element()
            }
        });
        let at = chip(cx).expect("the chip").bounds.center();
        click(at, cx);
        assert!(dialog_open(cx));
        assert!(lines(cx).iter().any(|line| line == "open"));

        processes.borrow_mut().clear();
        frame(cx);
        cx.run_until_parked();
        frame(cx);
        assert!(chip(cx).is_none());
        assert!(lines(cx).iter().any(|line| line == "folded"));

        processes.borrow_mut().push(site());
        frame(cx);
        assert!(!dialog_open(cx));
        let at = chip(cx).expect("the chip is back").bounds.center();
        click(at, cx);
        assert!(dialog_open(cx));
    }

    #[test]
    fn the_chip_says_the_wait_the_run_and_the_source_whole() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Behind::new(
                "behind",
                BehindProps {
                    wait: Some(BehindWait {
                        place: Some("2nd in Up next".into()),
                        ..BehindWait::default()
                    }),
                    processes: vec![site()],
                    sources: vec![ListenSource {
                        id: "pr".into(),
                        label: "PR #317".into(),
                        ..ListenSource::default()
                    }],
                    ..BehindProps::default()
                },
            )
            .into_any_element()
        });
        let chip = &with_role(Role::Button, cx)[0];
        assert_eq!(
            chip.node.label(),
            Some(
                "Waiting for a place, 2nd in Up next · Site dev server, localhost:5173 · Listening to PR #317"
            )
        );
    }

    #[test]
    fn held_back_says_so_and_offers_to_start_it_anyway() {
        let started = Rc::new(RefCell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let started = started.clone();
            move |_, _| {
                let started = started.clone();
                Behind::new(
                    "behind",
                    BehindProps {
                        wait: Some(BehindWait {
                            place: Some("First in Up next".into()),
                            held: Some("until memory frees up".into()),
                            ..BehindWait::default()
                        }),
                        default_open: true,
                        ..BehindProps::default()
                    },
                )
                .on_start_anyway(move |_, _| *started.borrow_mut() += 1)
                .into_any_element()
            }
        });
        let chip = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|l| l.starts_with("Held back"))
            })
            .expect("the chip");
        assert_eq!(
            chip.node.label(),
            Some("Held back, until memory frees up, First in Up next")
        );
        assert!(lines(cx).iter().any(|line| line == "Until memory frees up"));
        let anyway = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label() == Some("Start anyway"))
            .expect("Start anyway");
        click(anyway.bounds.center(), cx);
        assert_eq!(*started.borrow(), 1);
    }

    #[test]
    fn what_finished_well_folds_away_and_is_cleared_together() {
        let dismissed: Rc<RefCell<Vec<String>>> = Rc::default();
        let finished = |at: u32| RunningProcess {
            id: format!("done-{at}").into(),
            name: Some(format!("Step {at}").into()),
            command: "bun run step".into(),
            exited: Some(Some(0.)),
            ..RunningProcess::default()
        };
        let mut app = app();
        let cx = open(&mut app, {
            let dismissed = dismissed.clone();
            move |_, _| {
                let dismissed = dismissed.clone();
                Behind::new(
                    "behind",
                    BehindProps {
                        processes: vec![site(), finished(0), finished(1), finished(2)],
                        default_open: true,
                        ..BehindProps::default()
                    },
                )
                .on_dismiss(move |id, _, _| dismissed.borrow_mut().push(id.to_string()))
                .into_any_element()
            }
        });
        // Not counted on the chip, folded in the list under a line.
        assert_eq!(
            chip(cx).expect("the chip").node.label(),
            Some("Site dev server, localhost:5173")
        );
        assert!(!lines(cx).iter().any(|line| line == "Step 0"));
        let clear = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label() == Some("Clear them"))
            .expect("Clear them");
        click(clear.bounds.center(), cx);
        assert_eq!(*dismissed.borrow(), ["done-0", "done-1", "done-2"]);
    }

    #[test]
    fn a_heard_key_reads_as_a_string_or_a_number() {
        let heard: Heard = serde_json::from_str(r#"{"key":1,"text":"a"}"#).unwrap();
        assert_eq!(heard.key, HeardKey::Number(1.));
        let heard: Heard = serde_json::from_str(r#"{"key":"x","text":"a"}"#).unwrap();
        assert_eq!(heard.key, HeardKey::Text("x".into()));
    }

    #[test]
    fn counts_what_it_listens_to_in_the_consumers_words() {
        let source = |id: &'static str| ListenSource {
            id: id.into(),
            mark: None,
            label: id.into(),
            place: None,
            what: None,
            last: None,
        };
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let props = BehindProps {
                sources: vec![source("PR #1"), source("PR #2")],
                ..BehindProps::default()
            };
            Behind::new("behind", props)
                .sources(|count| format!("{count} pull requests"))
                .into_any_element()
        });
        let said = lines(cx).join("\n");
        assert!(said.contains("2 pull requests"), "{said}");
        assert!(!said.contains("sources"), "{said}");
    }
}
