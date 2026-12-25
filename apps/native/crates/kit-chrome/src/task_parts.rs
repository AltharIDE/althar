//! `chrome/TaskParts`: a task's parts (ADR-097): its worktree, its pull requests, its reviews, the issues it came
//! from, what it runs, what it made. Their own marks sit in the bar just before the faces, the first four, then how
//! many more, one that waits on the person in its colour. The marks open a popover: what waits on the person first,
//! each with its button (Merge and Post it act from the row), then what runs, then the rest as chips. A part opens in
//! place, with a way back: where it stands and what to do with it. Add lists what a task can take on, and a short
//! form for the one picked.
//!
//! [`WorktreeBody`] (`WorktreeBody.tsx`) is the worktree's own body, open in its part; [`PartShots`] and
//! [`PartLines`] are what a part shows.
//!
//! Where the web hands a part's `facts` any node, the native part's facts are words; its `body`, `form` and the
//! consumer's other nodes are elements, made once per frame as the consumer makes its parts.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::focus_handle,
    css::{El, Module, el},
    foundations::{
        Brand, BrandMark, Icon, IconName,
        picture::{Kept, Picture, addressed, data_svg},
    },
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, ClickHandler, CopyButton, CopyText, Field,
        KeyValues, MergeButton, MergeStanding, OWN_ESCAPE, OpenWith, Opener, Opening, Path,
        Placement, Popover, Pressable,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ObjectFit, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    Task, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::OnPress;

static STYLES: Module = Module::new("chrome/TaskParts/TaskParts.module.css");
static WT: Module = Module::new("chrome/TaskParts/WorktreeBody.module.css");

/// The popover's `width={400}`.
const WIDTH: f32 = 400.;

/// What about a part waits on the person, failed, or runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartTone {
    You,
    Bad,
    Live,
}

impl PartTone {
    fn name(self) -> &'static str {
        match self {
            PartTone::You => "you",
            PartTone::Bad => "bad",
            PartTone::Live => "live",
        }
    }
}

/// A part's mark: an icon, or a product's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum PartIcon {
    Icon(IconName),
    Brand(Brand),
}

impl PartIcon {
    /// As the web's `<svg>`, so that what the module says of one (`.chip > svg`) is said of it.
    fn svg(self, size: f32) -> El {
        let mark = El::new().tag("svg");
        match self {
            PartIcon::Brand(brand) => mark.styling(BrandMark::new(brand).size(size - 1.)),
            PartIcon::Icon(icon) => mark.styling(Icon::new(icon).size(size)),
        }
    }
}

/// A button's variant as a part says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PartVariant {
    Signal,
    Quiet,
    Danger,
    #[default]
    Default,
}

impl PartVariant {
    fn button(self) -> ButtonVariant {
        match self {
            PartVariant::Signal => ButtonVariant::Signal,
            PartVariant::Quiet => ButtonVariant::Quiet,
            PartVariant::Danger => ButtonVariant::Danger,
            PartVariant::Default => ButtonVariant::Default,
        }
    }
}

/// What an action that loses something says first.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartConfirm {
    pub says: SharedString,
    pub keep: SharedString,
    pub go: SharedString,
}

/// One action of an open part.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartAction {
    pub label: SharedString,
    pub disabled: bool,
    pub variant: Option<PartVariant>,
    pub icon: Option<IconName>,
    /// It loses something: it says what first, with a way to keep it.
    pub confirm: Option<PartConfirm>,
    /// At the row's end, apart from the others: Remove, Stop.
    pub end: bool,
    /// Its key, said on the button: ⌘D.
    pub kbd: Option<SharedString>,
    /// It is Merge: where its merge stands from the press on (`None` while it has not been pressed).
    #[serde(skip)]
    pub standing: Option<Option<MergeStanding>>,
    #[serde(skip)]
    pub on_click: Option<OnPress>,
    #[serde(skip)]
    pub on_bypass_queue: Option<OnPress>,
}

impl PartAction {
    pub fn new(label: impl Into<SharedString>) -> PartAction {
        PartAction {
            label: label.into(),
            ..PartAction::default()
        }
    }
}

/// What the person does from a part's row, where something waits: Merge, Post it.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartAct {
    pub label: SharedString,
    /// It is Merge when checks pass: once pressed (`standing` waiting), it says so, with Don't merge beside it.
    pub when_green: bool,
    #[serde(skip)]
    pub on_click: Option<OnPress>,
    /// It is Merge, and where its merge stands (`Some(None)`: not pressed yet).
    #[serde(skip)]
    pub standing: Option<Option<MergeStanding>>,
    /// Don't merge, for a merge waiting for its checks.
    #[serde(skip)]
    pub on_leave: Option<OnPress>,
}

/// A task's part: what it is, where it stands, what is done from its row and what it shows open.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskPartModel {
    pub id: SharedString,
    pub icon: PartIcon,
    /// Its name, short: Worktree, #635, DEV-188.
    pub name: SharedString,
    /// Where it stands, in a few words: Open · checks pass.
    pub detail: SharedString,
    pub tone: Option<PartTone>,
    pub act: Option<PartAct>,
    /// Where it stands, as the part says it when open.
    pub facts: Vec<(SharedString, SharedString)>,
    #[serde(skip)]
    pub body: Option<AnyElement>,
    pub actions: Vec<PartAction>,
}

impl Default for TaskPartModel {
    fn default() -> TaskPartModel {
        TaskPartModel {
            id: SharedString::default(),
            icon: PartIcon::Icon(IconName::Folder),
            name: SharedString::default(),
            detail: SharedString::default(),
            tone: None,
            act: None,
            facts: Vec::new(),
            body: None,
            actions: Vec::new(),
        }
    }
}

impl TaskPartModel {
    pub fn new(
        id: impl Into<SharedString>,
        icon: PartIcon,
        name: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> TaskPartModel {
        TaskPartModel {
            id: id.into(),
            icon,
            name: name.into(),
            detail: detail.into(),
            ..TaskPartModel::default()
        }
    }

    /// Something about it waits on the person, or failed.
    fn waits(&self) -> bool {
        matches!(self.tone, Some(PartTone::You | PartTone::Bad))
    }

    /// A part stays in the first group where its merge is under way, or waits for its checks, though it no longer
    /// waits: Merged from its row, it stays while it merges, its Merge answering the press.
    fn stays(&self) -> bool {
        self.waits()
            || matches!(
                self.act.as_ref().and_then(|act| act.standing),
                Some(Some(MergeStanding::Merging | MergeStanding::Waiting))
            )
            || self.act.as_ref().is_some_and(|act| act.on_leave.is_some())
    }
}

/// The form for a kind of part; `done` goes back to the list.
pub type PartForm = Rc<dyn Fn(OnPress) -> AnyElement>;

/// What a task can take on, and the short form for it.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartKind {
    pub kind: SharedString,
    pub icon: Option<IconName>,
    pub name: SharedString,
    pub about: SharedString,
    /// The form for it. Without one, it can't be added here now, and isn't offered.
    #[serde(skip)]
    pub form: Option<PartForm>,
}

/// Pictures as a part shows them: thumbnails, four a row, at most eight, each named by its label.
pub struct PartShots {
    id: ElementId,
    shots: Vec<(SharedString, SharedString, SharedString)>,
}

impl PartShots {
    /// Each shot is its id, its source and its label.
    pub fn new(
        id: impl Into<ElementId>,
        shots: Vec<(SharedString, SharedString, SharedString)>,
    ) -> PartShots {
        PartShots {
            id: id.into(),
            shots,
        }
    }

