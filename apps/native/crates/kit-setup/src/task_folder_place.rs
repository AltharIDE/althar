//! `setup/TaskFolderPlace`: where new tasks' folders go, as one row of "Work on this computer". At its end, quiet till
//! the pointer comes, the place as a file manager says it (the folder above, then its own), opening a menu: the folder
//! chosen and the default, another folder from the system's picker, and the folder shown in the file manager. Under the
//! name, one line of facts: trouble first, a warm dot and a few words, then the disk's free space, folders left in
//! earlier places, and who set it where it's set outside. A picked folder Althar won't use is said under the row.
//!
//! Drawn from `TaskFolderPlace.module.css`, in a [`SettingRow`]. The words are the kit's own; the web's `text` prop
//! (words overridden by a caller) is not carried, no story or screen here gives one.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, device::device},
    observe::Observe as _,
    primitives::{
        Align, Menu, MenuItem, MenuRadioGroup, MenuRadioItem, MenuSeparator, Opener, Opening,
        Pressable, Problem, ProblemSize,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, IntoElement, ParentElement, RenderOnce, SharedString,
    Window, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{Bit, Said, SettingRow};

static STYLES: Module = Module::new("setup/TaskFolderPlace/TaskFolderPlace.module.css");

/// Under this much free space a task's folder may not fit: a fresh worktree and its setup's installs take a few GB.
pub const TASK_FOLDERS_LOW: f64 = 5.0 * 1024.0 * 1024.0 * 1024.0;

/// Who set it: the person or the platform, which the menu changes; set outside, it only says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceFrom {
    #[default]
    Setting,
    Default,
    Environment,
    Sandboxed,
}

/// Why the chosen folder can't be used now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaceProblem {
    Missing,
    Unwritable,
}

/// An earlier place that still holds tasks' folders.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Earlier {
    pub folder: String,
    pub count: f64,
}

/// What a story's JSON gives the row beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskFolderPlaceProps {
    /// The folder above, then its own name: what the control says.
    pub crumbs: (String, String),
    /// The folder's full path, as the person knows the place.
    pub path: String,
    /// Where the platform keeps them, the same way.
    pub default_path: String,
    /// Where new tasks' folders go now: the default while the chosen one can't be used.
    pub in_use: String,
    pub from: PlaceFrom,
    pub problem: Option<PlaceProblem>,
    /// The disk's free space, in bytes; none where it couldn't be read.
    pub free: Option<f64>,
    pub earlier: Vec<Earlier>,
    /// What went wrong just now: a pick refused, the folder that couldn't be shown.
    pub error: Option<String>,
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// Where new tasks' folders go: the place as a quiet menu at the row's end, and one line of facts under its name.
#[derive(IntoElement)]
pub struct TaskFolderPlace {
    id: ElementId,
    props: TaskFolderPlaceProps,
    on_choose: Option<Press>,
    on_default: Option<Press>,
    on_show: Option<Press>,
}

impl TaskFolderPlace {
    pub fn new(id: impl Into<ElementId>, props: TaskFolderPlaceProps) -> TaskFolderPlace {
        TaskFolderPlace {
            id: id.into(),
            props,
            on_choose: None,
            on_default: None,
            on_show: None,
        }
    }

