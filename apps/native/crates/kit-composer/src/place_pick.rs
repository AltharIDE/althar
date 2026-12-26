//! `composer/PlacePick`: where what is asked goes, in the composer's lower row before who answers it: no project, a chat
//! on this computer, or one of the projects, where it goes to the project's coordinator. A quiet button with the place's
//! glyph, its name and a chevron opens the places, one a row, each saying what picking it does at the menu's foot while
//! it is highlighted. On a workspace that isn't the person's own computer there is no chat on no project, so without
//! `computer` there are only the projects.
//!
//! [`Pickers`] puts the composer's pickers side by side, a hairline between each: where it goes, then who answers.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _, HasPopup},
    css::{Module, el},
    forced::{self, Forced, Kind},
    foundations::{Icon, IconName, ProjectInk, ProjectMark},
    observe::Observe as _,
    primitives::{
        Align, Descriptions, Menu, MenuRadioGroup, MenuRadioItem, OpenWith, Placement, Pressable,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement, RenderOnce, SharedString,
    StyleRefinement, Styled, Window,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/PlacePick/PlacePick.module.css");

/// The radio value of no project: one no project's id takes.
const NONE: &str = "\u{0}none";

/// A project as the window knows it (`ProjectRef`): what its mark is drawn from, and what it is called.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRef {
    pub seed: SharedString,
    pub ink: ProjectInk,
    pub name: SharedString,
}

/// A project it can go to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacePickProject {
    pub id: SharedString,
    pub project: ProjectRef,
}

/// What a story's JSON gives the pick, beside its handler.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlacePickProps {
    /// A project's id, or none for no project.
    pub value: Option<SharedString>,
    pub projects: Vec<PlacePickProject>,
    /// This computer's name (This Mac), for a chat on no project. Without it there is no such place, and `value` is a
    /// project.
    pub computer: Option<SharedString>,
}

/// What no project means, said for a computer's name.
pub type NoneNote = Rc<dyn Fn(&str) -> String>;

/// The words a consumer may give in place of the kit's (`text`).
#[derive(Clone, Default)]
pub struct PlacePickWords {
    /// What the button and its menu are.
    pub label: Option<SharedString>,
    /// No project.
    pub none: Option<SharedString>,
    /// What no project means, on the computer it is named by.
    pub none_note: Option<NoneNote>,
}

type OnChange = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;

/// Where what is asked goes ([module docs](self)).
#[derive(IntoElement)]
pub struct PlacePick {
    id: ElementId,
    props: PlacePickProps,
    on_change: Option<OnChange>,
    text: PlacePickWords,
    forced: Forced,
    style: StyleRefinement,
}

impl PlacePick {
    pub fn new(id: impl Into<ElementId>, props: PlacePickProps) -> PlacePick {
        PlacePick {
            id: id.into(),
            props,
            on_change: None,
            text: PlacePickWords::default(),
            forced: forced::take(Kind::new("button")),
            style: StyleRefinement::default(),
        }
    }

    /// The window's words, where they say it differently.
    pub fn text(mut self, text: PlacePickWords) -> PlacePick {
        self.text = text;
        self
    }

    /// A place picked: a project's id, or none for no project.
    pub fn on_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> PlacePick {
        self.on_change = Some(Rc::new(on));
        self
    }
}

impl Styled for PlacePick {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PlacePick {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.composer.place_pick;
        let (label_text, none_text): (SharedString, SharedString) = (
            self.text.label.clone().unwrap_or_else(|| t.label.into()),
            self.text.none.clone().unwrap_or_else(|| t.none.into()),
        );
        let none_note = |computer: &str| match &self.text.none_note {
            Some(note) => note(computer),
            None => t.none_note(computer),
        };
        let p = self.props;
        let chosen = p
            .value
            .as_ref()
            .and_then(|value| p.projects.iter().find(|one| &one.id == value))
            .cloned();
        let none = p.computer.is_some() && chosen.is_none();
        // With no place it can name (no computer, and no project given), it asks where.
        let name: SharedString = match &chosen {
            Some(chosen) => chosen.project.name.clone(),
            None if none => none_text.clone(),
            None => label_text.clone(),
        };
        let label: SharedString = if name == label_text {
            name.clone()
        } else {
            t.named(&label_text, &name).into()
        };

        let trigger = OpenWith(Box::new({
            let id = (self.id.clone(), "button");
            let (chosen, forced, style) = (chosen.clone(), self.forced, self.style);
            move |opening| {
                let expanded = opening.expanded.unwrap_or(false);
                (
                    Button {
                        id: id.into(),
                        label,
                        name,
                        chosen,
                        none,
                        expanded,
                        focus: opening.focus,
                        popup: opening.popup,
                        forced,
                        style,
                    }
                    .into_any_element(),
                    true,
                )
            }
        }));

