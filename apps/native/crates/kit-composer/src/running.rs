//! `composer/Running`: what the agent left running (a dev server, a watcher, a test run in the background), as a pill
//! above the composer and, opened, the list of each one: what it is called and where it answers, how long it has run,
//! and how to stop, clear or read it. One that exited on its own stays, to say how.
//!
//! The pill is the popover's own trigger, as [`ContextRing`](crate::context_ring)'s ring is. The chevron turns over
//! while it is open on the web (`transition: transform` to `rotate(180deg)`), which the CSS engine doesn't draw:
//! [`Chevron`] draws it turning, for this pill and for the composer's other chips that open the same way.
//!
//! The address is a [`LinkButton`], which names itself by its words: its web `aria-label` ("Open localhost:5173")
//! has no native counterpart yet.

use std::{f32::consts::PI, rc::Rc};

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, HasPopup},
    control::{FOCUS_OFFSET, eased, eased_number_over, focus_ring},
    css::{El, Module, el},
    forced::{self, Forced, Kind},
    foundations::{
        Icon, IconName,
        icon::{Assets, stroke},
    },
    observe::{Looped, Observe as _, ObservePart as _},
    primitives::{
        ActionButton, ActionSize, InitialFocus, LiveDot, OpenWith, Placement, Popover, Pressable,
    },
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    App, AssetSource as _, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement, Refineable as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Transformation, Window,
    baseline_in_line, div, prelude::FluentBuilder as _, px, radians, svg,
};
use serde::{Deserialize, Deserializer};

static STYLES: Module = Module::new("composer/Running/Running.module.css");

/// A field that is there, even as `null`: `Some(None)`, apart from one left out, `None`.
fn present<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<f64>>, D::Error> {
    Option::<f64>::deserialize(from).map(Some)
}

/// One thing the agent left running.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunningProcess {
    pub id: SharedString,
    /// What was run, whole. Shown in full on hover.
    pub command: SharedString,
    /// What the agent says it does, where that says more than the command: Site dev server.
    pub name: Option<SharedString>,
    /// The same at a glance, where it can be said shorter: bun dev.
    pub label: Option<SharedString>,
    /// Where it answers, when it serves: localhost:5173.
    pub url: Option<SharedString>,
    /// How long it has run, or when it stopped: 12m.
    pub since: Option<SharedString>,
    /// Where it runs, where several places run things.
    #[serde(rename = "where")]
    pub place: Option<SharedString>,
    /// The branch or pull request it runs a copy of.
    pub branch: Option<SharedString>,
    /// Where it runs, on one of the workspace's workers.
    pub on: Option<SharedString>,
    /// It exited on its own, with this code; `Some(None)` where the code isn't known.
    #[serde(deserialize_with = "present")]
    pub exited: Option<Option<f64>>,
    /// Its output can be shown; false for one whose output isn't kept anywhere to read.
    pub output: Option<bool>,
}

impl RunningProcess {
    /// What a process is called: its name, else its command at a glance, else the command.
    fn called(&self) -> &SharedString {
        self.name
            .as_ref()
            .or(self.label.as_ref())
            .unwrap_or(&self.command)
    }
}

/// An exit that went wrong, as far as it is known.
fn bad(code: Option<f64>) -> bool {
    code.is_some_and(|code| code != 0.)
}

/// What a story's JSON gives the pill, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunningProps {
    pub processes: Vec<RunningProcess>,
    pub open: Option<bool>,
    pub default_open: bool,
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnId = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// What the agent left running ([module docs](self)).
#[derive(IntoElement)]
pub struct Running {
    id: ElementId,
    props: RunningProps,
    list: RunningList,
    on_open_change: Option<OnOpenChange>,
    /// What it is called while something runs, in place of "Running".
    title: Option<SharedString>,
    forced: Forced,
}

impl Running {
    pub fn new(id: impl Into<ElementId>, props: RunningProps) -> Running {
        let id = id.into();
        Running {
            forced: forced::take(Kind::new("button")),
            list: RunningList::new((id.clone(), "list"), props.processes.clone()),
            id,
            props,
            on_open_change: None,
            title: None,
        }
    }

