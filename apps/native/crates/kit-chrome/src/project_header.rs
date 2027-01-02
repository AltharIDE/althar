//! `chrome/ProjectHeader`: the top of a project's screen, under the window's bar: the bar a task has, so nothing at the
//! top moves between a project and its tasks. Where a task has its way back and its title, the project has its mark
//! and its name, the screen's heading. Then, as a task's: where it stands in one chip, its views as its faces, and what
//! it opens at the end.
//!
//! Where it stands is violet while something waits on you, its count a way into the first of it (pointed at, what each
//! is); blue while work runs, how much; grey and checked when neither. Until the work is read, no chip. Its views are
//! the project's rooms ([`room_options`]); at the end, what it runs (a `RunButton`), then ⋯: Tasks' layout
//! ([`PaneLayoutGroup`]), then what it is made of: its repositories, each with its host's mark, and the tracker its
//! tasks name, each opening where it lives. The project's colour is in its mark alone.
//!
//! Drawn from `ProjectHeader.module.css`, on [`TitleBar`] and [`TaskHeader`], its faces named as the project's views.

use std::rc::Rc;

use althar_kit::{
    css::{Module, el},
    forced::{self, Kind},
    foundations::{Brand, BrandMark, IconName, ProjectInk, ProjectMark, Room, TaskStatus},
    motion::named::names,
    observe::Observe as _,
    primitives::{Align, HeadingLevel, Menu, MenuGroup, MenuItem, Pressable},
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Refineable as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

use crate::{
    OnPress,
    chrome_button::ChromeButton,
    pane_layout::PaneLayoutGroup,
    project_tabs::Trigger,
    room_switch::{ArtifactsNews, RoomOptionsOf, room_face, room_options},
    task_header::TaskHeader,
    title_bar::{Lights, TitleBar, TitleBarProps},
    work_status::{PreviewAlign, WorkNeed, WorkStatus, WorkStatusProps},
};

static STYLES: Module = Module::new("chrome/ProjectHeader/ProjectHeader.module.css");

/// Something the project is made of: a repository with its host's mark, or the tracker its tasks name.
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectPart {
    pub id: SharedString,
    pub name: SharedString,
    /// Its host's or tracker's mark; without one, an empty place where it would be.
    pub brand: Option<Brand>,
    /// What opening it says: Open on GitHub.
    pub open_label: Option<SharedString>,
    /// Opens it where it lives; without it, it is listed, not offered.
    #[serde(skip)]
    pub on_open: Option<OnPress>,
}

/// What a story's JSON gives the header, beside its handlers and slots.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectHeaderProps {
    pub name: SharedString,
    /// What its mark is drawn from: what stays when it is renamed, such as its id.
    pub seed: SharedString,
    pub ink: ProjectInk,
    /// How many things wait on you; with this and `in_progress` both unknown, no chip.
    pub yours: Option<u32>,
    pub in_progress: Option<u32>,
    pub room: Room,
    /// The conversation has something you haven't seen.
    pub news: Option<bool>,
    pub settings_need_you: Option<bool>,
    pub automations_need_you: Option<bool>,
    pub artifacts: Option<ArtifactsNews>,
    /// Under the tabs, none; a window of its own leaves room for the system's lights.
    pub lights: Lights,
    pub heading_level: Option<u8>,
}

impl Default for ProjectHeaderProps {
    fn default() -> ProjectHeaderProps {
        ProjectHeaderProps {
            name: SharedString::default(),
            seed: SharedString::default(),
            ink: ProjectInk::Teal,
            yours: None,
            in_progress: None,
            room: Room::Both,
            news: None,
            settings_need_you: None,
            automations_need_you: None,
            artifacts: None,
            lights: Lights::None,
            heading_level: None,
        }
    }
}

type OnRoom = Rc<dyn Fn(Room, &mut Window, &mut App)>;

/// The project's header: `ProjectHeader::new("header", props).on_room(…)`.
#[derive(IntoElement)]
pub struct ProjectHeader {
    id: ElementId,
    props: ProjectHeaderProps,
    needs: Vec<WorkNeed>,
    on_yours: Option<OnPress>,
    on_room: Option<OnRoom>,
    parts: Vec<ProjectPart>,
    panes: Option<PaneLayoutGroup>,
    run: Vec<AnyElement>,
    style: StyleRefinement,
}

