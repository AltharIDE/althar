//! `setup/TaskFolders`: when finished tasks' folders go, and what this computer's disk holds of them, as one row of
//! Work on this computer. The choice is at its end, Smart to start. Under it, one bar of the disk: what the rest of
//! the Mac uses, the folders Althar holds back in a paler cobalt, and what could go now hatched. Its legend says each
//! in GB and opens a compact list, one line a folder: what Clean up takes, then, below a hairline, what is held back,
//! each with why and its own Remove, which takes the place of its words and size on the row the pointer is on and
//! asks first, under the row, where something of the person's goes with it.
//!
//! Sent here (`lit`), the row has a well behind it that fades back after a moment, and while it does it is marked
//! `data-glow`, by which the end-to-end driver finds it (the web's by its `glow` class).
//!
//! What the native side does differently from the web: the row brings itself into view on the settings page, since
//! GPUI's focus scrolls nothing.
//! The shimmer on a pending total (`background-clip: text`) is the engine's to draw.

use std::{rc::Rc, time::Duration};

use althar_kit::{
    aria::AriaExt as _,
    control::focus_handle,
    css::{El, Module, State, el},
    dom::{Block, reveal_in_scroller},
    forced::{self, Kind},
    foundations::{
        Icon, IconName,
        picture::{Picture, css},
    },
    observe::Observe as _,
    primitives::{
        Button, ButtonSize, ButtonVariant, Caret, LinkButton, Opener, Opening, Popover, Pressable,
        Problem, ProblemSize, Select, SelectOption,
    },
    theme::colour,
};
use althar_words::{types::TaskFoldersText, words};
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, LayoutId, ParentElement as _, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Style, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, relative,
};
use serde::Deserialize;

use crate::{SettingRow, setting_parts::page_scroll};

static STYLES: Module = Module::new("setup/TaskFolders/TaskFolders.module.css");

/// How long the row's well stands before it fades back, as the web's.
const GLOW: Duration = Duration::from_millis(1100);

/// When finished tasks' folders go: by how each task ended, or one wait for all, or only when the person cleans up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderWait {
    #[default]
    Smart,
    Day,
    Week,
    Month,
    Never,
}

impl FolderWait {
    /// The choices, in the order the menu offers them.
    pub const ORDER: [FolderWait; 5] = [
        FolderWait::Smart,
        FolderWait::Day,
        FolderWait::Week,
        FolderWait::Month,
        FolderWait::Never,
    ];

    /// As data names it.
    pub fn as_str(self) -> &'static str {
        match self {
            FolderWait::Smart => "smart",
            FolderWait::Day => "day",
            FolderWait::Week => "week",
            FolderWait::Month => "month",
            FolderWait::Never => "never",
        }
    }

    fn from_str(value: &str) -> Option<FolderWait> {
        FolderWait::ORDER
            .into_iter()
            .find(|wait| wait.as_str() == value)
    }
}

/// How a finished task ended, which its folder's wait goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderKind {
    #[default]
    Merged,
    Done,
    Abandoned,
    Review,
}

/// Why a folder whose wait is up is held back: Althar won't remove it by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeldWhy {
    Uncommitted,
    Unpushed,
    #[default]
    Running,
    Opened,
    Unreadable,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FinishedFolder {
    /// Its task, by id.
    pub id: SharedString,
    pub title: SharedString,
    pub kind: FolderKind,
    /// When it finished, in words: 2 days ago.
    pub when: SharedString,
    /// On disk, in bytes; none until measured.
    pub bytes: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HeldFolder {
    pub id: SharedString,
    pub title: SharedString,
    pub kind: FolderKind,
    pub when: SharedString,
    pub bytes: Option<f64>,
    pub why: HeldWhy,
    /// How many: the files not committed, the commits never pushed.
    pub count: Option<f64>,
}

/// This Mac's disk, in bytes: its size and what is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Disk {
    pub total: f64,
    pub used: f64,
}

