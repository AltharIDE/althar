//! `ToolParts`: what the server and skill tiles and their sheets are made of.

use std::rc::Rc;

use althar_kit::{
    ActiveTheme as _,
    aria::{Aria, AriaExt as _},
    css::{El, el},
    forced::{self, Kind},
    foundations::{Brand, BrandChip, BrandMark, Icon, IconName, ProjectMark},
    motion::list_motion::Lists,
    observe::{Observe as _, ObservePart as _},
    primitives::{
        Button, ButtonSize, ButtonVariant, Heading, HeadingLevel, Pressable, Problem, Skeleton,
        SkeletonShape, VisuallyHidden,
    },
    theme,
};
use althar_words::types::ToolWordsText;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    accesskit, div, prelude::FluentBuilder as _,
};

use super::{
    STYLES,
    tools::{Reach, TOOL_ROLES, ToolProjectView, ToolRoleId},
};
use crate::{
    control_center::{ControlGrid, ControlLine, ControlToggle, ControlTone},
    empty_state::EmptyState,
    preferences::SettingGroup,
    said::Said,
};

type Do = Rc<dyn Fn(&mut Window, &mut App)>;

/// A status's politeness: a browser reads `role="status"` as a polite live region.
pub(super) fn polite() -> Aria {
    Aria {
        live: Some(gpui_kit::accesskit::Live::Polite),
        ..Aria::default()
    }
}
type Turn = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Who gets a tool and where, in a line: off, or its roles and, where there are several projects and it isn't a
/// repository's own, the projects it is off in or on in.
pub fn reach_of(one: &impl Reach, projects: &[ToolProjectView], t: &ToolWordsText) -> String {
    if one.roles().is_empty() {
        return t.off.to_owned();
    }
    let named = projects.len() > 1 && one.repository().is_none();
    let names = |off: bool| -> Vec<&str> {
        match named {
            false => Vec::new(),
            true => projects
                .iter()
                .filter(|project| one.off_in().contains(&project.id) == off)
                .map(|project| project.name.as_ref())
                .collect(),
        }
    };
    let roles: Vec<&str> = one.roles().iter().map(|role| role.name()).collect();
    t.reach(&t.who_gets(&roles), &t.r#where(&names(true), &names(false)))
}

/// A project's name by its id, or the id where it isn't one of them.
pub fn project_name(projects: &[ToolProjectView], id: &str) -> SharedString {
    projects
        .iter()
        .find(|one| one.id.as_ref() == id)
        .map(|one| one.name.clone())
        .unwrap_or_else(|| id.to_owned().into())
}

/// One rank down, for a part's inner headings, stopping at 6.
pub fn under(level: HeadingLevel) -> HeadingLevel {
    level.below()
}

/// A tool's picture: its product's mark, or its first letter.
fn tile_glyph(name: &str, brand: Option<Brand>) -> AnyElement {
    match brand {
        Some(brand) => BrandMark::new(brand).size(17.).into_any_element(),
        None => el(&STYLES, "letter")
            .tag("span")
            .attr("aria-hidden", "true")
            .text(name.chars().take(1).collect::<String>().to_uppercase())
            .into_any_element(),
    }
}

/// A tool as a quick card: its picture turns it on or off, its words open its sheet.
///
/// A name cut short with … shows whole on hover, as its `title`; the web's `Tooltip` shows it as its words take focus
/// too, which isn't done here.
#[derive(IntoElement)]
pub struct ToolTile {
    /// The tile's key: what it is found by after its sheet shuts (`data-tile`).
    key: SharedString,
    id: ElementId,
    name: SharedString,
    brand: Option<Brand>,
    line: Option<AnyElement>,
    /// The name its words open the sheet by: its name and its line's words.
    opens_name: Option<SharedString>,
    on: bool,
    on_change: Option<Turn>,
    on_open: Option<Do>,
    /// The lists it moves among, and what draws it again, still, as it fades once it is gone.
    moves: Option<(Lists, Rc<dyn Fn() -> ToolTile>)>,
}

impl ToolTile {
    pub fn new(
        id: impl Into<ElementId>,
        key: impl Into<SharedString>,
        name: impl Into<SharedString>,
        on: bool,
    ) -> ToolTile {
        ToolTile {
            key: key.into(),
            id: id.into(),
            name: name.into(),
            brand: None,
            line: None,
            opens_name: None,
            on,
            on_change: None,
            on_open: None,
            moves: None,
        }
    }

    /// Moves with its lists (`data-move`, the web's `ListMotion`): slides where they change order, rises in, and fades as
    /// `still` draws it once it is gone.
    pub fn moving(mut self, lists: &Lists, still: impl Fn() -> ToolTile + 'static) -> ToolTile {
        self.moves = Some((lists.clone(), Rc::new(still)));
        self
    }

    /// The name its words open the sheet by, where it isn't just its name: its name and its line's words.
    pub fn opens_name(mut self, name: impl Into<SharedString>) -> ToolTile {
        self.opens_name = Some(name.into());
        self
    }

    pub fn brand(mut self, brand: Option<Brand>) -> ToolTile {
        self.brand = brand;
        self
    }

    /// The line under its name; none where it says nothing.
    pub fn line(mut self, line: impl IntoElement) -> ToolTile {
        self.line = Some(line.into_any_element());
        self
    }

    pub fn on_change(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> ToolTile {
        self.on_change = Some(Rc::new(on));
        self
    }

    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ToolTile {
        self.on_open = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ToolTile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut toggle = ControlToggle::new(
            self.id.clone(),
            self.name.clone(),
            self.on,
            tile_glyph(&self.name, self.brand),
        )
        .class(&STYLES, "tile")
        .titled_when_cut();
        if let Some(line) = self.line {
            toggle = toggle.line(line);
        }
        if let Some(on_change) = self.on_change {
            toggle = toggle.on_change(move |on, window, cx| on_change(on, window, cx));
        }
        if let Some(name) = self.opens_name {
            toggle = toggle.opens_name(name);
        }
        if let Some(on_open) = self.on_open {
            toggle = toggle.on_open(move |_, window, cx| on_open(window, cx));
        }
        let key = self.key.clone();
        let paper = theme::colour(cx.theme().tokens.paper);
        let cell = el(&STYLES, "cell")
            .attr("data-move", self.key.clone())
            .attr("data-tile", self.key)
            .id((self.id.clone(), "cell"));
        match self.moves {
            Some((lists, still)) => cell.on(div().id((self.id, "cell"))).finish(move |cell| {
                // The cell shows through, so what is behind it is painted under it as it passes the others.
                // What moves as its list does is the cell, not the module in it: named as the web names it.
                (lists.item(key.clone(), cell.keyed_part("cell", &key)))
                    .backdrop(paper)
                    .copy(move |_, _| still().into_any_element())
                    .into_any_element()
            }),
            None => cell,
        }
        .element(toggle)
    }
}

/// How a tile's line reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileTone {
    Failed,
    Yours,
}

/// A tile's line: in red where the tool failed, with a dot where it waits on the person, else quiet.
#[derive(IntoElement)]
pub struct TileLine {
    tone: Option<TileTone>,
    words: Said,
}

impl TileLine {
    pub fn new(tone: Option<TileTone>, words: impl Into<Said>) -> TileLine {
        TileLine {
            tone,
            words: words.into(),
        }
    }
}

impl RenderOnce for TileLine {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        match self.tone {
            Some(TileTone::Failed) => self
                .words
                .into(el(&STYLES, "lineFailed").tag("span"))
                .into_any_element(),
            tone => {
                let line = ControlLine::new(tone.map(|_| ControlTone::Yours));
                // The web's is inline in `.toggleLine`, whose own line (11.5px at 1.45) holds it a pixel down: the
                // engine sets no strut round an element.
                El::new()
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("padding-top", "1px")
                    .style("min-height", "16.675px")
                    .element(match self.words {
                        Said::Words(words) => line.words(words),
                        other => line.child(other.into(El::new())),
                    })
                    .into_any_element()
            }
        }
    }
}