    /// What it is called while something runs: what keeps a place, under a task that waits for one.
    pub fn title(mut self, title: impl Into<SharedString>) -> Running {
        self.title = Some(title.into());
        self
    }

    /// Stop one. Without it, the list has no Stop buttons.
    pub fn on_stop(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Running {
        self.list = self.list.on_stop(on);
        self
    }

    /// Clear one that exited.
    pub fn on_dismiss(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Running {
        self.list = self.list.on_dismiss(on);
        self
    }

    /// Show one's output, in the consumer's panel.
    pub fn on_output(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Running {
        self.list = self.list.on_output(on);
        self
    }

    /// Open where one answers. Without it, the address is plain text.
    pub fn on_open_url(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Running {
        self.list = self.list.on_open_url(on);
        self
    }

    pub fn on_open_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> Running {
        self.on_open_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for Running {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.running;
        let processes = self.props.processes;
        if processes.is_empty() {
            return div().into_any_element();
        }
        let running = processes.iter().filter(|p| p.exited.is_none()).count();
        let live = running > 0;
        let lead: SharedString = match (live, self.title) {
            (true, Some(title)) => title,
            (true, None) => t.title.into(),
            (false, _) => t.ran.into(),
        };
        // The pill names the one still running, or the only one; else it counts them.
        let one = if running == 1 {
            processes.iter().find(|p| p.exited.is_none())
        } else if processes.len() == 1 {
            processes.first()
        } else {
            None
        }
        .cloned();
        let ended = processes.len() - running;

        // The pill's words, as one run, for its name.
        let mut name: Vec<String> = vec![lead.to_string()];
        match &one {
            Some(one) => name.push(one.called().to_string()),
            None => name.push(t.count((if live { running } else { processes.len() }) as f64)),
        }
        if let Some(one) = &one {
            if let Some(branch) = &one.branch {
                name.push(format!("· {branch}"));
            }
            if let Some(url) = &one.url {
                name.push(format!("· {url}"));
            }
            if let Some(code) = one.exited {
                name.push(format!("· {}", t.exited(code)));
            }
        }
        if live && ended > 0 {
            name.push(format!("· {}", t.some_exited(ended as f64)));
        }

        let id = self.id.clone();
        let trigger = OpenWith(Box::new({
            let id = id.clone();
            let (forced, called) = (self.forced, lead.clone());
            move |opening| {
                let expanded = opening.expanded.unwrap_or(false);
                (
                    Pill {
                        id: (id, "pill").into(),
                        name: name.join(" ").into(),
                        lead: called,
                        live,
                        one,
                        count: if live { running } else { processes.len() },
                        ended,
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

        let mut popover = Popover::new(id.clone(), trigger, lead.clone())
            .placement(Placement::Above)
            .width(420.)
            .padded(false)
            .initial_focus(InitialFocus::Panel)
            .default_open(self.props.default_open)
            .p(px(5.))
            .child(el(&STYLES, "head").attr("aria-hidden", "true").text(lead))
            .child(self.list);
        if let Some(open) = self.props.open {
            popover = popover.open(open);
        }
        if let Some(on) = self.on_open_change {
            popover = popover.on_open_change(move |open, window, cx| on(open, window, cx));
        }
        popover.into_any_element()
    }
}

/// The pill: `.pill`, with what it says in `.text`.
#[derive(IntoElement)]
struct Pill {
    id: ElementId,
    name: SharedString,
    lead: SharedString,
    live: bool,
    one: Option<RunningProcess>,
    count: usize,
    ended: usize,
    expanded: bool,
    opening_focus: gpui_kit::FocusHandle,
    popup: Option<HasPopup>,
    forced: Forced,
}

impl RenderOnce for Pill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.running;
        let (root, pointer) = Pressable {
            focus: Some(self.opening_focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.name, self.forced)
        }
        .build(window, cx);
        let popup = self.popup;
        let id = self.id.clone();

        // The pill's words come in as they are first drawn (`@keyframes in`), which an element with an identity keeps.
        let mut text = el(&STYLES, "text")
            .tag("span")
            .on(div().id((id.clone(), "text")))
            .finish(|text| text.part("text").into_any_element())
            .child(el(&STYLES, "k").tag("span").text(self.lead));
        text = match &self.one {
            Some(one) => text.child(
                El::new()
                    .class(&STYLES, "name")
                    .class(&STYLES, "mono")
                    .when(one.name.is_none(), |e| e.class(&STYLES, "code"))
                    // `.mono`'s `max-width: 36ch`, which the engine doesn't read: 36 of its font's zeros.
                    .style(
                        "max-width",
                        if one.name.is_none() {
                            "237.6px"
                        } else {
                            "270.1px"
                        },
                    )
                    .tag("span")
                    .attr("title", one.command.clone())
                    .text(one.called().clone()),
            ),
            None => text.child(
                el(&STYLES, "name")
                    .tag("span")
                    .text(t.count(self.count as f64)),
            ),
        };
        if let Some(one) = &self.one {
            if let Some(branch) = &one.branch {
                text = text.child(
                    el(&STYLES, "what branch")
                        .tag("span")
                        .attr("title", branch.clone())
                        .text(format!("· {branch}")),
                );
            }
            if let Some(url) = &one.url {
                text = text.child(el(&STYLES, "what").tag("span").text(format!("· {url}")));
            }
            if let Some(code) = one.exited {
                text = text.child(
                    El::new()
                        .class(&STYLES, "what")
                        .when(bad(code), |e| e.class(&STYLES, "bad"))
                        .tag("span")
                        .text(format!("· {}", t.exited(code))),
                );
            }
        }
        if self.live && self.ended > 0 {
            text = text.child(
                el(&STYLES, "what")
                    .tag("span")
                    .text(format!("· {}", t.some_exited(self.ended as f64))),
            );
        }

        let glyph = if self.live {
            El::new().element(LiveDot::new((id.clone(), "dot")))
        } else {
            el(&STYLES, "still")
                .tag("svg")
                .styling(Icon::new(IconName::Terminal).size(11.))
        };
        // `.pill[aria-expanded='true'] .chev { transform: rotate(180deg) }`, which the engine doesn't draw.
        let chev = Chevron::new((id.clone(), "chev"), self.expanded, 9.);

        el(&STYLES, "pill")
            .tag("button")
            .attr("type", "button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id)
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
            })
            .child(glyph)
            .child(text)
            .child(el(&STYLES, "chev").tag("svg").styling(chev))
    }
}

/// The chevron of a chip that opens: half a turn while its chip is open, over `--fast` on `--ease`, as its module's
/// `.chev { transition: transform var(--fast) var(--ease) }` turns it to `rotate(180deg)`. The CSS engine draws no
/// turn, so it is drawn here, as the kit's `Caret` is: still, the icon's own picture, pointing down or up, as the
/// web's turned layer lands on the drawing turned over; turning, the same drawing turned about its middle. The motion
/// capture samples it as `chev`, by how far it is turned.
#[derive(IntoElement)]
pub(crate) struct Chevron {
    id: ElementId,
    open: bool,
    size: f32,
    style: StyleRefinement,
}

impl Chevron {
    pub(crate) fn new(id: impl Into<ElementId>, open: bool, size: f32) -> Chevron {
        Chevron {
            id: id.into(),
            open,
            size,
            style: StyleRefinement::default(),
        }
    }

    /// The icon's drawing at its size, as `Icon` makes it: the root's stroke set to land near 1.25 px.
    fn drawing(size: f32) -> Option<String> {
        let source = Assets
            .load(&format!("icons/{}", IconName::ChevronD.file()))
            .ok()??;
        let stroke = stroke(size);
        Some(std::str::from_utf8(&source).ok()?.replacen(
            r#"stroke-width="1.5""#,
            &format!(r#"width="{size}" height="{size}" stroke-width="{stroke}""#),
            1,
        ))
    }
}

impl Styled for Chevron {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Chevron {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let to = if self.open { 1. } else { 0. };
        let turned = match cx.reduce_motion() {
            true => to,
            false => eased_number_over(
                (self.id, "turn"),
                to,
                tokens::FAST,
                tokens::EASE,
                window,
                cx,
            ),
        };
        let turning = (turned > 0. && turned < 1.)
            .then(|| Chevron::drawing(self.size))
            .flatten();
        match turning {
            // Turning, the capture reads how far: its own transform turns it and no more, as a pressed chip round it
            // scales it.
            Some(drawing) => {
                let mut chev = svg()
                    .flex_none()
                    .size(px(self.size))
                    .data(drawing.as_bytes())
                    .with_transformation(Transformation::rotate(radians(PI * turned)));
                chev.style().refine(&self.style);
                chev.looping_part(
                    "chev",
                    Looped {
                        rotate: Some(turned * 180.),
                        scale: Some(1.),
                        ..Looped::default()
                    },
                )
                .into_any_element()
            }
            // Still, it moves only as its chip lays it out, which is no move of its own.
            None => {
                let mut chev = Icon::new(if turned >= 0.5 {
                    IconName::ChevronU
                } else {
                    IconName::ChevronD
                })
                .size(self.size);
                chev.style().refine(&self.style);
                chev.into_element().part("chev").into_any_element()
            }
        }
    }
}

/// The pill's list, on its own, for what shows what runs elsewhere: each one, where it answers, and how to stop, clear
/// or read it.
#[derive(IntoElement)]
pub struct RunningList {
    id: ElementId,
    processes: Vec<RunningProcess>,
    on_stop: Option<OnId>,
    on_dismiss: Option<OnId>,
    on_output: Option<OnId>,
    on_open_url: Option<OnId>,
}

impl RunningList {
    pub fn new(id: impl Into<ElementId>, processes: Vec<RunningProcess>) -> RunningList {
        RunningList {
            id: id.into(),
            processes,
            on_stop: None,
            on_dismiss: None,
            on_output: None,
            on_open_url: None,
        }
    }

    pub fn on_stop(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunningList {
        self.on_stop = Some(Rc::new(on));
        self
    }

    pub fn on_dismiss(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunningList {
        self.on_dismiss = Some(Rc::new(on));
        self
    }

    pub fn on_output(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> RunningList {
        self.on_output = Some(Rc::new(on));
        self
    }

    pub fn on_open_url(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> RunningList {
        self.on_open_url = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RunningList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.running;
        let list = self.id.clone();
        el(&STYLES, "list")
            .tag("ul")
            .on(div().id((list.clone(), "ul")).role(Role::List))
            .observed()
            .children(self.processes.iter().map(|p| {
                let pid = p.id.clone();
                let row_id: ElementId = (list.clone(), p.id.clone()).into();
                let exited = p.exited.is_some();

                // What it is and where it answers.
                let mut title = el(&STYLES, "rowTitle").tag("span");
                title = match &p.name {
                    None => title.child(
                        el(&STYLES, "command")
                            .tag("code")
                            .attr("title", p.command.clone())
                            .text(p.label.clone().unwrap_or_else(|| p.command.clone())),
                    ),
                    Some(name) => title.child(
                        el(&STYLES, "called")
                            .tag("span")
                            .attr("title", p.command.clone())
                            .text(name.clone()),
                    ),
                };
                if let Some(url) = &p.url {
                    title = match self.on_open_url.clone() {
                        Some(on) => {
                            let pid = pid.clone();
                            title.child(
                                el(&STYLES, "url")
                                    .tag("button")
                                    .attr("title", url.clone())
                                    .styling(UrlLink {
                                        id: (row_id.clone(), "url").into(),
                                        label: url.clone(),
                                        name: t.open_label(url).into(),
                                        on_click: Rc::new(move |_, window, cx| {
                                            on(&pid, window, cx)
                                        }),
                                        forced: forced::take(Kind::new("button")),
                                        style: StyleRefinement::default(),
                                    }),
                            )
                        }
                        None => title.child(
                            el(&STYLES, "url")
                                .tag("span")
                                .attr("title", url.clone())
                                .text(url.clone()),
                        ),
                    };
                }

                // The quiet line: the command at a glance, where it runs, how it ended and how long.
                let mut parts: Vec<El> = Vec::new();
                if p.name.is_some() {
                    parts.push(
                        el(&STYLES, "line")
                            .tag("code")
                            .attr("title", p.command.clone())
                            .text(p.label.clone().unwrap_or_else(|| p.command.clone())),
                    );
                }
                if let Some(branch) = &p.branch {
                    parts.push(
                        el(&STYLES, "where branch")
                            .tag("span")
                            .attr("title", branch.clone())
                            .child(
                                el(&STYLES, "branchGlyph")
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Branch).size(10.)),
                            )
                            .text(branch.clone()),
                    );
                } else if let Some(place) = &p.place {
                    parts.push(el(&STYLES, "where").tag("span").text(place.clone()));
                }
                if let Some(on) = &p.on {
                    parts.push(
                        el(&STYLES, "where")
                            .tag("span")
                            .attr("title", t.on(on))
                            .text(t.on(on)),
                    );
                }
                if let Some(code) = p.exited {
                    parts.push(
                        El::new()
                            .when(bad(code), |e| e.class(&STYLES, "bad"))
                            .tag("span")
                            .text(t.exited(code)),
                    );
                }
                if let Some(since) = &p.since {
                    parts.push(El::new().tag("span").text(since.clone()));
                }
                let mut meta = el(&STYLES, "rowMeta").tag("span");
                for (at, part) in parts.into_iter().enumerate() {
                    if at > 0 {
                        meta = meta.child(El::new().tag("span").text("\u{a0}·\u{a0}"));
                    }
                    meta = meta.child(part);
                }

                let called = p.called().to_string();
                let button = |name: &'static str, label: &'static str, aria: String, on: OnId| {
                    let pid = pid.clone();
                    ActionButton::new((row_id.clone(), name), label)
                        .size(ActionSize::Small)
                        .aria_label(aria)
                        .on_click(move |_, window, cx| on(&pid, window, cx))
                };

                let mut row = El::new()
                    .class(&STYLES, "row")
                    .tag("li")
                    .on(div().id(row_id.clone()).role(Role::ListItem))
                    .observed()
                    .child(el(&STYLES, "rowGlyph").tag("span").element(if exited {
                        Icon::new(IconName::Terminal).size(12.).into_any_element()
                    } else {
                        LiveDot::new((row_id.clone(), "dot")).into_any_element()
                    }))
                    .child(el(&STYLES, "rowMain").tag("span").child(title).child(meta));
                if let (Some(on), true) = (self.on_output.clone(), p.output != Some(false)) {
                    row = row.element(button("output", t.output, t.output_label(&called), on));
                }
                if let (Some(on), false) = (self.on_stop.clone(), exited) {
                    row = row.element(button("stop", t.stop, t.stop_label(&called), on));
                }
                if let (Some(on), true) = (self.on_dismiss.clone(), exited) {
                    row = row.element(button("dismiss", t.dismiss, t.dismiss_label(&called), on));
                }
                row
            }))
    }
}

/// A [`LinkButton`](althar_kit::primitives::LinkButton) that names itself by what it does (`aria-label="Open
/// localhost:5173"`), as the web's does: the link's own look (its words in `--t-3`, a faint line under them that darkens
/// on hover and thickens while pressed), written again here for its name, which the kit's has no way to give.
#[derive(IntoElement)]
struct UrlLink {
    id: ElementId,
    label: SharedString,
    name: SharedString,
    on_click: ClickHandler,
    forced: Forced,
    style: StyleRefinement,
}

impl Styled for UrlLink {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for UrlLink {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_click = self.on_click;
        let (root, pointer) = Pressable {
            on_click: Some(on_click),
            ..Pressable::new(self.id.clone(), self.name, self.forced)
        }
        .build(window, cx);
        let theme = cx.theme().tokens;
        let (hovered, active) = (pointer.hovered, pointer.held);
        let ink = if hovered || active {
            theme.t_1
        } else {
            theme.t_3
        };
        let ink = eased((self.id.clone(), "color"), colour(ink), window, cx);
        let line = if hovered { ink } else { colour(theme.line_2) };
        let line = eased((self.id.clone(), "line"), line, window, cx);
        let size = px(11.5);
        let style = window.text_style();
        let rem = window.rem_size();
        let font_id = window.text_system().resolve_font(&style.font());
        let line_height = style.line_height.to_pixels(size.into(), rem);
        let baseline = baseline_in_line(
            line_height,
            window.text_system().ascent(font_id, size),
            window.text_system().descent(font_id, size),
        );
        let mut link = root.relative().text_size(size).text_color(ink);
        link.style().refine(&self.style);
        let link = link
            .child(self.label)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(baseline + px(2.))
                    .h(px(if active { 2. } else { 1. }))
                    .bg(line),
            )
            .when(pointer.focus_visible, |link| {
                link.child(focus_ring(0., FOCUS_OFFSET, cx))
            });
        althar_kit::observe::say_colours(None, ink);
        link.observe()
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/Running/Running.test.tsx`: a run on a worker opens its preview, with the worker as
    //! where it runs.

    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{app, click, lines, open, with_role};

    #[test]
    fn says_a_run_on_a_worker_opens_its_preview_with_the_worker_as_where_it_runs() {
        let opened: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let opened = opened.clone();
            move |_, _| {
                let opened = opened.clone();
                RunningList::new(
                    "list",
                    vec![RunningProcess {
                        id: "run:1".into(),
                        command: "bun run dev".into(),
                        url: Some("preview".into()),
                        on: Some("Linux worker 3f9a2c".into()),
                        since: Some("3m".into()),
                        ..RunningProcess::default()
                    }],
                )
                .on_open_url(move |id, _, _| opened.borrow_mut().push(id.to_string()))
                .into_any_element()
            }
        });
        let link = with_role(Role::Button, cx)
            .into_iter()
            .find(|node| node.node.label() == Some("Open preview"))
            .expect("a button named Open preview");
        click(link.bounds.center(), cx);
        assert_eq!(*opened.borrow(), ["run:1"]);
        assert!(
            lines(cx)
                .iter()
                .any(|line| line == "on Linux worker 3f9a2c")
        );
    }

    #[test]
    fn the_pill_names_the_one_running_and_says_the_other_exited() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let process = |id: &str, exited: Option<Option<f64>>| RunningProcess {
                id: id.into(),
                command: "bun dev".into(),
                exited,
                ..RunningProcess::default()
            };
            Running::new(
                "running",
                RunningProps {
                    processes: vec![process("dev", None), process("worker", Some(Some(1.)))],
                    ..RunningProps::default()
                },
            )
            .into_any_element()
        });
        let pill = &with_role(Role::Button, cx)[0];
        assert_eq!(pill.node.label(), Some("Running bun dev · 1 exited"));
    }

    #[test]
    fn nothing_running_shows_nothing() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Running::new("running", RunningProps::default()).into_any_element()
        });
        assert!(with_role(Role::Button, cx).is_empty());
    }

    #[test]
    fn an_exit_with_no_code_is_there_and_a_missing_one_is_not() {
        let known: RunningProcess = serde_json::from_str(r#"{"id":"a","exited":null}"#).unwrap();
        let running: RunningProcess = serde_json::from_str(r#"{"id":"a"}"#).unwrap();
        assert_eq!(known.exited, Some(None));
        assert_eq!(running.exited, None);
    }
}
