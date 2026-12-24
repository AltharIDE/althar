//! `screens/ProjectRules`' `ProjectRules`, as its stories' `Live` draws it: each value kept as it is changed, and each change
//! also given to its spy; and `LiveAsks`, what asks while everything else is allowed.

use std::{collections::HashMap, rc::Rc};

use althar_kit::foundations::{CommandMatch, PermissionPolicy, RuleKind, RulePlace};
use althar_kit_screens::project_rules::{
    AskKind, AskPlace, KindTally, ProjectRules, RuleCommand, Sandbox, SandboxList, WhatAsks,
};
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};
use serde_json::Value;

use crate::tree::{Props, Registry};

const STORIES: &str = "src/screens/ProjectRules/ProjectRules.stories.tsx";

/// What the `Refused` story's `onAddCommand` answers, which the export can't say: a function's return.
const REFUSED: &str =
    "“stripe” is under Ask me, which comes first, so nothing changed. Take it out there first.";

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Live", |props, window, cx| {
        live(props, None, window, cx)
    });
    registry.local(STORIES, "LiveAsks", live_asks);
}

#[derive(Clone)]
struct Kept {
    mode: PermissionPolicy,
    allow_all: bool,
    kinds: HashMap<RuleKind, RulePlace>,
    commands: Vec<RuleCommand>,
    hosts: Vec<SharedString>,
    outside: Vec<SharedString>,
}

fn text(of: &Value, key: &str) -> SharedString {
    of[key].as_str().unwrap_or_default().to_owned().into()
}

fn command(of: &Value) -> RuleCommand {
    RuleCommand {
        id: text(of, "id"),
        pattern: text(of, "pattern"),
        matches: serde_json::from_value(of["match"].clone()).expect("a match"),
        place: serde_json::from_value(of["place"].clone()).expect("a place"),
    }
}