/// A `<button>` of this module's: its host and where the pointer has it.
fn press(
    id: &ElementId,
    name: SharedString,
    on_click: Option<Do>,
    window: &mut Window,
    cx: &mut App,
) -> (
    gpui_kit::Stateful<gpui_kit::Div>,
    althar_kit::control::Pointer,
) {
    Pressable {
        on_click: on_click.map(|on_click| {
            Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| on_click(window, cx))
                as _
        }),
        ..Pressable::new(id.clone(), name, forced::take(Kind::new("button")))
    }
    .build(window, cx)
}

/// The tile that adds one: a plus in a circle and what it adds.
#[derive(IntoElement)]
pub struct AddTile {
    id: ElementId,
    words: SharedString,
    on_click: Option<Do>,
    /// A class of the consumer's module, as a `className` does.
    class: Option<&'static str>,
}

impl AddTile {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> AddTile {
        AddTile {
            id: id.into(),
            words: words.into(),
            on_click: None,
            class: None,
        }
    }

    pub fn on_click(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddTile {
        self.on_click = Some(Rc::new(on));
        self
    }

    /// Adds a class of `ToolTiles.module.css`, as the tiles' own `className` on it.
    pub fn class(mut self, class: &'static str) -> AddTile {
        self.class = Some(class);
        self
    }
}

impl RenderOnce for AddTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = press(&self.id, self.words.clone(), self.on_click, window, cx);
        el(&STYLES, "add")
            .tag("button")
            .when_some(self.class, |add, class| add.class(&STYLES, class))
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|add| add.observe().into_any_element())
            .child(
                el(&STYLES, "addCircle")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .glyph(Icon::new(IconName::Plus).size(16.)),
            )
            .child(el(&STYLES, "addWords").tag("span").text(self.words))
    }
}

