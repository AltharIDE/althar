//! `setup/Conventions`: how a team names its branches and pull requests (`NamingRule`), and the template its
//! descriptions are written in (`TemplateSources`). Althar follows what each repository's own docs say; the person
//! can set a pattern of their own over them. Both say where what Althar follows comes from, so a repository whose
//! docs say nothing reads as that, not as Althar guessing.
//!
//! The pattern's field keeps what is typed itself (`Field::state`); what shows in it is set from elsewhere when
//! `value` changes, as the web's `shownValue` does. Enter and leaving the field give the pattern; Escape puts back
//! the value. The field has no read-only form in the kit yet: where `on_change` is not given the field can be typed
//! in but nothing is given.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    primitives::{Button, ButtonSize, ButtonVariant, Field, FieldError},
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Subscription, Window, base::input::InputEvent, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("setup/Conventions/Conventions.module.css");

/// The pattern one repository's docs spell out, with the doc.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Found {
    pub pattern: SharedString,
    pub from: SharedString,
}

/// One of the project's repositories, and the pattern its docs spell out.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RepositoryNaming {
    pub id: SharedString,
    pub name: SharedString,
    pub found: Option<Found>,
}

/// Words a consumer says its own way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NamingRuleText {
    pub field: Option<SharedString>,
}

type Given = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Example = Rc<dyn Fn(&str) -> String>;

/// What the field's subscription calls: the commit as this frame has it.
#[derive(Default)]
struct Listening {
    commit: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
    subscription: Option<Subscription>,
}

/// A pattern for names, the person's own over each repository's, with what it makes and where each repository's
/// comes from.
#[derive(IntoElement)]
pub struct NamingRule {
    id: ElementId,
    value: Option<SharedString>,
    on_change: Option<Given>,
    error: Option<SharedString>,
    example_of: Example,
    fallback: SharedString,
    repositories: Vec<RepositoryNaming>,
    text: NamingRuleText,
    style: StyleRefinement,
}

impl NamingRule {
    pub fn new(
        id: impl Into<ElementId>,
        value: Option<SharedString>,
        example_of: impl Fn(&str) -> String + 'static,
        fallback: impl Into<SharedString>,
        repositories: Vec<RepositoryNaming>,
    ) -> NamingRule {
        NamingRule {
            id: id.into(),
            value,
            on_change: None,
            error: None,
            example_of: Rc::new(example_of),
            fallback: fallback.into(),
            repositories,
            text: NamingRuleText::default(),
            style: StyleRefinement::default(),
        }
    }

    /// A pattern given, on Enter or leaving the field; none when it is emptied or taken back.
    pub fn on_change(
        mut self,
        on: impl Fn(Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> NamingRule {
        self.on_change = Some(Rc::new(on));
        self
    }

    /// Why the pattern given won't do, beside the field.
    pub fn error(mut self, error: impl Into<SharedString>) -> NamingRule {
        self.error = Some(error.into());
        self
    }

    pub fn text(mut self, text: NamingRuleText) -> NamingRule {
        self.text = text;
        self
    }
}

impl Styled for NamingRule {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for NamingRule {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.naming_rule;
        let id = self.id;
        let field_id: ElementId = (id.clone(), "pattern").into();
        let line = Field::state(field_id.clone(), window, cx);
        // What the person set from elsewhere, or took back, shows in the field.
        let shown =
            window.use_keyed_state(
                (id.clone(), "shown"),
                cx,
                |_, _| None::<Option<SharedString>>,
            );
        let value_text = self.value.clone().unwrap_or_default();
        let first = shown.read(cx).is_none();
        // What was typed, as often as the field changes.
        let typed = window.use_keyed_state((id.clone(), "typed"), cx, |_, _| 0usize);
        let _ = typed.read(cx);
        if shown.read(cx).as_ref() != Some(&self.value) {
            shown.update(cx, |shown, _| *shown = Some(self.value.clone()));
            if !first || !value_text.is_empty() {
                line.update(cx, |line, cx| {
                    line.set_value(value_text.clone(), window, cx)
                });
            }
        }
        let draft = if first {
            value_text.clone()
        } else {
            line.read(cx).value()
        };
        let followed: SharedString = self
            .repositories
            .first()
            .and_then(|repository| repository.found.as_ref())
            .map(|found| found.pattern.clone())
            .unwrap_or_else(|| self.fallback.clone());
        let trimmed = draft.trim();
        let example_for = if trimmed.is_empty() {
            followed.to_string()
        } else {
            trimmed.to_owned()
        };
        let several = self.repositories.len() > 1;
        let own = self.value.is_some();
        let sourced = |repository: &RepositoryNaming| -> String {
            let said = match &repository.found {
                None => t.none(&self.fallback),
                Some(found) => t.found(&found.from, &found.pattern),
            };
            if own {
                t.with_overridden(&said, t.overridden)
            } else {
                said
            }
        };
        let example = t.example(&(self.example_of)(&example_for));
        let mut description = vec![example.clone()];
        description.extend(self.repositories.iter().map(|repository| match several {
            true => format!("{}{}", repository.name, sourced(repository)),
            false => sourced(repository),
        }));
        if let Some(error) = &self.error {
            description.push(error.to_string());
        }

        // Enter and leaving the field give the pattern.
        let given = self.on_change.clone();
        let current = self.value.clone();
        let commit: Rc<dyn Fn(&mut Window, &mut App)> = {
            let line = line.clone();
            let given = given.clone();
            Rc::new(move |window, cx| {
                let pattern = line.read(cx).value().trim().to_owned();
                if pattern != current.clone().unwrap_or_default()
                    && let Some(given) = &given
                {
                    given(
                        (!pattern.is_empty()).then(|| SharedString::from(pattern)),
                        window,
                        cx,
                    );
                }
            })
        };
        let listening =
            window.use_keyed_state((id.clone(), "listening"), cx, |_, _| Listening::default());
        listening.update(cx, |listening, _| listening.commit = Some(commit.clone()));
        if listening.read(cx).subscription.is_none() {
            let handler = listening.downgrade();
            let subscription = window.subscribe(&line, cx, move |_, event, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                    && let Some(commit) = handler
                        .upgrade()
                        .and_then(|listening| listening.read(cx).commit.clone())
                {
                    commit(window, cx);
                }
            });
            listening.update(cx, |listening, _| {
                listening.subscription = Some(subscription)
            });
        }

        let field = Field::new(field_id)
            .default_value(value_text.to_string())
            .aria_label(
                self.text
                    .field
                    .clone()
                    .unwrap_or_else(|| t.field.into())
                    .to_string(),
            )
            .description(description.join(" "))
            .placeholder(followed.to_string())
            .invalid(self.error.is_some())
            .on_change({
                let typed = typed.clone();
                move |_, _, cx| {
                    typed.update(cx, |typed, cx| {
                        *typed += 1;
                        cx.notify();
                    })
                }
            });
        let escape = {
            let (line, value) = (line.clone(), value_text.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    line.update(cx, |line, cx| line.set_value(value.clone(), window, cx));
                    window.refresh();
                }
            }
        };
        let clear = match (&self.value, &given) {
            (Some(_), Some(given)) => {
                let given = given.clone();
                Some(
                    Button::new((id.clone(), "clear"), t.clear)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .on_click(move |_, window, cx| given(None, window, cx)),
                )
            }
            _ => None,
        };
        el(&STYLES, "rule")
            .id(id.clone())
            .refine(&self.style)
            .child(
                el(&STYLES, "line")
                    .tag("span")
                    .on(div().id((id.clone(), "line")).on_key_down(escape))
                    .child(el(&STYLES, "pattern").styling(field))
                    .when_some(clear, |line, clear| line.element(clear)),
            )
            .when_some(self.error.clone(), |rule, error| {
                rule.element(FieldError::new((id.clone(), "error"), error))
            })
            .child(
                el(&STYLES, "notes")
                    .tag("span")
                    .child(el(&STYLES, "example").tag("span").text(example))
                    .children(self.repositories.iter().map(|repository| {
                        el(&STYLES, "note")
                            .tag("span")
                            .when(several, |note| {
                                note.child(
                                    el(&STYLES, "name")
                                        .tag("span")
                                        .text(repository.name.clone()),
                                )
                            })
                            .text(sourced(repository))
                    })),
            )
    }
}