fn words(of: &Value) -> Vec<SharedString> {
    (of.as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(|word| word.to_owned().into())
        .collect()
}

fn tally(of: &Value) -> KindTally {
    let count = |key: &str| of[key].as_u64().unwrap_or(0) as u32;
    KindTally {
        kind: text(of, "kind"),
        asked: count("asked"),
        allowed: count("allowed"),
        refused: count("refused"),
        worked_around: count("workedAround"),
    }
}

fn live_asks(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let places = window.use_keyed_state((props.id(), "asks"), cx, |_, _| {
        HashMap::from([
            (AskKind::History, AskPlace::Asks),
            (AskKind::Publish, AskPlace::Asks),
            (AskKind::Speak, AskPlace::Asks),
        ])
    });
    let more = props.mock("onAskMore");
    let changed = places.clone();
    let asks = WhatAsks {
        places: places.read(cx).clone(),
        on_change: Rc::new(move |kind, place, window, cx| {
            changed.update(cx, |places, _| {
                places.insert(kind, place);
            });
            window.refresh();
        }),
        on_ask_more: Rc::new(move |_, _| more.call(())),
    };
    live(props, Some(asks), window, cx)
}

fn live(props: &Props, asks: Option<WhatAsks>, window: &mut Window, cx: &mut App) -> AnyElement {
    let sandbox = props.at("sandbox");
    let first = Kept {
        mode: props.get("mode").expect("a mode"),
        allow_all: props.bool("allowAll") || asks.is_some(),
        kinds: props.get("kinds").unwrap_or_default(),
        commands: (props.get::<Vec<Value>>("commands").unwrap_or_default())
            .iter()
            .map(command)
            .collect(),
        hosts: (sandbox.as_ref())
            .and_then(|sandbox| sandbox.get::<Value>("hosts"))
            .map(|hosts| words(&hosts))
            .unwrap_or_default(),
        outside: (sandbox.as_ref())
            .and_then(|sandbox| sandbox.get::<Value>("commands"))
            .map(|commands| words(&commands))
            .unwrap_or_default(),
    };
    let kept = window.use_keyed_state((props.id(), "live"), cx, |_, _| first);
    let now = kept.read(cx).clone();

    let (mode_kept, all_kept, kind_kept, remove_kept, add_kept) = (
        kept.clone(),
        kept.clone(),
        kept.clone(),
        kept.clone(),
        kept.clone(),
    );
    let (on_mode, on_all, on_kind, on_remove, on_add) = (
        props.handler("onModeChange"),
        props.handler("onAllowAllChange"),
        props.handler("onKindChange"),
        props.handler("onRemoveCommand"),
        props.handler("onAddCommand"),
    );
    let refused = props.story() == "screens-projectrules--refused";

    let mut rules = ProjectRules::new(props.id(), props.text("project"), now.mode, now.kinds)
        .allow_all(now.allow_all)
        .commands(now.commands)
        .what_asks(asks)
        .tally(
            props
                .get::<Vec<Value>>("tally")
                .map(|all| all.iter().map(tally).collect()),
        )
        .on_mode_change(move |mode, window, cx| {
            mode_kept.update(cx, |kept, _| kept.mode = mode);
            window.refresh();
            if let Some(on) = &on_mode {
                on.call([mode.as_str()]);
            }
        })
        .on_allow_all_change(move |on, window, cx| {
            all_kept.update(cx, |kept, _| kept.allow_all = on);
            window.refresh();
            if let Some(spy) = &on_all {
                spy.call([on]);
            }
        })
        .on_kind_change(move |kind, place, window, cx| {
            kind_kept.update(cx, |kept, _| {
                kept.kinds.insert(kind, place);
            });
            window.refresh();
            if let Some(on) = &on_kind {
                on.call([kind.as_str(), place.as_str()]);
            }
        })
        .on_remove_command(move |id, window, cx| {
            remove_kept.update(cx, |kept, _| {
                kept.commands.retain(|command| command.id != *id);
            });
            window.refresh();
            if let Some(on) = &on_remove {
                on.call([id.to_string()]);
            }
        })
        .on_add_command(move |place, pattern, matches: CommandMatch, window, cx| {
            if let Some(on) = &on_add {
                on.call((place.as_str(), pattern.to_string(), matches.as_str()));
            }
            if refused {
                return Some(REFUSED.into());
            }
            add_kept.update(cx, |kept, _| {
                kept.commands.push(RuleCommand {
                    id: format!("{}:{}:{pattern}", place.as_str(), matches.as_str()).into(),
                    pattern: pattern.clone(),
                    matches,
                    place,
                });
            });
            window.refresh();
            None
        });

    if let Some(sandbox) = sandbox {
        let (add_spy, remove_spy) = (sandbox.handler("onAdd"), sandbox.handler("onRemove"));
        let (added, removed) = (kept.clone(), kept.clone());
        rules = rules.sandbox(Some(Sandbox {
            commands: now.outside,
            hosts: now.hosts,
            on_add: Rc::new(move |list, typed, window, cx| {
                if let Some(on) = &add_spy {
                    on.call([list_name(list), typed.as_ref()]);
                }
                added.update(cx, |kept, _| {
                    let typed: SharedString = typed.trim().to_owned().into();
                    match list {
                        SandboxList::Commands => kept.outside.push(typed),
                        SandboxList::Hosts => kept.hosts.push(typed),
                    }
                });
                window.refresh();
                None
            }),
            on_remove: Rc::new(move |list, value, window, cx| {
                removed.update(cx, |kept, _| match list {
                    SandboxList::Commands => kept.outside.retain(|each| each != value),
                    SandboxList::Hosts => kept.hosts.retain(|each| each != value),
                });
                window.refresh();
                if let Some(on) = &remove_spy {
                    on.call([list_name(list), value.as_ref()]);
                }
            }),
        }));
    }
    rules.into_any_element()
}

fn list_name(list: SandboxList) -> &'static str {
    match list {
        SandboxList::Commands => "commands",
        SandboxList::Hosts => "hosts",
    }
}