        let value: SharedString = chosen
            .as_ref()
            .map(|chosen| chosen.id.clone())
            .unwrap_or_else(|| NONE.into());
        let mut group = MenuRadioGroup::new(label_text.clone(), value);
        if let Some(on) = self.on_change {
            group = group.on_change(move |picked, window, cx| {
                on((picked != NONE).then_some(picked), window, cx)
            });
        }
        if let Some(computer) = &p.computer {
            group = group.child(
                MenuRadioItem::new(NONE, none_text)
                    .lead(Icon::new(IconName::Computer).size(16.))
                    .description(none_note(computer)),
            );
        }
        for PlacePickProject { id, project } in &p.projects {
            group = group.child(
                MenuRadioItem::new(id.clone(), project.name.clone())
                    .lead(ProjectMark::new(project.seed.clone(), project.ink).size(16.))
                    .description(t.project_note),
            );
        }
        Menu::new(self.id, trigger, label_text)
            .placement(Placement::Below)
            .align(Align::Start)
            .width(288.)
            .descriptions(Descriptions::Foot)
            .child(group)
    }
}

/// The button: a place's glyph, its name and a chevron.
#[derive(IntoElement)]
struct Button {
    id: ElementId,
    label: SharedString,
    name: SharedString,
    chosen: Option<PlacePickProject>,
    none: bool,
    expanded: bool,
    focus: gpui_kit::FocusHandle,
    popup: Option<HasPopup>,
    forced: Forced,
    style: StyleRefinement,
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            expanded: Some(self.expanded),
            ..Pressable::new(self.id.clone(), self.label, self.forced)
        }
        .build(window, cx);
        let popup = self.popup;
        let mut button = el(&STYLES, "button")
            .tag("button")
            .attr("type", "button")
            .attr(
                "aria-expanded",
                if self.expanded { "true" } else { "false" },
            )
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .refine(&self.style)
            .finish(move |button| {
                button
                    .aria(Aria {
                        has_popup: popup,
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            });
        if let Some(chosen) = &self.chosen {
            button = button.child(el(&STYLES, "glyph").tag("svg").styling(
                ProjectMark::new(chosen.project.seed.clone(), chosen.project.ink).size(14.),
            ));
        } else if self.none {
            button = button.child(
                el(&STYLES, "glyph")
                    .tag("svg")
                    .styling(Icon::new(IconName::Computer).size(14.)),
            );
        }
        button
            .child(
                el(&STYLES, "name")
                    .attr("dir", "auto")
                    .tag("span")
                    .text(self.name),
            )
            .child(
                el(&STYLES, "chevron")
                    .tag("svg")
                    .styling(Icon::new(IconName::ChevronD).size(10.)),
            )
    }
}