    pub fn into_el(self) -> El {
        let shots_id = self.id.clone();
        let mut shots = el(&STYLES, "shots").id(self.id);
        for (id, src, label) in self.shots.into_iter().take(8) {
            let id: ElementId = (shots_id.clone(), id).into();
            shots = shots.child(
                El::new()
                    .tag("img")
                    .attr("alt", label.clone())
                    .on(div().id(id).role(Role::Image).aria_label(label))
                    .observed()
                    .when_some(data_svg(&src), |img, svg| {
                        img.element(Picture::new(svg).covering(Kept::Center))
                    })
                    .when_some(addressed(&src), |img, shot| {
                        img.element(shot.size_full().object_fit(ObjectFit::Cover))
                    }),
            );
        }
        shots
    }
}

/// A line of a part: the text, what it says beside it, and what it is.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PartLine(
    pub SharedString,
    pub SharedString,
    #[serde(default)] pub Option<LineKind>,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Path,
    Text,
}

impl PartLine {
    pub fn new(text: impl Into<SharedString>, beside: impl Into<SharedString>) -> PartLine {
        PartLine(text.into(), beside.into(), None)
    }

    /// What it is: as given, else a path where something is beside it (a file with its lines), else text.
    fn kind(&self) -> LineKind {
        self.2.unwrap_or(if self.1.is_empty() {
            LineKind::Text
        } else {
            LineKind::Path
        })
    }
}

/// A part's lines, as a changed file or a failing check's last lines show: the text, what it says beside it, and what
/// it is: a path (shortened by whole folders where narrow) or text (as it comes). With `log`, the text alone as a
/// block.
pub fn part_lines(id: impl Into<ElementId>, lines: Vec<PartLine>, log: bool) -> El {
    let id: ElementId = id.into();
    if log {
        let text: Vec<String> = lines.iter().map(|line| line.0.to_string()).collect();
        // The browser's own face for a `<pre>`, which the module leaves.
        return el(&STYLES, "log")
            .tag("pre")
            .style("font-family", "monospace")
            .text(text.join("\n"));
    }
    let mut files = ul(&STYLES, "files", (id.clone(), "files").into());
    for (at, line) in lines.into_iter().enumerate() {
        let first = match line.kind() {
            LineKind::Path => el(&STYLES, "path")
                .styling(Path::new((id.clone(), format!("path{at}")), line.0.clone())),
            LineKind::Text => el(&STYLES, "plain").tag("span").text(line.0.clone()),
        };
        files = files.child(
            li((id.clone(), format!("li{at}")).into())
                .child(first)
                .child(el(&STYLES, "delta").tag("span").text(line.1.clone())),
        );
    }
    files
}

/// A `<ul>`: a list, as assistive technology reads it.
fn ul(module: &'static Module, class: &'static str, id: ElementId) -> El {
    el(module, class)
        .tag("ul")
        .id(id.clone())
        .on(div().id(id).role(gpui_kit::Role::List))
        .observed()
}

/// A `<li>`: an item of a list.
fn li(id: ElementId) -> El {
    El::new()
        .tag("li")
        .id(id.clone())
        .on(div().id(id).role(gpui_kit::Role::ListItem))
        .observed()
}

/// A button as the parts' popover makes them: its class, its name, what it does.
fn pressed(
    window: &mut Window,
    cx: &mut App,
    id: ElementId,
    class: &'static str,
    name: impl Into<SharedString>,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    pressed_described(window, cx, id, class, name, None, on)
}

/// [`pressed`], with what describes it (its `title`).
fn pressed_described(
    window: &mut Window,
    cx: &mut App,
    id: ElementId,
    class: &'static str,
    name: impl Into<SharedString>,
    description: Option<SharedString>,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let on: ClickHandler = Rc::new(move |_, window, cx| on(window, cx));
    let (root, pointer) = Pressable {
        on_click: Some(on),
        description,
        ..Pressable::new(id.clone(), name.into(), Default::default())
    }
    .build(window, cx);
    el(&STYLES, class)
        .tag("button")
        .id(id)
        .pointer(pointer)
        .on(root)
        .finish(|button| button.aria(Aria::default()).observe().into_any_element())
}

/// Where the popover is: the list, a part open, Add, or the form for a kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    List,
    Part(SharedString),
    Add,
    Form(SharedString),
}

type Viewing = gpui_kit::Entity<View>;

fn go(view: &Viewing, to: View) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.clone();
    move |window, cx| {
        view.update(cx, |view, _| *view = to.clone());
        window.refresh();
    }
}

/// What the popover holds: what waits on the person, what runs, the rest as chips; each opens in place, and Add opens
/// a form.
#[derive(IntoElement)]
pub struct PartsDrill {
    id: ElementId,
    parts: Vec<TaskPartModel>,
    kinds: Vec<PartKind>,
    view: Viewing,
}

impl PartsDrill {
    fn back(&self, window: &mut Window, cx: &mut App, to: View) -> El {
        let t = &words().kit.chrome.task_parts;
        pressed(
            window,
            cx,
            (self.id.clone(), "back").into(),
            "back",
            t.back,
            go(&self.view, to),
        )
        .attr("aria-label", t.back)
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::ChevronL).size(13.)),
        )
    }
}

impl RenderOnce for PartsDrill {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_parts;
        let id = self.id.clone();
        let view = self.view.read(cx).clone();
        let addable: Vec<usize> = (0..self.kinds.len())
            .filter(|at| self.kinds[*at].form.is_some())
            .collect();

        if let View::Part(part_id) = &view
            && let Some(at) = self.parts.iter().position(|one| one.id == *part_id)
        {
            let mut part = self.parts.swap_remove(at);
            let head = el(&STYLES, "head")
                .child(self.back(window, cx, View::List))
                .child({
                    let mut glyph = el(&STYLES, "headGlyph").tag("span");
                    if let Some(tone) = part.tone {
                        glyph = glyph.attr("data-tone", tone.name());
                    }
                    glyph.child(part.icon.svg(14.))
                })
                .child(el(&STYLES, "headName").tag("span").text(part.name.clone()))
                .child({
                    let mut detail = el(&STYLES, "headDetail").tag("span");
                    if let Some(tone) = part.tone {
                        detail = detail.attr("data-tone", tone.name());
                    }
                    detail.text(part.detail.clone())
                });
            let body = part_view(el(&STYLES, "body"), &id, &mut part, window, cx);
            return el(&STYLES, "list").child(head).child(body);
        }

        if matches!(view, View::Add | View::Form(_)) {
            let kind = match &view {
                View::Form(kind) => addable
                    .iter()
                    .copied()
                    .find(|at| self.kinds[*at].kind == *kind),
                _ => None,
            };
            let back = self.back(
                window,
                cx,
                if kind.is_some() {
                    View::Add
                } else {
                    View::List
                },
            );
            let mut head = el(&STYLES, "head").child(back);
            if let Some(kind) = kind
                && let Some(icon) = self.kinds[kind].icon
            {
                head = head.child(
                    el(&STYLES, "headGlyph")
                        .tag("span")
                        .glyph(Icon::new(icon).size(13.)),
                );
            }
            head = head.child(el(&STYLES, "headName").tag("span").text(match kind {
                Some(kind) => self.kinds[kind].name.clone(),
                None => t.add.into(),
            }));
            let body = match kind {
                None => {
                    let mut pick = ul(&STYLES, "pick", (id.clone(), "pick").into());
                    for at in addable {
                        let one = &self.kinds[at];
                        let mut row = pressed(
                            window,
                            cx,
                            (id.clone(), format!("pick-{}", one.kind)).into(),
                            "pickRow",
                            format!("{} {}", one.name, one.about),
                            go(&self.view, View::Form(one.kind.clone())),
                        );
                        if let Some(icon) = one.icon {
                            row =
                                row.child(El::new().tag("svg").styling(Icon::new(icon).size(13.)));
                        }
                        pick = pick.child(
                            li((id.clone(), format!("pick-li-{}", one.kind)).into()).child(
                                row.child(
                                    el(&STYLES, "pickName").tag("span").text(one.name.clone()),
                                )
                                .child(
                                    el(&STYLES, "pickAbout").tag("span").text(one.about.clone()),
                                ),
                            ),
                        );
                    }
                    pick
                }
                Some(kind) => {
                    let done: OnPress = {
                        let to = go(&self.view, View::List);
                        Rc::new(move |window, cx| to(window, cx))
                    };
                    let form = self.kinds[kind].form.clone();
                    let mut body = El::new();
                    if let Some(form) = form {
                        body = body.element(form(done));
                    }
                    body
                }
            };
            return el(&STYLES, "list")
                .child(head)
                .child(el(&STYLES, "body").child(body));
        }

