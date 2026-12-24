//! `chrome/TaskWaits`: the tasks around one that waits for others (tasks wait for their blockers), as its header's
//! chip opens them: what it waits for, each with how it stands (a merged one quiet, as it holds nothing up), then
//! what waits for it. Each opens its task; one it still waits for can be let go on hover, an abandoned one
//! reopened; and, while it waits, it can start now.
//!
//! On a task something else waits for, a part of its chip says what does ([`TaskWaitedBy`]), and opens the same
//! list. [`TaskWaitsPopover`] is the popover the list opens in.
//!
//! The words are the kit's (`words().kit.chrome.task_waits`); the web's `text` override is not ported (no story or
//! consumer of the native kit says them otherwise).

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    foundations::{BlockerStands, Icon, IconName, TaskStatus, blocker_stands_text},
    observe::Observe as _,
    primitives::{
        ActionButton, ActionSize, Align, ClickHandler, InitialFocus, LinkButton, OpenWith, Opener,
        Opening, Placement, Popover, Pressable, TaskGlyph,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement as _, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{OnPress, turning::Turning};

static STYLES: Module = Module::new("chrome/TaskWaits/TaskWaits.module.css");

/// The popover's `width={400}`.
const WIDTH: f32 = 400.;

/// A task it waits for, and how it stands.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WaitsForTask {
    pub id: SharedString,
    pub title: SharedString,
    pub stands: BlockerStands,
    #[serde(skip)]
    pub on_open: Option<OnPress>,
    #[serde(skip)]
    pub on_reopen: Option<OnPress>,
    #[serde(skip)]
    pub on_stop_waiting: Option<OnPress>,
}

impl Default for WaitsForTask {
    fn default() -> WaitsForTask {
        WaitsForTask {
            id: SharedString::default(),
            title: SharedString::default(),
            stands: BlockerStands::Planned,
            on_open: None,
            on_reopen: None,
            on_stop_waiting: None,
        }
    }
}

impl WaitsForTask {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        stands: BlockerStands,
    ) -> WaitsForTask {
        WaitsForTask {
            id: id.into(),
            title: title.into(),
            stands,
            ..WaitsForTask::default()
        }
    }

    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WaitsForTask {
        self.on_open = Some(Rc::new(on));
        self
    }

    pub fn on_reopen(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WaitsForTask {
        self.on_reopen = Some(Rc::new(on));
        self
    }

    pub fn on_stop_waiting(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WaitsForTask {
        self.on_stop_waiting = Some(Rc::new(on));
        self
    }
}

/// A task that waits for this one: what else it waits for, if anything, is its line.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WaitedByTask {
    pub id: SharedString,
    pub title: SharedString,
    /// Its line: Also waits for Hosts screen; Starts once this merges.
    pub meta: SharedString,
    #[serde(skip)]
    pub on_open: Option<OnPress>,
}