/// What a story's JSON gives it beside its handlers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskFoldersProps {
    pub wait: FolderWait,
    /// None until read, which leaves the bar out.
    pub disk: Option<Disk>,
    /// Folders Clean up takes now.
    pub goes: Vec<FinishedFolder>,
    /// Folders whose wait is up, which Althar holds back.
    pub held: Vec<HeldFolder>,
    /// Their sizes are still being worked out.
    pub measuring: bool,
    /// What was freed just now, in bytes.
    pub freed: Option<f64>,
    /// What is being removed: `clean`, or one folder by its task's id.
    pub busy: Option<SharedString>,
    pub error: Option<SharedString>,
    /// The person was sent here to free space.
    pub lit: bool,
    /// Whether the folders themselves are known.
    pub listed: bool,
}

impl Default for TaskFoldersProps {
    fn default() -> TaskFoldersProps {
        TaskFoldersProps {
            wait: FolderWait::Smart,
            disk: None,
            goes: Vec::new(),
            held: Vec::new(),
            measuring: false,
            freed: None,
            busy: None,
            error: None,
            lit: false,
            listed: true,
        }
    }
}

type Wait = Rc<dyn Fn(FolderWait, &mut Window, &mut App)>;
type Nothing = Rc<dyn Fn(&mut Window, &mut App)>;
type Folder = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// When finished tasks' folders go, the choice at the row's end; under it this computer's disk as one bar, its legend
/// opening the folders, and Clean up.
#[derive(IntoElement)]
pub struct TaskFolders {
    id: ElementId,
    props: TaskFoldersProps,
    on_wait: Option<Wait>,
    on_clean_up: Option<Nothing>,
    on_remove: Option<Folder>,
    on_open: Option<Folder>,
}

impl TaskFolders {
    pub fn new(id: impl Into<ElementId>, props: TaskFoldersProps) -> TaskFolders {
        TaskFolders {
            id: id.into(),
            props,
            on_wait: None,
            on_clean_up: None,
            on_remove: None,
            on_open: None,
        }
    }

    pub fn on_wait(mut self, on: impl Fn(FolderWait, &mut Window, &mut App) + 'static) -> Self {
        self.on_wait = Some(Rc::new(on));
        self
    }

    /// Removes every folder Clean up takes; without it they're listed with nothing to press.
    pub fn on_clean_up(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clean_up = Some(Rc::new(on));
        self
    }

    /// Removes one held folder, by its task's id.
    pub fn on_remove(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_remove = Some(Rc::new(on));
        self
    }

    /// Opens a folder's task from its row.
    pub fn on_open(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(on));
        self
    }
}

fn sized(bytes: f64) -> String {
    words().kit.setup.task_folders_size(bytes)
}

/// What removing folders frees; none until each is measured, never a part as if it were the whole.
fn total(folders: &[Option<f64>]) -> Option<f64> {
    folders
        .iter()
        .try_fold(0.0, |sum, one| one.map(|one| sum + one))
}

/// A group's total as words: its figure; while some are being measured, the placeholder; where some couldn't be,
/// what the rest take, as such.
fn total_words(folders: &[Option<f64>], measuring: bool, t: &TaskFoldersText) -> String {
    match total(folders) {
        Some(bytes) => sized(bytes),
        None if measuring => t.measuring.to_string(),
        None => t.unknown(folders.iter().map(|one| one.unwrap_or(0.0)).sum()),
    }
}

/// `<Total>` inside `parent`.
fn put_total(parent: El, folders: &[Option<f64>], measuring: bool, t: &TaskFoldersText) -> El {
    match total(folders) {
        None if measuring => parent.child(el(&STYLES, "pending").tag("span").text(t.measuring)),
        _ => parent.text(total_words(folders, measuring, t)),
    }
}

/// Removing it by hand loses something of the person's: its Remove is red.
fn loses(why: HeldWhy) -> bool {
    matches!(why, HeldWhy::Uncommitted | HeldWhy::Unreadable)
}

fn kind_glyph(kind: FolderKind) -> IconName {
    match kind {
        FolderKind::Merged | FolderKind::Done => IconName::Check,
        FolderKind::Abandoned => IconName::Stop,
        FolderKind::Review => IconName::Answer,
    }
}

