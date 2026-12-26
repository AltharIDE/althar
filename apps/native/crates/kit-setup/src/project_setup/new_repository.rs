//! A new repository on a host: its owner, its name and who can see it, on one line.

use std::rc::Rc;

use althar_kit::{
    css::el,
    primitives::{
        Button, ButtonSize, ButtonVariant, Field, Problem, ProblemSize, Segmented, SegmentedOption,
        Select, SelectOption, SelectVariant,
    },
};
use althar_words::types::ProjectSetupText;
use gpui_kit::{App, ElementId, IntoElement, RenderOnce, SharedString, Styled as _, Window};
use serde::Deserialize;

use super::{Named, STYLES, Then, project_setup_text, sub};

/// Where a new repository can be made: the person's own account, or an organization of theirs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RepositoryOwner {
    pub id: SharedString,
    pub name: SharedString,
}

/// Who can see a new repository.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepositoryVisibility {
    #[default]
    Private,
    Public,
}

impl RepositoryVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            RepositoryVisibility::Private => "private",
            RepositoryVisibility::Public => "public",
        }
    }
}

type OnVisibility = Rc<dyn Fn(RepositoryVisibility, &mut Window, &mut App)>;

/// A new repository's owner, its name and who can see it, on one line.
///
/// The name's field keeps what is typed itself (`Field::state`); what shows in it is set from `name` when that
/// changes.
#[derive(IntoElement)]
pub struct NewRepositoryFields {
    id: ElementId,
    /// Where it can be made; `None` while they are read.
    owners: Option<Vec<RepositoryOwner>>,
    owner: Option<SharedString>,
    name: SharedString,
    visibility: RepositoryVisibility,
    /// What is wrong with its name or owner, said at the name.
    error: Option<SharedString>,
    /// What puts it right, beside what is wrong: its words, and what it does.
    fix: Option<(SharedString, Then)>,
    on_owner: Option<Named>,
    on_name: Option<Named>,
    on_visibility: Option<OnVisibility>,
    text: ProjectSetupText,
}

impl NewRepositoryFields {
    pub fn new(
        id: impl Into<ElementId>,
        owners: Option<Vec<RepositoryOwner>>,
        owner: Option<SharedString>,
        name: impl Into<SharedString>,
        visibility: RepositoryVisibility,
    ) -> NewRepositoryFields {
        NewRepositoryFields {
            id: id.into(),
            owners,
            owner,
            name: name.into(),
            visibility,
            error: None,
            fix: None,
            on_owner: None,
            on_name: None,
            on_visibility: None,
            text: project_setup_text(),
        }
    }

    /// What is wrong with its name or owner, said at the name.
    pub fn error(mut self, error: Option<SharedString>) -> NewRepositoryFields {
        self.error = error;
        self
    }