/// A server to start from, as a tile: its mark or letter, its name and a line, and a plus.
#[derive(IntoElement)]
pub struct StarterTile {
    id: ElementId,
    name: SharedString,
    brand: Option<Brand>,
    line: SharedString,
    label: SharedString,
    on_click: Option<Do>,
}

impl StarterTile {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        line: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> StarterTile {
        StarterTile {
            id: id.into(),
            name: name.into(),
            brand: None,
            line: line.into(),
            label: label.into(),
            on_click: None,
        }
    }

    pub fn brand(mut self, brand: Option<Brand>) -> StarterTile {
        self.brand = brand;
        self
    }

    pub fn on_click(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> StarterTile {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for StarterTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = press(&self.id, self.label, self.on_click, window, cx);
        let picture = match self.brand {
            Some(brand) => el(&STYLES, "starterChip")
                .tag("span")
                .styling(BrandChip::new(Some(brand)).size(30.)),
            None => el(&STYLES, "letter starterLetter")
                .tag("span")
                .attr("aria-hidden", "true")
                .text(self.name.chars().take(1).collect::<String>().to_uppercase()),
        };
        el(&STYLES, "add")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|add| add.observe().into_any_element())
            .child(picture)
            .child(
                el(&STYLES, "starterWords")
                    .tag("span")
                    .child(el(&STYLES, "starterName").tag("span").text(self.name))
                    .child(el(&STYLES, "starterLine").tag("span").text(self.line)),
            )
            .child(
                el(&STYLES, "starterPlus")
                    .tag("svg")
                    .styling(Icon::new(IconName::Plus).size(14.)),
            )
    }
}

/// The tiles' grid: six columns, a tile across two; a group by its name where it has one.
#[derive(IntoElement)]
pub struct TileGrid {
    id: ElementId,
    label: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl TileGrid {
    pub fn new(id: impl Into<ElementId>) -> TileGrid {
        TileGrid {
            id: id.into(),
            label: None,
            children: Vec::new(),
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> TileGrid {
        self.label = Some(label.into());
        self
    }
}

impl gpui_kit::ParentElement for TileGrid {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TileGrid {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut grid = ControlGrid::new().columns(6).class(&STYLES, "grid");
        if let Some(label) = self.label {
            grid = grid.group(self.id, label);
        }
        grid.children(self.children)
    }
}

/// A group of tiles under its name, as a section of settings.
#[derive(IntoElement)]
pub struct ToolGroup {
    group: SettingGroup,
}

impl ToolGroup {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        heading_level: HeadingLevel,
    ) -> ToolGroup {
        ToolGroup {
            group: SettingGroup::new(id, title)
                .heading_level(heading_level)
                .class(&STYLES, "group"),
        }
    }

    pub fn note(mut self, note: impl Into<Said>) -> ToolGroup {
        self.group = self.group.note(note);
        self
    }
}

impl gpui_kit::ParentElement for ToolGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.group.extend(elements);
    }
}

impl RenderOnce for ToolGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.group
    }
}

/// Where an agent keeps its tools: its name, its mark, and the path.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolPlace {
    pub id: SharedString,
    pub name: SharedString,
    pub brand: Option<Brand>,
    pub path: SharedString,
}