fn why_glyph(why: HeldWhy) -> IconName {
    match why {
        HeldWhy::Uncommitted => IconName::Pencil,
        HeldWhy::Unpushed => IconName::Up,
        HeldWhy::Running => IconName::Play,
        HeldWhy::Opened => IconName::External,
        HeldWhy::Unreadable => IconName::Close,
    }
}

fn why_words(why: HeldWhy, t: &TaskFoldersText) -> &'static str {
    match why {
        HeldWhy::Uncommitted => t.why.uncommitted,
        HeldWhy::Unpushed => t.why.unpushed,
        HeldWhy::Running => t.why.running,
        HeldWhy::Opened => t.why.opened,
        HeldWhy::Unreadable => t.why.unreadable,
    }
}

fn ask_words(why: HeldWhy, count: f64, t: &TaskFoldersText) -> String {
    match why {
        HeldWhy::Uncommitted => t.ask.uncommitted(count),
        HeldWhy::Unpushed => t.ask.unpushed(count),
        HeldWhy::Opened => t.ask.opened(count),
        HeldWhy::Unreadable | HeldWhy::Running => t.ask.unreadable(count),
    }
}

/// An element of the legend's popover that is a list item.
fn item_of(id: ElementId, row: El) -> El {
    row.on(div().id(id).role(Role::ListItem)).observed()
}

/// The legend's one button, which opens the list: its keys, and a caret.
#[derive(IntoElement)]
struct Keys {
    id: ElementId,
    name: SharedString,
    lands: bool,
    keys: Vec<El>,
    opening: Option<Opening>,
}

impl Opener for Keys {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.opening = Some(opening);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for Keys {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let opening = self.opening;
        let popup = opening.as_ref().and_then(|opening| opening.popup);
        let expanded = opening.as_ref().and_then(|opening| opening.expanded);
        let slot = match opening {
            Some(opening) => althar_kit::slot::Slotted {
                popup: opening.popup,
                expanded: opening.expanded,
                description: opening.description,
                focus: Some(opening.focus),
                ..Default::default()
            },
            None => Default::default(),
        };
        let (root, pointer) = Pressable {
            slot,
            ..Pressable::new(
                self.id.clone(),
                self.name,
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "keys")
            .tag("button")
            .attr("type", "button")
            .when(self.lands, |keys| keys.attr("data-lands", ""))
            .when_some(expanded, |keys, open| {
                keys.attr("data-state", if open { "open" } else { "closed" })
            })
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(althar_kit::aria::Aria {
                    has_popup: popup,
                    ..Default::default()
                })
                .observe()
                .into_any_element()
            })
            .children(self.keys)
            .element(Caret::new().open(false))
    }
}

impl RenderOnce for TaskFolders {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.setup.task_folders;
        let id = self.id;
        let p = self.props;
        let sub = |name: &str| ElementId::from((id.clone(), SharedString::from(name.to_string())));
        let asking: Entity<Option<SharedString>> =
            window.use_keyed_state((id.clone(), "asking"), cx, |_, _| None);
        let asking_now = asking.read(cx).clone();

        let goes_sizes: Vec<Option<f64>> = p.goes.iter().map(|one| one.bytes).collect();
        let held_sizes: Vec<Option<f64>> = p.held.iter().map(|one| one.bytes).collect();
        let going = total(&goes_sizes);
        let holding = total(&held_sizes);
        let any = !p.goes.is_empty() || !p.held.is_empty();
        let none = !any && !p.measuring && p.freed.is_none();
        let cleanable = !p.goes.is_empty();

