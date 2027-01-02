//! `setup/Conventions`: how a team names its branches and pull requests (`NamingRule`), and the template its
//! descriptions are written in (`TemplateSources`). Althar follows what each repository's own docs say; the person
//! can set a pattern of their own over them. Both say where what Althar follows comes from, so a repository whose
//! docs say nothing reads as that, not as Althar guessing.
//!
//! The pattern's field keeps what is typed itself; what shows in it is set from elsewhere (through `Field::state`,
//! so it stays the field it was) when `value` changes, as the web's `shownValue` does. Enter and leaving the field
//! give the pattern; Escape puts back the value. The field has no read-only form in the kit yet: where `on_change` is not given the field can be typed
//! in but nothing is given.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    css::{El, Module, el},
    primitives::{Button, ButtonSize, ButtonVariant, Field, FieldError, Form, Provide},
};
use althar_words::words;
use gpui_kit::base::input::InputEvent;
use gpui_kit::{
    App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Subscription, Window,
    div, prelude::FluentBuilder as _,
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
type Then = Rc<dyn Fn(&mut Window, &mut App)>;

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

/// What the field holds as it is written, and what is to be put in it.
struct Written {
    /// What was last set from `value`.
    shown: Option<Option<SharedString>>,
    draft: SharedString,
    /// What the field is given as it is next drawn: it keeps what is typed itself, so a value set from elsewhere or
    /// put back by Escape is put into it, and it stays the field it was, as the web's input does.
    put: Option<SharedString>,
    /// Focus goes into the field as it is next drawn.
    refocus: Rc<Cell<bool>>,
    /// Gives the pattern, as Enter does and as the field is left.
    commit: Option<Then>,
    heard: Option<Subscription>,
}

/// The pattern's field, given what is to be put in it: drawn where the field is, in its place and with its style,
/// since the line a field keeps is kept by its place in the tree.
#[derive(IntoElement)]
struct Pattern {
    id: ElementId,
    put: Option<SharedString>,
    written: Entity<Written>,
    field: Field,
}

impl Styled for Pattern {
    fn style(&mut self) -> &mut StyleRefinement {
        self.field.style()
    }
}

impl RenderOnce for Pattern {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = Field::state(self.id, window, cx);
        if let Some(put) = self.put {
            line.update(cx, |line, cx| line.set_value(put, window, cx));
        }
        if self.written.read(cx).heard.is_none() {
            let weak = self.written.downgrade();
            let heard = window.subscribe(&line, cx, move |_, event, window, cx| {
                let commit = (weak.upgrade())
                    .filter(|_| matches!(event, InputEvent::Blur))
                    .and_then(|written| written.read(cx).commit.clone());
                if let Some(commit) = commit {
                    commit(window, cx);
                }
            });
            self.written
                .update(cx, |written, _| written.heard = Some(heard));
        }
        self.field
    }
}

