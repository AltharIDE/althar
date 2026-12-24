//! The pieces a screen lays a project's setup out of: a titled section with how it is going, a few choices as rows
//! on one sheet, a host to connect where a choice would be, a fact where a choice would be, the three ways its code
//! comes in with the room under them, and what was chosen.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    aria::{Aria, AriaExt as _},
    control::{Pointer, fieldset_disabled, focus_as_drawn, focus_handle},
    css::{El, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, brands::Brand},
    observe::Observe as _,
    primitives::{Button, ButtonSize, Heading, HeadingLevel, LinkButton, Spinner, SpinnerSize},
    text::Case,
};
use althar_words::types::ProjectSetupText;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    accesskit::Toggled, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{STYLES, SetupHost, Then, list_or, project_setup_text, sub};

/// Which way its code comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupWay {
    Clone,
    Folder,
    New,
}

impl SetupWay {
    /// As the web names it, and as `data-way` says it.
    pub fn as_str(self) -> &'static str {
        match self {
            SetupWay::Clone => "clone",
            SetupWay::Folder => "folder",
            SetupWay::New => "new",
        }
    }
}

/// How a part of the setup is going once the project is being made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupStatus {
    #[default]
    Idle,
    Waiting,
    Doing,
    Done,
}

fn toggled(on: bool) -> Toggled {
    if on { Toggled::True } else { Toggled::False }
}