        // Sent here: the well behind the row shows at once, and fades back after a moment.
        let glow = window.use_keyed_state((id.clone(), "glow"), cx, |_, _| None::<bool>);
        let glowing = match (p.lit, *glow.read(cx)) {
            (true, None) => {
                glow.update(cx, |glow, _| *glow = Some(true));
                let glow = glow.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor().timer(GLOW).await;
                        let _ = glow.update(cx, |glow, cx| {
                            *glow = Some(false);
                            cx.notify();
                        });
                    })
                    .detach();
                true
            }
            (true, Some(glowing)) => glowing,
            (false, _) => {
                glow.update(cx, |glow, _| *glow = None);
                false
            }
        };

        // Sent here: Clean up takes focus, else the list of folders, else the wait.
        if p.lit {
            let landed = window.use_keyed_state((id.clone(), "landed"), cx, |_, _| false);
            if !*landed.read(cx) {
                landed.update(cx, |landed, _| *landed = true);
                let target = if cleanable && p.on_clean_up_known(&self.on_clean_up) {
                    Some(focus_handle(&sub("clean"), window, cx))
                } else if any {
                    Some(focus_handle(
                        &(sub("list"), SharedString::from("trigger")).into(),
                        window,
                        cx,
                    ))
                } else {
                    None
                };
                if let Some(target) = target {
                    window.defer(cx, move |window, cx| target.focus(window, cx));
                }
            }
        }

        let wait = p.wait;
        let on_wait = self.on_wait.clone();
        let options = FolderWait::ORDER
            .into_iter()
            .map(|value| SelectOption {
                value: value.as_str().into(),
                label: wait_words(value, &t).0.into(),
                disabled: false,
            })
            .collect::<Vec<_>>();

        let under = (p.listed
            && (p.disk.is_some()
                || any
                || p.measuring
                || p.freed.is_some()
                || p.error.is_some()
                || none))
            .then(|| {
                let width = |n: f64| {
                    let share = match p.disk {
                        Some(disk) if disk.total != 0.0 => n.max(0.0) / disk.total * 100.0,
                        _ => 0.0,
                    };
                    format!("{share}%")
                };
                let bar = p.disk.map(|disk| {
                    el(&STYLES, "bar")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .child(el(&STYLES, "others").tag("i").style(
                            "width",
                            width(disk.used - going.unwrap_or(0.0) - holding.unwrap_or(0.0)),
                        ))
                        .child(
                            el(&STYLES, "heldPart")
                                .tag("i")
                                .style("width", width(holding.unwrap_or(0.0))),
                        )
                        .child(
                            el(&STYLES, "goesPart")
                                .tag("i")
                                .style("width", width(going.unwrap_or(0.0)))
                                .element(Hatch::element(2., 5., 0.)),
                        )
                });

                let mut legend = el(&STYLES, "legend").tag("span");
                if any {
                    let mut keys = Vec::new();
                    let mut name = Vec::new();
                    if !p.goes.is_empty() {
                        let figure = total_words(&goes_sizes, p.measuring, &t);
                        keys.push(
                            el(&STYLES, "key")
                                .tag("span")
                                .child(
                                    el(&STYLES, "hatch")
                                        .tag("i")
                                        .attr("aria-hidden", "true")
                                        .element(Hatch::element(1.5, 3.5, 2.)),
                                )
                                .text(format!("{} ", t.can_go))
                                .child(put_total(El::new().tag("b"), &goes_sizes, p.measuring, &t)),
                        );
                        name.push(format!("{} {}", t.can_go, figure));
                    }
                    if !p.held.is_empty() {
                        let figure = total_words(&held_sizes, p.measuring, &t);
                        keys.push(
                            el(&STYLES, "key")
                                .tag("span")
                                .child(el(&STYLES, "pale").tag("i").attr("aria-hidden", "true"))
                                .text(format!("{} ", t.held))
                                .child(put_total(El::new().tag("b"), &held_sizes, p.measuring, &t)),
                        );
                        name.push(format!("{} {}", t.held, figure));
                    }
                    let list_id = sub("list");
                    let trigger = Keys {
                        id: (list_id.clone(), SharedString::from("keys")).into(),
                        name: name.join(" ").into(),
                        lands: !cleanable,
                        keys,
                        opening: None,
                    };
                    let list = folder_list(
                        &id,
                        &p,
                        &t,
                        &asking,
                        asking_now.clone(),
                        self.on_remove.clone(),
                        self.on_open.clone(),
                        &goes_sizes,
                        &held_sizes,
                        window,
                        cx,
                    );
                    legend = legend.element(
                        Popover::new(list_id, trigger, t.list)
                            .width(480.)
                            .padded(false)
                            .child(list),
                    );
                }
                if none {
                    legend = legend.child(
                        el(&STYLES, "key none")
                            .tag("span")
                            .child(el(&STYLES, "emptyKey").tag("i").attr("aria-hidden", "true"))
                            .text(t.none),
                    );
                }
                if p.measuring && going.is_some() && holding.is_some() {
                    legend = legend.child(El::new().tag("span").text(t.measuring));
                }
                legend = legend.child(el(&STYLES, "grow").tag("span"));
                if let Some(freed) = p.freed {
                    legend = legend.child(El::new().tag("span").text(t.freed(freed)));
                }
                if cleanable && let Some(clean) = self.on_clean_up.clone() {
                    let clean_id = sub("clean");
                    let focus = focus_handle(&clean_id, window, cx);
                    legend = legend.element(
                        Button::new(clean_id, t.clean_up)
                            .size(ButtonSize::Small)
                            .busy(p.busy.as_deref() == Some("clean"))
                            .track_focus(&focus)
                            .on_click(move |_, window, cx| clean(window, cx)),
                    );
                }
                // Sent here: what's under the row comes into view on the page, and again where what loads above moves it.
                // The person's own scrolling moves nothing on the page, so it is theirs.
                let lands = p.lit.then(page_scroll).flatten().map(|scroll| {
                    let at = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| None);
                    canvas(
                        move |bounds, window, cx| {
                            let on_page = bounds.origin.y - scroll.offset().y;
                            if *at.read(cx) != Some(on_page) {
                                at.update(cx, |at, _| *at = Some(on_page));
                                window.defer(cx, move |window, _| {
                                    reveal_in_scroller(&scroll, bounds, Block::Nearest);
                                    window.refresh();
                                });
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                });
                el(&STYLES, "space")
                    .children(bar)
                    .child(legend)
                    .when_some(p.error.clone(), |space, error| {
                        space.element(Problem::new(sub("error"), error).size(ProblemSize::Small))
                    })
                    .when_some(lands, |space, lands| space.element(lands))
            });

        let select_id = sub("wait");
        SettingRow::new(id.clone(), t.title, move |_, _, _| {
            let mut select =
                Select::new(select_id, options, Some(SharedString::from(wait.as_str())))
                    .label(t.title)
                    .width(190.);
            if let Some(on_wait) = on_wait {
                select = select.on_change(move |value, window, cx| {
                    if let Some(value) = FolderWait::from_str(&value) {
                        on_wait(value, window, cx);
                    }
                });
            }
            select.into_any_element()
        })
        .note(wait_words(wait, &t).1)
        .glyph(Icon::new(IconName::Folder).size(15.))
        .when_some(under, |row, under| row.under(under))
        .when(p.lit, |row| row.class(&STYLES, "lit"))
        .when(glowing, |row| {
            row.class(&STYLES, "glow").attr("data-glow", "true")
        })
    }
}