impl ProjectHeader {
    pub fn new(id: impl Into<ElementId>, props: ProjectHeaderProps) -> ProjectHeader {
        ProjectHeader {
            id: id.into(),
            props,
            needs: Vec::new(),
            on_yours: None,
            on_room: None,
            parts: Vec::new(),
            panes: None,
            run: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// What waits on you, shown while the count is pointed at, each opening its own.
    pub fn needs(mut self, needs: Vec<WorkNeed>) -> ProjectHeader {
        self.needs = needs;
        self
    }

    /// Opens the first thing that waits on you; without it, the count is words.
    pub fn on_yours(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ProjectHeader {
        self.on_yours = Some(Rc::new(on));
        self
    }

    /// A view was chosen, or its home pressed (the board).
    pub fn on_room(mut self, on: impl Fn(Room, &mut Window, &mut App) + 'static) -> ProjectHeader {
        self.on_room = Some(Rc::new(on));
        self
    }

    /// What the project is made of, its repositories first; with none, no ⋯.
    pub fn parts(mut self, parts: Vec<ProjectPart>) -> ProjectHeader {
        self.parts = parts;
        self
    }

    /// The home's panes, laid out from ⋯.
    pub fn panes(mut self, panes: PaneLayoutGroup) -> ProjectHeader {
        self.panes = Some(panes);
        self
    }

    /// What it runs, with no agent: a `RunButton`, after the picker of where it runs, given first.
    pub fn run(mut self, run: impl IntoElement) -> ProjectHeader {
        self.run.push(run.into_any_element());
        self
    }
}

impl Styled for ProjectHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Where it stands: what waits on you first, then what runs, then neither; nothing until either is known.
enum Standing {
    Nothing,
    Words(SharedString),
    Count,
}

impl RenderOnce for ProjectHeader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.chrome.project_header;
        let id = self.id.clone();
        let props = self.props;
        let (status, standing) = match (props.yours, props.in_progress) {
            (None, None) => (TaskStatus::Done, Standing::Nothing),
            (Some(yours), _) if yours > 0 => (TaskStatus::Yours, Standing::Count),
            (_, Some(running)) if running > 0 => (
                TaskStatus::Running,
                Standing::Words(
                    words()
                        .kit
                        .chrome
                        .work_status
                        .running(f64::from(running))
                        .into(),
                ),
            ),
            _ => (TaskStatus::Done, Standing::Words(t.quiet.into())),
        };
        let mut header =
            TaskHeader::new((id.clone(), "task"), props.name.clone(), status).faces_label(t.views);
        header = match standing {
            Standing::Nothing => header,
            Standing::Words(words) => header.state(words),
            Standing::Count => {
                let mut count = WorkStatus::new(
                    (id.clone(), "status"),
                    WorkStatusProps {
                        yours: props.yours.unwrap_or_default(),
                        bare: true,
                        align: PreviewAlign::Start,
                        ..WorkStatusProps::default()
                    },
                )
                .needs(self.needs);
                if let Some(on) = self.on_yours {
                    count = count.on_yours(move |window, cx| on(window, cx));
                }
                header.state_node(count)
            }
        };
        // The views have no shortcut of their own: ⌘ and a number belongs to the window's tabs.
        let faces = room_options(&RoomOptionsOf {
            news: props.news.unwrap_or_default(),
            needs_you: props.settings_need_you.unwrap_or_default(),
            automations_need_you: props.automations_need_you.unwrap_or_default(),
            artifacts: props.artifacts,
            no_shortcuts: true,
        });
        header = header.faces(faces, room_face(props.room).as_str());
        if let Some(on_room) = self.on_room.clone() {
            header = header.on_face(move |face, window, cx| {
                if let Some(room) = Room::ALL.iter().find(|room| room.as_str() == face.as_ref()) {
                    on_room(*room, window, cx);
                }
            });
        }
        for run in self.run {
            header = header.action(run);
        }
        if self.panes.is_some() || !self.parts.is_empty() {
            header = header.action(more(&id, self.parts, self.panes, t.more, t.made_of));
        }

        // The project's mark and name: the screen's heading, and the way to its board.
        let home_id: ElementId = (id.clone(), "home").into();
        let forced = forced::take(Kind::new("button"));
        let on_room = self.on_room;
        let (root, pointer) = Pressable {
            on_click: on_room.map(|on| {
                Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    on(Room::Board, window, cx)
                }) as althar_kit::primitives::ClickHandler
            }),
            ..Pressable::new(home_id.clone(), props.name.clone(), forced)
        }
        .build(window, cx);
        let home = el(&STYLES, "home")
            .tag("button")
            .id(home_id)
            .pointer(pointer)
            .on(root)
            .finish(|host| host.observe().into_any_element())
            .child(
                el(&STYLES, "mark")
                    .tag("svg")
                    .attr("data-ink", props.ink.as_str())
                    .styling(ProjectMark::new(props.seed.clone(), props.ink).size(18.)),
            )
            .child(
                el(&STYLES, "name")
                    .attr("dir", "auto")
                    .tag("span")
                    .text(props.name.clone()),
            );
        let level = props.heading_level.unwrap_or(1).clamp(1, 6);
        let crumb_id: ElementId = (id.clone(), "crumb").into();
        let crumb = el(&STYLES, "crumb")
            .tag("h1")
            .id(crumb_id.clone())
            .on(div()
                .id(crumb_id)
                .role(Role::Heading)
                .aria_level(usize::from(level))
                .aria_label(props.name.clone()))
            .attr("title", props.name.clone())
            .observed()
            .element(names(&props.name))
            .child(home);
        let _ = HeadingLevel::H1;