        // The list: what waits (or merges), what runs, the rest as chips.
        let (now, rest): (Vec<_>, Vec<_>) = self.parts.into_iter().partition(|one| one.stays());
        let (live, rest): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|one| one.tone == Some(PartTone::Live));
        let mut list = el(&STYLES, "list").child({
            let mut head =
                el(&STYLES, "listHead").child(el(&STYLES, "listTitle").tag("span").text(t.parts));
            if !addable.is_empty() {
                head = head.child(
                    pressed(
                        window,
                        cx,
                        (id.clone(), "add").into(),
                        "add",
                        t.add,
                        go(&self.view, View::Add),
                    )
                    .child(
                        El::new()
                            .tag("svg")
                            .styling(Icon::new(IconName::Plus).size(12.)),
                    )
                    .text(t.add),
                );
            }
            head
        });
        if !now.is_empty() {
            let mut waits = el(&STYLES, "waitsOn").tag("section");
            for one in now {
                let open = go(&self.view, View::Part(one.id.clone()));
                let open: OnPress = Rc::new(move |window, cx| open(window, cx));
                waits = waits.child(wait_row(&id, one, open, window, cx));
            }
            list = list.child(waits);
        }
        if !live.is_empty() {
            let mut items = ul(&STYLES, "items", (id.clone(), "items").into());
            for one in live {
                let mut item = pressed(
                    window,
                    cx,
                    (id.clone(), format!("item-{}", one.id)).into(),
                    "item",
                    format!("{} {}", one.name, one.detail),
                    go(&self.view, View::Part(one.id.clone())),
                );
                if let Some(tone) = one.tone {
                    item = item.attr("data-tone", tone.name());
                }
                items = items.child(
                    li((id.clone(), format!("item-li-{}", one.id)).into()).child(
                        item.child(
                            el(&STYLES, "itemGlyph")
                                .tag("span")
                                .child(one.icon.svg(13.)),
                        )
                        .child(el(&STYLES, "itemName").tag("span").text(one.name.clone()))
                        .child(
                            el(&STYLES, "itemDetail")
                                .tag("span")
                                .text(one.detail.clone()),
                        ),
                    ),
                );
            }
            list = list.child(el(&STYLES, "group").tag("section").child(items));
        }
        if !rest.is_empty() {
            let mut chips = ul(&STYLES, "chips", (id.clone(), "chips").into());
            for one in rest {
                chips = chips.child(
                    li((id.clone(), format!("chip-li-{}", one.id)).into()).child(
                        pressed_described(
                            window,
                            cx,
                            (id.clone(), format!("chip-{}", one.id)).into(),
                            "chip",
                            one.name.clone(),
                            Some(one.detail.clone()),
                            go(&self.view, View::Part(one.id.clone())),
                        )
                        .attr("title", one.detail.clone())
                        .child(one.icon.svg(12.))
                        .child(El::new().tag("span").text(one.name.clone())),
                    ),
                );
            }
            list = list.child(chips);
        }
        list
    }
}

/// A row of what waits: its mark, its name and where it stands (which open it), and its act.
fn wait_row(
    id: &ElementId,
    one: TaskPartModel,
    open: OnPress,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let row_id: ElementId = (id.clone(), format!("wait-{}", one.id)).into();
    let opening = open.clone();
    let mut row = el(&STYLES, "waitRow").id(row_id.clone());
    if let Some(tone) = one.tone {
        row = row.attr("data-tone", tone.name());
    }
    row = row.child(
        el(&STYLES, "itemGlyph")
            .tag("span")
            .child(one.icon.svg(14.)),
    );
    row = row.child(
        pressed(
            window,
            cx,
            (row_id.clone(), "open").into(),
            "waitOpen",
            format!("{} {}", one.name, one.detail),
            move |window, cx| opening(window, cx),
        )
        .child(el(&STYLES, "itemName").tag("span").text(one.name.clone()))
        .child(
            el(&STYLES, "itemDetail")
                .tag("span")
                .text(one.detail.clone()),
        ),
    );
    if let Some(act) = one.act {
        let run = act.on_click.clone().unwrap_or(open);
        row = match act.standing {
            Some(standing) => {
                let mut merge = MergeButton::new((row_id.clone(), "act"))
                    .size(ButtonSize::Small)
                    .standing(standing)
                    .words(act.label.clone())
                    .when(act.when_green, |merge| merge.when_green(true))
                    .on_merge(move |window, cx| run(window, cx));
                if let Some(leave) = act.on_leave.clone() {
                    merge = merge.on_leave(move |window, cx| leave(window, cx));
                }
                row.element(merge)
            }
            None => row.element(
                Button::new((row_id.clone(), "act"), act.label.clone())
                    .size(ButtonSize::Small)
                    .when(one.tone == Some(PartTone::You), |button| {
                        button.variant(ButtonVariant::Signal)
                    })
                    .on_click(move |_, window, cx| run(window, cx)),
            ),
        };
    }
    row
}

/// A part open: its facts, what it shows, and its actions, or the question an action that loses something asks, as
/// children of its `.body` grid (`view`).
fn part_view(
    mut view: El,
    id: &ElementId,
    part: &mut TaskPartModel,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let base: ElementId = (id.clone(), format!("part-{}", part.id)).into();
    let sure = window.use_keyed_state((base.clone(), "sure"), cx, |_, _| None::<Asked>);
    let asking = sure.read(cx).clone();
    if !part.facts.is_empty() {
        let items = part
            .facts
            .iter()
            .map(|(key, value)| (key.clone(), div().child(value.clone()).into_any_element()));
        view = view.element(KeyValues::new(items).key_width(74.).text_size(px(12.5)));
    }
    if let Some(body) = part.body.take() {
        view = view.element(body);
    }
    // The action it was asked of, wherever its part has it by now: one gone asks nothing.
    let confirm = asking.and_then(|asked| {
        (part.actions.iter()).find_map(|action| {
            let confirm = action.confirm.clone()?;
            (asked == (action.label.clone(), confirm.says.clone()))
                .then(|| (confirm, action.on_click.clone()))
        })
    });
    if let Some((confirm, run)) = confirm {
        let (keep, go_on) = (sure.clone(), sure.clone());
        view.child(
            el(&STYLES, "sure")
                .child(El::new().tag("span").text(confirm.says))
                .element(
                    Button::new((base.clone(), "keep"), confirm.keep)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| {
                            keep.update(cx, |sure, _| *sure = None);
                            window.refresh();
                        }),
                )
                .element(
                    Button::new((base.clone(), "go"), confirm.go)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Danger)
                        .on_click(move |_, window, cx| {
                            go_on.update(cx, |sure, _| *sure = None);
                            window.refresh();
                            if let Some(run) = &run {
                                run(window, cx);
                            }
                        }),
                ),
        )
    } else if !part.actions.is_empty() {
        let mut acts = el(&STYLES, "acts");
        for (at, action) in std::mem::take(&mut part.actions).into_iter().enumerate() {
            acts = acts.child_act(action_button(&base, at, action, &sure));
        }
        view.child(acts)
    } else {
        view
    }
}

