//! `home/ProjectList`: every project, as the home's side list: a row each, the ones that need you first, then the ones
//! with work in progress, then the quiet ones. A row is the project's mark, its name, and a quiet line under it: what
//! is off (held for a reset, waiting for a free agent, or on a call of the person's), or else how much is in progress,
//! or else when it last had a task. At its end, how many calls wait there, in violet; otherwise a still grey tick for
//! each task in progress. The row opens the project. Past [`QUIET_FOLD`] projects, the quiet ones fold into one line at
//! the end. The list scrolls on its own. Hovered or focused, a row shows its menu at its end, over what it counts: its
//! conversation, its settings, and apart, in red, taking it out of Althar.

use std::rc::Rc;

use althar_kit::{
    control::focus_handle,
    css::{self, El, Module, State, el},
    forced::{self, Kind},
    foundations::{IconName, ProjectMark, mod_key, vocabulary::TaskStatus},
    primitives::{
        Align, Caret, ClickHandler, Disclosure, DisclosureTrigger, Fold, IconButton,
        IconButtonSize, Menu, MenuItem, MenuSeparator, MenuTone, OpenWith, Opening, Pressable,
        Tipped, VisuallyHidden,
    },
    slot::Slotted,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, div,
};
use serde::Deserialize;

use crate::ProjectRef;

static STYLES: Module = Module::new("home/ProjectList/ProjectList.module.css");
/// `home/WorkTicks`' module: a row's ticks are its ticks, hidden from a screen reader.
static TICKS_STYLES: Module = Module::new("home/WorkTicks/WorkTicks.module.css");

/// Past this many projects, the quiet ones fold away.
pub const QUIET_FOLD: usize = 8;

/// A row's mark, as its `<ProjectMark size={30}>` says it.
const MARK: f32 = 30.;

/// The most ticks a row draws.
const TICKS: usize = 5;

/// A task in progress, as a tick in its project's row: still, when held or waiting.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProjectListTask {
    pub id: SharedString,
    #[serde(default)]
    pub status: Option<TaskStatus>,
}

/// A project, as its row is given it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectListItem {
    pub id: SharedString,
    pub project: ProjectRef,
    /// Calls in it that wait on you.
    pub yours: u32,
    /// Its tasks in progress, in order.
    pub tasks: Vec<ProjectListTask>,
    /// What a project with nothing going on says under its name: Last task 11 days ago.
    #[serde(default)]
    pub note: Option<SharedString>,
}

/// What a story's JSON gives the list beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectListProps {
    pub projects: Vec<ProjectListItem>,
}

trait MapIf: Sized {
    fn map_if(self, on: bool, with: impl FnOnce(Self) -> Self) -> Self {
        if on { with(self) } else { self }
    }
}

impl MapIf for El {}

type WithId = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
/// What a project's waiting tasks wait for, by how many and which: 2 waiting: 4 of 4 agents busy.
type QueuedWords = Rc<dyn Fn(usize, &[&str]) -> String>;

/// What a row, and its menu, does.
#[derive(Clone, Default)]
struct RowWays {
    on_open_project: Option<WithId>,
    on_talk: Option<WithId>,
    on_project_settings: Option<WithId>,
    on_remove_project: Option<WithId>,
}

/// The home's side list of projects.
#[derive(IntoElement)]
pub struct ProjectList {
    id: ElementId,
    props: ProjectListProps,
    ways: RowWays,
    on_new_project: Option<ClickHandler>,
    queued: Option<QueuedWords>,
    style: StyleRefinement,
}

impl ProjectList {
    pub fn new(id: impl Into<ElementId>, props: ProjectListProps) -> ProjectList {
        ProjectList {
            id: id.into(),
            props,
            ways: RowWays::default(),
            on_new_project: None,
            queued: None,
            style: StyleRefinement::default(),
        }
    }

    /// Says why a project's tasks wait their turn, in place of only how many do.
    pub fn queued(mut self, words: impl Fn(usize, &[&str]) -> String + 'static) -> ProjectList {
        self.queued = Some(Rc::new(words));
        self
    }