impl TaskFoldersProps {
    fn on_clean_up_known(&self, on: &Option<Nothing>) -> bool {
        on.is_some()
    }
}

/// A choice's name and its line.
fn wait_words(wait: FolderWait, t: &TaskFoldersText) -> (&'static str, &'static str) {
    let one = match wait {
        FolderWait::Smart => t.waits.smart,
        FolderWait::Day => t.waits.day,
        FolderWait::Week => t.waits.week,
        FolderWait::Month => t.waits.month,
        FolderWait::Never => t.waits.never,
    };
    (one.label, one.note)
}

/// What the legend opens: what Clean up takes, then, below a hairline, what is held back.
#[allow(clippy::too_many_arguments)]
fn folder_list(
    id: &ElementId,
    p: &TaskFoldersProps,
    t: &TaskFoldersText,
    asking: &Entity<Option<SharedString>>,
    asking_now: Option<SharedString>,
    on_remove: Option<Folder>,
    on_open: Option<Folder>,
    goes_sizes: &[Option<f64>],
    held_sizes: &[Option<f64>],
    window: &mut Window,
    cx: &mut App,
) -> El {
    let sub = |name: String| ElementId::from((id.clone(), SharedString::from(name)));
    let section = |apart: bool, head: &'static str, sizes: &[Option<f64>]| {
        el(&STYLES, "section")
            .when(apart, |section| section.class(&STYLES, "apart"))
            .tag("section")
            .on(div()
                .id(sub(format!("section-{head}")))
                .role(Role::Region)
                .aria_label(head))
            .observed()
            .child(
                el(&STYLES, "head")
                    .child(
                        el(&STYLES, "eyebrow")
                            .tag("h3")
                            .on(div()
                                .id(sub(format!("eyebrow-{head}")))
                                .role(Role::Heading)
                                .aria_level(3)
                                .aria_label(head.to_uppercase()))
                            .observed()
                            .text(head),
                    )
                    .child(put_total(
                        el(&STYLES, "total").tag("span"),
                        sizes,
                        p.measuring,
                        t,
                    )),
            )
    };
    let mut list = el(&STYLES, "list");
    if !p.goes.is_empty() {
        let rows = el(&STYLES, "rows")
            .tag("ul")
            .on(div().id(sub("goes-rows".into())).role(Role::List))
            .observed()
            .children(p.goes.iter().map(|one| {
                let size = one.bytes.map(sized).unwrap_or_default();
                let row = |outer: El| {
                    outer
                        .child(
                            el(
                                &STYLES,
                                if one.kind == FolderKind::Merged {
                                    "mark merged"
                                } else {
                                    "mark"
                                },
                            )
                            .tag("svg")
                            .styling(Icon::new(kind_glyph(one.kind)).size(11.)),
                        )
                        .child(el(&STYLES, "title").tag("span").text(one.title.clone()))
                        .child(el(&STYLES, "meta").tag("span").text(one.when.clone()))
                        .child(el(&STYLES, "size").tag("span").text(size.clone()))
                };
                let inner = match on_open.clone() {
                    None => row(el(&STYLES, "item")),
                    Some(open) => {
                        let button_id = sub(format!("open-{}", one.id));
                        let task = one.id.clone();
                        let name = [one.title.as_ref(), one.when.as_ref(), size.as_str()]
                            .iter()
                            .filter(|part| !part.is_empty())
                            .copied()
                            .collect::<Vec<_>>()
                            .join(" ");
                        let (root, pointer) = Pressable {
                            on_click: Some(Rc::new(move |_, window, cx| open(&task, window, cx))),
                            ..Pressable::new(
                                button_id.clone(),
                                name.into(),
                                forced::take(Kind::new("button")),
                            )
                        }
                        .build(window, cx);
                        let within =
                            focus_handle(&button_id, window, cx).contains_focused(window, cx);
                        row(el(&STYLES, "item opens")
                            .tag("button")
                            .state(State::FocusWithin, within)
                            .attr("type", "button")
                            .id(button_id)
                            .pointer(pointer)
                            .on(root)
                            .observed())
                    }
                };
                item_of(sub(format!("goes-{}", one.id)), El::new().tag("li")).child(inner)
            }));
        list = list.child(section(false, t.goes_head, goes_sizes).child(rows));
    }
    if !p.held.is_empty() {
        let rows = el(&STYLES, "rows")
            .tag("ul")
            .on(div().id(sub("held-rows".into())).role(Role::List))
            .observed()
            .children(p.held.iter().map(|one| {
                let removable = one.why != HeldWhy::Running && on_remove.is_some();
                let asking_this = asking_now.as_ref() == Some(&one.id);
                let size = one.bytes.map(sized).unwrap_or_default();
                let task = one.id.clone();
                let ask = {
                    let (asking, task) = (asking.clone(), task.clone());
                    move |on: bool, cx: &mut App| {
                        asking.update(cx, |asking, cx| {
                            *asking = on.then(|| task.clone());
                            cx.notify();
                        })
                    }
                };
                let within = focus_handle(&sub(format!("within-{}", one.id)), window, cx);
                let in_focus = within.contains_focused(window, cx);
                let item = el(&STYLES, "item")
                    .state(State::FocusWithin, in_focus)
                    .when(asking_this, |item| item.class(&STYLES, "asking"))
                    .when(removable && !asking_this, |item| {
                        item.class(&STYLES, "removable")
                    })
                    .tag("li")
                    .child(
                        el(&STYLES, "mark warm")
                            .tag("svg")
                            .styling(Icon::new(why_glyph(one.why)).size(11.)),
                    )
                    .child(el(&STYLES, "title").tag("span").text(one.title.clone()))
                    .child(
                        el(&STYLES, "meta why")
                            .tag("span")
                            .attr("title", one.when.clone())
                            .text(why_words(one.why, t)),
                    )
                    .child(el(&STYLES, "size").tag("span").text(size))
                    .when(removable && !asking_this, |item| {
                        let ask = ask.clone();
                        item.child(
                            el(&STYLES, "act").tag("span").element(
                                Button::new(sub(format!("remove-{}", one.id)), t.remove)
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Quiet)
                                    .on_click(move |_, _, cx| ask(true, cx)),
                            ),
                        )
                    })
                    .when(removable && asking_this, |item| {
                        let remove = on_remove.clone().expect("removable has a remove");
                        let (cancel, ask_task) = (ask.clone(), task.clone());
                        let danger = loses(one.why);
                        item.child(
                            el(&STYLES, "ask")
                                .tag("fieldset")
                                .on(div()
                                    .id(sub(format!("ask-{}", one.id)))
                                    .role(Role::Group)
                                    .aria_label(t.remove_named(t.remove, &one.title)))
                                .observed()
                                .child(el(&STYLES, "askWords").tag("span").text(ask_words(
                                    one.why,
                                    one.count.unwrap_or(0.0),
                                    t,
                                )))
                                .element(
                                    LinkButton::new(sub(format!("cancel-{}", one.id)), t.cancel)
                                        .on_click(move |_, _, cx| cancel(false, cx)),
                                )
                                .element(
                                    Button::new(
                                        sub(format!("confirm-{}", one.id)),
                                        if danger { t.remove_anyway } else { t.remove },
                                    )
                                    .size(ButtonSize::Small)
                                    .variant(if danger {
                                        ButtonVariant::Danger
                                    } else {
                                        ButtonVariant::Default
                                    })
                                    .busy(p.busy.as_ref() == Some(&one.id))
                                    .on_click(move |_, window, cx| remove(&ask_task, window, cx)),
                                ),
                        )
                    });
                let item_id = sub(format!("held-{}", one.id));
                item.on(div()
                    .id(item_id)
                    .role(Role::ListItem)
                    .track_focus(&within.tab_stop(false)))
                    .observed()
            }));
        list = list.child(section(!p.goes.is_empty(), t.held_head, held_sizes).child(rows));
    }
    list
}