/// The action being asked of, by what it says and what it asks.
type Asked = (SharedString, SharedString);

/// An El holds children that are Els: an action is a Button or a MergeButton, held as an element.
trait ChildAct {
    fn child_act(self, act: (AnyElement, bool)) -> El;
}

impl ChildAct for El {
    fn child_act(self, (act, end): (AnyElement, bool)) -> El {
        match end {
            true => self.child(el(&STYLES, "end").element(act)),
            false => self.element(act),
        }
    }
}

/// One action of an open part; one that loses something asks first, in place.
fn action_button(
    base: &ElementId,
    at: usize,
    action: PartAction,
    sure: &gpui_kit::Entity<Option<Asked>>,
) -> (AnyElement, bool) {
    let id: ElementId = (base.clone(), format!("act{at}")).into();
    let variant = action.variant.unwrap_or_default();
    let on = action.on_click.clone();
    if action.on_bypass_queue.is_some() || action.standing.is_some() {
        let mut merge = MergeButton::new(id)
            .size(ButtonSize::Small)
            .variant(match variant {
                PartVariant::Danger => ButtonVariant::Default,
                other => other.button(),
            })
            .standing(action.standing.flatten())
            .words(action.label)
            .on_merge(move |window, cx| {
                if let Some(on) = &on {
                    on(window, cx);
                }
            });
        if let Some(bypass) = action.on_bypass_queue {
            merge = merge.on_bypass_queue(move |window, cx| bypass(window, cx));
        }
        return (merge.into_any_element(), false);
    }
    let asks =
        (action.confirm.as_ref()).map(|confirm| (action.label.clone(), confirm.says.clone()));
    let sure = sure.clone();
    let mut button = Button::new(id, action.label)
        .size(ButtonSize::Small)
        .variant(variant.button())
        .disabled(action.disabled)
        .on_click(move |_, window, cx| {
            if let Some(asks) = &asks {
                sure.update(cx, |sure, _| *sure = Some(asks.clone()));
                window.refresh();
            } else if let Some(on) = &on {
                on(window, cx);
            }
        });
    if let Some(icon) = action.icon {
        button = button.icon(icon);
    }
    if let Some(kbd) = action.kbd {
        button = button.kbd(kbd);
    }
    (button.into_any_element(), action.end)
}

/// The parts' own marks, the first four, then how many more; one that waits on the person in its colour.
struct Stack {
    id: ElementId,
    shown: Vec<(PartIcon, Option<PartTone>)>,
    more: usize,
    count: usize,
    waiting: bool,
}

impl althar_kit::primitives::Presses for Stack {}

impl Opener for Stack {
    fn opening(self, opening: Opening) -> (AnyElement, bool) {
        (StackButton(self, opening).into_any_element(), true)
    }
}

#[derive(IntoElement)]
struct StackButton(Stack, Opening);

impl RenderOnce for StackButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let StackButton(stack, opening) = self;
        let t = &words().kit.chrome.task_parts;
        let name: SharedString = match stack.count {
            0 => t.label.into(),
            count => t.stack(count as f64, stack.waiting).into(),
        };
        let expanded = opening.expanded == Some(true);
        let (root, pointer) = Pressable {
            slot: Slotted::from(&opening),
            ..Pressable::new(stack.id.clone(), name, Default::default())
        }
        .build(window, cx);
        let popup = opening.popup;
        let mut button = el(&STYLES, "stack")
            .tag("button")
            .id(stack.id)
            .pointer(pointer)
            .when(expanded, |button| button.attr("aria-expanded", "true"))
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
        if stack.count == 0 {
            return button.child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Plus).size(13.)),
            );
        }
        for (icon, tone) in stack.shown {
            let mut glyph = el(&STYLES, "stackGlyph").tag("span");
            if let Some(tone) = tone {
                glyph = glyph.attr("data-tone", tone.name());
            }
            button = button.child(glyph.child(icon.svg(13.)));
        }
        if stack.more > 0 {
            button = button.child(
                el(&STYLES, "stackMore")
                    .tag("span")
                    .text(format!("+{}", stack.more)),
            );
        }
        button
    }
}

/// The task's parts, in the bar just before the faces: `TaskParts::new("parts", parts, kinds)`.
#[derive(IntoElement)]
pub struct TaskParts {
    id: ElementId,
    parts: Vec<TaskPartModel>,
    kinds: Vec<PartKind>,
}

impl TaskParts {
    pub fn new(
        id: impl Into<ElementId>,
        parts: Vec<TaskPartModel>,
        kinds: Vec<PartKind>,
    ) -> TaskParts {
        TaskParts {
            id: id.into(),
            parts,
            kinds,
        }
    }
}

impl RenderOnce for TaskParts {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.task_parts;
        if self.parts.is_empty() && self.kinds.iter().all(|one| one.form.is_none()) {
            return div().into_any_element();
        }
        // Waiting ones first, then the rest, the first four.
        let waiting = self.parts.iter().any(TaskPartModel::waits);
        let mut ordered: Vec<&TaskPartModel> =
            self.parts.iter().filter(|one| one.waits()).collect();
        ordered.extend(self.parts.iter().filter(|one| !one.waits()));
        let shown: Vec<(PartIcon, Option<PartTone>)> = ordered
            .iter()
            .take(4)
            .map(|one| (one.icon, one.tone))
            .collect();
        let stack = Stack {
            id: (self.id.clone(), "stack").into(),
            more: self.parts.len().saturating_sub(shown.len()),
            count: self.parts.len(),
            shown,
            waiting,
        };
        let view = window.use_keyed_state((self.id.clone(), "view"), cx, |_, _| View::List);
        // Shut, the popover forgets where it was, as its content unmounts.
        let forget = view.clone();
        Popover::new(
            self.id.clone(),
            OpenWith(Box::new(move |opening| stack.opening(opening))),
            t.label,
        )
        .placement(Placement::Below)
        .align(Align::End)
        .width(WIDTH)
        .padded(false)
        .on_open_change(move |open, _, cx| {
            if !open {
                forget.update(cx, |view, _| *view = View::List);
            }
        })
        .child(PartsDrill {
            id: self.id,
            parts: self.parts,
            kinds: self.kinds,
            view,
        })
        .into_any_element()
    }
}

// ---- WorktreeBody

/// A file a worktree changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeFile {
    pub path: SharedString,
    pub add: u32,
    pub del: u32,
    pub binary: bool,
}

/// What a story's JSON gives a worktree body, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeBodyProps {
    pub branch: Option<SharedString>,
    /// The branch it goes into: main, release/0.8.0.
    pub target: Option<SharedString>,
    /// Its folder here, or where it is in words (a worker's name), as `place`.
    pub folder: Option<SharedString>,
    pub place: Option<SharedString>,
    pub files: Vec<WorktreeFile>,
    /// What working toward another does for this task, in one line.
    pub toward_note: Option<SharedString>,
}

/// Points it at another branch, and answers, once it is known, why it was refused, if it was.
pub type OnToward = Rc<dyn Fn(&str, &mut Window, &mut App) -> Task<Option<SharedString>>>;