/// No tools yet: said plainly, with where each agent keeps its own, and what adds one under it.
#[derive(IntoElement)]
pub struct ToolsEmpty {
    id: ElementId,
    icon: IconName,
    title: SharedString,
    line: SharedString,
    places: Vec<ToolPlace>,
    heading_level: HeadingLevel,
    children: Vec<AnyElement>,
}

impl ToolsEmpty {
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        title: impl Into<SharedString>,
        line: impl Into<SharedString>,
        heading_level: HeadingLevel,
    ) -> ToolsEmpty {
        ToolsEmpty {
            id: id.into(),
            icon,
            title: title.into(),
            line: line.into(),
            places: Vec::new(),
            heading_level,
            children: Vec::new(),
        }
    }

    pub fn places(mut self, places: Vec<ToolPlace>) -> ToolsEmpty {
        self.places = places;
        self
    }
}

impl gpui_kit::ParentElement for ToolsEmpty {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for ToolsEmpty {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut empty = EmptyState::new((self.id.clone(), "empty"), self.title, self.line)
            .icon(self.icon)
            .heading_level(self.heading_level);
        if !self.places.is_empty() {
            let places = el(&STYLES, "places")
                .tag("dl")
                .children(self.places.into_iter().map(|place| {
                    el(&STYLES, "place")
                        .child(
                            El::new()
                                .tag("dt")
                                .child(
                                    el(&STYLES, "placeMark")
                                        .tag("span")
                                        .attr("aria-hidden", "true")
                                        .element(match place.brand {
                                            Some(brand) => {
                                                BrandMark::new(brand).size(13.).into_any_element()
                                            }
                                            None => Icon::new(IconName::Plug)
                                                .size(13.)
                                                .into_any_element(),
                                        }),
                                )
                                .text(place.name),
                        )
                        .child(
                            El::new()
                                .tag("dd")
                                .child(el(&STYLES, "truncate").tag("code").text(place.path)),
                        )
                }));
            empty = empty.actions([places.into_any_element()]);
        }
        let mut none = el(&STYLES, "none").element(empty);
        for child in self.children {
            none = none.element(child);
        }
        none
    }
}

/// The name of a kind of tiles, as a heading.
#[derive(IntoElement)]
pub struct TilesKind {
    id: ElementId,
    words: SharedString,
    heading_level: HeadingLevel,
}

impl TilesKind {
    pub fn new(
        id: impl Into<ElementId>,
        words: impl Into<SharedString>,
        heading_level: HeadingLevel,
    ) -> TilesKind {
        TilesKind {
            id: id.into(),
            words: words.into(),
            heading_level,
        }
    }
}

impl RenderOnce for TilesKind {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "kind")
            .tag("h3")
            .styling(Heading::new(self.id, self.heading_level, self.words))
    }
}

/// The tiles while they load: six ghosts, said to a screen reader as loading.
#[derive(IntoElement)]
pub struct TilesLoading {
    id: ElementId,
    label: SharedString,
}

impl TilesLoading {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> TilesLoading {
        TilesLoading {
            id: id.into(),
            label: label.into(),
        }
    }
}

impl RenderOnce for TilesLoading {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = self.id;
        let mut grid = TileGrid::new((id.clone(), "grid"));
        for at in 0..6_usize {
            grid = grid.child(
                el(&STYLES, "cell").tag("span").child(
                    el(&STYLES, "ghost").styling(
                        Skeleton::new((id.clone(), SharedString::from(format!("ghost-{at}"))))
                            .shape(SkeletonShape::Sheet)
                            .height(66.),
                    ),
                ),
            );
        }
        // `role="status" aria-busy="true"`: a status has no name of its own; its hidden words are what it says.
        El::new()
            .attr("aria-busy", "true")
            .on(div().id(id).role(Role::Status))
            .finish(|status| status.aria(polite()).observe().into_any_element())
            .element(VisuallyHidden::new(self.label))
            .element(grid)
    }
}

/// The tiles couldn't be read: why, on a wash, with a way to try again.
#[derive(IntoElement)]
pub struct TilesFailed {
    id: ElementId,
    error: SharedString,
    retry: SharedString,
    on_retry: Option<Do>,
}