impl RenderOnce for NamingRule {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.naming_rule;
        let id = self.id;
        let value_text = self.value.clone().unwrap_or_default();
        let written = window.use_keyed_state((id.clone(), "written"), cx, |_, _| Written {
            shown: None,
            draft: SharedString::default(),
            put: None,
            refocus: Rc::new(Cell::new(false)),
            commit: None,
            heard: None,
        });
        // What the person set from elsewhere, or took back, shows in the field, but never over what they have written since.
        if written.read(cx).shown.as_ref() != Some(&self.value) {
            let (value, text) = (self.value.clone(), value_text.clone());
            written.update(cx, |written, _| {
                let was = written.shown.replace(value);
                let first = was.is_none();
                let as_was = written.draft.trim() == was.flatten().as_deref().unwrap_or_default();
                // What the person just gave is in the field already.
                if !first && as_was && written.draft.trim() != text.as_ref() {
                    written.draft = text.clone();
                    written.put = Some(text);
                } else if first {
                    written.draft = text;
                }
            });
        }
        let field_id = ElementId::from((id.clone(), SharedString::from("pattern")));
        let put = written.update(cx, |written, _| written.put.take());
        let (draft, refocus) = {
            let written = written.read(cx);
            (written.draft.clone(), written.refocus.clone())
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

        // Enter gives the pattern.
        let given = self.on_change.clone();
        let current = self.value.clone();
        let commit: Then = {
            let (written, given) = (written.clone(), given.clone());
            Rc::new(move |window, cx| {
                let pattern = written.read(cx).draft.trim().to_owned();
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

        written.update(cx, |written, _| written.commit = Some(commit.clone()));
        let field = Field::new(field_id.clone())
            .spell_check(false)
            .default_value(value_text.to_string())
            .focus_when(refocus)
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
            .read_only(self.on_change.is_none())
            .on_change({
                let written = written.clone();
                move |value, _, cx| {
                    written.update(cx, |written, cx| {
                        written.draft = value.clone();
                        cx.notify();
                    })
                }
            });
        let escape = {
            let (written, value) = (written.clone(), value_text.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    written.update(cx, |written, cx| {
                        written.draft = value.clone();
                        written.put = Some(value.clone());
                        written.refocus.set(true);
                        cx.notify();
                    });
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
                    .on(div().id((id.clone(), "line")).capture_key_down(escape))
                    // The field is the line's own flex item, as `.pattern`'s `flex: 1 1 220px` has it: what gives it its
                    // form is laid out as the field is, with nothing between it and the line. `.pattern` says no
                    // display, which dressed on the field would make a block of the flex box that grows its input
                    // to its width: the input would stay twenty letters wide, and a press past them miss it.
                    .element(Provide::new(
                        Rc::new(Form::new(commit.clone())),
                        el(&STYLES, "pattern")
                            .style("display", "flex")
                            .styling(Pattern {
                                id: field_id,
                                put,
                                written: written.clone(),
                                field,
                            }),
                    ))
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
    use crate::harness::{app, click, frame, keys, nodes, open};

    /// A pattern given, as the web's test has the rule given one.
    fn rule(
        value: Option<&str>,
        heard: Rc<RefCell<Vec<Option<String>>>>,
    ) -> impl Fn(&mut gpui_kit::Window, &mut gpui_kit::App) -> gpui_kit::AnyElement {
        let value = value.map(SharedString::from);
        move |_, _| {
            let heard = heard.clone();
            NamingRule::new(
                "rule",
                value.clone(),
                |pattern| pattern.to_owned(),
                "althar/{key}",
                Vec::new(),
            )
            .on_change(move |pattern, _, _| {
                heard
                    .borrow_mut()
                    .push(pattern.map(|pattern| pattern.to_string()))
            })
            .into_any_element()
        }
    }

    fn field(cx: &mut gpui_kit::VisualTestContext) -> althar_kit::observe::Node {
        nodes(cx)
            .into_iter()
            .find(|node| {
                node.node.role() == Role::TextInput && node.node.label() == Some("Pattern")
            })
            .expect("the field")
    }

    // Typed spaces only, and Enter, go back to following the repository.
    #[test]
    fn goes_back_to_following_the_repository_when_its_pattern_is_emptied() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = open(&mut app, rule(Some("mer/{key}"), heard.clone()));
        click(field(cx).bounds.center(), cx);
        keys("ctrl-a backspace", cx);
        cx.simulate_input("  ");
        frame(cx);
        keys("enter", cx);
        assert_eq!(*heard.borrow(), [None]);
    }

    // Escape empties what was typed where there was none of its own, and gives nothing.
    #[test]
    fn empties_what_was_typed_on_escape_where_there_was_none_of_its_own() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let cx = open(&mut app, rule(None, heard.clone()));
        click(field(cx).bounds.center(), cx);
        cx.simulate_input("mer/");
        frame(cx);
        assert_eq!(field(cx).node.value(), Some("mer/"));
        keys("escape", cx);
        frame(cx);
        assert_eq!(field(cx).node.value(), None);
        assert!(heard.borrow().is_empty());
    }

    // As wide as its line, the field takes a press anywhere along it, as the web's input does.
    #[test]
    fn takes_what_is_typed_after_a_press_in_the_middle_of_a_wide_field() {
        use gpui_kit::{ParentElement as _, Styled as _};
        let heard = Rc::new(RefCell::new(Vec::new()));
        let mut app = app();
        let rule = rule(None, heard.clone());
        let cx = open(&mut app, move |window, cx| {
            gpui_kit::div()
                .w(gpui_kit::px(440.))
                .child(rule(window, cx))
                .into_any_element()
        });
        let bounds = field(cx).bounds;
        assert_eq!(bounds.size.width, gpui_kit::px(440.));
        click(bounds.center(), cx);
        cx.simulate_input("mer/");
        frame(cx);
        assert_eq!(field(cx).node.value(), Some("mer/"));
    }

    // Leaving the field gives what was written in it, as Enter does; and a pattern set elsewhere meanwhile takes none of it.
    #[test]
    fn gives_what_was_written_as_the_field_is_left_whatever_was_set_meanwhile() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let value = Rc::new(RefCell::new("mer/{key}"));
        let (hears, now) = (heard.clone(), value.clone());
        let mut app = app();
        let cx = open(&mut app, move |window, cx| {
            let drawn = rule(Some(*now.borrow()), hears.clone())(window, cx);
            gpui_kit::ParentElement::child(gpui_kit::div(), drawn).into_any_element()
        });
        // It hears its field left only in the window in front.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        frame(cx);
        click(field(cx).bounds.center(), cx);
        keys("end", cx);
        cx.simulate_input("-x");
        frame(cx);
        *value.borrow_mut() = "main/{key}";
        frame(cx);
        assert_eq!(field(cx).node.value(), Some("mer/{key}-x"));
        assert!(heard.borrow().is_empty());
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        frame(cx);
        assert_eq!(*heard.borrow(), [Some("mer/{key}-x".to_owned())]);
    }
}