/// What the form keeps while it is open.
struct Toward {
    open: bool,
    /// Focus goes into the field as it is next drawn.
    asked: Rc<Cell<bool>>,
    typed: SharedString,
    refused: Option<SharedString>,
    listed: bool,
}

impl Default for Toward {
    fn default() -> Toward {
        Toward {
            open: false,
            asked: Rc::new(Cell::new(false)),
            typed: SharedString::default(),
            refused: None,
            listed: false,
        }
    }
}

/// `<span aria-live="polite">`: where the web's CopyButton says it copied, after its button. Empty until then, it is
/// still the line's last item, a gap from the button before it.
fn copied_said() -> El {
    El::new().tag("span").attr("aria-live", "polite")
}

/// A text that shortens in its middle, keeping its start and its last `keep` characters.
fn middle(text: &SharedString, keep: usize, class: &'static str) -> El {
    let chars: Vec<char> = text.chars().collect();
    let cut = chars.len().saturating_sub(keep);
    let (start, tail): (String, String) =
        (chars[..cut].iter().collect(), chars[cut..].iter().collect());
    el(&WT, "middle")
        .class(&WT, class)
        .tag("span")
        .attr("title", text.clone())
        .child(el(&WT, "start").tag("span").text(start))
        .child(el(&WT, "tail").tag("span").text(tail))
}

/// A folder keeps its last name whole: …/althar. Past any slashes it ends with, to its last separator, at most 28.
pub fn folder_tail(path: &str) -> usize {
    let chars: Vec<char> = path.chars().collect();
    let mut end = chars.len();
    while end > 0 && matches!(chars[end - 1], '/' | '\\') {
        end -= 1;
    }
    match chars[..end].iter().rposition(|c| matches!(c, '/' | '\\')) {
        None => chars.len(),
        Some(at) => (chars.len() - at).min(28),
    }
}

/// A task's worktree, open in its parts: its branch and the branch it goes into on one line, its folder under it;
/// what it changed as one bar, its lines added and removed, opening into the files. A long branch or folder keeps
/// both its ends and shortens in the middle, whole on hover and copied whole. Pressing the branch it goes into asks
/// for another, with the one line that holds for it.
#[derive(IntoElement)]
pub struct WorktreeBody {
    id: ElementId,
    props: WorktreeBodyProps,
    on_toward: Option<OnToward>,
}

impl WorktreeBody {
    pub fn new(id: impl Into<ElementId>, props: WorktreeBodyProps) -> WorktreeBody {
        WorktreeBody {
            id: id.into(),
            props,
            on_toward: None,
        }
    }

    pub fn on_toward(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) -> Task<Option<SharedString>> + 'static,
    ) -> WorktreeBody {
        self.on_toward = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for WorktreeBody {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.chrome.worktree_body;
        let id = self.id;
        let props = self.props;
        let state = window.use_keyed_state((id.clone(), "toward"), cx, |_, _| Toward::default());
        let (open, listed, typed, refused) = {
            let kept = state.read(cx);
            (
                kept.open,
                kept.listed,
                kept.typed.clone(),
                kept.refused.clone(),
            )
        };
        let target_focus = focus_handle(&(id.clone(), "target").into(), window, cx);
        let added: u32 = props
            .files
            .iter()
            .filter(|f| !f.binary)
            .map(|f| f.add)
            .sum();
        let removed: u32 = props
            .files
            .iter()
            .filter(|f| !f.binary)
            .map(|f| f.del)
            .sum();
        let lines = added + removed;
        let toggler = self.on_toward.is_some();

        let mut where_ = el(&WT, "where");
        if props.branch.is_some() || props.target.is_some() || toggler {
            let mut flow = el(&WT, "flow").child(
                el(&WT, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Branch).size(12.)),
            );
            if let Some(branch) = &props.branch {
                flow = flow.child(middle(branch, 14, "branch"));
            }
            if props.target.is_some() || toggler {
                flow = flow.child(
                    el(&WT, "arrow")
                        .tag("svg")
                        .styling(Icon::new(IconName::Arrow).size(11.)),
                );
            }
            if !toggler {
                if let Some(target) = &props.target {
                    flow = flow.child(
                        el(&WT, "target")
                            .tag("span")
                            .attr("title", target.clone())
                            .child(El::new().tag("code").text(target.clone())),
                    );
                }
            } else {
                let toggle = {
                    let state = state.clone();
                    move |window: &mut Window, cx: &mut App| {
                        state.update(cx, |kept, _| {
                            kept.open = !kept.open;
                            kept.asked.set(kept.open);
                        });
                        window.refresh();
                    }
                };
                let name: SharedString = match &props.target {
                    Some(target) => t.change_target(target).into(),
                    None => t.toward_other.into(),
                };
                let mut button = pressed_wt(
                    window,
                    cx,
                    (id.clone(), "target").into(),
                    "target",
                    name,
                    None,
                    Some(target_focus.clone()),
                    Some(open),
                    toggle,
                );
                button = match &props.target {
                    Some(target) => button
                        .attr("title", target.clone())
                        .child(El::new().tag("code").text(target.clone())),
                    None => button.child(El::new().tag("span").text(t.toward_other)),
                };
                flow = flow.child(
                    button.child(
                        El::new().tag("svg").styling(
                            Icon::new(if open {
                                IconName::ChevronU
                            } else {
                                IconName::ChevronD
                            })
                            .size(10.),
                        ),
                    ),
                );
            }
            if let Some(branch) = &props.branch {
                flow = flow.child(
                    el(&WT, "copy").element(
                        CopyButton::new((id.clone(), "copy-branch"), branch.clone())
                            .ghost(true)
                            .text(CopyText {
                                copy: Some(t.copy_branch.into()),
                                ..CopyText::default()
                            }),
                    ),
                );
                flow = flow.child(copied_said());
            }
            where_ = where_.child(flow);
        }
        if props.folder.is_some() || props.place.is_some() {
            let mut flow = el(&WT, "flow").child(
                el(&WT, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Folder).size(12.)),
            );
            flow = match &props.folder {
                None => flow.child(
                    el(&WT, "place")
                        .tag("span")
                        .text(props.place.clone().unwrap_or_default()),
                ),
                Some(folder) => flow
                    .child(middle(folder, folder_tail(folder), "folder"))
                    .child(
                        el(&WT, "copy").element(
                            CopyButton::new((id.clone(), "copy-folder"), folder.clone())
                                .ghost(true)
                                .text(CopyText {
                                    copy: Some(t.copy_folder.into()),
                                    ..CopyText::default()
                                }),
                        ),
                    )
                    .child(copied_said()),
            };
            where_ = where_.child(flow);
        }
        let mut body = el(&WT, "body").child(where_);

        if open && let Some(on_toward) = self.on_toward {
            body = body.child(toward_form(
                &id,
                target_focus.clone(),
                &state,
                &typed,
                refused,
                props.toward_note.clone(),
                on_toward,
                cx,
            ));
        }

        if !props.files.is_empty() {
            let count = props.files.len();
            let toggle = {
                let state = state.clone();
                move |window: &mut Window, cx: &mut App| {
                    state.update(cx, |kept, _| kept.listed = !kept.listed);
                    window.refresh();
                }
            };
            let name: SharedString = match listed {
                true => t.hide_files.into(),
                false => t.show_files(count as f64).into(),
            };
            let grow = |share: u32| share.to_string();
            let stat = pressed_wt(
                window,
                cx,
                (id.clone(), "stat").into(),
                "stat",
                name,
                None,
                None,
                Some(listed),
                toggle,
            )
            .child(el(&WT, "statCount").tag("span").text(t.files(count as f64)))
            .child(el(&WT, "add").tag("span").text(format!("+{added}")))
            .child(el(&WT, "del").tag("span").text(format!("−{removed}")))
            .child(
                el(&WT, "meter")
                    .tag("span")
                    .child(el(&WT, "meterAdd").tag("span").style(
                        "flex-grow",
                        if lines == 0 { "1".into() } else { grow(added) },
                    ))
                    .child(el(&WT, "meterDel").tag("span").style(
                        "flex-grow",
                        if lines == 0 {
                            "0".into()
                        } else {
                            grow(removed)
                        },
                    )),
            )
            .child(
                el(&WT, "statChevron").tag("svg").styling(
                    Icon::new(if listed {
                        IconName::ChevronU
                    } else {
                        IconName::ChevronD
                    })
                    .size(11.),
                ),
            );
            let mut changes = el(&WT, "changes").child(stat);
            if listed {
                let mut files = ul(&WT, "files", (id.clone(), "files").into());
                for (at, file) in props.files.iter().enumerate() {
                    let mut line = li((id.clone(), format!("file-li{at}")).into()).child(
                        el(&WT, "path").styling(Path::new(
                            (id.clone(), format!("file{at}")),
                            file.path.clone(),
                        )),
                    );
                    if !file.binary {
                        line = line.child(
                            el(&WT, "delta")
                                .tag("span")
                                .child(el(&WT, "add").tag("span").text(format!("+{}", file.add)))
                                .child(el(&WT, "del").tag("span").text(format!("−{}", file.del))),
                        );
                    }
                    files = files.child(line);
                }
                changes = changes.child(files);
            }
            body = body.child(changes);
        }
        body
    }
}