    /// A button beside what is wrong, to put it right: read where it can go again, say.
    pub fn fix(
        mut self,
        words: impl Into<SharedString>,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> NewRepositoryFields {
        self.fix = Some((words.into(), Rc::new(on)));
        self
    }

    pub fn on_owner(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewRepositoryFields {
        self.on_owner = Some(Rc::new(on));
        self
    }

    pub fn on_name(
        mut self,
        on: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> NewRepositoryFields {
        self.on_name = Some(Rc::new(on));
        self
    }

    pub fn on_visibility(
        mut self,
        on: impl Fn(RepositoryVisibility, &mut Window, &mut App) + 'static,
    ) -> NewRepositoryFields {
        self.on_visibility = Some(Rc::new(on));
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: ProjectSetupText) -> NewRepositoryFields {
        self.text = text;
        self
    }
}

impl RenderOnce for NewRepositoryFields {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = self.text;
        let id = self.id;

        let reading = self.owners.is_none();
        let options = match self.owners {
            None => vec![SelectOption {
                value: SharedString::default(),
                label: t.reading_owners.clone().into(),
                disabled: false,
            }],
            Some(owners) => owners
                .into_iter()
                .map(|one| SelectOption {
                    value: one.id,
                    label: one.name,
                    disabled: false,
                })
                .collect(),
        };
        let mut owner = Select::new(
            sub(&id, "owner"),
            options,
            Some(self.owner.unwrap_or_default()),
        )
        .variant(SelectVariant::Filled)
        .label(t.owner.clone())
        .width(140.)
        .disabled(reading);
        if let Some(on_owner) = self.on_owner {
            owner = owner.on_change(move |value, window, cx| on_owner(&value, window, cx));
        }

        // The name given goes in the field when it changes, as a controlled input's value does.
        let name_id = sub(&id, "name");
        let line = Field::state(name_id.clone(), window, cx);
        let given = window.use_keyed_state((id.clone(), "given"), cx, |_, _| self.name.clone());
        if *given.read(cx) != self.name {
            given.update(cx, |given, _| *given = self.name.clone());
            if line.read(cx).value() != self.name {
                let name = self.name.clone();
                line.update(cx, |input, cx| input.set_value(name, window, cx));
            }
        }
        let mut name = Field::new(name_id)
            .on_line(&line)
            .spell_check(false)
            .aria_label(t.name.clone())
            .default_value(self.name.to_string())
            .said_invalid(self.error.is_some());
        if let Some(error) = &self.error {
            name = name.description(error.clone());
        }
        if let Some(on_name) = self.on_name {
            name = name.on_change(move |value, window, cx| on_name(value, window, cx));
        }

        let mut visibility = Segmented::new(
            sub(&id, "visibility"),
            vec![
                SegmentedOption::new(RepositoryVisibility::Private.as_str(), t.private.clone()),
                SegmentedOption::new(RepositoryVisibility::Public.as_str(), t.public.clone()),
            ],
            Some(self.visibility.as_str().into()),
        )
        .label(t.visibility.clone());
        if let Some(on_visibility) = self.on_visibility {
            visibility = visibility.on_change(move |value, window, cx| {
                let to = if value == RepositoryVisibility::Public.as_str() {
                    RepositoryVisibility::Public
                } else {
                    RepositoryVisibility::Private
                };
                on_visibility(to, window, cx);
            });
        }

        el(&STYLES, "hostFields")
            .child(
                el(&STYLES, "ownerName")
                    .element(owner)
                    .child(el(&STYLES, "slash").tag("span").text("/"))
                    // The field keeps its own padding: the class only says how wide it is.
                    .child(el(&STYLES, "nameField").element(name.w_full())),
            )
            .element(visibility)
            .children(self.error.map(|error| {
                let mut problem = Problem::new(sub(&id, "error"), error).size(ProblemSize::Small);
                if let Some((words, on)) = self.fix {
                    problem = problem.action(
                        Button::new(sub(&id, "fix"), words)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Quiet)
                            .on_click(move |_, window, cx| on(window, cx)),
                    );
                }
                el(&STYLES, "fieldsError").tag("p").styling(problem)
            }))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use althar_kit::observe::Node;
    use gpui_kit::{IntoElement as _, Role, SharedString, TestAppContext, VisualTestContext, div};
    use gpui_kit::{ParentElement as _, Styled as _, px};

    use super::{NewRepositoryFields, RepositoryOwner, RepositoryVisibility};
    use crate::harness::{app, click, frame, nodes, open};

    #[derive(Clone, Default)]
    struct Heard {
        names: Rc<RefCell<Vec<String>>>,
        visibilities: Rc<RefCell<Vec<RepositoryVisibility>>>,
    }

    fn fields<'a>(
        app: &'a mut TestAppContext,
        owners: Option<Vec<RepositoryOwner>>,
        owner: Option<&'static str>,
        error: Option<&'static str>,
        heard: &Heard,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        open(app, move |_, _| {
            let (names, visibilities) = (heard.names.clone(), heard.visibilities.clone());
            div()
                .w(px(520.))
                .child(
                    NewRepositoryFields::new(
                        "new",
                        owners.clone(),
                        owner.map(SharedString::from),
                        "kestrel",
                        RepositoryVisibility::Private,
                    )
                    .error(error.map(SharedString::from))
                    .on_name(move |name, _, _| names.borrow_mut().push(name.to_string()))
                    .on_visibility(move |to, _, _| visibilities.borrow_mut().push(to)),
                )
                .into_any_element()
        })
    }

    fn one(cx: &mut VisualTestContext, role: Role, name: &str) -> Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
            .unwrap_or_else(|| panic!("no {role:?} named {name}"))
    }

    #[test]
    fn waits_for_owners_ties_the_servers_error_to_the_name_and_lets_the_person_change_visibility() {
        let heard = Heard::default();
        let mut waiting = app();
        let cx = fields(
            &mut waiting,
            None,
            None,
            Some("That repository already exists."),
            &heard,
        );
        assert!(one(cx, Role::ComboBox, "Owner").node.is_disabled());
        let field = one(cx, Role::TextInput, "Name");
        assert_eq!(field.node.value(), Some("kestrel"));
        assert_eq!(
            field.node.description(),
            Some("That repository already exists.")
        );
        assert!(field.node.invalid().is_some());
        click(field.bounds.center(), cx);
        cx.simulate_keystrokes("x");
        frame(cx);
        assert_eq!(heard.names.borrow().len(), 1);
        assert!(heard.names.borrow()[0].contains('x'));

        let mut read = app();
        let cx = fields(
            &mut read,
            Some(vec![RepositoryOwner {
                id: "org".into(),
                name: "Kestrel".into(),
            }]),
            Some("org"),
            None,
            &heard,
        );
        let owner = one(cx, Role::ComboBox, "Owner");
        assert!(!owner.node.is_disabled());
        assert_eq!(owner.node.value(), Some("Kestrel"));
        let field = one(cx, Role::TextInput, "Name");
        assert!(field.node.invalid().is_none());
        assert_eq!(field.node.description(), None);
        let public = one(cx, Role::RadioButton, "Public");
        click(public.bounds.center(), cx);
        assert_eq!(*heard.visibilities.borrow(), [RepositoryVisibility::Public]);
    }

    /// A name given anew, as the folder picked says another, is what the field shows.
    #[test]
    fn a_name_given_anew_goes_in_the_field() {
        let given = Rc::new(RefCell::new("kestrel"));
        let mut app = app();
        let cx = {
            let given = given.clone();
            open(&mut app, move |_, _| {
                NewRepositoryFields::new(
                    "new",
                    Some(Vec::new()),
                    None,
                    *given.borrow(),
                    RepositoryVisibility::Private,
                )
                .into_any_element()
            })
        };
        assert_eq!(
            one(cx, Role::TextInput, "Name").node.value(),
            Some("kestrel")
        );
        *given.borrow_mut() = "heron";
        frame(cx);
        frame(cx);
        assert_eq!(one(cx, Role::TextInput, "Name").node.value(), Some("heron"));
    }
}