        let bar = TitleBar::new(
            id,
            TitleBarProps {
                lights: props.lights,
                controls: None,
            },
        )
        .child(crumb)
        .end(header);
        let mut bar = bar.flex_none();
        bar.style().refine(&self.style);
        bar
    }
}

/// ⋯: the home's layout, then what the project is made of, each opening where it lives.
fn more(
    id: &ElementId,
    parts: Vec<ProjectPart>,
    panes: Option<PaneLayoutGroup>,
    label: &'static str,
    made_of: &'static str,
) -> impl IntoElement {
    let mut menu = Menu::new(
        (id.clone(), "more"),
        Trigger(
            ChromeButton::new((id.clone(), "more-button"), IconName::More, label).compact(true),
        ),
        label,
    )
    .align(Align::End)
    .width(280.);
    if let Some(panes) = panes {
        menu = menu.child(panes);
    }
    if !parts.is_empty() {
        let mut group = MenuGroup::new(made_of);
        for part in parts {
            let lead: AnyElement = match part.brand {
                Some(brand) => BrandMark::new(brand).size(14.).into_any_element(),
                None => el(&STYLES, "noMark")
                    .tag("span")
                    .attr("aria-hidden", "true")
                    .into_any_element(),
            };
            let mut item = MenuItem::new(part.name.clone())
                .lead(lead)
                .disabled(part.on_open.is_none());
            if let Some(hint) = part.open_label.clone() {
                item = item.hint(hint);
            }
            let on_open = part.on_open.clone();
            item = item.on_select(move |_, window, cx| {
                if let Some(on) = &on_open {
                    on(window, cx);
                }
            });
            group = group.child(item);
        }
        menu = menu.child(group);
    }
    menu
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::Role;

    use super::*;
    use crate::harness;

    fn kestrel() -> ProjectHeaderProps {
        ProjectHeaderProps {
            name: "Kestrel".into(),
            seed: "kestrel".into(),
            yours: Some(2),
            in_progress: Some(3),
            ..ProjectHeaderProps::default()
        }
    }

    /// Its name is the screen's heading, where what waits is said, and what runs is not said again beside it.
    #[test]
    fn names_the_screen_and_says_what_waits_not_what_runs() {
        let mut app = harness::app();
        let cx = harness::open(&mut app, |_, _| {
            ProjectHeader::new("header", kestrel())
                .on_yours(|_, _| {})
                .into_any_element()
        });
        let heading = harness::node(cx, Role::Heading, "Kestrel");
        assert_eq!(heading.node.level(), Some(1));
        harness::node(cx, Role::Button, "2 need you");
        assert!(
            harness::texts(cx)
                .iter()
                .all(|text| !text.contains("running")),
            "{:?}",
            harness::texts(cx)
        );
    }

    /// Where nothing waits, it says what runs, or that nothing does; until the work is read, it says neither.
    #[test]
    fn says_what_runs_then_that_nothing_does_and_nothing_before_it_is_read() {
        let says = |yours, running| {
            let mut app = harness::app();
            let cx = harness::open(&mut app, move |_, _| {
                ProjectHeader::new(
                    "header",
                    ProjectHeaderProps {
                        yours,
                        in_progress: running,
                        ..kestrel()
                    },
                )
                .into_any_element()
            });
            harness::texts(cx)
        };
        assert!(
            says(Some(0), Some(3))
                .iter()
                .any(|text| text.contains("3 running"))
        );
        assert!(
            says(Some(0), Some(0))
                .iter()
                .any(|text| text == "Nothing running")
        );
        let unread = says(None, None);
        assert!(
            unread.iter().all(|text| !text.contains("running")),
            "{unread:?}"
        );
    }

    /// Its mark and name are the way to its board.
    #[test]
    fn its_mark_and_name_go_to_its_board() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let seen = log.clone();
        let cx = harness::open(&mut app, move |_, _| {
            let seen = seen.clone();
            ProjectHeader::new("header", kestrel())
                .on_room(move |room, _, _| seen.borrow_mut().push(room))
                .into_any_element()
        });
        let home = harness::node(cx, Role::Button, "Kestrel");
        harness::click(harness::middle(&home), cx);
        assert_eq!(*log.borrow(), vec![Room::Board]);
    }

    /// With nothing to lay out and nothing it is made of, no ⋯.
    #[test]
    fn has_no_more_with_nothing_to_offer() {
        let has_more = |parts: Vec<ProjectPart>| {
            let mut app = harness::app();
            let cx = harness::open(&mut app, move |_, _| {
                ProjectHeader::new("header", kestrel())
                    .parts(parts.clone())
                    .into_any_element()
            });
            harness::nodes(cx)
                .iter()
                .any(|node| node.node.label() == Some("More"))
        };
        assert!(!has_more(Vec::new()));
        assert!(has_more(vec![ProjectPart {
            id: "api".into(),
            name: "kestrel-api".into(),
            ..ProjectPart::default()
        }]));
    }
}