/// A button of the worktree's body.
#[allow(clippy::too_many_arguments)]
fn pressed_wt(
    window: &mut Window,
    cx: &mut App,
    id: ElementId,
    class: &'static str,
    name: impl Into<SharedString>,
    description: Option<SharedString>,
    focus: Option<gpui_kit::FocusHandle>,
    expanded: Option<bool>,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> El {
    let on: ClickHandler = Rc::new(move |_, window, cx| on(window, cx));
    let (root, pointer) = Pressable {
        on_click: Some(on),
        description,
        focus,
        expanded,
        ..Pressable::new(id.clone(), name.into(), Default::default())
    }
    .build(window, cx);
    el(&WT, class)
        .tag("button")
        .id(id)
        .when_some(expanded, |button, expanded| {
            button.attr("aria-expanded", if expanded { "true" } else { "false" })
        })
        .pointer(pointer)
        .on(root)
        .finish(|button| button.aria(Aria::default()).observe().into_any_element())
}

/// The form that points it at another branch: a field, its button, and the one line that holds for it, or why it was
/// refused. It closes at the press, its name kept; a refusal opens it again with the name and the reason.
#[allow(clippy::too_many_arguments)]
fn toward_form(
    id: &ElementId,
    target: gpui_kit::FocusHandle,
    state: &gpui_kit::Entity<Toward>,
    typed: &SharedString,
    refused: Option<SharedString>,
    note: Option<SharedString>,
    on_toward: OnToward,
    cx: &mut App,
) -> El {
    let t = &words().kit.chrome.worktree_body;
    let asked = state.read(cx).asked.clone();
    let submit: OnPress = Rc::new({
        let (state, on_toward, target) = (state.clone(), on_toward.clone(), target.clone());
        move |window: &mut Window, cx: &mut App| {
            let name = state.read(cx).typed.trim().to_string();
            if name.is_empty() {
                return;
            }
            state.update(cx, |kept, _| {
                kept.refused = None;
                kept.open = false;
                kept.typed = name.clone().into();
            });
            target.focus(window, cx);
            window.refresh();
            let (answer, state) = (on_toward(&name, window, cx), state.downgrade());
            window
                .spawn(cx, async move |cx| {
                    let refused = answer.await;
                    let _ = state.update_in(cx, |kept, window, _| {
                        match refused {
                            // Another is being written, or was asked for since: why this one was refused isn't its.
                            Some(_) if kept.typed.trim() != name => {}
                            None if kept.typed.trim() == name => {
                                kept.typed = SharedString::default();
                            }
                            None => {}
                            Some(why) => {
                                kept.refused = Some(why);
                                kept.open = true;
                                kept.asked.set(true);
                            }
                        }
                        window.refresh();
                    });
                })
                .detach();
            window.refresh();
        }
    });
    let blank = typed.trim().is_empty();
    let field = {
        let state = state.clone();
        let mut field = Field::new((id.clone(), "toward-field"))
            .spell_check(false)
            .placeholder(t.toward_field)
            .aria_label(t.toward_field)
            .default_value(typed.to_string())
            .invalid(refused.is_some())
            .focus_when(asked)
            .on_change(move |value, window, cx| {
                state.update(cx, |kept, _| {
                    kept.typed = value.clone();
                    kept.refused = None;
                });
                window.refresh();
            });
        if let Some(why) = &refused {
            field = field.description(why.clone());
        }
        field
    };
    let button = {
        let submit = submit.clone();
        Button::new((id.clone(), "toward-go"), t.toward_it)
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Signal)
            .disabled(blank)
            .on_click(move |_, window, cx| submit(window, cx))
    };
    // The form's own keys: Enter submits it, as an `<input>`'s form does, and Escape closes it, taking the key from
    // whatever would shut the popover.
    let keys = {
        let (state, submit) = (state.clone(), submit.clone());
        div()
            .id((id.clone(), "toward-keys"))
            .flex_1()
            .min_w(px(0.))
            .key_context(OWN_ESCAPE)
            .capture_key_down(
                move |event, window, cx| match event.keystroke.key.as_str() {
                    "enter" => {
                        submit(window, cx);
                        cx.stop_propagation();
                    }
                    "escape" => {
                        state.update(cx, |kept, _| kept.open = false);
                        target.focus(window, cx);
                        window.refresh();
                        cx.stop_propagation();
                    }
                    _ => {}
                },
            )
            .child(field)
    };
    let mut form = el(&WT, "toward")
        .tag("form")
        .child(el(&WT, "towardRow").element(keys).element(button));
    form = match (refused, note) {
        (Some(why), _) => form.child(
            el(&WT, "refused")
                .tag("p")
                .id((id.clone(), "refused"))
                .on(div()
                    .id((id.clone(), "refused"))
                    .role(gpui_kit::Role::Alert))
                // `role="alert"`, which Chromium reads as assertive.
                .finish(|alert| {
                    alert
                        .aria(Aria {
                            live: Some(althar_kit::aria::Live::Assertive),
                            ..Aria::default()
                        })
                        .observe()
                        .into_any_element()
                })
                .text(why),
        ),
        (None, Some(note)) => form.child(el(&WT, "note").tag("p").text(note)),
        (None, None) => form,
    };
    form
}

#[cfg(test)]
mod tests {
    use gpui_kit::{IntoElement, Role};

    use super::*;
    use crate::run_button::harness::{self, Calls};

    fn part(id: &str) -> TaskPartModel {
        TaskPartModel::new(
            id.to_string(),
            PartIcon::Icon(IconName::Pr),
            format!("#{id}"),
            "Open",
        )
    }

    fn drawn(
        parts: impl Fn() -> Vec<TaskPartModel> + 'static,
        kinds: impl Fn() -> Vec<PartKind> + 'static,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement {
        move |_, _| TaskParts::new("parts", parts(), kinds()).into_any_element()
    }

    fn kind(name: &str, form: bool) -> PartKind {
        PartKind {
            kind: name.to_string().into(),
            icon: Some(IconName::Pr),
            name: format!("A {name}").into(),
            about: "Opened".into(),
            form: form.then(|| -> PartForm {
                Rc::new(|done: OnPress| {
                    let _ = done;
                    div().child("The form").into_any_element()
                })
            }),
        }
    }