impl WaitedByTask {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        meta: impl Into<SharedString>,
    ) -> WaitedByTask {
        WaitedByTask {
            id: id.into(),
            title: title.into(),
            meta: meta.into(),
            on_open: None,
        }
    }

    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> WaitedByTask {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// The glyph of how a blocker stands.
fn blocker_glyph(id: ElementId, stands: BlockerStands) -> El {
    let glyph = el(&STYLES, "glyph").tag("span");
    match stands {
        BlockerStands::Working | BlockerStands::Review => {
            glyph.element(TaskGlyph::new(id, TaskStatus::Running))
        }
        BlockerStands::Stuck => glyph.element(TaskGlyph::new(id, TaskStatus::Stopped)),
        BlockerStands::Merged => glyph.element(TaskGlyph::new(id, TaskStatus::Done)),
        BlockerStands::Abandoned => glyph.child(
            el(&STYLES, "bad")
                .tag("svg")
                .styling(Icon::new(IconName::Close).size(11.)),
        ),
        BlockerStands::Planned => glyph.element(TaskGlyph::new(id, TaskStatus::Queued)),
    }
}

fn troubled(stands: BlockerStands) -> bool {
    matches!(stands, BlockerStands::Stuck | BlockerStands::Abandoned)
}

/// What can be done to a row's task.
struct Act {
    label: SharedString,
    aria: SharedString,
    run: OnPress,
}

/// One row: what it opens, and the acts beside it.
struct Row {
    id: ElementId,
    title: SharedString,
    glyph: El,
    meta: SharedString,
    bad: bool,
    quiet: bool,
    on_open: Option<OnPress>,
    acts: Vec<Act>,
}

impl Row {
    fn draw(self, window: &mut Window, cx: &mut App) -> El {
        let open_id = ElementId::from((self.id.clone(), "open"));
        let disabled = self.on_open.is_none();
        let name: SharedString = format!("{} {}", self.title, self.meta).into();
        let on_open = self.on_open.clone();
        let (root, pointer) = Pressable {
            disabled,
            on_click: on_open.map(|on| -> ClickHandler { Rc::new(move |_, w, cx| on(w, cx)) }),
            ..Pressable::new(open_id.clone(), name, Default::default())
        }
        .build(window, cx);
        let open = el(&STYLES, "open")
            .tag("button")
            .id(open_id)
            .pointer(pointer)
            .disabled(disabled)
            .on(root)
            .finish(move |button| {
                button
                    .aria(Aria {
                        disabled,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(self.glyph)
            .child(
                el(&STYLES, "main")
                    .tag("span")
                    .child(
                        el(&STYLES, "title")
                            .tag("span")
                            .attr("title", self.title.clone())
                            .text(self.title.clone()),
                    )
                    .child(
                        if self.bad {
                            el(&STYLES, "meta bad")
                        } else {
                            el(&STYLES, "meta")
                        }
                        .tag("span")
                        .text(self.meta),
                    ),
            );
        let mut row = el(&STYLES, "row")
            .tag("li")
            .id(self.id.clone())
            .on(div().id(self.id.clone()).role(Role::ListItem))
            .observed()
            .child(open);
        if self.quiet {
            row = row.attr("data-quiet", "true");
        }
        for (at, act) in self.acts.into_iter().enumerate() {
            let run = act.run;
            row = row.child(
                el(&STYLES, "act").styling(
                    ActionButton::new((self.id.clone(), format!("act{at}")), act.label)
                        .size(ActionSize::Small)
                        .aria_label(act.aria)
                        .on_click(move |_, w, cx| run(w, cx)),
                ),
            );
        }
        row
    }
}

/// The list: what it waits for, then what waits for it.
#[derive(IntoElement)]
pub struct TaskWaits {
    id: ElementId,
    waits_for: Vec<WaitsForTask>,
    waited_by: Vec<WaitedByTask>,
    on_start_now: Option<OnPress>,
    style: StyleRefinement,
}

impl TaskWaits {
    pub fn new(
        id: impl Into<ElementId>,
        waits_for: Vec<WaitsForTask>,
        waited_by: Vec<WaitedByTask>,
    ) -> TaskWaits {
        TaskWaits {
            id: id.into(),
            waits_for,
            waited_by,
            on_start_now: None,
            style: StyleRefinement::default(),
        }
    }

    /// Starts it now, whatever it waits for; left out where it can't be started from here.
    pub fn on_start_now(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskWaits {
        self.on_start_now = Some(Rc::new(on));
        self
    }
}

impl Styled for TaskWaits {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A section: its name for assistive technology, the heading hidden from it, and its rows.
fn section(id: ElementId, label: &'static str, rows: Vec<El>) -> El {
    el(&STYLES, "section")
        .tag("section")
        .id(id.clone())
        .on(div().id(id.clone()).role(Role::Region).aria_label(label))
        .observed()
        .child(el(&STYLES, "head").text(label))
        .child(
            el(&STYLES, "rows")
                .tag("ul")
                .id((id, "rows"))
                .on(div().id("rows").role(Role::List))
                .observed()
                .children(rows),
        )
}

impl RenderOnce for TaskWaits {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_waits;
        let waiting = self
            .waits_for
            .iter()
            .any(|one| one.stands != BlockerStands::Merged);
        let mut list = el(&STYLES, "list")
            .id(self.id.clone())
            .on(div().id(self.id.clone()))
            .refine(&self.style);
        if waiting {
            let rows = self
                .waits_for
                .iter()
                .map(|one| {
                    let row_id = ElementId::from((self.id.clone(), format!("waits-{}", one.id)));
                    let mut acts = Vec::new();
                    if let (BlockerStands::Abandoned, Some(run)) =
                        (one.stands, one.on_reopen.clone())
                    {
                        acts.push(Act {
                            label: t.reopen.into(),
                            aria: t.reopen_of(&one.title).into(),
                            run,
                        });
                    }
                    if let (true, Some(run)) = (
                        one.stands != BlockerStands::Merged,
                        one.on_stop_waiting.clone(),
                    ) {
                        acts.push(Act {
                            label: t.stop_waiting.into(),
                            aria: t.stop_waiting_for(&one.title).into(),
                            run,
                        });
                    }
                    Row {
                        glyph: blocker_glyph((row_id.clone(), "glyph").into(), one.stands),
                        id: row_id,
                        title: one.title.clone(),
                        meta: blocker_stands_text(one.stands).into(),
                        bad: troubled(one.stands),
                        quiet: one.stands == BlockerStands::Merged,
                        on_open: one.on_open.clone(),
                        acts,
                    }
                    .draw(window, cx)
                })
                .collect();
            let mut waits = section((self.id.clone(), "waits-for").into(), t.waits_for, rows);
            if let Some(start) = self.on_start_now.clone() {
                waits = waits.child(
                    el(&STYLES, "foot").inline(
                        LinkButton::new((self.id.clone(), "start-now"), t.start_now)
                            .on_click(move |_, w, cx| start(w, cx)),
                    ),
                );
            }
            list = list.child(waits);
        }
        if !self.waited_by.is_empty() {
            let rows = self
                .waited_by
                .iter()
                .map(|one| {
                    let row_id = ElementId::from((self.id.clone(), format!("then-{}", one.id)));
                    Row {
                        glyph: el(&STYLES, "glyph").tag("span").element(TaskGlyph::new(
                            (row_id.clone(), "glyph"),
                            TaskStatus::Queued,
                        )),
                        id: row_id,
                        title: one.title.clone(),
                        meta: one.meta.clone(),
                        bad: false,
                        quiet: false,
                        on_open: one.on_open.clone(),
                        acts: Vec::new(),
                    }
                    .draw(window, cx)
                })
                .collect();
            list = list.child(section(
                (self.id.clone(), "waited-by").into(),
                if waiting { t.then } else { t.waited_by },
                rows,
            ));
        }
        list
    }
}

/// The popover the list opens in, from the trigger given: the header's words, or the part that says what waits.
#[derive(IntoElement)]
pub struct TaskWaitsPopover {
    id: ElementId,
    trigger: Box<dyn FnOnce(Opening) -> (AnyElement, bool)>,
    label: SharedString,
    list: TaskWaits,
}

impl TaskWaitsPopover {
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl Opener,
        label: impl Into<SharedString>,
        list: TaskWaits,
    ) -> TaskWaitsPopover {
        TaskWaitsPopover {
            id: id.into(),
            trigger: Box::new(move |opening| trigger.opening(opening)),
            label: label.into(),
            list,
        }
    }
}

impl RenderOnce for TaskWaitsPopover {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // `.pop { padding: 5px; max-height: min(70vh, 560px); overflow: auto }`.
        Popover::new(self.id, OpenWith(self.trigger), self.label)
            .placement(Placement::Below)
            .align(Align::End)
            .width(WIDTH)
            .padded(false)
            .initial_focus(InitialFocus::Panel)
            .child(
                div()
                    .id("pop")
                    .p(px(5.))
                    .max_h(px(560.))
                    .overflow_y_scroll()
                    .child(self.list),
            )
    }
}

/// On a task others wait for: a part of its header's chip, after its words, saying what does, which opens the list.
#[derive(IntoElement)]
pub struct TaskWaitedBy {
    id: ElementId,
    waited_by: Vec<WaitedByTask>,
}

impl TaskWaitedBy {
    pub fn new(id: impl Into<ElementId>, waited_by: Vec<WaitedByTask>) -> TaskWaitedBy {
        TaskWaitedBy {
            id: id.into(),
            waited_by,
        }
    }
}

/// `<button className={s.beside}>`: the words, and a chevron that turns over while the list is open.
struct Beside {
    id: ElementId,
    words: SharedString,
}

impl althar_kit::primitives::Presses for Beside {}

impl Opener for Beside {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        (BesideButton(self, opening).into_any_element(), true)
    }
}

#[derive(IntoElement)]
struct BesideButton(Beside, Opening);

impl RenderOnce for BesideButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let BesideButton(Beside { id, words }, opening) = self;
        let expanded = opening.expanded == Some(true);
        let (root, pointer) = Pressable {
            focus: Some(opening.focus.clone()),
            expanded: opening.expanded,
            description: opening.description.clone(),
            ..Pressable::new(id.clone(), words.clone(), Default::default())
        }
        .build(window, cx);
        let popup = opening.popup.or(Some(HasPopup::Dialog));
        let chev = id.clone();
        el(&STYLES, "beside")
            .tag("button")
            .id(id)
            .pointer(pointer)
            .when(expanded, |beside| beside.attr("aria-expanded", "true"))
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
            .text(words)
            // `.beside[aria-expanded='true'] .chev { transform: rotate(180deg) }`: the chevron turns over.
            .child(
                el(&STYLES, "chev").tag("svg").styling(
                    Turning::new(
                        (chev, "chev"),
                        IconName::ChevronD,
                        IconName::ChevronU,
                        180.,
                        9.,
                    )
                    .turned(expanded),
                ),
            )
    }
}

impl RenderOnce for TaskWaitedBy {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_waits;
        match (!self.waited_by.is_empty()).then(|| {
            let first = self.waited_by[0].title.clone();
            let beside = Beside {
                id: (self.id.clone(), "beside").into(),
                words: t.waits_for_this(self.waited_by.len() as f64, &first).into(),
            };
            TaskWaitsPopover::new(
                self.id.clone(),
                beside,
                t.waited_title,
                TaskWaits::new((self.id, "list"), Vec::new(), self.waited_by),
            )
        }) {
            Some(popover) => popover.into_any_element(),
            None => div().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::run_button::harness::{self, Calls};

    fn list(calls: &Calls) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let calls = calls.clone();
        move |_, _| {
            let say = |what: &'static str| {
                let calls = calls.clone();
                move |_: &mut Window, _: &mut App| calls.push(what)
            };
            TaskWaits::new(
                "waits",
                vec![
                    WaitsForTask::new("host", "Host service", BlockerStands::Merged)
                        .on_open(say("open host")),
                    WaitsForTask::new("seal", "Seal secrets at rest", BlockerStands::Abandoned)
                        .on_reopen(say("reopen seal"))
                        .on_stop_waiting(say("stop seal")),
                ],
                vec![WaitedByTask::new(
                    "reconnect",
                    "Reconnect after sleep",
                    "Starts once this merges",
                )],
            )
            .on_start_now(say("start now"))
            .into_any_element()
        }
    }

    /// What it waits for (a merged one among them, quiet), then what waits for it; Reopen and Stop waiting beside an
    /// abandoned one, each named for it, and Start now.
    #[test]
    fn lists_what_it_waits_for_then_what_waits_for_it() {
        let calls = Calls::default();
        let mut app = harness::app();
        let cx = harness::open(&mut app, list(&calls));
        for name in ["Waits for", "Then"] {
            assert!(harness::has(cx, Role::Region, name), "{name}");
        }
        assert!(harness::has(cx, Role::Button, "Host service Merged"));
        assert!(harness::has(
            cx,
            Role::Button,
            "Seal secrets at rest Abandoned"
        ));
        harness::press(cx, Role::Button, "Reopen Seal secrets at rest");
        harness::press(cx, Role::Button, "Stop waiting for Seal secrets at rest");
        harness::press(cx, Role::Button, "Start now, without waiting");
        harness::press(cx, Role::Button, "Host service Merged");
        assert_eq!(
            calls.get(),
            ["reopen seal", "stop seal", "start now", "open host"]
        );
        // A merged one holds nothing up: it has no Stop waiting.
        assert!(!harness::has(
            cx,
            Role::Button,
            "Stop waiting for Host service"
        ));
        // One whose task can't be opened is a disabled row.
        assert!(harness::has(
            cx,
            Role::Button,
            "Reconnect after sleep Starts once this merges"
        ));
    }

    /// Where nothing is waited for, what waits for it is its own list, named as such.
    #[test]
    fn where_it_waits_for_nothing_only_what_waits_for_it_is_listed() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            TaskWaits::new(
                "waits",
                Vec::new(),
                vec![WaitedByTask::new(
                    "a",
                    "Reconnect",
                    "Starts once this merges",
                )],
            )
            .into_any_element()
        });
        assert!(harness::has(cx, Role::Region, "Waiting for this"));
        assert!(!harness::has(cx, Role::Region, "Waits for"));
    }
}