    pub fn on_open_project(
        mut self,
        open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectList {
        self.ways.on_open_project = Some(Rc::new(open));
        self
    }

    /// Start a new project, in a tab of its own. Without it, no way to from here.
    pub fn on_new_project(mut self, new: impl Fn(&mut Window, &mut App) + 'static) -> ProjectList {
        self.on_new_project = Some(Rc::new(
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| new(window, cx),
        ));
        self
    }

    /// A row's menu: its conversation with its coordinator.
    pub fn on_talk(
        mut self,
        talk: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectList {
        self.ways.on_talk = Some(Rc::new(talk));
        self
    }

    /// A row's menu: its settings.
    pub fn on_project_settings(
        mut self,
        settings: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectList {
        self.ways.on_project_settings = Some(Rc::new(settings));
        self
    }

    /// A row's menu: taking it out of Althar. Asks first: it opens what confirms it, and nothing goes until that is
    /// pressed.
    pub fn on_remove_project(
        mut self,
        remove: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> ProjectList {
        self.ways.on_remove_project = Some(Rc::new(remove));
        self
    }
}

impl Styled for ProjectList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Only what is off, in a few words; nothing when all is well.
fn off_of(tasks: &[ProjectListTask], why: Option<&QueuedWords>) -> String {
    let text = &words().kit.home.project_list;
    let of = |status| {
        tasks
            .iter()
            .filter(|task| task.status == Some(status))
            .count()
    };
    let queued: Vec<&str> = tasks
        .iter()
        .filter(|task| task.status == Some(TaskStatus::Queued))
        .map(|task| task.id.as_ref())
        .collect();
    [
        (of(TaskStatus::Paused) > 0).then(|| text.held(of(TaskStatus::Paused) as f64)),
        (!queued.is_empty()).then(|| match why {
            Some(why) => why(queued.len(), &queued),
            None => text.queued(queued.len() as f64, &queued),
        }),
        (of(TaskStatus::Yours) > 0).then(|| text.waiting(of(TaskStatus::Yours) as f64)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// All a row reads: its project, what is off in it, and which things it does.
#[derive(Clone, PartialEq)]
struct Says {
    project: ProjectListItem,
    off: String,
    does: [bool; 4],
}

/// [`row`], drawn again only when what it reads changed: the list is drawn with the whole home, as anything in it moves.
fn kept_row(
    list: &ElementId,
    project: ProjectListItem,
    ways: &RowWays,
    queued: Option<&QueuedWords>,
) -> impl IntoElement + use<> {
    let says = Says {
        off: off_of(&project.tasks, queued),
        does: [
            ways.on_open_project.is_some(),
            ways.on_talk.is_some(),
            ways.on_project_settings.is_some(),
            ways.on_remove_project.is_some(),
        ],
        project,
    };
    let kept_as = ElementId::from((list.clone(), says.project.id.clone()));
    let (list, ways, of) = (list.clone(), ways.clone(), says.clone());
    css::kept((kept_as, "kept"), says, move |window, cx| {
        row(&list, &of, &ways, window, cx)
    })
}

/// A project's row: a `li`, its button (or words where it can't be opened) and, over its end, its menu.
fn row(list: &ElementId, says: &Says, ways: &RowWays, window: &mut Window, cx: &mut App) -> El {
    let p = &says.project;
    let text = &words().kit.home.project_list;
    let id: ElementId = (list.clone(), p.id.clone()).into();
    let within = focus_handle(&(id.clone(), "within").into(), window, cx);
    // Held open while its menu is, so the row stays as it was hovered.
    let menu_open = window.use_keyed_state((id.clone(), "menu-open"), cx, |_, _| false);
    let open = *menu_open.read(cx);
    let in_focus = within.contains_focused(window, cx);
    let menu = ways.on_talk.is_some()
        || ways.on_project_settings.is_some()
        || ways.on_remove_project.is_some();
    let quiet = p.yours == 0 && p.tasks.is_empty();
    let said = if !says.off.is_empty() {
        Some(says.off.clone())
    } else if !p.tasks.is_empty() {
        Some(text.in_progress(p.tasks.len() as f64))
    } else {
        p.note.as_ref().map(|note| note.to_string())
    }
    .filter(|said| !said.is_empty());
    let name = p.project.name.clone();
    let classes = match (quiet, menu) {
        (false, false) => "item",
        (true, false) => "item quietItem",
        (false, true) => "item withMenu",
        (true, true) => "item quietItem withMenu",
    };
    let body = |row: El| {
        let mut words_el = el(&STYLES, "words").tag("span").child(
            el(&STYLES, "name")
                .attr("dir", "auto")
                .tag("span")
                .text(name.clone()),
        );
        if let Some(said) = &said {
            words_el = words_el.child(el(&STYLES, "said").tag("span").text(said.clone()));
        }
        let row = row
            .child(
                el(&STYLES, "mark").tag("svg").styling(
                    ProjectMark::new(p.project.seed.clone(), p.project.ink)
                        .size(MARK)
                        .quiet(quiet),
                ),
            )
            .child(words_el);
        if p.yours > 0 {
            row.child(
                el(&STYLES, "yours")
                    .tag("span")
                    .child(El::new().tag("i"))
                    .child(El::new().tag("span").text(p.yours.to_string()))
                    .element(VisuallyHidden::new(text.after(&text.yours(p.yours as f64)))),
            )
        } else if !p.tasks.is_empty() {
            // `<WorkTicks aria-hidden>`: its ticks, hidden from a screen reader as the web hides them, so drawn from
            // its module here rather than as its `img`.
            let shown = p.tasks.iter().take(TICKS).map(|task| {
                let still = task.status.unwrap_or(TaskStatus::Running) != TaskStatus::Running;
                el(&TICKS_STYLES, if still { "tick still" } else { "tick" }).tag("i")
            });
            row.child(
                el(&TICKS_STYLES, "ticks")
                    .class(&STYLES, "ticks")
                    .tag("span")
                    .children(shown)
                    .map_if(p.tasks.len() > TICKS, |ticks| {
                        ticks.child(
                            el(&TICKS_STYLES, "more")
                                .tag("span")
                                .text(format!("+{}", p.tasks.len() - TICKS)),
                        )
                    }),
            )
        } else {
            row
        }
    };
    let row_el = match &ways.on_open_project {
        Some(open) => {
            let (open, project_id) = (open.clone(), p.id.clone());
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        open(&project_id, window, cx)
                    },
                )),
                ..Pressable::new(
                    (id.clone(), "open").into(),
                    button_name(p, said.as_deref()).into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            body(
                el(&STYLES, "row")
                    .tag("button")
                    .attr("type", "button")
                    .pointer(pointer)
                    .on(root)
                    .observed(),
            )
        }
        None => body(el(&STYLES, "row").tag("span")),
    };
    let mut item = el(&STYLES, classes)
        .tag("li")
        .on(div()
            .id(id.clone())
            .role(Role::ListItem)
            .track_focus(&within.tab_stop(false)))
        .observed()
        .state(State::FocusWithin, in_focus)
        .child(row_el);
    if open {
        item = item.attr("data-open", "true");
    }
    if !menu {
        return item;
    }
    let label = SharedString::from(text.menu(&p.project.name));
    let mut menu_el = Menu::new(
        (id.clone(), "menu"),
        IconButton::new((id.clone(), "more"), IconName::More, label.clone())
            .size(IconButtonSize::Small)
            // The kit's every icon button says its name in a tooltip too, which describes it while it shows.
            .tipped((id.clone(), "more-tip"), window, cx),
        label,
    )
    .align(Align::End)
    .open(open)
    .on_open_change({
        let menu_open = menu_open.clone();
        move |next, window, cx| {
            menu_open.update(cx, |open, _| *open = next);
            window.refresh();
        }
    });
    let pick = |on: &WithId, project: &SharedString| {
        let (on, project) = (on.clone(), project.clone());
        move |_, window: &mut Window, cx: &mut App| on(&project, window, cx)
    };
    if let Some(talk) = &ways.on_talk {
        menu_el = menu_el.child(
            MenuItem::new(text.talk)
                .icon(IconName::Comment)
                .on_select(pick(talk, &p.id)),
        );
    }
    if let Some(settings) = &ways.on_project_settings {
        menu_el = menu_el.child(
            MenuItem::new(text.settings)
                .icon(IconName::Gear)
                .on_select(pick(settings, &p.id)),
        );
    }
    if let Some(remove) = &ways.on_remove_project {
        if ways.on_talk.is_some() || ways.on_project_settings.is_some() {
            menu_el = menu_el.child(MenuSeparator::new());
        }
        menu_el = menu_el.child(
            MenuItem::new(text.remove)
                .icon(IconName::Close)
                .tone(MenuTone::Danger)
                .on_select(pick(remove, &p.id)),
        );
    }
    // Over the row's button, which mustn't hear the menu's press too.
    item.child(
        el(&STYLES, "more")
            .tag("span")
            .on(div().id((id, "over")).occlude())
            .element(menu_el),
    )
}

/// A row's button is named by what it reads: the project's name, what is under it, and what waits there.
fn button_name(p: &ProjectListItem, said: Option<&str>) -> String {
    let text = &words().kit.home.project_list;
    let mut name = p.project.name.to_string();
    if let Some(said) = said {
        name.push(' ');
        name.push_str(said);
    }
    if p.yours > 0 {
        name.push(' ');
        name.push_str(&text.after(&text.yours(p.yours as f64)));
    }
    name
}

/// The fold's line: how many quiet projects, and a caret.
#[derive(IntoElement)]
struct QuietLine {
    id: ElementId,
    name: SharedString,
    opening: Opening,
}

impl RenderOnce for QuietLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            slot: Slotted::from(&self.opening),
            ..Pressable::new(
                self.id,
                self.name.clone(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&STYLES, "quietLine")
            .tag("button")
            .attr("type", "button")
            .pointer(pointer)
            .on(root)
            .observed()
            .text(self.name)
            .element(Caret::new())
    }
}

impl RenderOnce for ProjectList {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.project_list;
        let projects = self.props.projects;
        let quiet_of = |p: &ProjectListItem| p.yours == 0 && p.tasks.is_empty();
        // Needs you, then work in progress, then quiet: each group in the order given.
        let order: Vec<&ProjectListItem> = projects
            .iter()
            .filter(|p| p.yours > 0)
            .chain(
                projects
                    .iter()
                    .filter(|p| p.yours == 0 && !p.tasks.is_empty()),
            )
            .collect();
        let quiet: Vec<&ProjectListItem> = projects.iter().filter(|p| quiet_of(p)).collect();
        let fold = projects.len() > QUIET_FOLD;
        let rows = |name: &'static str, shown: Vec<&ProjectListItem>| {
            let rows = shown
                .into_iter()
                .map(|p| kept_row(&self.id, p.clone(), &self.ways, self.queued.as_ref()));
            rows.fold(
                el(&STYLES, "rows")
                    .tag("ul")
                    .on(div().id((self.id.clone(), name)).role(Role::List))
                    .observed(),
                |list, row| list.element(row),
            )
        };
        let head = el(&STYLES, "head")
            .tag("header")
            .child(
                el(&STYLES, "title")
                    .tag("h2")
                    .on(div()
                        .id((self.id.clone(), "title"))
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(text.title))
                    .observed()
                    .text(text.title),
            )
            .child(
                el(&STYLES, "count")
                    .tag("span")
                    .text(projects.len().to_string()),
            )
            .children(self.on_new_project.clone().map(|on_new| {
                let add =
                    IconButton::new((self.id.clone(), "new"), IconName::Plus, text.new_project)
                        .kbd(mod_key("N"))
                        .size(IconButtonSize::Small)
                        .on_click(move |event, window, cx| on_new(event, window, cx));
                el(&STYLES, "add").tag("button").styling(add)
            }));
        let mut first = order.clone();
        if !fold {
            first.extend(quiet.iter().copied());
        }
        let mut scroll = el(&STYLES, "scroll").child(rows("rows", first));
        if fold && !quiet.is_empty() {
            let inside = rows("quiet-rows", quiet.clone());
            let (name, line_id) = (
                SharedString::from(text.quiet(quiet.len() as f64)),
                (self.id.clone(), "quiet-line"),
            );
            let line = OpenWith(Box::new(move |opening| {
                let line = QuietLine {
                    id: line_id.into(),
                    name,
                    opening,
                };
                (line.into_any_element(), true)
            }));
            let disclosure = Disclosure::new((self.id.clone(), "quiet"))
                .child(DisclosureTrigger::new(line))
                .child(Fold::new().bleed(false).child(inside));
            scroll = scroll.child(el(&STYLES, "quiet").holding().styling(disclosure));
        }
        el(&STYLES, "list")
            .tag("aside")
            .on(div()
                .id(self.id.clone())
                .role(Role::Complementary)
                .aria_label(text.title))
            .observed()
            .refine(&self.style)
            .child(head)
            .child(scroll)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::foundations::{ProjectInk, vocabulary::TaskStatus};
    use gpui_kit::{IntoElement, Role, VisualTestContext};

    use super::{
        ProjectList, ProjectListItem, ProjectListProps, ProjectListTask, QueuedWords, off_of,
    };
    use crate::{
        ProjectRef,
        harness::{app, click, nodes, open},
    };
    use althar_words::words;

    fn project(
        id: &str,
        yours: u32,
        tasks: &[Option<TaskStatus>],
        note: Option<&str>,
    ) -> ProjectListItem {
        ProjectListItem {
            id: id.into(),
            project: ProjectRef {
                seed: id.into(),
                ink: ProjectInk::Moss,
                name: id.into(),
            },
            yours,
            tasks: tasks
                .iter()
                .enumerate()
                .map(|(at, status)| ProjectListTask {
                    id: format!("{id}-{at}").into(),
                    status: *status,
                })
                .collect(),
            note: note.map(Into::into),
        }
    }

    fn names(cx: &mut VisualTestContext) -> Vec<String> {
        nodes(cx)
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect()
    }

    #[test]
    fn opens_a_rows_menu_without_opening_the_row() {
        let opened: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            let projects = vec![project("kestrel", 2, &[None], None)];
            ProjectList::new("projects", ProjectListProps { projects })
                .on_open_project(move |id, _, _| log.borrow_mut().push(id.to_string()))
                .on_project_settings(|_, _, _| {})
                .into_any_element()
        });
        let menu = nodes(cx)
            .iter()
            .find(|node| {
                node.node.role() == Role::Button
                    && node
                        .node
                        .label()
                        .is_some_and(|label| label.contains("Manage"))
            })
            .map(|node| node.bounds.center())
            .expect("the row's menu");
        click(menu, cx);
        assert!(opened.borrow().is_empty(), "{:?}", opened.borrow());
    }

    #[test]
    fn puts_what_needs_you_first_then_work_in_progress_then_the_quiet_and_opens_a_row() {
        let opened: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            let projects = vec![
                project("ferrous", 0, &[], Some("Last task 11 days ago")),
                project("halyard", 0, &[None, Some(TaskStatus::Paused)], None),
                project("kestrel", 2, &[None, None], None),
            ];
            ProjectList::new("projects", ProjectListProps { projects })
                .on_open_project(move |id, _, _| log.borrow_mut().push(id.to_string()))
                .into_any_element()
        });
        assert_eq!(
            names(cx),
            [
                "kestrel 2 tasks in progress , 2 need you",
                "halyard 1 held for a reset",
                "ferrous Last task 11 days ago"
            ]
        );
        let at = nodes(cx)
            .iter()
            .find(|node| node.node.label() == Some("halyard 1 held for a reset"))
            .unwrap()
            .bounds
            .center();
        click(at, cx);
        assert_eq!(*opened.borrow(), ["halyard"]);
    }

    #[test]
    fn folds_the_quiet_ones_past_eight_projects() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let projects = (0..10)
                .map(|at| {
                    project(
                        &format!("p{at}"),
                        0,
                        if at < 6 { &[None] } else { &[] },
                        None,
                    )
                })
                .collect();
            ProjectList::new("projects", ProjectListProps { projects })
                .on_open_project(|_, _, _| {})
                .into_any_element()
        });
        let names = names(cx);
        assert!(names.iter().any(|name| name == "4 quiet projects"));
        assert_eq!(names.len(), 7);
    }

    #[test]
    fn folds_the_one_quiet_project_away_under_a_line_saying_so() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut projects: Vec<ProjectListItem> = (0..super::QUIET_FOLD)
                .map(|at| project(&format!("busy-{at}"), 1, &[], None))
                .collect();
            projects.push(project("quiet", 0, &[], None));
            ProjectList::new("projects", ProjectListProps { projects })
                .on_open_project(|_, _, _| {})
                .into_any_element()
        });
        assert!(names(cx).iter().any(|name| name == "1 quiet project"));
    }

    /// The window says what waiting tasks wait for, by how many and which; without it, only how many wait.
    #[test]
    fn says_why_a_projects_tasks_wait_in_the_windows_words() {
        let task = |id: &'static str, status| ProjectListTask {
            id: id.into(),
            status: Some(status),
        };
        let tasks = [
            task("h207", TaskStatus::Running),
            task("h209", TaskStatus::Queued),
            task("h211", TaskStatus::Queued),
        ];
        let why: QueuedWords = Rc::new(|n, ids| format!("{n} waiting for {}", ids.join(" and ")));
        assert_eq!(off_of(&tasks, Some(&why)), "2 waiting for h209 and h211");
        assert_eq!(
            off_of(&tasks, None),
            words().kit.home.project_list.queued(2., &["h209", "h211"])
        );
    }
}