/// One of the project's repositories, and its pull request template, by its path.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RepositoryTemplate {
    pub id: SharedString,
    pub name: SharedString,
    pub path: Option<SharedString>,
}

/// Which template each repository's pull requests are described in.
#[derive(IntoElement)]
pub struct TemplateSources {
    id: ElementId,
    repositories: Vec<RepositoryTemplate>,
    style: StyleRefinement,
}

impl TemplateSources {
    pub fn new(id: impl Into<ElementId>, repositories: Vec<RepositoryTemplate>) -> TemplateSources {
        TemplateSources {
            id: id.into(),
            repositories,
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for TemplateSources {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for TemplateSources {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.template_sources;
        let several = self.repositories.len() > 1;
        let id = self.id;
        let mut list = el(&STYLES, "templates")
            .tag("ul")
            .on(div().id(id.clone()).role(Role::List))
            .observed()
            .refine(&self.style);
        for repository in self.repositories {
            list = list.child(
                El::new()
                    .tag("li")
                    .class(&STYLES, "note")
                    .on(div()
                        .id((id.clone(), repository.id.clone()))
                        .role(Role::ListItem))
                    .observed()
                    .when(several, |item| {
                        item.child(
                            el(&STYLES, "name")
                                .tag("span")
                                .text(repository.name.clone()),
                        )
                    })
                    .text(match &repository.path {
                        None => t.none.to_owned(),
                        Some(path) => t.found(path),
                    }),
            );
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{IntoElement, Role, SharedString};

    use super::NamingRule;
    use crate::harness::{app, click, keys, nodes, open};

    /// A pattern given, as the web's test has the rule given one.
    fn rule(value: Option<&str>, heard: Rc<RefCell<Vec<Option<String>>>>) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let value = value.map(SharedString::from);
        move |_, _| {
            let heard = heard.clone();
            NamingRule::new("rule", value.clone(), |pattern| pattern.to_owned(), "althar/{key}", Vec::new())
                .on_change(move |pattern, _, _| {
                    heard.borrow_mut().push(pattern.map(|pattern| pattern.to_string()))
                })
                .into_any_element()
        }
    }

    fn field(cx: &mut gpui_kit::VisualTestContext) -> althar_kit::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == Role::TextInput && node.node.label() == Some("Pattern"))
            .expect("the field")
    }

    // Typed spaces only, and Enter, go back to following the repository.
    #[test]
    fn goes_back_to_following_the_repository_when_its_pattern_is_emptied() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = open(&mut app, rule(Some("mer/{key}"), heard.clone()));
        click(field(cx).bounds.center(), cx);
        keys("cmd-a backspace space space enter", cx);
        assert_eq!(*heard.borrow(), [None]);
    }

    // Escape empties what was typed where there was none of its own, and gives nothing.
    #[test]
    fn empties_what_was_typed_on_escape_where_there_was_none_of_its_own() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = open(&mut app, rule(None, heard.clone()));
        click(field(cx).bounds.center(), cx);
        keys("m e r / escape", cx);
        assert_eq!(field(cx).node.value(), None);
        assert!(heard.borrow().is_empty());
    }
}