    pub fn on_choose(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskFolderPlace {
        self.on_choose = Some(Rc::new(on));
        self
    }

    pub fn on_default(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskFolderPlace {
        self.on_default = Some(Rc::new(on));
        self
    }

    pub fn on_show(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> TaskFolderPlace {
        self.on_show = Some(Rc::new(on));
        self
    }
}

/// The row's line: trouble first, then the facts. What it says, as the row describes its control by it: each thing
/// after the first with the middle dot the module puts before it.
pub struct Line {
    pub trouble: Option<String>,
    pub facts: Vec<String>,
}

impl Line {
    fn described(&self) -> String {
        let all = self.trouble.iter().chain(self.facts.iter());
        let mut said = String::new();
        for (at, one) in all.enumerate() {
            if at > 0 {
                said.push_str(" ·");
            }
            said.push_str(one);
        }
        said
    }
}

/// What the row says under its name for these props.
pub fn line_of(props: &TaskFolderPlaceProps) -> Line {
    let t = words().kit.setup.task_folder_place(device().files);
    let size = |bytes: f64| words().kit.setup.task_folder_place_size(bytes);
    let low = props.problem.is_none() && props.free.is_some_and(|free| free < TASK_FOLDERS_LOW);
    let trouble = match (props.problem, props.free) {
        (Some(PlaceProblem::Missing), _) => Some(t.missing(&props.in_use)),
        (Some(PlaceProblem::Unwritable), _) => Some(t.unwritable(&props.in_use)),
        (None, Some(free)) if low => Some(t.low(&size(free))),
        _ => None,
    };
    let mut facts = Vec::new();
    if let (None, Some(free)) = (&trouble, props.free) {
        facts.push(t.free(&size(free)));
    }
    for one in &props.earlier {
        facts.push(t.earlier(one.count, &one.folder));
    }
    match props.from {
        PlaceFrom::Environment => facts.push(t.environment.clone()),
        PlaceFrom::Sandboxed => facts.push(t.sandboxed.clone()),
        _ => {}
    }
    Line { trouble, facts }
}

fn facts(line: &Line) -> El {
    el(&STYLES, "facts")
        .tag("span")
        .when_some(line.trouble.clone(), |facts, trouble| {
            facts.child(
                el(&STYLES, "trouble")
                    .tag("span")
                    .child(el(&STYLES, "dot").tag("span").attr("aria-hidden", "true"))
                    .text(trouble),
            )
        })
        .children(
            line.facts
                .iter()
                .map(|fact| El::new().tag("span").text(fact.clone())),
        )
}

/// The place itself, the button that opens the menu.
#[derive(IntoElement)]
struct Place {
    id: ElementId,
    name: SharedString,
    title: String,
    crumbs: (String, String),
    outside: bool,
    description: SharedString,
    popup: Option<HasPopup>,
    expanded: bool,
    focus: Option<FocusHandle>,
}

impl althar_kit::primitives::Presses for Place {}

impl Opener for Place {
    fn opening(mut self, opening: Opening) -> (AnyElement, bool) {
        self.focus = Some(opening.focus);
        self.popup = opening.popup;
        self.expanded = opening.expanded == Some(true);
        (self.into_any_element(), true)
    }
}

impl RenderOnce for Place {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: self.focus,
            disabled: self.outside,
            expanded: Some(self.expanded),
            description: Some(self.description),
            ..Pressable::new(
                self.id.clone(),
                self.name,
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        let popup = self.popup;
        let outside = self.outside;
        el(&STYLES, "place")
            .tag("button")
            .attr("title", self.title)
            .when(self.expanded, |place| place.attr("data-state", "open"))
            .id(self.id)
            .disabled(outside)
            .pointer(pointer)
            .on(root)
            .finish(move |host| {
                host.aria(Aria {
                    disabled: outside,
                    has_popup: popup,
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(
                el(&STYLES, "crumbs")
                    .tag("span")
                    .child(el(&STYLES, "above").tag("span").text(self.crumbs.0))
                    .child(
                        el(&STYLES, "sep")
                            .tag("svg")
                            .styling(Icon::new(IconName::Chevron).size(10.)),
                    )
                    .child(el(&STYLES, "name").tag("span").text(self.crumbs.1)),
            )
            .when(!outside, |place| {
                place.child(
                    el(&STYLES, "caret")
                        .tag("svg")
                        .styling(Icon::new(IconName::ChevronD).size(12.)),
                )
            })
    }
}

impl RenderOnce for TaskFolderPlace {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = words().kit.setup.task_folder_place(device().files);
        let id = self.id;
        let props = self.props;
        let line = line_of(&props);
        let description: SharedString = line.described().into();
        let outside = matches!(props.from, PlaceFrom::Environment | PlaceFrom::Sandboxed);
        let mut row = SettingRow::new(id.clone(), t.title.clone(), {
            let id = id.clone();
            let props = props.clone();
            let t = t.clone();
            let (choose, default, show) = (self.on_choose, self.on_default, self.on_show);
            move |ids, _, _| {
                let at_default = props.from == PlaceFrom::Default;
                let places: Vec<String> = if at_default || props.path == props.default_path {
                    vec![props.default_path.clone()]
                } else {
                    vec![props.path.clone(), props.default_path.clone()]
                };
                let mut menu = Menu::new(
                    (id.clone(), "menu"),
                    Place {
                        id: (id.clone(), "place").into(),
                        name: format!("{} {} {}", ids.labelled_by, props.crumbs.0, props.crumbs.1)
                            .into(),
                        title: props.path.clone(),
                        crumbs: props.crumbs.clone(),
                        outside,
                        description,
                        popup: None,
                        expanded: false,
                        focus: None,
                    },
                    t.menu.clone(),
                )
                .align(Align::End)
                .width(320.);
                if props.problem.is_some() {
                    menu = menu
                        .child(
                            MenuItem::new(t.use_instead(&props.default_path))
                                .icon(IconName::Arrow)
                                .on_select({
                                    let default = default.clone();
                                    move |_, window, cx| {
                                        if let Some(on) = &default {
                                            on(window, cx);
                                        }
                                    }
                                }),
                        )
                        .child(MenuSeparator::new());
                }
                let mut group = MenuRadioGroup::new(
                    t.go_in.clone(),
                    if at_default {
                        props.default_path.clone()
                    } else {
                        props.path.clone()
                    },
                )
                .on_change({
                    let default = default.clone();
                    let default_path = props.default_path.clone();
                    move |value, window, cx| {
                        if value.as_ref() == default_path
                            && !at_default
                            && let Some(on) = &default
                        {
                            on(window, cx);
                        }
                    }
                });
                for one in places {
                    let mut item = MenuRadioItem::new(one.clone(), one.clone())
                        .content(el(&STYLES, "path").tag("span").text(one.clone()));
                    if one == props.default_path {
                        item = item.hint(t.default.clone());
                    }
                    group = group.child(item);
                }
                menu = menu
                    .child(group)
                    .child(MenuSeparator::new())
                    .child(
                        MenuItem::new(t.choose.clone())
                            .icon(IconName::Folder)
                            .on_select(move |_, window, cx| {
                                if let Some(on) = &choose {
                                    on(window, cx);
                                }
                            }),
                    )
                    .child(
                        MenuItem::new(t.show.clone())
                            .icon(IconName::External)
                            .on_select(move |_, window, cx| {
                                if let Some(on) = &show {
                                    on(window, cx);
                                }
                            }),
                    );
                menu.into_any_element()
            }
        })
        .glyph(Icon::new(IconName::Folder).size(15.))
        // An inline box in the note's line, as the web's span: its baseline is set on the line's.
        .note(Said::Line(vec![Bit::Span(Box::new(facts(&line)))]));
        if let Some(error) = props.error {
            row = row.under(Problem::new((id, "problem"), error).size(ProblemSize::Small));
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement, ParentElement as _, Role};
    use serde_json::json;

    use super::{TaskFolderPlace, TaskFolderPlaceProps, line_of};
    use crate::{
        SettingList,
        harness::{Count, after, app, click, nodes, open},
    };

    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    fn props(change: serde_json::Value) -> TaskFolderPlaceProps {
        let mut given = json!({
            "crumbs": ["Studio SSD", "Althar"],
            "path": "/Volumes/Studio SSD/Althar",
            "defaultPath": "~/Althar",
            "inUse": "/Volumes/Studio SSD/Althar",
            "from": "setting",
            "problem": null,
            "free": 612.0 * GB,
            "earlier": [{ "folder": "~/Althar", "count": 11 }],
        });
        given
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        serde_json::from_value(given).expect("the props read")
    }

    fn named<'a>(nodes: &'a [Node], role: Role, name: &str) -> Option<&'a Node> {
        nodes
            .iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    fn place(
        props: TaskFolderPlaceProps,
        handlers: &(Count, Count, Count),
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement + 'static {
        let (choose, default, show) = handlers.clone();
        move |_, _| {
            let (choose, default, show) = (choose.clone(), default.clone(), show.clone());
            SettingList::new()
                .child(
                    TaskFolderPlace::new("place", props.clone())
                        .on_choose(move |_, _| choose.bump())
                        .on_default(move |_, _| default.bump())
                        .on_show(move |_, _| show.bump()),
                )
                .into_any_element()
        }
    }

    fn trigger(nodes: &[Node]) -> &Node {
        nodes
            .iter()
            .find(|node| {
                node.node.role() == Role::Button
                    && node
                        .node
                        .label()
                        .is_some_and(|name| name.starts_with("Task folders"))
            })
            .expect("the place's button")
    }

    #[test]
    fn says_the_place_as_a_file_manager_does_its_full_path_on_hover_and_one_line_of_facts() {
        let line = line_of(&props(json!({})));
        assert_eq!(line.trouble, None);
        assert_eq!(
            line.facts,
            ["612 GB free", "11 earlier folders still in ~/Althar"]
        );
        let mut app = app();
        let cx = open(&mut app, place(props(json!({})), &Default::default()));
        let nodes = nodes(cx);
        let button = trigger(&nodes);
        assert_eq!(button.node.label(), Some("Task folders Studio SSD Althar"));
        assert_eq!(
            button.node.description(),
            Some("612 GB free ·11 earlier folders still in ~/Althar")
        );
    }

    #[test]
    fn leads_with_whats_wrong_and_the_menu_leads_with_the_way_back() {
        let line = line_of(&props(
            json!({ "problem": "missing", "inUse": "~/Althar", "free": null, "earlier": [] }),
        ));
        assert_eq!(
            line.trouble.as_deref(),
            Some("Not connected · new tasks use ~/Althar")
        );
        assert!(line.facts.is_empty());
        let handlers = Default::default();
        let mut app = app();
        let cx = open(
            &mut app,
            place(
                props(
                    json!({ "problem": "missing", "inUse": "~/Althar", "free": null, "earlier": [] }),
                ),
                &handlers,
            ),
        );
        let at = trigger(&nodes(cx)).bounds.center();
        click(at, cx);
        after(Duration::from_millis(400), cx);
        let nodes = nodes(cx);
        let item = named(&nodes, Role::MenuItem, "Use ~/Althar instead")
            .expect("the way back leads the menu");
        click(item.bounds.center(), cx);
        after(Duration::from_millis(400), cx);
        assert_eq!(handlers.1.get(), 1);
    }

    #[test]
    fn says_when_the_disk_has_little_room_left() {
        let line = line_of(&props(json!({ "free": 1.2 * GB, "earlier": [] })));
        assert_eq!(line.trouble.as_deref(), Some("1.2 GB left"));
        assert!(line.facts.is_empty());
    }

    #[test]
    fn offers_the_chosen_folder_and_the_default_another_folder_and_the_folder_in_the_file_manager()
    {
        let handlers = Default::default();
        let mut app = app();
        let cx = open(&mut app, place(props(json!({})), &handlers));
        let at = trigger(&nodes(cx)).bounds.center();
        click(at, cx);
        after(Duration::from_millis(400), cx);
        let found = nodes(cx);
        let radios: Vec<_> = found
            .iter()
            .filter(|node| node.node.role() == Role::MenuItemRadio)
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(radios.len(), 2);
        assert!(radios[0].starts_with("/Volumes/Studio SSD/Althar"));
        assert!(radios[1].starts_with("~/Althar"));
        let default = found
            .iter()
            .find(|node| {
                node.node.role() == Role::MenuItemRadio
                    && node
                        .node
                        .label()
                        .is_some_and(|name| name.starts_with("~/Althar"))
            })
            .unwrap();
        click(default.bounds.center(), cx);
        after(Duration::from_millis(400), cx);
        assert_eq!(handlers.1.get(), 1);
        let at = trigger(&nodes(cx)).bounds.center();
        click(at, cx);
        after(Duration::from_millis(400), cx);
        let found = nodes(cx);
        let choose = named(&found, Role::MenuItem, "Choose another folder…").expect("choose");
        click(choose.bounds.center(), cx);
        after(Duration::from_millis(400), cx);
        assert_eq!(handlers.0.get(), 1);
    }

    #[test]
    fn only_says_so_where_it_is_set_outside_althar() {
        let line = line_of(&props(json!({ "from": "environment", "earlier": [] })));
        assert!(line.facts.contains(&"Set by ALTHAR_WORKTREES".to_owned()));
        let mut app = app();
        let cx = open(
            &mut app,
            place(
                props(json!({ "from": "environment", "earlier": [] })),
                &Default::default(),
            ),
        );
        let nodes = nodes(cx);
        assert!(trigger(&nodes).node.is_disabled());
    }

    #[test]
    fn says_a_refused_pick_in_red_under_the_row() {
        let mut app = app();
        let cx = open(
            &mut app,
            place(
                props(
                    json!({ "error": "That folder is in a git repository. Choose one outside it." }),
                ),
                &Default::default(),
            ),
        );
        let nodes = nodes(cx);
        // Its words are painted, not in the node (the compare holds them); the alert is announced.
        assert!(nodes.iter().any(|node| node.node.role() == Role::Alert));
    }
}