/// What the engine can't draw, a `repeating-linear-gradient(-45deg, live 0 a, live 28% a b)` (a hatch, and the bar's part
/// of what could go): an SVG pattern of the same stripes, drawn at the box's own size, its phase from the box's
/// bottom right corner where a gradient pointing up and left starts.
struct Hatch {
    /// Where the solid stripe ends and the pale one ends, along the gradient.
    solid: f32,
    period: f32,
    /// The box's corners' radius.
    radius: f32,
}

impl Hatch {
    fn element(solid: f32, period: f32, radius: f32) -> Hatch {
        Hatch {
            solid,
            period,
            radius,
        }
    }
}

impl Element for Hatch {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        use althar_kit::ActiveTheme as _;
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if w <= 0. || h <= 0. {
            return;
        }
        let live = css(colour(cx.theme().tokens.live));
        // Along the gradient, 225° from the pattern's x axis, from the bottom right corner.
        let doc = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\
             <defs><pattern id=\"p\" width=\"{period}\" height=\"{period}\" patternUnits=\"userSpaceOnUse\" \
             patternTransform=\"translate({w} {h}) rotate(225)\">\
             <rect width=\"{solid}\" height=\"{period}\" fill=\"{live}\"/>\
             <rect x=\"{solid}\" width=\"{pale}\" height=\"{period}\" fill=\"{live}\" fill-opacity=\"0.28\"/>\
             </pattern></defs>\
             <rect width=\"{w}\" height=\"{h}\" rx=\"{radius}\" fill=\"url(#p)\"/></svg>",
            period = self.period,
            solid = self.solid,
            pale = self.period - self.solid,
            radius = self.radius,
        );
        Picture::new(doc).paint(id, inspector, bounds, &mut (), &mut (), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Role, ScrollHandle, div, px};
    use serde_json::json;

    use super::*;
    use crate::harness::{after, app, named, open, painted};
    use crate::setting_parts::InSettingsPage;

    #[test]
    fn lists_held_folders_with_nothing_to_press_and_shows_only_when_they_go_where_not_listed() {
        let shown = |props: serde_json::Value| {
            let mut app = app();
            app.update(gpui_kit::base::init);
            let props: TaskFoldersProps = serde_json::from_value(props).expect("props");
            let cx = open(&mut app, move |_, _| {
                div()
                    .w(px(600.))
                    .child(TaskFolders::new("folders", props.clone()).on_wait(|_, _, _| {}))
                    .into_any_element()
            });
            let clean = named(cx, Role::Button, "Clean up").is_some();
            (clean, painted(cx))
        };
        let (clean, _) = shown(json!({
            "wait": "smart",
            "disk": { "total": 100, "used": 50 },
            "goes": [{ "id": "t2", "title": "Old change", "kind": "merged", "when": "5d", "bytes": 20 }],
            "held": [{
                "id": "t1", "title": "Fix the login", "kind": "done", "when": "2d", "bytes": 10,
                "why": "uncommitted", "count": 2
            }],
        }));
        assert!(!clean);
        let (_, said) = shown(json!({ "wait": "week", "disk": null, "listed": false }));
        assert!(!said.contains("No finished tasks’ folders yet"), "{said}");
        assert!(said.contains("Remove finished tasks’ folders"), "{said}");
    }

    #[test]
    fn comes_into_view_on_its_settings_page_when_the_person_is_sent_to_it() {
        let scroll = ScrollHandle::new();
        let mut app = app();
        app.update(gpui_kit::base::init);
        let props: TaskFoldersProps = serde_json::from_value(json!({
            "wait": "smart",
            "disk": { "total": 100, "used": 50 },
            "goes": [{ "id": "t2", "title": "Old change", "kind": "merged", "when": "5d", "bytes": 20 }],
            "held": [],
            "lit": true,
        }))
        .expect("props");
        let tracked = scroll.clone();
        let cx = open(&mut app, move |_, _| {
            let row = TaskFolders::new("folders", props.clone()).on_clean_up(|_, _| {});
            div()
                .id("page")
                .w(px(600.))
                .h(px(120.))
                .overflow_y_scroll()
                .track_scroll(&tracked)
                .child(div().h(px(600.)))
                .child(InSettingsPage::scrolled(tracked.clone(), row))
                .into_any_element()
        });
        painted(cx);
        assert!(scroll.offset().y < px(0.), "{:?}", scroll.offset());
    }

    #[test]
    fn is_lit_for_a_moment_when_the_person_is_sent_to_it() {
        let mut app = app();
        app.update(gpui_kit::base::init);
        let props: TaskFoldersProps = serde_json::from_value(json!({
            "wait": "smart",
            "disk": null,
            "lit": true,
        }))
        .expect("props");
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(600.))
                .child(TaskFolders::new("folders", props.clone()))
                .into_any_element()
        });
        let lit = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| althar_kit::observe::dom(window))
                .iter()
                .any(|one| one.attrs.iter().any(|(name, _)| name == "data-glow"))
        };
        assert!(lit(cx));
        after(Duration::from_millis(1000), cx);
        assert!(lit(cx));
        after(Duration::from_millis(200), cx);
        assert!(!lit(cx));
    }
}