    /// Four marks, what waits first, and how many more; and it says when something waits.
    #[test]
    fn shows_four_marks_what_waits_first_and_how_many_more() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            drawn(
                || {
                    let mut waiting = part("5");
                    waiting.tone = Some(PartTone::You);
                    vec![
                        part("1"),
                        part("2"),
                        part("3"),
                        part("4"),
                        waiting,
                        part("6"),
                    ]
                },
                Vec::new,
            ),
        );
        assert!(harness::has(
            cx,
            Role::Button,
            "Parts, 6, something waits on you"
        ));
        assert_eq!(harness::texts(cx), ["+2"]);
    }

    /// With no parts, Add sits behind a plus; with nothing to add, nothing at all.
    #[test]
    fn with_no_parts_offers_add_behind_a_plus_and_with_nothing_to_add_nothing() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, drawn(Vec::new, || vec![kind("pr", true)]));
        harness::press(cx, Role::Button, "This task’s parts");
        assert!(harness::has(cx, Role::Button, "Add"));

        let mut app = harness::app();
        let cx = harness::open(&mut app, drawn(Vec::new, || vec![kind("pr", false)]));
        assert!(harness::nodes(cx).is_empty());
    }

    /// Acts from the row of what waits, and opens the part where its act does nothing of its own; Back returns.
    #[test]
    fn acts_from_the_row_and_opens_the_part_where_its_act_does_nothing() {
        let calls = Calls::default();
        let mut app = harness::app();
        let seen = calls.clone();
        let cx = harness::open(
            &mut app,
            drawn(
                move || {
                    let seen = seen.clone();
                    let mut merge = part("635");
                    merge.tone = Some(PartTone::You);
                    merge.act = Some(PartAct {
                        label: "Merge".into(),
                        on_click: Some(Rc::new(move |_, _| seen.push("merge"))),
                        ..PartAct::default()
                    });
                    let mut check = part("639");
                    check.tone = Some(PartTone::Bad);
                    check.detail = "1 check fails".into();
                    check.act = Some(PartAct {
                        label: "See the check".into(),
                        ..PartAct::default()
                    });
                    check.facts = vec![("Checks".into(), "11 pass, 1 fails".into())];
                    check.actions = vec![PartAction::new("Ask the lead to fix it")];
                    vec![merge, check]
                },
                Vec::new,
            ),
        );
        harness::press(cx, Role::Button, "Parts, 2, something waits on you");
        harness::press(cx, Role::Button, "Merge");
        assert_eq!(calls.get(), ["merge"]);

        harness::press(cx, Role::Button, "See the check");
        assert!(harness::texts(cx).contains(&"11 pass, 1 fails".to_string()));
        assert!(harness::has(cx, Role::Button, "Ask the lead to fix it"));
        harness::press(cx, Role::Button, "Back");
        assert!(harness::has(cx, Role::Button, "See the check"));
    }

    /// An action that loses something asks first, and is done only once told to.
    #[test]
    fn asks_first_before_an_action_that_loses_something() {
        let calls = Calls::default();
        let mut app = harness::app();
        let seen = calls.clone();
        let cx = harness::open(
            &mut app,
            drawn(
                move || {
                    let seen = seen.clone();
                    let mut worktree = part("wt");
                    worktree.tone = Some(PartTone::You);
                    worktree.act = Some(PartAct {
                        label: "Open it".into(),
                        ..PartAct::default()
                    });
                    worktree.actions = vec![PartAction {
                        confirm: Some(PartConfirm {
                            says: "Remove its folder?".into(),
                            keep: "Keep it".into(),
                            go: "Remove".into(),
                        }),
                        on_click: Some(Rc::new(move |_, _| seen.push("remove"))),
                        ..PartAction::new("Remove worktree")
                    }];
                    vec![worktree]
                },
                Vec::new,
            ),
        );
        harness::press(cx, Role::Button, "Parts, 1, something waits on you");
        harness::press(cx, Role::Button, "Open it");
        harness::press(cx, Role::Button, "Remove worktree");
        assert!(calls.get().is_empty());
        assert!(harness::texts(cx).contains(&"Remove its folder?".to_string()));
        harness::press(cx, Role::Button, "Keep it");
        assert!(harness::has(cx, Role::Button, "Remove worktree"));
        harness::press(cx, Role::Button, "Remove worktree");
        harness::press(cx, Role::Button, "Remove");
        assert_eq!(calls.get(), ["remove"]);
    }

    /// Add offers only the kinds with a form, and goes back a step at a time.
    #[test]
    fn adds_one_by_the_form_for_its_kind_and_goes_back_a_step_at_a_time() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            drawn(
                || vec![part("1")],
                || vec![kind("pr", true), kind("worktree", false)],
            ),
        );
        harness::press(cx, Role::Button, "Parts, 1");
        harness::press(cx, Role::Button, "Add");
        assert!(harness::has(cx, Role::Button, "A pr Opened"));
        assert!(!harness::has(cx, Role::Button, "A worktree Opened"));
        harness::press(cx, Role::Button, "A pr Opened");
        assert!(harness::texts(cx).contains(&"The form".to_string()));
        harness::press(cx, Role::Button, "Back");
        assert!(harness::has(cx, Role::Button, "A pr Opened"));
        harness::press(cx, Role::Button, "Back");
        assert!(harness::has(cx, Role::Button, "Add"));
    }

    fn worktree(
        props: WorktreeBodyProps,
        on: Option<OnToward>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement {
        move |_, _| {
            let mut body = WorktreeBody::new("wt", props.clone());
            if let Some(on) = on.clone() {
                body = body.on_toward(move |branch, w, cx| on(branch, w, cx));
            }
            body.into_any_element()
        }
    }

    fn files(binary: bool) -> Vec<WorktreeFile> {
        vec![
            WorktreeFile {
                path: "logo.png".into(),
                add: 0,
                del: 0,
                binary,
            },
            WorktreeFile {
                path: "icon.png".into(),
                add: 3,
                del: 2,
                binary,
            },
        ]
    }

    /// Works toward another branch: the field closes at the press, and is empty once the name is taken.
    #[test]
    fn works_toward_another_branch() {
        let calls = Calls::default();
        let mut app = harness::app();
        let seen = calls.clone();
        let on: OnToward = Rc::new(move |branch, _, _| {
            seen.push(branch);
            Task::ready(None)
        });
        let cx = harness::open(
            &mut app,
            worktree(
                WorktreeBodyProps {
                    branch: Some("althar/retry".into()),
                    target: Some("main".into()),
                    folder: Some("/repo/retry".into()),
                    toward_note: Some("Its commits go to a new pull request.".into()),
                    ..WorktreeBodyProps::default()
                },
                Some(on),
            ),
        );
        let target = "Goes into main. Work toward another branch";
        harness::press(cx, Role::Button, target);
        assert!(harness::has(
            cx,
            Role::TextInput,
            "Another branch to work toward"
        ));
        assert!(harness::texts(cx).contains(&"Its commits go to a new pull request.".to_string()));
        harness::type_in("  release/0.9 ", cx);
        let typed = harness::texts(cx);
        harness::keys("enter", cx);
        assert_eq!(calls.get(), ["release/0.9"], "after typing: {typed:?}");
        assert!(!harness::has(
            cx,
            Role::TextInput,
            "Another branch to work toward"
        ));
        harness::press(cx, Role::Button, target);
        assert!(harness::has(
            cx,
            Role::TextInput,
            "Another branch to work toward"
        ));
        harness::press(cx, Role::Button, target);
        assert!(!harness::has(
            cx,
            Role::TextInput,
            "Another branch to work toward"
        ));
    }

    /// In its popover, the form for another branch opens without shutting the popover.
    #[test]
    fn the_form_for_another_branch_keeps_the_popover_open() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            drawn(
                || {
                    let mut worktree = part("wt");
                    worktree.name = "Worktree".into();
                    worktree.body = Some(
                        WorktreeBody::new(
                            "wtb",
                            WorktreeBodyProps {
                                branch: Some("althar/retry".into()),
                                target: Some("main".into()),
                                toward_note: Some("Its branch moves onto it.".into()),
                                files: files(false),
                                ..WorktreeBodyProps::default()
                            },
                        )
                        .on_toward(|_, _, _| Task::ready(None))
                        .into_any_element(),
                    );
                    vec![worktree]
                },
                Vec::new,
            ),
        );
        harness::press(cx, Role::Button, "Parts, 1");
        harness::press(cx, Role::Button, "Worktree");
        harness::press(
            cx,
            Role::Button,
            "Goes into main. Work toward another branch",
        );
        assert!(harness::has(
            cx,
            Role::TextInput,
            "Another branch to work toward"
        ));
        assert!(harness::has(cx, Role::Dialog, "This task’s parts"));
        assert!(harness::texts(cx).contains(&"Its branch moves onto it.".to_string()));
    }

    /// Where it can't be pointed elsewhere it only says where it goes, and with no branch it says nothing.
    #[test]
    fn says_only_where_it_goes_where_it_cannot_be_pointed_elsewhere() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            worktree(
                WorktreeBodyProps {
                    branch: Some("althar/retry".into()),
                    target: Some("main".into()),
                    ..WorktreeBodyProps::default()
                },
                None,
            ),
        );
        assert!(harness::texts(cx).contains(&"main".to_string()));
        assert!(!harness::nodes(cx).iter().any(|node| {
            node.node
                .label()
                .is_some_and(|name| name.contains("Work toward"))
        }));
        let mut app = harness::app();
        let cx = harness::open(&mut app, worktree(WorktreeBodyProps::default(), None));
        assert!(harness::texts(cx).is_empty());
    }

    /// Counts lines of the files it can (not a binary's), and lists them on its bar.
    #[test]
    fn counts_lines_of_the_files_it_can_and_lists_them_on_its_bar() {
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            worktree(
                WorktreeBodyProps {
                    files: files(true),
                    ..WorktreeBodyProps::default()
                },
                None,
            ),
        );
        let texts = harness::texts(cx);
        assert!(texts.contains(&"+0".to_string()) && texts.contains(&"−0".to_string()));
        harness::press(cx, Role::Button, "Show the 2 files");
        let items = harness::nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::ListItem)
            .count();
        assert_eq!(items, 2);
        harness::press(cx, Role::Button, "Hide the files");
        assert!(
            !harness::nodes(cx)
                .iter()
                .any(|node| node.node.role() == Role::ListItem)
        );
    }

    #[test]
    fn keeps_a_folders_last_name_whole_past_trailing_slashes_and_on_windows() {
        assert_eq!(folder_tail("/Users/me/Charrette/althar"), "/althar".len());
        assert_eq!(
            folder_tail("/Users/me/Charrette/althar//"),
            "/althar//".len()
        );
        assert_eq!(folder_tail("C:\\Users\\me\\althar"), "\\althar".len());
        // A name with no separator is whole; a long last name is cut at 28.
        assert_eq!(folder_tail("althar"), 6);
        assert_eq!(folder_tail("/a/"), 3);
        assert_eq!(folder_tail(&format!("/{}", "x".repeat(40))), 28);
    }

    #[test]
    fn a_line_is_a_path_where_something_is_beside_it() {
        assert_eq!(PartLine::new("a/b.rs", "+3 −1").kind(), LineKind::Path);
        assert_eq!(PartLine::new("12 more", "").kind(), LineKind::Text);
        assert_eq!(
            PartLine("x.png".into(), "".into(), Some(LineKind::Path)).kind(),
            LineKind::Path
        );
    }

    #[test]
    fn what_waits_stays_with_a_merge_under_way() {
        let mut part = TaskPartModel::new("pr", PartIcon::Icon(IconName::Pr), "#1", "Open");
        assert!(!part.stays());
        part.tone = Some(PartTone::Bad);
        assert!(part.stays());
        part.tone = Some(PartTone::Live);
        part.act = Some(PartAct {
            standing: Some(Some(MergeStanding::Merging)),
            ..PartAct::default()
        });
        assert!(part.stays());
        part.act = Some(PartAct {
            standing: Some(Some(MergeStanding::Queued)),
            ..PartAct::default()
        });
        assert!(!part.stays());
    }

    /// Asked of one action, it does that one or nothing where the part's actions change meanwhile.
    #[test]
    fn what_is_asked_of_an_action_is_never_done_of_another() {
        let (calls, gone) = (Calls::default(), Rc::new(Cell::new(false)));
        let mut app = harness::app();
        let (seen, went) = (calls.clone(), gone.clone());
        let cx = harness::open(
            &mut app,
            drawn(
                move || {
                    let loses = |label: &'static str, says: &'static str| {
                        let seen = seen.clone();
                        PartAction {
                            confirm: Some(PartConfirm {
                                says: says.into(),
                                keep: "Keep it".into(),
                                go: "Go on".into(),
                            }),
                            on_click: Some(Rc::new(move |_, _| seen.push(label))),
                            ..PartAction::new(label)
                        }
                    };
                    let mut worktree = part("wt");
                    worktree.tone = Some(PartTone::You);
                    worktree.act = Some(PartAct {
                        label: "Open it".into(),
                        ..PartAct::default()
                    });
                    worktree.actions = vec![
                        loses("Stop it", "Stop what runs?"),
                        loses("Remove it", "Remove its folder?"),
                    ];
                    if went.get() {
                        worktree.actions.remove(0);
                    }
                    vec![worktree]
                },
                Vec::new,
            ),
        );
        harness::press(cx, Role::Button, "Parts, 1, something waits on you");
        harness::press(cx, Role::Button, "Open it");
        harness::press(cx, Role::Button, "Stop it");
        gone.set(true);
        harness::frame(cx);
        assert!(!harness::has(cx, Role::Button, "Go on"), "it is gone");
        harness::press(cx, Role::Button, "Remove it");
        harness::press(cx, Role::Button, "Go on");
        assert_eq!(calls.get(), ["Remove it"]);
    }

    /// Refused once another name is being written, it says nothing of that one, and leaves it as it is.
    #[test]
    fn why_a_branch_was_refused_is_said_of_that_name_alone() {
        const LATE: std::time::Duration = std::time::Duration::from_secs(60);
        let on: OnToward = Rc::new(move |_, _, cx| {
            let late = cx.background_executor().timer(LATE);
            cx.spawn(async move |_| {
                late.await;
                Some("No branch release.".into())
            })
        });
        let mut app = harness::app();
        let cx = harness::open(
            &mut app,
            worktree(
                WorktreeBodyProps {
                    branch: Some("althar/retry".into()),
                    target: Some("main".into()),
                    ..WorktreeBodyProps::default()
                },
                Some(on),
            ),
        );
        let target = "Goes into main. Work toward another branch";
        harness::press(cx, Role::Button, target);
        harness::type_in("release", cx);
        harness::keys("enter", cx);
        harness::press(cx, Role::Button, target);
        harness::type_in("-2", cx);
        harness::after(LATE, cx);
        harness::frame(cx);
        assert!(!harness::texts(cx).contains(&"No branch release.".to_string()));
    }
}
