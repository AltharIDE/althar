//! `composer/Commands`: the commands' and the picks' stories, whose component is their own `Example`, a composer
//! holding what is written; and the commands as a story's JSON gives them, for the composer's builder too.

use std::rc::Rc;

use althar_kit::foundations::IconName;
use althar_kit_composer::{
    commands::{CommandDetail, CommandOption, ComposerCommand, PickSource},
    composer::{Composer, ComposerHandlers, ComposerProps},
    model_pick::{ModelPick, ModelPickProps},
};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div, px,
};
use serde::Deserialize;

use crate::tree::{Props, Registry};

const COMMANDS: &str = "src/composer/Commands/Commands.stories.tsx";
const PICKS: &str = "src/composer/Commands/Picks.stories.tsx";

pub fn register(registry: &mut Registry) {
    registry.local(COMMANDS, "Example", |props, window, cx| {
        example(props, true, window, cx)
    });
    registry.local(PICKS, "Example", |props, window, cx| {
        example(props, false, window, cx)
    });
}

/// A command's data, as the JSON has it beside its functions.
#[derive(Deserialize, Default)]
#[serde(default)]
struct CommandData {
    name: SharedString,
    does: SharedString,
    icon: Option<IconName>,
    now: Option<SharedString>,
    unavailable: Option<SharedString>,
    takes: Option<SharedString>,
    detail: Option<CommandDetail>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct OptionData {
    name: SharedString,
    label: Option<SharedString>,
    does: Option<SharedString>,
    icon: Option<IconName>,
    now: Option<SharedString>,
    fill: Option<SharedString>,
}

/// What Enter does with a command's words, as the stories' `action` functions say it: their source can't be exported,
/// so each is said here by the command it belongs to.
fn action_of(data: &CommandData) -> Option<Rc<dyn Fn(&str) -> Option<SharedString>>> {
    let does: &'static str = match data.name.as_ref() {
        "goal" => match (
            &data.now,
            data.detail.as_ref().and_then(|d| d.now.as_deref()),
        ) {
            (_, Some("A new task")) => "Start a task toward it",
            (Some(_), _) => "Replace the goal",
            (None, _) => "Set the goal",
        },
        "rename" => "Rename the task",
        "aside" => "Start the aside",
        _ => return None,
    };
    Some(Rc::new(move |words: &str| {
        (!words.trim().is_empty()).then(|| SharedString::from(does))
    }))
}

/// The commands a story's props give under `key`, each with its handlers recording its calls.
pub fn commands_of(props: &Props, key: &str) -> Vec<ComposerCommand> {
    props
        .list(key)
        .into_iter()
        .map(|one| {
            let data = one.de::<CommandData>();
            let run = one.handler("run");
            let options = one
                .list("options")
                .into_iter()
                .map(|option| {
                    let data = option.de::<OptionData>();
                    let run = option.handler("run");
                    CommandOption {
                        name: data.name,
                        label: data.label,
                        does: data.does,
                        icon: data.icon,
                        now: data.now,
                        fill: data.fill,
                        run: run.map(|run| {
                            Rc::new(move |_: &mut Window, _: &mut App| run.call(()))
                                as Rc<dyn Fn(&mut Window, &mut App)>
                        }),
                    }
                })
                .collect();
            ComposerCommand {
                action: action_of(&data),
                name: data.name,
                does: data.does,
                icon: data.icon.unwrap_or(IconName::Tool),
                now: data.now,
                unavailable: data.unavailable,
                takes: data.takes,
                options,
                detail: data.detail,
                run: Rc::new(move |words: &str, _: &mut Window, _: &mut App| {
                    if let Some(run) = &run {
                        run.call(words.to_string());
                    }
                }),
            }
        })
        .collect()
}

/// `Example`: a composer holding what is written, with the story's commands or picks.
fn example(props: &Props, commands: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let initial: SharedString = props.get::<String>("initial").unwrap_or_default().into();
    let value = window.use_keyed_state((id.clone(), "value"), cx, |_, _| initial);
    let now = value.read(cx).clone();
    let set = value.clone();
    let on = ComposerHandlers {
        on_change: Some(Rc::new(
            move |next: SharedString, window: &mut Window, cx: &mut App| {
                set.update(cx, |value, _| *value = next);
                window.refresh();
            },
        )),
        on_submit: props.handler("onSubmit").map(|on| {
            Rc::new(move |text: SharedString, _: &mut Window, _: &mut App| {
                on.call(text.to_string())
            }) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        }),
        ..ComposerHandlers::default()
    };
    let mut composer = Composer::new(
        (id.clone(), "composer"),
        ComposerProps {
            value: now,
            placeholder: "Tell Claude Code something".into(),
            ..ComposerProps::default()
        },
    )
    .handlers(on)
    .commands(commands_of(props, "commands"))
    .picks(props.get::<Vec<PickSource>>("picks").unwrap_or_default());
    if commands {
        // The Commands stories' `Picker`: the model, as it stands.
        let opus = super::model_pick::models()
            .into_iter()
            .find(|x| x.id.as_ref() == "claude-opus-5")
            .unwrap_or_default();
        composer = composer.picker(ModelPick::new(
            (id.clone(), "picker"),
            ModelPickProps {
                model: opus,
                effort: Some("High".into()),
                default_effort: Some("High".into()),
                owner: "Lead".into(),
                count: Some(super::model_pick::models().len() as f64),
                ..ModelPickProps::default()
            },
        ));
    }
    // `<div style={{ width: 620, paddingTop: 16 }}>`.
    div()
        .w(px(620.))
        .pt(px(16.))
        .child(composer)
        .into_any_element()
}