impl TilesFailed {
    pub fn new(
        id: impl Into<ElementId>,
        error: impl Into<SharedString>,
        retry: impl Into<SharedString>,
    ) -> TilesFailed {
        TilesFailed {
            id: id.into(),
            error: error.into(),
            retry: retry.into(),
            on_retry: None,
        }
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TilesFailed {
        self.on_retry = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for TilesFailed {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut problem = Problem::new(self.id.clone(), self.error).banner(true);
        if let Some(on_retry) = self.on_retry {
            problem = problem.action(
                Button::new((self.id, "retry"), self.retry)
                    .size(ButtonSize::Small)
                    .icon(IconName::Reload)
                    .on_click(move |_, window, cx| on_retry(window, cx)),
            );
        }
        problem
    }
}

/// One fact of a sheet: its label and what it is.
#[derive(IntoElement)]
pub struct SheetFact {
    label: SharedString,
    value: AnyElement,
}

impl SheetFact {
    pub fn new(label: impl Into<SharedString>, value: impl IntoElement) -> SheetFact {
        SheetFact {
            label: label.into(),
            value: value.into_any_element(),
        }
    }
}

impl RenderOnce for SheetFact {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "fact")
            .child(el(&STYLES, "factLabel").tag("span").text(self.label))
            .child(el(&STYLES, "factValue").element(self.value))
    }
}

/// Taking a tool out, at the foot of its sheet: a quiet button.
#[derive(IntoElement)]
pub struct RemoveAction {
    id: ElementId,
    words: SharedString,
    on_click: Option<Do>,
}

impl RemoveAction {
    pub fn new(id: impl Into<ElementId>, words: impl Into<SharedString>) -> RemoveAction {
        RemoveAction {
            id: id.into(),
            words: words.into(),
            on_click: None,
        }
    }

    pub fn on_click(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> RemoveAction {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for RemoveAction {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut button = Button::new(self.id, self.words)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .class(&STYLES, "removeButton");
        if let Some(on_click) = self.on_click {
            button = button.on_click(move |_, window, cx| on_click(window, cx));
        }
        el(&STYLES, "remove").element(button)
    }
}

type Roles = Rc<dyn Fn(Vec<ToolRoleId>, &mut Window, &mut App)>;

/// Who gets a tool: a round switch for each role.
#[derive(IntoElement)]
pub struct RoleSwitches {
    id: ElementId,
    name: SharedString,
    roles: Vec<ToolRoleId>,
    on_change: Option<Roles>,
    text: &'static ToolWordsText,
}

impl RoleSwitches {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        roles: Vec<ToolRoleId>,
        text: &'static ToolWordsText,
    ) -> RoleSwitches {
        RoleSwitches {
            id: id.into(),
            name: name.into(),
            roles,
            on_change: None,
            text,
        }
    }

    pub fn on_change(
        mut self,
        on: impl Fn(Vec<ToolRoleId>, &mut Window, &mut App) + 'static,
    ) -> RoleSwitches {
        self.on_change = Some(Rc::new(on));
        self
    }
}

/// A role's glyph.
fn role_glyph(role: ToolRoleId) -> IconName {
    match role {
        ToolRoleId::Lead => IconName::Work,
        ToolRoleId::Reviewer => IconName::Comment,
        ToolRoleId::Coordinator => IconName::Agents,
    }
}

impl RenderOnce for RoleSwitches {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (id, text, roles) = (self.id, self.text, self.roles);
        let mut group = el(&STYLES, "roles")
            .attr("role", "group")
            .on(div()
                .id(id.clone())
                .role(Role::Group)
                .aria_label(text.who_gets_label))
            .observed();
        for role in TOOL_ROLES {
            let on = roles.contains(&role);
            let label: SharedString = text.role_gets(role.name(), &self.name).into();
            let switch_id: ElementId = (id.clone(), role.name()).into();
            let (on_change, now) = (self.on_change.clone(), roles.clone());
            let (root, pointer) = Pressable {
                on_click: on_change.map(|on_change| {
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let next = TOOL_ROLES
                            .into_iter()
                            .filter(|one| match *one == role {
                                true => !on,
                                false => now.contains(one),
                            })
                            .collect();
                        on_change(next, window, cx)
                    }) as _
                }),
                ..Pressable::new(
                    switch_id.clone(),
                    label.clone(),
                    forced::take(
                        Kind::new("button")
                            .role("switch")
                            .attr("aria-label", &label),
                    ),
                )
            }
            .build(window, cx);
            let name = match role {
                ToolRoleId::Lead => text.roles.lead,
                ToolRoleId::Reviewer => text.roles.reviewer,
                ToolRoleId::Coordinator => text.roles.coordinator,
            };
            group = group.child(
                el(&STYLES, "role")
                    .tag("button")
                    .attr("role", "switch")
                    .attr("aria-checked", if on { "true" } else { "false" })
                    .id(switch_id)
                    .pointer(pointer)
                    .on(root.role(Role::Switch).aria_toggled(if on {
                        accesskit::Toggled::True
                    } else {
                        accesskit::Toggled::False
                    }))
                    .finish(|role| role.observe().into_any_element())
                    .child(
                        el(&STYLES, "roleCircle")
                            .tag("span")
                            .when(on, |circle| circle.class(&STYLES, "roleOn"))
                            .attr("aria-hidden", "true")
                            .glyph(Icon::new(role_glyph(role)).size(16.)),
                    )
                    .child(
                        el(&STYLES, "roleName")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .text(name),
                    ),
            );
        }
        group
    }
}

