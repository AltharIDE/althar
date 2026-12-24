//! Adding something more to run: its command typed, a script picked, or the coordinator asked.

use std::rc::Rc;

use althar_kit::{
    css::el,
    primitives::{
        Button, ButtonVariant, CheckItem, CheckList, Dialog, Field, FormRow, Problem, Segmented,
        SegmentedOption, Select, Spinner, SpinnerSize,
    },
};
use althar_words::{types::AddRunnableText, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window,
    div,
};
use serde::Deserialize;

use super::{AddWay, PickableScript, STYLES, Then, list::OnIds, named, repository_options, sub};

type OnTyped = Rc<dyn Fn(&Typed, &mut Window, &mut App)>;

/// What is typed, to add.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub name: Option<String>,
    pub command: String,
    pub repository: Option<String>,
}

/// Whether `one` has every word of what is typed in its command, body or repository.
pub fn script_matches(one: &PickableScript, find: &str) -> bool {
    format!(
        "{} {} {}",
        one.command,
        one.body,
        one.repository.as_deref().unwrap_or("")
    )
    .to_lowercase()
    .contains(&find.trim().to_lowercase())
}

/// What a story's JSON gives `AddRunnable` beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddRunnableProps {
    /// The way it opens on.
    pub way: AddWay,
    /// The project's repositories, by name: a choice of where it runs, where there are several.
    pub repositories: Vec<SharedString>,
    /// The scripts not kept yet; `None` while they are read.
    pub scripts: Option<Vec<PickableScript>>,
    /// Keeping what was typed or picked: the ask waits on nothing.
    pub busy: bool,
    pub error: Option<SharedString>,
}

/// What the dialog keeps while it is open.
#[derive(Clone, Debug)]
struct Adding {
    way: AddWay,
    command: SharedString,
    name: SharedString,
    repository: Option<SharedString>,
    find: SharedString,
    picked: Vec<SharedString>,
}

/// Whether adding can go ahead for what is typed or picked.
pub fn add_ready(way: AddWay, command: &str, picked: usize) -> bool {
    match way {
        AddWay::Type => !command.trim().is_empty(),
        AddWay::Scripts => picked > 0,
        AddWay::Ask => true,
    }
}

/// What a project runs, to add one: typed, picked from its scripts, or asked of the coordinator.
#[derive(IntoElement)]
pub struct AddRunnable {
    id: ElementId,
    props: AddRunnableProps,
    on_add: Option<OnTyped>,
    on_add_scripts: Option<OnIds>,
    on_ask: Option<Then>,
    on_close: Option<Then>,
}

impl AddRunnable {
    pub fn new(id: impl Into<ElementId>, props: AddRunnableProps) -> AddRunnable {
        AddRunnable {
            id: id.into(),
            props,
            on_add: None,
            on_add_scripts: None,
            on_ask: None,
            on_close: None,
        }
    }