fn checked(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

/* ---- Sections ---- */

/// A part of the setup, titled, with how it is going once the project is being made.
#[derive(IntoElement)]
pub struct SetupSection {
    id: ElementId,
    title: SharedString,
    status: SetupStatus,
    children: Vec<AnyElement>,
}

impl SetupSection {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> SetupSection {
        SetupSection {
            id: id.into(),
            title: title.into(),
            status: SetupStatus::Idle,
            children: Vec::new(),
        }
    }

    pub fn status(mut self, status: SetupStatus) -> SetupSection {
        self.status = status;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> SetupSection {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SetupSection {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let busy = self.status == SetupStatus::Doing;
        // In the capitals `.sectionTitle` asks for: a `Heading` draws its own words, which the engine's
        // `text-transform` doesn't reach. The browser names the heading, and the part it labels, by them too.
        let title = Case::Upper.of(&self.title);
        let head = el(&STYLES, "sectionHead")
            .tag("header")
            .child(el(&STYLES, "sectionTitle").tag("h3").styling(Heading::new(
                sub(&id, "title"),
                HeadingLevel::H3,
                title.clone(),
            )))
            .map(|head| match self.status {
                SetupStatus::Doing => {
                    head.element(Spinner::new(sub(&id, "spinner")).size(SpinnerSize::Small))
                }
                SetupStatus::Done => head.child(
                    el(&STYLES, "tick")
                        .tag("span")
                        .on(div()
                            .id(sub(&id, "tick"))
                            .role(Role::Image)
                            .aria_label(project_setup_text().done))
                        .observed()
                        .glyph(Icon::new(IconName::Check).size(10.)),
                ),
                SetupStatus::Idle | SetupStatus::Waiting => head,
            });
        let mut section = el(&STYLES, "section")
            .tag("section")
            .on(div().id(id.clone()).role(Role::Region).aria_label(title))
            .finish(move |host| {
                host.aria(Aria {
                    busy,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(head);
        for child in self.children {
            section = section.element(child);
        }
        section
    }
}

/* ---- Picks: one of a few, as rows on one sheet ---- */

/// A few choices as rows on one sheet, one of them chosen; the chosen one opens to what it needs.
#[derive(IntoElement)]
pub struct SetupPicks {
    id: ElementId,
    label: SharedString,
    children: Vec<SetupRow>,
}

impl SetupPicks {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> SetupPicks {
        SetupPicks {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
        }
    }

    /// A [`SetupPick`], or a [`SetupConnectRow`] where one would be.
    pub fn child(mut self, child: impl Into<SetupRow>) -> SetupPicks {
        self.children.push(child.into());
        self
    }
}

/// A row of [`SetupPicks`]. It is drawn as part of the sheet's own tree, so the rule between one row and the next
/// (`.pick + .connectRow`) sees both.
pub enum SetupRow {
    Pick(SetupPick),
    Connect(SetupConnectRow),
}

impl From<SetupPick> for SetupRow {
    fn from(pick: SetupPick) -> SetupRow {
        SetupRow::Pick(pick)
    }
}

impl From<SetupConnectRow> for SetupRow {
    fn from(row: SetupConnectRow) -> SetupRow {
        SetupRow::Connect(row)
    }
}

impl RenderOnce for SetupPicks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut picks = el(&STYLES, "picks")
            .on(div()
                .id(self.id)
                .role(Role::RadioGroup)
                .aria_label(self.label))
            .observed();
        for row in self.children {
            picks = picks.child(match row {
                SetupRow::Pick(pick) => pick.into_el(window, cx),
                SetupRow::Connect(row) => row.into_el(),
            });
        }
        picks
    }
}

/// One of a few: its mark, what it is and a note; chosen, what it needs under it.
#[derive(IntoElement)]
pub struct SetupPick {
    id: ElementId,
    checked: bool,
    mark: AnyElement,
    title: SharedString,
    note: Option<SharedString>,
    disabled: bool,
    on_choose: Option<Then>,
    children: Option<Vec<AnyElement>>,
}

impl SetupPick {
    pub fn new(
        id: impl Into<ElementId>,
        checked: bool,
        mark: impl IntoElement,
        title: impl Into<SharedString>,
    ) -> SetupPick {
        SetupPick {
            id: id.into(),
            checked,
            mark: mark.into_any_element(),
            title: title.into(),
            note: None,
            disabled: false,
            on_choose: None,
            children: None,
        }
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> SetupPick {
        self.note = Some(note.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> SetupPick {
        self.disabled = disabled;
        self
    }

    pub fn on_choose(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupPick {
        self.on_choose = Some(Rc::new(on));
        self
    }

    /// What it needs, shown under it while it is chosen.
    pub fn child(mut self, child: impl IntoElement) -> SetupPick {
        self.children
            .get_or_insert_default()
            .push(child.into_any_element());
        self
    }
}

impl RenderOnce for SetupPick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl SetupPick {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let id = self.id;
        let head_id = sub(&id, "head");
        let focus = focus_handle(&head_id, window, cx);
        let pointer = Pointer::read(
            &head_id,
            &focus,
            forced::take(Kind::new("button")),
            window,
            cx,
        );
        // Named by what it holds, as a button is: what it is, then its note.
        let name: SharedString = match &self.note {
            Some(note) => format!("{} {note}", self.title).into(),
            None => self.title.clone(),
        };
        let disabled = self.disabled || fieldset_disabled(cx);
        let mut host = div()
            .id(head_id.clone())
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(toggled(self.checked))
            .when(!disabled, |host| host.cursor_pointer());
        if !disabled || focus.is_focused(window) {
            host = host.track_focus(&focus.clone().tab_stop(!disabled));
        }
        if !disabled {
            host = Pointer::track(&head_id, host, window, cx);
            if let Some(on_choose) = self.on_choose {
                host = host.on_click(move |_, window, cx| on_choose(window, cx));
            }
        }
        let head = el(&STYLES, "pickHead")
            .tag("button")
            .attr("type", "button")
            .attr("aria-checked", checked(self.checked))
            .id(head_id)
            .pointer(pointer)
            .disabled(disabled)
            .on(host)
            .finish(move |host| {
                host.aria(Aria {
                    disabled,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(el(&STYLES, "dot").tag("span"))
            .child(el(&STYLES, "pickMark").tag("span").element(self.mark))
            .child(el(&STYLES, "pickTitle").tag("span").text(self.title))
            .when_some(self.note, |head, note| {
                head.child(el(&STYLES, "pickNote").tag("span").text(note))
            });
        el(&STYLES, if self.checked { "pick pickOn" } else { "pick" })
            .id(id)
            .child(head)
            .when_some(self.children.filter(|_| self.checked), |pick, children| {
                let mut more = el(&STYLES, "pickMore");
                for child in children {
                    more = more.element(child);
                }
                pick.child(more)
            })
    }
}

/// Something it could use, not connected yet: where a pick would be, with Connect.
#[derive(IntoElement)]
pub struct SetupConnectRow {
    id: ElementId,
    brand: Brand,
    title: SharedString,
    note: SharedString,
    connect: SharedString,
    on_connect: Option<Then>,
    action: Option<AnyElement>,
}

impl SetupConnectRow {
    pub fn new(
        id: impl Into<ElementId>,
        brand: Brand,
        title: impl Into<SharedString>,
        note: impl Into<SharedString>,
    ) -> SetupConnectRow {
        SetupConnectRow {
            id: id.into(),
            brand,
            title: title.into(),
            note: note.into(),
            connect: project_setup_text().connect.into(),
            on_connect: None,
            action: None,
        }
    }

    pub fn on_connect(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupConnectRow {
        self.on_connect = Some(Rc::new(on));
        self
    }

    /// What its button says, where it isn't Connect.
    pub fn connect(mut self, connect: impl Into<SharedString>) -> SetupConnectRow {
        self.connect = connect.into();
        self
    }

    /// In place of Connect: a menu of what to connect, say.
    pub fn action(mut self, action: impl IntoElement) -> SetupConnectRow {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for SetupConnectRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.into_el()
    }
}

impl SetupConnectRow {
    fn into_el(self) -> El {
        let id = self.id;
        let row = el(&STYLES, "connectRow")
            .child(el(&STYLES, "dotless").tag("span"))
            .child(
                el(&STYLES, "pickMark away")
                    .tag("span")
                    .glyph(BrandMark::new(self.brand).size(16.)),
            )
            .child(
                el(&STYLES, "pickTitle")
                    .tag("span")
                    .text(self.title.clone()),
            )
            .child(el(&STYLES, "pickNote").tag("span").text(self.note));
        match self.action {
            Some(action) => row.element(action),
            None => {
                let mut connect = Button::new(sub(&id, "connect"), self.connect.clone())
                    .size(ButtonSize::Small)
                    .aria_label(project_setup_text().connect_named(&self.connect, &self.title));
                if let Some(on_connect) = self.on_connect {
                    connect = connect.on_click(move |_, window, cx| on_connect(window, cx));
                }
                row.element(connect)
            }
        }
    }
}

/// A fact where a choice would be, as for a clone, whose code lives where it came from.
#[derive(IntoElement)]
pub struct SetupFixed {
    mark: AnyElement,
    children: Vec<AnyElement>,
}

impl SetupFixed {
    pub fn new(mark: impl IntoElement) -> SetupFixed {
        SetupFixed {
            mark: mark.into_any_element(),
            children: Vec::new(),
        }
    }

    /// The fact, in words.
    pub fn child(mut self, child: impl IntoElement) -> SetupFixed {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SetupFixed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut said = El::new().tag("span");
        for child in self.children {
            said = said.inline(child);
        }
        el(&STYLES, "fixed")
            .tag("p")
            .child(el(&STYLES, "fixedMark").tag("span").element(self.mark))
            .child(said)
    }
}

/* ---- The three ways in ---- */

type OnWay = Rc<dyn Fn(SetupWay, &mut Window, &mut App)>;

/// Clone, a folder or Start empty, side by side, and under them the one chosen, in room that stays the same
/// whichever it is (`min_height`).
#[derive(IntoElement)]
pub struct SetupWays {
    id: ElementId,
    way: SetupWay,
    /// The hosts a clone comes from: those connected, else all Althar works with.
    hosts: Vec<SetupHost>,
    min_height: f32,
    focus_when: Option<Rc<Cell<bool>>>,
    on_way: Option<OnWay>,
    children: Vec<AnyElement>,
    text: ProjectSetupText,
}

impl SetupWays {
    pub fn new(
        id: impl Into<ElementId>,
        way: SetupWay,
        hosts: Vec<SetupHost>,
        min_height: f32,
    ) -> SetupWays {
        SetupWays {
            id: id.into(),
            way,
            hosts,
            min_height,
            focus_when: None,
            on_way: None,
            children: Vec::new(),
            text: project_setup_text(),
        }
    }

    pub fn on_way(mut self, on: impl Fn(SetupWay, &mut Window, &mut App) + 'static) -> SetupWays {
        self.on_way = Some(Rc::new(on));
        self
    }

    /// Focus goes to the way chosen as it is next drawn after `asked` is set, as when what had it under the three went;
    /// drawing it puts `asked` back.
    pub fn focus_when(mut self, asked: Rc<Cell<bool>>) -> SetupWays {
        self.focus_when = Some(asked);
        self
    }

    /// What the way chosen holds, in the room under the three.
    pub fn child(mut self, child: impl IntoElement) -> SetupWays {
        self.children.push(child.into_any_element());
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: ProjectSetupText) -> SetupWays {
        self.text = text;
        self
    }
}

/// What a clone is said to come from: the hosts connected, else all of them, or its address where there are none.
pub fn clone_note(hosts: &[SetupHost], t: &ProjectSetupText) -> String {
    let connected = hosts.iter().any(|host| host.connected);
    let from: Vec<&str> = hosts
        .iter()
        .filter(|host| !connected || host.connected)
        .map(|host| host.name.as_ref())
        .collect();
    if from.is_empty() {
        t.clone_anywhere.clone()
    } else {
        t.clone_from(&list_or(&from))
    }
}

const WAYS: [SetupWay; 3] = [SetupWay::Clone, SetupWay::Folder, SetupWay::New];

impl RenderOnce for SetupWays {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text;
        let id = self.id;
        let way = self.way;
        // In a form being sent: nothing moves the way.
        let off = fieldset_disabled(cx);
        let ids: Vec<ElementId> = WAYS
            .iter()
            .map(|one| sub(&id, format!("way-{}", one.as_str())))
            .collect();
        let focuses: Rc<Vec<FocusHandle>> =
            Rc::new(ids.iter().map(|id| focus_handle(id, window, cx)).collect());

        if self.focus_when.is_some_and(|asked| asked.replace(false))
            && let Some(at) = WAYS.iter().position(|one| *one == way)
        {
            focus_as_drawn(&focuses[at], window, cx);
        }

        // A radio group's arrows move the choice, as a native one's do.
        let (walk, moved) = (focuses.clone(), self.on_way.clone());
        let group = div()
            .id(sub(&id, "ways"))
            .role(Role::RadioGroup)
            .aria_label(t.ways.clone())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if off {
                    return;
                }
                let step = match event.keystroke.key.as_str() {
                    "right" | "down" => 1,
                    "left" | "up" => WAYS.len() - 1,
                    _ => return,
                };
                let at = WAYS.iter().position(|one| *one == way).unwrap_or(0);
                let next = (at + step) % WAYS.len();
                if let Some(moved) = &moved {
                    moved(WAYS[next], window, cx);
                }
                window.focus(&walk[next], cx);
                window.prevent_default();
                cx.stop_propagation();
            });

        let mut row = el(&STYLES, "wayRow").on(group).observed();
        for (at, one) in WAYS.into_iter().enumerate() {
            let (title, note, art) = match one {
                SetupWay::Clone => (
                    t.clone.clone(),
                    clone_note(&self.hosts, &t),
                    self.hosts
                        .iter()
                        .fold(el(&STYLES, "wayMarks").tag("span"), |marks, host| {
                            marks.glyph(BrandMark::new(host.brand).size(20.))
                        }),
                ),
                SetupWay::Folder => (
                    t.folder.clone(),
                    t.folder_note.clone(),
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Folder).size(22.)),
                ),
                SetupWay::New => (
                    t.fresh.clone(),
                    t.fresh_note.clone(),
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Create).size(22.)),
                ),
            };
            let on = way == one;
            let pointer = Pointer::read(
                &ids[at],
                &focuses[at],
                forced::take(Kind::new("button")),
                window,
                cx,
            );
            let mut host = div()
                .id(ids[at].clone())
                .role(Role::RadioButton)
                .aria_label(format!("{title} {note}"))
                .aria_toggled(toggled(on))
                .when(!off, |host| host.cursor_pointer())
                // One stop in the tab order: the way chosen.
                .track_focus(&focuses[at].clone().tab_stop(on && !off));
            host = Pointer::track(&ids[at], host, window, cx);
            if let Some(on_way) = self.on_way.clone().filter(|_| !off) {
                host = host.on_click(move |_, window, cx| on_way(one, window, cx));
            }
            row = row.child(
                el(
                    &STYLES,
                    if one == SetupWay::Clone {
                        "way wayClone"
                    } else {
                        "way"
                    },
                )
                .tag("button")
                .attr("type", "button")
                .attr("aria-checked", checked(on))
                .attr("data-way", one.as_str())
                .id(ids[at].clone())
                .pointer(pointer)
                .disabled(off)
                .on(host)
                .finish(move |host| {
                    host.aria(Aria {
                        disabled: off,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
                })
                .child(el(&STYLES, "wayArt").tag("span").child(art))
                .child(el(&STYLES, "wayTitle").tag("span").text(title))
                .child(el(&STYLES, "wayNote").tag("span").text(note)),
            );
        }

        let mut body = el(&STYLES, "wayBody").style("min-height", format!("{}px", self.min_height));
        for child in self.children {
            body = body.element(child);
        }
        el(&STYLES, "ways").child(row).child(body)
    }
}

/// Nothing chosen yet, for a folder: where one is dropped, and the way to choose one.
#[derive(IntoElement)]
pub struct SetupDrop {
    id: ElementId,
    over: bool,
    on_choose: Option<Then>,
    text: ProjectSetupText,
}

impl SetupDrop {
    pub fn new(id: impl Into<ElementId>) -> SetupDrop {
        SetupDrop {
            id: id.into(),
            over: false,
            on_choose: None,
            text: project_setup_text(),
        }
    }

    /// A folder is held over it.
    pub fn over(mut self, over: bool) -> SetupDrop {
        self.over = over;
        self
    }

    pub fn on_choose(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupDrop {
        self.on_choose = Some(Rc::new(on));
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: ProjectSetupText) -> SetupDrop {
        self.text = text;
        self
    }
}

impl RenderOnce for SetupDrop {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = self.text;
        let mut choose = Button::new(sub(&self.id, "choose"), t.choose)
            .size(ButtonSize::Small)
            .icon(IconName::Folder);
        if let Some(on_choose) = self.on_choose {
            choose = choose.on_click(move |_, window, cx| on_choose(window, cx));
        }
        el(
            &STYLES,
            if self.over {
                "zone zoneEmpty zoneOver"
            } else {
                "zone zoneEmpty"
            },
        )
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Folder).size(18.)),
        )
        .child(el(&STYLES, "zoneTitle").tag("span").text(t.drop))
        .element(choose)
    }
}

/// Room under the three ways for what the one chosen holds; `empty`, a dashed place where nothing is yet.
#[derive(IntoElement)]
pub struct SetupZone {
    empty: bool,
    children: Vec<AnyElement>,
}

impl SetupZone {
    #[allow(clippy::new_without_default)]
    pub fn new() -> SetupZone {
        SetupZone {
            empty: false,
            children: Vec::new(),
        }
    }

    pub fn empty(mut self, empty: bool) -> SetupZone {
        self.empty = empty;
        self
    }

    pub fn child(mut self, child: impl IntoElement) -> SetupZone {
        self.children.push(child.into_any_element());
        self
    }
}

impl RenderOnce for SetupZone {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut zone = el(&STYLES, if self.empty { "zone zoneEmpty" } else { "zone" });
        for child in self.children {
            zone = zone.element(child);
        }
        zone
    }
}

/* ---- What was chosen ---- */

/// How a source's line reads: as it should be, or as something wrong with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SetupLineTone {
    #[default]
    Fine,
    Bad,
}

/// Where its code comes from, once chosen: the repository or folder, where it is or will be, and a line saying what
/// git is in it, or what is wrong with it, with what puts it right. While it is being cloned, it fills.
#[derive(IntoElement)]
pub struct SetupSource {
    id: ElementId,
    mark: AnyElement,
    owner: Option<SharedString>,
    name: SharedString,
    place: SharedString,
    facts: Option<SharedString>,
    line: Option<(SetupLineTone, IconName, El)>,
    on_change: Option<Then>,
    filling: bool,
    text: ProjectSetupText,
}

impl SetupSource {
    /// `place` is the web's `where`: where it is, or will be.
    pub fn new(
        id: impl Into<ElementId>,
        mark: impl IntoElement,
        name: impl Into<SharedString>,
        place: impl Into<SharedString>,
    ) -> SetupSource {
        SetupSource {
            id: id.into(),
            mark: mark.into_any_element(),
            owner: None,
            name: name.into(),
            place: place.into(),
            facts: None,
            line: None,
            on_change: None,
            filling: false,
            text: project_setup_text(),
        }
    }

    /// As its host names it, before its name: balazs/.
    pub fn owner(mut self, owner: impl Into<SharedString>) -> SetupSource {
        self.owner = Some(owner.into());
        self
    }

    pub fn facts(mut self, facts: impl Into<SharedString>) -> SetupSource {
        self.facts = Some(facts.into());
        self
    }

    /// What git is in it, or what is wrong with it, with what puts it right.
    pub fn line(mut self, tone: SetupLineTone, icon: IconName, said: El) -> SetupSource {
        self.line = Some((tone, icon, said));
        self
    }

    pub fn on_change(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> SetupSource {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Being cloned: it fills, in the project's colour, for as long as it takes.
    pub fn filling(mut self, filling: bool) -> SetupSource {
        self.filling = filling;
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: ProjectSetupText) -> SetupSource {
        self.text = text;
        self
    }
}

impl RenderOnce for SetupSource {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let filling = self.filling;
        let tall = self.line.is_some();
        el(&STYLES, if tall { "card cardTall" } else { "card" })
            .on(div().id(id.clone()))
            // The web's card is a plain `div` that says `aria-busy`; a GPUI div says nothing of itself without a
            // role, so while it fills it is a group, which is busy.
            .finish(move |host| match filling {
                true => host
                    .role(Role::Group)
                    .aria(Aria {
                        busy: true,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element(),
                false => host.into_any_element(),
            })
            .child(el(&STYLES, "cardMark").tag("span").element(self.mark))
            .child(
                el(&STYLES, "cardMain")
                    .tag("span")
                    .child(
                        el(&STYLES, "cardName")
                            .tag("span")
                            .attr(
                                "title",
                                match &self.owner {
                                    Some(owner) => format!("{owner}/{}", self.name),
                                    None => self.name.to_string(),
                                },
                            )
                            .when_some(self.owner, |name, owner| {
                                name.child(
                                    el(&STYLES, "owner").tag("span").text(format!("{owner}/")),
                                )
                            })
                            .text(self.name),
                    )
                    .child(
                        el(&STYLES, "cardFacts")
                            .tag("span")
                            .child(
                                el(&STYLES, "mono")
                                    .tag("span")
                                    .attr("title", self.place.clone())
                                    .text(self.place),
                            )
                            .when_some(self.facts, |facts, said| {
                                facts.child(El::new().tag("span").text(said))
                            }),
                    ),
            )
            .when_some(self.on_change, |card, on_change| {
                card.element(
                    LinkButton::new(sub(&id, "change"), self.text.change.clone())
                        .class(&STYLES, "cardChange")
                        .on_click(move |_, window, cx| on_change(window, cx)),
                )
            })
            .when_some(self.line, |card, (tone, icon, said)| {
                card.child(
                    el(
                        &STYLES,
                        match tone {
                            SetupLineTone::Fine => "cardLine",
                            SetupLineTone::Bad => "cardLine cardBad",
                        },
                    )
                    .tag("p")
                    .child(El::new().tag("svg").styling(Icon::new(icon).size(13.)))
                    .child(said),
                )
            })
            .when(filling, |card| card.child(el(&STYLES, "fill").tag("span")))
    }
}

#[cfg(test)]
mod tests {
    use althar_kit::css::El;
    use althar_kit::observe::Observe as _;
    use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};

    use std::{cell::RefCell, rc::Rc};

    use althar_kit::{
        control::fieldset,
        foundations::{Icon, IconName, brands::Brand},
        observe::Node,
        primitives::Button,
    };
    use gpui_kit::{
        IntoElement as _, ParentElement as _, Role, Styled as _, TestAppContext, VisualTestContext,
        accesskit::Toggled, div, prelude::FluentBuilder as _,
    };
    use serde_json::json;

    use super::{
        SetupConnectRow, SetupDrop, SetupFixed, SetupLineTone, SetupPick, SetupPicks, SetupSection,
        SetupSource, SetupStatus, SetupWay, SetupWays, SetupZone,
    };
    use crate::{
        harness::{Count, app, click, frame, keys, nodes, open},
        project_setup::{SetupHost, list_or},
    };

    fn host(id: &str, connected: bool) -> SetupHost {
        serde_json::from_value(json!({
            "id": id,
            "name": id,
            "brand": if id == "GitLab" { "gitlab" } else { "github" },
            "thing": "repository",
            "connected": connected,
            "how": "in the browser",
        }))
        .expect("a host")
    }

    fn of_role(cx: &mut VisualTestContext, role: Role) -> Vec<Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| node.node.role() == role)
            .collect()
    }

    fn named(cx: &mut VisualTestContext, role: Role, name: &str) -> Option<Node> {
        of_role(cx, role)
            .into_iter()
            .find(|node| node.node.label().is_some_and(|label| label.contains(name)))
    }

    fn painted(cx: &mut VisualTestContext) -> String {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
    }

    type Ways = Rc<RefCell<Vec<SetupWay>>>;

    fn ways<'a>(
        app: &'a mut TestAppContext,
        way: SetupWay,
        hosts: Vec<SetupHost>,
        heard: &Ways,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        open(app, move |_, _| {
            let heard = heard.clone();
            SetupWays::new("ways", way, hosts.clone(), 40.)
                .on_way(move |way, _, _| heard.borrow_mut().push(way))
                .child(div().child("body"))
                .into_any_element()
        })
    }

    #[test]
    fn joins_names_with_or_and_leaves_one_or_none_as_it_is() {
        assert_eq!(list_or(&[]), "");
        assert_eq!(list_or(&["GitHub"]), "GitHub");
        assert_eq!(
            list_or(&["GitHub", "GitLab", "Bitbucket"]),
            "GitHub, GitLab or Bitbucket"
        );
    }

    #[test]
    fn offers_clone_from_the_hosts_that_are_connected_or_from_an_address_where_none_are() {
        let heard = Ways::default();
        let mut one = app();
        let cx = ways(&mut one, SetupWay::Clone, Vec::new(), &heard);
        let clone = named(cx, Role::RadioButton, "Clone").expect("the clone way");
        assert_eq!(clone.node.label(), Some("Clone From its address"));
        assert!(painted(cx).contains("From its address"));
        assert!(painted(cx).contains("body"));

        let mut two = app();
        let cx = ways(
            &mut two,
            SetupWay::Clone,
            vec![host("GitHub", false), host("GitLab", false)],
            &heard,
        );
        assert!(named(cx, Role::RadioButton, "From GitHub or GitLab").is_some());

        let mut three = app();
        let cx = ways(
            &mut three,
            SetupWay::Folder,
            vec![host("GitHub", true), host("GitLab", false)],
            &heard,
        );
        let clone = named(cx, Role::RadioButton, "Clone").expect("the clone way");
        assert_eq!(clone.node.label(), Some("Clone From GitHub"));
        let empty = named(cx, Role::RadioButton, "Start empty").expect("the empty way");
        click(empty.bounds.center(), cx);
        assert_eq!(*heard.borrow(), [SetupWay::New]);
        // The way given is still the folder: left of it is the clone, down from it the empty one.
        keys("left", cx);
        assert_eq!(heard.borrow().last(), Some(&SetupWay::Clone));
        keys("down", cx);
        assert_eq!(heard.borrow().last(), Some(&SetupWay::New));
        assert_eq!(heard.borrow().len(), 3);
    }

    #[test]
    fn offers_cloning_by_address_without_hosts_and_wraps_its_keyboard_choice_to_a_new_repository() {
        let heard = Ways::default();
        let mut app = app();
        let cx = ways(&mut app, SetupWay::Clone, Vec::new(), &heard);
        let radios = of_role(cx, Role::RadioButton);
        assert_eq!(radios.len(), 3);
        assert_eq!(radios[0].node.label(), Some("Clone From its address"));
        assert_eq!(radios[0].node.toggled(), Some(Toggled::True));
        assert_eq!(radios[1].node.toggled(), Some(Toggled::False));
        assert!(of_role(cx, Role::RadioGroup).len() == 1);
        // A press on the one chosen takes the focus there; left of the first is the last.
        click(radios[0].bounds.center(), cx);
        heard.borrow_mut().clear();
        keys("left", cx);
        assert_eq!(*heard.borrow(), [SetupWay::New]);
        // The focus goes with the choice: Space presses the one it went to, not the one it left.
        keys("space", cx);
        assert_eq!(*heard.borrow(), [SetupWay::New, SetupWay::New]);
    }

    #[test]
    fn shows_a_picks_extra_only_while_it_is_chosen_and_connects_or_offers_another_action() {
        let (chosen, connected) = (Count::default(), Count::default());
        let pick = |checked: bool, chosen: Count| {
            SetupPick::new("pick", checked, div().child("M"), "Clone")
                .on_choose(move |_, _| chosen.bump())
        };

        let mut one = app();
        let heard = chosen.clone();
        let cx = open(&mut one, move |_, _| {
            SetupSection::new("code", "Code")
                .status(SetupStatus::Doing)
                .child(
                    SetupPicks::new("picks", "Where it lives")
                        .child(pick(false, heard.clone()).note("From a host")),
                )
                .into_any_element()
        });
        assert!(!painted(cx).contains("more"));
        let section = named(cx, Role::Region, "CODE").expect("the section");
        assert!(section.node.is_busy(), "busy while it is doing");
        assert!(named(cx, Role::RadioGroup, "Where it lives").is_some());
        let radio = named(cx, Role::RadioButton, "Clone").expect("the pick");
        assert_eq!(radio.node.label(), Some("Clone From a host"));
        assert_eq!(radio.node.toggled(), Some(Toggled::False));
        click(radio.bounds.center(), cx);
        assert_eq!(chosen.get(), 1);

        // Chosen, it opens to what it needs; not chosen, what it needs isn't drawn.
        for checked in [true, false] {
            let mut two = app();
            let heard = chosen.clone();
            let cx = open(&mut two, move |_, _| {
                pick(checked, heard.clone())
                    .child(div().child("more"))
                    .into_any_element()
            });
            assert_eq!(painted(cx).contains("more"), checked);
            let radio = named(cx, Role::RadioButton, "Clone").expect("the pick");
            assert_eq!(
                radio.node.toggled(),
                Some(if checked {
                    Toggled::True
                } else {
                    Toggled::False
                })
            );
        }

        let mut three = app();
        let heard = connected.clone();
        let cx = open(&mut three, move |_, _| {
            let heard = heard.clone();
            SetupConnectRow::new("row", Brand::GitHub, "GitHub", "Not connected")
                .on_connect(move |_, _| heard.bump())
                .into_any_element()
        });
        let connect = named(cx, Role::Button, "Connect GitHub").expect("its Connect");
        assert_eq!(connect.node.label(), Some("Connect GitHub"));
        click(connect.bounds.center(), cx);
        assert_eq!(connected.get(), 1);

        let mut four = app();
        let cx = open(&mut four, move |_, _| {
            SetupConnectRow::new("row", Brand::GitLab, "GitLab", "Not connected")
                .action(Button::new("menu", "Menu"))
                .into_any_element()
        });
        assert!(named(cx, Role::Button, "Menu").is_some());
        assert!(named(cx, Role::Button, "Connect").is_none());

        let mut five = app();
        let heard = chosen.clone();
        let cx = open(&mut five, move |_, _| {
            let heard = heard.clone();
            SetupDrop::new("drop")
                .over(true)
                .on_choose(move |_, _| heard.bump())
                .into_any_element()
        });
        let choose = named(cx, Role::Button, "Choose a folder…").expect("the way to choose one");
        click(choose.bounds.center(), cx);
        assert_eq!(chosen.get(), 2);
    }

    #[test]
    fn in_a_form_being_sent_nothing_of_the_setup_is_pressed_or_moved() {
        let (chosen, ways, off) = (
            Count::default(),
            Count::default(),
            Rc::new(std::cell::Cell::new(true)),
        );
        let mut app = app();
        let (picked, moved, sending) = (chosen.clone(), ways.clone(), off.clone());
        let cx = open(&mut app, move |_, _| {
            let (picked, moved) = (picked.clone(), moved.clone());
            let ways = SetupWays::new("ways", SetupWay::Folder, vec![], 100.)
                .on_way(move |_, _, _| moved.bump())
                .child(
                    SetupPick::new("pick", false, div().child("M"), "Stay here")
                        .on_choose(move |_, _| picked.bump()),
                )
                .child(Button::new("add", "Add a folder"));
            fieldset(sending.get(), ways).into_any_element()
        });
        let radio = named(cx, Role::RadioButton, "Stay here").expect("the pick");
        let way = named(cx, Role::RadioButton, "Clone").expect("a way");
        let add = named(cx, Role::Button, "Add a folder").expect("the button");
        assert!(radio.node.is_disabled(), "pick");
        assert!(way.node.is_disabled(), "way");
        assert!(add.node.is_disabled(), "add");
        click(radio.bounds.center(), cx);
        click(way.bounds.center(), cx);
        // No Tab stop is left in it, so the arrows have nothing to move.
        keys("tab right down", cx);
        assert_eq!((chosen.get(), ways.get()), (0, 0));

        // Refused, the form is the person's again.
        off.set(false);
        frame(cx);
        let radio = named(cx, Role::RadioButton, "Stay here").expect("the pick");
        assert!(!radio.node.is_disabled());
        click(radio.bounds.center(), cx);
        click(way.bounds.center(), cx);
        assert_eq!((chosen.get(), ways.get()), (1, 1));
    }

    #[test]
    fn a_disabled_pick_is_not_chosen_by_a_press() {
        let chosen = Count::default();
        let mut app = app();
        let heard = chosen.clone();
        let cx = open(&mut app, move |_, _| {
            let heard = heard.clone();
            SetupPick::new("pick", false, div().child("M"), "Clone")
                .disabled(true)
                .on_choose(move |_, _| heard.bump())
                .into_any_element()
        });
        let radio = named(cx, Role::RadioButton, "Clone").expect("the pick");
        assert!(radio.node.is_disabled());
        click(radio.bounds.center(), cx);
        assert_eq!(chosen.get(), 0);
    }

    #[test]
    fn says_a_section_done_and_what_was_chosen_with_its_line_and_its_way_to_change_it() {
        let changed = Count::default();
        let mut one = app();
        let cx = open(&mut one, move |_, _| {
            SetupSection::new("code", "Code")
                .status(SetupStatus::Done)
                .child(
                    SetupFixed::new(Icon::new(IconName::Folder).size(16.))
                        .child("Where it came from"),
                )
                .child(
                    SetupZone::new()
                        .empty(true)
                        .child(div().child("Nothing yet")),
                )
                .into_any_element()
        });
        let section = named(cx, Role::Region, "CODE").expect("the section");
        assert!(!section.node.is_busy());
        assert!(named(cx, Role::Image, "Done").is_some());
        let said = painted(cx);
        assert!(said.contains("Where it came from"));
        assert!(said.contains("Nothing yet"));

        for filling in [false, true] {
            let mut two = app();
            let heard = changed.clone();
            let cx = open(&mut two, move |_, _| {
                let heard = heard.clone();
                div()
                    .w(gpui_kit::px(420.))
                    .child(
                        SetupSource::new(
                            "source",
                            Icon::new(IconName::Folder).size(18.),
                            "kestrel-web",
                            "~/code/kestrel-web",
                        )
                        .owner("kestrel")
                        .facts("New")
                        .line(
                            SetupLineTone::Bad,
                            IconName::Info,
                            El::new().tag("span").text("Not a git repository"),
                        )
                        .filling(filling)
                        .when(!filling, |source| {
                            source.on_change(move |_, _| heard.bump())
                        }),
                    )
                    .into_any_element()
            });
            let said = painted(cx);
            for words in [
                "kestrel/",
                "kestrel-web",
                "~/code/kestrel-web",
                "New",
                "Not a git repository",
            ] {
                assert!(said.contains(words), "{words} in {said}");
            }
            let busy = nodes(cx).iter().any(|node| node.node.is_busy());
            assert_eq!(busy, filling, "busy while it fills");
            match named(cx, Role::Link, "Change").or_else(|| named(cx, Role::Button, "Change")) {
                Some(change) => {
                    assert!(!filling);
                    click(change.bounds.center(), cx);
                    assert_eq!(changed.get(), 1);
                }
                None => assert!(filling, "its way to change it"),
            }
        }
    }

    /// Its name and place, cut short, are whole in their titles.
    #[test]
    fn a_source_says_its_name_and_place_on_hover() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            SetupSource::new("source", div(), "atlas", "~/code/atlas")
                .owner("ada")
                .into_any_element()
        });
        for (words, title) in [("atlas", "ada/atlas"), ("~/code/atlas", "~/code/atlas")] {
            cx.update(|window, _| window.keep_painted_text(true));
            frame(cx);
            let at = cx.update(|window, _| {
                (althar_kit::observe::painted_text(window).into_iter())
                    .find(|line| line.text.ends_with(words))
                    .expect("drawn")
                    .bounds
                    .center()
            });
            cx.update(|window, _| window.keep_painted_text(false));
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
            frame(cx);
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(700));
            cx.run_until_parked();
            frame(cx);
            let said = cx.update(|window, cx| althar_kit::css::titled::said(window, cx));
            assert_eq!(said.as_deref(), Some(title));
        }
    }

    /// What is said under it goes on over as many lines as it takes, inside the card.
    #[test]
    fn what_is_said_under_a_folder_wraps_in_its_card() {
        let tall = |said: &'static str| {
            let mut one = app();
            let cx = open(&mut one, move |_, _| {
                let said = El::new().tag("span").text(said);
                let source = SetupSource::new("source", div(), "atlas", "~/code/atlas")
                    .on_change(|_, _| {})
                    .line(SetupLineTone::Fine, IconName::Reload, said);
                div()
                    .id("card")
                    .role(Role::Group)
                    .aria_label("card")
                    .w(gpui_kit::px(300.))
                    .child(source)
                    .observe()
                    .into_any_element()
            });
            named(cx, Role::Group, "card")
                .expect("the card")
                .bounds
                .size
                .height
        };
        let long = "atlas was removed from Althar. It comes back as it was, with its own name, colour and settings.";
        assert!(tall(long) > tall("Short.") + gpui_kit::px(15.));
    }
}