/// The composer's pickers side by side, a hairline between each: for its `picker` slot.
#[derive(IntoElement, Default)]
pub struct Pickers {
    pickers: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Pickers {
    pub fn new() -> Pickers {
        Pickers {
            pickers: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl ParentElement for Pickers {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.pickers.extend(elements);
    }
}

impl Styled for Pickers {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Pickers {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut row = el(&STYLES, "pickers").refine(&self.style);
        for (at, picker) in self.pickers.into_iter().enumerate() {
            if at > 0 {
                row = row.child(el(&STYLES, "rule").tag("span").attr("aria-hidden", "true"));
            }
            row = row.element(picker);
        }
        row
    }
}

#[cfg(test)]
mod tests {
    //! `packages/ui/tests/composer/PlacePick/PlacePick.test.tsx`.

    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{app, click, open, with_role, words_of};

    fn projects() -> Vec<PlacePickProject> {
        [
            ("kestrel", "Kestrel", ProjectInk::Teal),
            ("halyard", "Halyard", ProjectInk::Clay),
            ("tessera", "Tessera", ProjectInk::Teal),
            ("ferrous", "Ferrous", ProjectInk::Clay),
        ]
        .into_iter()
        .map(|(id, name, ink)| PlacePickProject {
            id: id.into(),
            project: ProjectRef {
                seed: id.into(),
                ink,
                name: name.into(),
            },
        })
        .collect()
    }

    fn pick(
        value: Option<&str>,
        computer: Option<&str>,
        changes: Rc<RefCell<Vec<Option<String>>>>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let props = PlacePickProps {
            value: value.map(Into::into),
            projects: projects(),
            computer: computer.map(Into::into),
        };
        move |_, _| {
            let changes = changes.clone();
            PlacePick::new("place", props.clone())
                .on_change(move |next, _, _| {
                    changes.borrow_mut().push(next.map(|next| next.to_string()))
                })
                .into_any_element()
        }
    }

    #[test]
    fn names_the_place_in_its_button_after_what_it_is() {
        for (value, name, shown) in [
            (None, "Where it goes: No project", "No project"),
            (Some("halyard"), "Where it goes: Halyard", "Halyard"),
        ] {
            let mut app = app();
            let cx = open(&mut app, pick(value, Some("This Mac"), Rc::default()));
            let button = &with_role(Role::Button, cx)[0];
            assert_eq!(button.node.label(), Some(name));
            assert_eq!(words_of(button, cx), shown);
        }
    }

    #[test]
    fn picks_no_project_as_none_and_a_project_by_its_id_saying_what_each_means() {
        let changes: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
        let mut app = app();
        let cx = open(
            &mut app,
            pick(Some("kestrel"), Some("This Mac"), changes.clone()),
        );
        let button = with_role(Role::Button, cx)[0].bounds.center();
        click(button, cx);
        let items = with_role(Role::MenuItemRadio, cx);
        // No project first, then the projects in their order, each named alone.
        let names: Vec<_> = items
            .iter()
            .map(|item| item.node.label().unwrap())
            .collect();
        assert_eq!(
            names,
            ["No project", "Kestrel", "Halyard", "Tessera", "Ferrous"]
        );
        assert_eq!(items[0].node.description(), Some("A chat on This Mac"));
        assert_eq!(items[1].node.description(), Some("To its coordinator"));
        assert_eq!(
            items[1].node.toggled(),
            Some(gpui_kit::accesskit::Toggled::True)
        );
        click(items[0].bounds.center(), cx);
        assert_eq!(changes.borrow().last(), Some(&None));
    }

    #[test]
    fn offers_no_chat_on_no_project_on_a_workspace_that_isnt_this_computer() {
        let changes: Rc<RefCell<Vec<Option<String>>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, pick(Some("kestrel"), None, changes.clone()));
        let button = with_role(Role::Button, cx)[0].bounds.center();
        click(button, cx);
        let items = with_role(Role::MenuItemRadio, cx);
        assert!(
            items
                .iter()
                .all(|item| item.node.label() != Some("No project"))
        );
        let tessera = items
            .iter()
            .find(|item| item.node.label() == Some("Tessera"))
            .expect("Tessera is offered");
        click(tessera.bounds.center(), cx);
        assert_eq!(changes.borrow().last(), Some(&Some("tessera".to_string())));
    }

    #[test]
    fn asks_where_with_no_place_it_can_name() {
        let mut app = app();
        let cx = open(&mut app, pick(None, None, Rc::default()));
        let button = &with_role(Role::Button, cx)[0];
        assert_eq!(button.node.label(), Some("Where it goes"));
        assert_eq!(words_of(button, cx), "Where it goes");
    }

    #[test]
    fn says_it_in_the_windows_words() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            PlacePick::new(
                "place",
                PlacePickProps {
                    projects: projects(),
                    computer: Some("this PC".into()),
                    ..PlacePickProps::default()
                },
            )
            .text(PlacePickWords {
                label: Some("Goes to".into()),
                none: Some("Just a chat".into()),
                none_note: Some(Rc::new(|on| format!("Kept on {on}"))),
            })
            .into_any_element()
        });
        let button = &with_role(Role::Button, cx)[0];
        assert_eq!(button.node.label(), Some("Goes to: Just a chat"));
        let at = button.bounds.center();
        click(at, cx);
        let items = with_role(Role::MenuItemRadio, cx);
        assert_eq!(items[0].node.description(), Some("Kept on this PC"));
    }

    #[test]
    fn puts_a_hairline_between_each_none_before_the_first() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut row = Pickers::new();
            for (at, name) in ["Where", "Who", "How hard"].into_iter().enumerate() {
                row = row.child(althar_kit::primitives::ActionButton::new(
                    ("picker", at),
                    name,
                ));
            }
            row.into_any_element()
        });
        let buttons = with_role(Role::Button, cx);
        let names: Vec<_> = buttons.iter().map(|b| b.node.label().unwrap()).collect();
        assert_eq!(names, ["Where", "Who", "How hard"]);
        // A 4 px gap each side of a rule 1 px wide with 2 px margins: 13 px between one and the next.
        for pair in buttons.windows(2) {
            let gap = f32::from(pair[1].bounds.left()) - f32::from(pair[0].bounds.right());
            assert!((gap - 13.).abs() < 0.01, "gap {gap}");
        }
    }
}