    /// Adds one typed in.
    pub fn on_add(mut self, on: impl Fn(&Typed, &mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Adds the scripts picked, by id.
    pub fn on_add_scripts(
        mut self,
        on: impl Fn(&[SharedString], &mut Window, &mut App) + 'static,
    ) -> AddRunnable {
        self.on_add_scripts = Some(Rc::new(on));
        self
    }

    /// Asks the coordinator to work out what the project runs: in its composer, for the person to send.
    pub fn on_ask(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_ask = Some(Rc::new(on));
        self
    }

    pub fn on_close(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> AddRunnable {
        self.on_close = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for AddRunnable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t: AddRunnableText = words().kit.setup.add_runnable;
        let id = self.id;
        let props = self.props;
        let state = window.use_keyed_state((id.clone(), "adding"), cx, |_, _| Adding {
            way: props.way,
            command: SharedString::default(),
            name: SharedString::default(),
            repository: props.repositories.first().cloned(),
            find: SharedString::default(),
            picked: Vec::new(),
        });
        let now = state.read(cx).clone();
        let scripts = props.scripts.clone();
        let found: Vec<&PickableScript> = scripts
            .iter()
            .flatten()
            .filter(|one| script_matches(one, &now.find))
            .collect();
        let count = if now.way == AddWay::Scripts {
            now.picked.len()
        } else {
            1
        };
        let ready = add_ready(now.way, &now.command, now.picked.len());
        // Asking hands the words to the coordinator's composer at once; only keeping one waits.
        let waiting = props.busy && now.way != AddWay::Ask;
        let on_close = self.on_close;
        let close = move |window: &mut Window, cx: &mut App| {
            if let Some(on) = &on_close {
                on(window, cx);
            }
        };
        let submit = {
            let (state, on_add, on_add_scripts, on_ask) =
                (state.clone(), self.on_add, self.on_add_scripts, self.on_ask);
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let now = state.read(cx).clone();
                if !add_ready(now.way, &now.command, now.picked.len()) || waiting {
                    return;
                }
                match now.way {
                    AddWay::Type => {
                        if let Some(on) = &on_add {
                            on(
                                &Typed {
                                    name: named(&now.name),
                                    command: now.command.trim().to_string(),
                                    repository: now.repository.as_ref().map(|one| one.to_string()),
                                },
                                window,
                                cx,
                            );
                        }
                    }
                    AddWay::Scripts => {
                        if let Some(on) = &on_add_scripts {
                            on(&now.picked, window, cx);
                        }
                    }
                    AddWay::Ask => {
                        if let Some(on) = &on_ask {
                            on(window, cx);
                        }
                    }
                }
            })
        };

        let cancel = {
            let close = close.clone();
            Button::new(sub(&id, "cancel"), t.cancel)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| close(window, cx))
        };
        let add = Button::new(
            sub(&id, "add"),
            if now.way == AddWay::Ask {
                t.ask.to_string()
            } else {
                t.add(count as f64)
            },
        )
        .variant(ButtonVariant::Ink)
        .submit(true)
        .disabled(!ready)
        .busy(waiting);

        let mut stack = el(&STYLES, "stack").element(
            Segmented::new(
                sub(&id, "way"),
                [AddWay::Type, AddWay::Scripts, AddWay::Ask]
                    .into_iter()
                    .map(|way| {
                        SegmentedOption::new(
                            way.as_str(),
                            match way {
                                AddWay::Type => t.ways.r#type,
                                AddWay::Scripts => t.ways.scripts,
                                AddWay::Ask => t.ways.ask,
                            },
                        )
                    })
                    .collect(),
                Some(now.way.as_str().into()),
            )
            .label(t.way)
            .on_change({
                let state = state.clone();
                move |value, window, cx| {
                    state.update(cx, |kept, _| kept.way = AddWay::from_value(&value));
                    window.refresh();
                }
            }),
        );

        match now.way {
            AddWay::Type => {
                let command = Field::new(sub(&id, "command"))
                    .spell_check(false)
                    .default_value(now.command.to_string())
                    .placeholder(t.command_placeholder)
                    .on_change({
                        let state = state.clone();
                        move |value, window, cx| {
                            let value = value.clone();
                            // Only what it turns on or off needs the dialog drawn again.
                            let flips = state.update(cx, |kept, _| {
                                let was = !kept.command.trim().is_empty();
                                kept.command = value;
                                was != !kept.command.trim().is_empty()
                            });
                            if flips {
                                window.refresh();
                            }
                        }
                    });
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
                let mut rows = el(&STYLES, "rows")
                    .element(
                        FormRow::new(
                            sub(&id, "command-row"),
                            t.command,
                            el(&STYLES, "wide").styling(command),
                        )
                        .note(t.command_note),
                    )
                    .element(
                        FormRow::new(
                            sub(&id, "name-row"),
                            t.name,
                            el(&STYLES, "wide").styling(name),
                        )
                        .note(t.name_note),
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
                                now.repository.clone(),
                            )
                            .on_change({
                                let state = state.clone();
                                move |value, window, cx| {
                                    state.update(cx, |kept, _| kept.repository = Some(value));
                                    window.refresh();
                                }
                            }),
                        ),
                    ));
                }
                stack = stack.child(rows);
            }
            AddWay::Scripts => match &scripts {
                None => {
                    stack = stack.child(
                        el(&STYLES, "quiet")
                            .tag("p")
                            .element(Spinner::new(sub(&id, "reading")).size(SpinnerSize::Small))
                            .text(t.reading),
                    );
                }
                Some(all) if all.is_empty() => {
                    stack = stack.child(el(&STYLES, "quiet").tag("p").text(t.no_scripts));
                }
                Some(all) => {
                    let find_label = t.find(all.len() as f64);
                    let items: Vec<CheckItem> = found
                        .iter()
                        .map(|one| CheckItem {
                            id: one.id.clone(),
                            label: format!(
                                "{} · {}{}",
                                one.command,
                                one.body,
                                one.repository
                                    .as_ref()
                                    .map(|repository| format!(" · {repository}"))
                                    .unwrap_or_default()
                            )
                            .into(),
                        })
                        .collect();
                    stack = stack
                        .element(
                            Field::new(sub(&id, "find"))
                                .aria_label(find_label.clone())
                                .placeholder(find_label)
                                .default_value(now.find.to_string())
                                .on_change({
                                    let state = state.clone();
                                    move |value, window, cx| {
                                        let value = value.clone();
                                        state.update(cx, |kept, _| kept.find = value);
                                        window.refresh();
                                    }
                                }),
                        )
                        .child(
                            el(&STYLES, "scroll").element(
                                CheckList::new(sub(&id, "scripts"), items, now.picked.clone())
                                    .label(t.scripts)
                                    .on_change({
                                        let state = state.clone();
                                        move |picked, window, cx| {
                                            state.update(cx, |kept, _| kept.picked = picked);
                                            window.refresh();
                                        }
                                    }),
                            ),
                        );
                }
            },
            AddWay::Ask => {
                stack = stack.child(el(&STYLES, "quiet").tag("p").text(t.ask_about));
            }
        }
        if let Some(error) = props.error.clone() {
            stack = stack.element(Problem::new(sub(&id, "error"), error));
        }

        Dialog::new(id.clone(), t.title, close)
            .description(t.description)
            .width(600.)
            .on_submit({
                let submit = submit.clone();
                move |window, cx| submit(window, cx)
            })
            .actions([cancel.into_any_element(), add.into_any_element()])
            .child(stack)
    }
}
