//! Changing one the project runs.

use std::rc::Rc;

use althar_kit::{
    css::el,
    foundations::IconName,
    primitives::{Button, ButtonVariant, Dialog, Field, FormRow, Problem, Select},
};
use althar_words::{types::EditRunnableText, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window,
    div,
};
use serde::Deserialize;

use super::{RunFrom, STYLES, Then, named, repository_options, sub};

type OnChanged = Rc<dyn Fn(&Changed, &mut Window, &mut App)>;

/// What is changed, to save: a `None` command keeps it its repository's own way.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub name: Option<String>,
    pub command: Option<String>,
    pub repository: String,
}

/// What a story's JSON gives `EditRunnable` beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditRunnableProps {
    pub name: Option<SharedString>,
    pub command: SharedString,
    /// It is its repository's own way to run, with no command of its own.
    pub own: bool,
    pub from: RunFrom,
    /// The repository it runs in.
    pub repository: SharedString,
    /// The project's, where there are several to move it to.
    pub repositories: Vec<SharedString>,
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// What the edit dialog keeps while it is open.
#[derive(Clone, Debug)]
struct Editing {
    name: SharedString,
    command: SharedString,
    repository: SharedString,
}

/// The command to save: its own way stays its own unless its command is changed.
pub fn kept_command(own: bool, command: &str, running: &str) -> Option<String> {
    if own && command.trim() == running {
        None
    } else {
        Some(command.trim().to_string())
    }
}

/// Changing one the person added: its name and command; or removing it.
#[derive(IntoElement)]
pub struct EditRunnable {
    id: ElementId,
    props: EditRunnableProps,
    on_save: Option<OnChanged>,
    on_remove: Option<Then>,
    on_close: Option<Then>,
}

impl EditRunnable {
    pub fn new(id: impl Into<ElementId>, props: EditRunnableProps) -> EditRunnable {
        EditRunnable {
            id: id.into(),
            props,
            on_save: None,
            on_remove: None,
            on_close: None,
        }
    }

    /// Saves it; a `None` command keeps it its repository's own way.
    pub fn on_save(
        mut self,
        on: impl Fn(&Changed, &mut Window, &mut App) + 'static,
    ) -> EditRunnable {
        self.on_save = Some(Rc::new(on));
        self
    }

    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EditRunnable {
        self.on_remove = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> EditRunnable {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for EditRunnable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: EditRunnableText = words().kit.setup.edit_runnable;
        let id = self.id;
        let props = self.props;
        let state = window.use_keyed_state((id.clone(), "editing"), cx, |_, _| Editing {
            name: props.name.clone().unwrap_or_default(),
            command: props.command.clone(),
            repository: props.repository.clone(),
        });
        let now = state.read(cx).clone();
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let busy = props.busy;
        let save = {
            let (state, on_save, own, running) = (
                state.clone(),
                self.on_save,
                props.own,
                props.command.clone(),
            );
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let now = state.read(cx).clone();
                if now.command.trim().is_empty() || busy {
                    return;
                }
                if let Some(on) = &on_save {
                    on(
                        &Changed {
                            name: named(&now.name),
                            command: kept_command(own, &now.command, &running),
                            repository: now.repository.to_string(),
                        },
                        window,
                        cx,
                    );
                }
            })
        };
        let on_remove = self.on_remove;
        let actions = [
            Button::new(sub(&id, "remove"), t.remove)
                .variant(ButtonVariant::Danger)
                .icon(IconName::Close)
                .class(&STYLES, "remove")
                .on_click(move |_, window, cx| {
                    if let Some(on) = &on_remove {
                        on(window, cx);
                    }
                })
                .into_any_element(),
            Button::new(sub(&id, "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click({
                    let close = close.clone();
                    move |_, window, cx| close(window, cx)
                })
                .into_any_element(),
            Button::new(sub(&id, "save"), t.save)
                .variant(ButtonVariant::Ink)
                .submit(true)
                .disabled(now.command.trim().is_empty())
                .busy(busy)
                .into_any_element(),
        ];

        let name = Field::new(sub(&id, "name"))
            .default_value(now.name.to_string())
            .placeholder(t.name_placeholder)
            .on_change({
                let state = state.clone();
                move |value, _, cx| {
                    let value = value.clone();
                    state.update(cx, |kept, _| kept.name = value);
                }
            });
        let command = Field::new(sub(&id, "command"))
            .spell_check(false)
            .default_value(now.command.to_string())
            .on_change({
                let state = state.clone();
                move |value, window, cx| {
                    let value = value.clone();
                    state.update(cx, |kept, _| kept.command = value);
                    window.refresh();
                }
            });
        let from = match props.from {
            RunFrom::Repository => t.from.repository,
            RunFrom::Coordinator => t.from.coordinator,
            RunFrom::Person => t.from.person,
            RunFrom::Agent => t.from.agent,
        };
        let mut rows = el(&STYLES, "rows")
            .element(FormRow::new(
                sub(&id, "name-row"),
                t.name,
                el(&STYLES, "wide").styling(name),
            ))
            .element(
                FormRow::new(
                    sub(&id, "command-row"),
                    t.command,
                    el(&STYLES, "wide").styling(command),
                )
                .note(if props.own { t.own } else { from }),
            );
        if props.repositories.len() > 1 {
            rows = rows.element(FormRow::new(
                sub(&id, "repository-row"),
                t.repository,
                // `display: inline-flex`: as wide as its words, not the row's.
                div().flex().child(
                    Select::new(
                        sub(&id, "repository"),
                        repository_options(&props.repositories),
                        Some(now.repository.clone()),
                    )
                    .on_change({
                        let state = state.clone();
                        move |value, window, cx| {
                            state.update(cx, |kept, _| kept.repository = value);
                            window.refresh();
                        }
                    }),
                ),
            ));
        }

        let label = props.name.clone().unwrap_or_else(|| props.command.clone());
        let mut dialog = Dialog::new(id.clone(), t.title(&label), close)
            .width(600.)
            .on_submit({
                let save = save.clone();
                move |window, cx| save(window, cx)
            })
            .actions(actions)
            .child(rows);
        if let Some(error) = props.error.clone() {
            dialog = dialog.child(Problem::new(sub(&id, "error"), error));
        }
        dialog
    }
}
