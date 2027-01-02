//! `home/OtherWorkspaces`: what waits in the person's other workspaces, as one quiet line over the home: each workspace
//! where something needs them, a press away, its count by the violet dot. Nothing is drawn where nothing waits
//! elsewhere. The glyph, the name, the dot and the count are seen; the button is named by them in one sentence.
//!
//! The web's `title` (the whole name, where it is cut) is the button's description; GPUI has no hover of the browser's
//! own to show it.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::Pressable,
};
use althar_words::words;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use serde::Deserialize;

static STYLES: Module = Module::new("home/OtherWorkspaces/OtherWorkspaces.module.css");

/// Each glyph's size, as its `<Icon size={13}>` says it.
const GLYPH: f32 = 13.;

/// Another workspace of the person's, and how much waits on them there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherWorkspace {
    pub id: SharedString,
    pub name: SharedString,
    pub icon: IconName,
    /// How many things there need the person.
    pub yours: u32,
}

/// What names a workspace's button: its name and how many things wait there.
pub type WorkspaceWords = Rc<dyn Fn(&str, u32) -> String>;

/// What opens a workspace: its id.
pub type OpenWorkspace = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The line of the person's other workspaces where something waits.
#[derive(IntoElement)]
pub struct OtherWorkspaces {
    id: ElementId,
    workspaces: Vec<OtherWorkspace>,
    on_open: Option<OpenWorkspace>,
    label: Option<SharedString>,
    workspace: Option<WorkspaceWords>,
    style: StyleRefinement,
}

impl OtherWorkspaces {
    pub fn new(id: impl Into<ElementId>, workspaces: Vec<OtherWorkspace>) -> OtherWorkspaces {
        OtherWorkspaces {
            id: id.into(),
            workspaces,
            on_open: None,
            label: None,
            workspace: None,
            style: StyleRefinement::default(),
        }
    }

    pub fn on_open(
        mut self,
        open: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> OtherWorkspaces {
        self.on_open = Some(Rc::new(open));
        self
    }

    /// The window's own words for the line's name (`text.label`).
    pub fn label(mut self, label: impl Into<SharedString>) -> OtherWorkspaces {
        self.label = Some(label.into());
        self
    }

    /// The window's own words for a workspace's button (`text.workspace`).
    pub fn workspace_words(
        mut self,
        workspace: impl Fn(&str, u32) -> String + 'static,
    ) -> OtherWorkspaces {
        self.workspace = Some(Rc::new(workspace));
        self
    }
}

impl Styled for OtherWorkspaces {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for OtherWorkspaces {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.home.other_workspaces;
        let label = self.label.unwrap_or(text.label.into());
        let waiting: Vec<_> = self
            .workspaces
            .into_iter()
            .filter(|workspace| workspace.yours > 0)
            .collect();
        if waiting.is_empty() {
            return div().into_any_element();
        }
        let items: Vec<_> = waiting
            .into_iter()
            .map(|workspace| {
                let name = match &self.workspace {
                    Some(words) => words(&workspace.name, workspace.yours),
                    None => text.workspace(&workspace.name, workspace.yours as f64),
                };
                let item: ElementId = (self.id.clone(), workspace.id.clone()).into();
                let on_open = self.on_open.clone();
                let id = workspace.id.clone();
                let (root, pointer) = Pressable {
                    on_click: on_open.map(|open| {
                        Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            open(&id, window, cx)
                        }) as althar_kit::primitives::ClickHandler
                    }),
                    description: Some(workspace.name.clone()),
                    ..Pressable::new(
                        (item.clone(), "open").into(),
                        name.into(),
                        forced::take(Kind::new("button")),
                    )
                }
                .build(window, cx);
                El::new()
                    .tag("li")
                    .on(div().id(item).role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "workspace")
                            .tag("button")
                            .attr("type", "button")
                            .pointer(pointer)
                            .on(root)
                            .observed()
                            .child(
                                el(&STYLES, "glyph")
                                    .tag("svg")
                                    .styling(Icon::new(workspace.icon).size(GLYPH)),
                            )
                            .child(
                                el(&STYLES, "name")
                                    .tag("span")
                                    .attr("title", workspace.name.clone())
                                    .text(workspace.name),
                            )
                            .child(el(&STYLES, "dot").tag("span"))
                            .child(
                                el(&STYLES, "count")
                                    .tag("span")
                                    .text(workspace.yours.to_string()),
                            ),
                    )
            })
            .collect();
        el(&STYLES, "line")
            .tag("nav")
            .on(div()
                .id(self.id.clone())
                .role(Role::Navigation)
                .aria_label(label.clone()))
            .observed()
            .refine(&self.style)
            .child(el(&STYLES, "label").tag("span").text(label))
            .child(
                el(&STYLES, "workspaces")
                    .tag("ul")
                    .on(div().id((self.id, "list")).role(Role::List))
                    .observed()
                    .children(items),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::foundations::IconName;
    use gpui_kit::{IntoElement, Role, SharedString};

    use super::{OtherWorkspace, OtherWorkspaces};
    use crate::harness::{app, click, nodes, open};

    fn homes() -> Vec<OtherWorkspace> {
        [
            ("studio", "studio", IconName::Home, 2),
            ("cloud", "Althar Cloud", IconName::Cloud, 1),
            ("vps", "vps", IconName::Home, 0),
        ]
        .into_iter()
        .map(|(id, name, icon, yours)| OtherWorkspace {
            id: id.into(),
            name: name.into(),
            icon,
            yours,
        })
        .collect()
    }

    #[test]
    fn names_each_workspace_where_something_waits_and_goes_there_when_pressed() {
        let opened: Rc<RefCell<Vec<SharedString>>> = Rc::default();
        let mut app = app();
        let log = opened.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            OtherWorkspaces::new("elsewhere", homes())
                .on_open(move |id, _, _| log.borrow_mut().push(id.clone()))
                .into_any_element()
        });
        let nodes = nodes(cx);
        let nav = nodes
            .iter()
            .find(|node| node.node.role() == Role::Navigation)
            .expect("a nav");
        assert_eq!(nav.node.label(), Some("In your other workspaces"));
        let buttons: Vec<_> = nodes
            .iter()
            .filter(|node| node.node.role() == Role::Button)
            .collect();
        let names: Vec<_> = buttons
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(
            names,
            [
                "studio, 2 things need you there",
                "Althar Cloud, 1 thing needs you there"
            ]
        );
        click(buttons[1].bounds.center(), cx);
        assert_eq!(*opened.borrow(), [SharedString::from("cloud")]);
    }

    #[test]
    fn draws_nothing_where_nothing_waits_elsewhere() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let none = homes()
                .into_iter()
                .map(|workspace| OtherWorkspace {
                    yours: 0,
                    ..workspace
                })
                .collect();
            OtherWorkspaces::new("elsewhere", none).into_any_element()
        });
        assert!(
            nodes(cx)
                .iter()
                .all(|node| node.node.role() != Role::Navigation)
        );
    }

    #[test]
    fn says_it_in_the_windows_own_words_where_it_gives_them() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            OtherWorkspaces::new("elsewhere", homes())
                .label("Elsewhere")
                .workspace_words(|name, _| format!("Go to {name}"))
                .into_any_element()
        });
        let nodes = nodes(cx);
        assert!(
            nodes.iter().any(|node| node.node.role() == Role::Navigation
                && node.node.label() == Some("Elsewhere"))
        );
        assert!(
            nodes.iter().any(|node| node.node.role() == Role::Button
                && node.node.label() == Some("Go to studio"))
        );
    }
}