type Pick = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;

/// The projects a tool is on in: a pill for each, pressed where it is.
#[derive(IntoElement)]
pub struct ProjectPicks {
    id: ElementId,
    name: SharedString,
    projects: Vec<ToolProjectView>,
    off_in: Vec<SharedString>,
    on_change: Option<Pick>,
    text: &'static ToolWordsText,
}

impl ProjectPicks {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        projects: Vec<ToolProjectView>,
        off_in: Vec<SharedString>,
        text: &'static ToolWordsText,
    ) -> ProjectPicks {
        ProjectPicks {
            id: id.into(),
            name: name.into(),
            projects,
            off_in,
            on_change: None,
            text,
        }
    }

    /// Hears a project turned on or off for the tool, by its id.
    pub fn on_change(
        mut self,
        on: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static,
    ) -> ProjectPicks {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for ProjectPicks {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let mut group = el(&STYLES, "picks")
            .attr("role", "group")
            .on(div()
                .id(id.clone())
                .role(Role::Group)
                .aria_label(self.text.projects_for(&self.name)))
            .observed();
        for project in self.projects {
            let on = !self.off_in.contains(&project.id);
            let pick_id: ElementId = (id.clone(), project.id.clone()).into();
            let (on_change, project_id) = (self.on_change.clone(), project.id.clone());
            let (root, pointer) = Pressable {
                pressed: Some(on),
                on_click: on_change.map(|on_change| {
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        on_change(&project_id, !on, window, cx)
                    }) as _
                }),
                ..Pressable::new(
                    pick_id.clone(),
                    project.name.clone(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            group = group.child(
                el(&STYLES, "pick")
                    .tag("button")
                    .when(!on, |pick| pick.class(&STYLES, "pickOut"))
                    .attr("aria-pressed", if on { "true" } else { "false" })
                    .id(pick_id)
                    .pointer(pointer)
                    .on(root)
                    .finish(|pick| pick.observe().into_any_element())
                    .child(
                        // Named as the web's motion names it, by its own class: it fades as its project is left out.
                        el(&STYLES, "pickMark")
                            .tag("svg")
                            .finish(|mark| mark.part("mark").into_any_element())
                            .styling(ProjectMark::new(project.id, project.ink).size(16.)),
                    )
                    .child(el(&STYLES, "truncate").tag("span").text(project.name)),
            );
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::css::titled::said;
    use gpui_kit::{
        IntoElement as _, Modifiers, ParentElement as _, Styled as _, VisualTestContext, div, px,
    };

    use super::ToolTile;
    use crate::harness::{after, app, frame, named, open};

    const LONG: &str = "a-server-with-a-name-far-too-long-for-its-tile";

    /// The title shown once the pointer has rested on the tile's name.
    fn rested(name: &'static str, cx: &mut VisualTestContext) -> Option<String> {
        let button = named(cx, gpui_kit::Role::Button, name).expect("its words");
        cx.simulate_mouse_move(button.bounds.center(), None, Modifiers::none());
        frame(cx);
        after(Duration::from_millis(700), cx);
        cx.update(|window, cx| said(window, cx))
            .map(|title| title.to_string())
    }

    /// A name cut short shows whole where the pointer rests on it; one that fits says nothing more.
    #[test]
    fn a_name_cut_short_shows_whole_on_hover() {
        for (name, cut) in [(LONG, true), ("figma", false)] {
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let tile = ToolTile::new("tile", "key", name, true).on_open(|_, _| {});
                div().w(px(180.)).child(tile).into_any_element()
            });
            frame(cx);
            frame(cx);
            assert_eq!(rested(name, cx), cut.then(|| name.to_owned()));
        }
    }
}
