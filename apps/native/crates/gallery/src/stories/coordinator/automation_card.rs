//! `coordinator/AutomationCard`, `AutomationNote` and `AutomationAsk`, wired as the stories' own harnesses wire them
//! (`Card`, `EventCard`, `Asking`): the choices, the reviewer, the prompt and the time are kept here, and each row's
//! picker is the composer's. Where a story draws the component itself, the picker says its model's name.

use std::collections::HashMap;

use althar_kit::primitives::{ModelInfo, SelectOption};
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps, ModelPickVariant, Opens};
use althar_kit_coordinator::{
    AutomationAsk, AutomationAskProps, AutomationCard, AutomationCardProps, AutomationChoice,
    AutomationFilter, AutomationLabel, AutomationLimit, AutomationMatch, AutomationNote,
    AutomationNoteProps, AutomationOnly, AutomationPick, AutomationReview, AutomationRole,
    AutomationTime,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, ElementId, Entity, IntoElement, ParentElement as _,
    SharedString, Window, div,
};

use crate::{
    stories::composer::model_pick::{DEFAULT_PINS, effort_for, models},
    tree::{Props, Registry},
};

const MODULE: &str = "src/coordinator/AutomationCard/AutomationCard.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "AutomationCard", card);
    registry.component(MODULE, "AutomationNote", note);
    registry.component(MODULE, "AutomationAsk", ask);
}

/// What a new automation's page keeps of its form (`NewPage`): the prompt typed, and whether one was missing as it was
/// saved.
#[derive(Clone, Default)]
pub struct Form {
    pub prompt: Option<SharedString>,
    pub missing: bool,
}

/// The form each window's page keeps: the page and its card are drawn apart, so by window.
#[derive(Default)]
struct Forms(HashMap<gpui_kit::WindowId, Entity<Form>>);

impl gpui_kit::Global for Forms {}

/// The form of the page being made, the same for the page and its card.
pub fn form(window: &mut Window, cx: &mut App) -> Entity<Form> {
    let id = window.window_handle().window_id();
    if let Some(form) = cx.default_global::<Forms>().0.get(&id) {
        return form.clone();
    }
    let form = cx.new(|_| Form::default());
    cx.default_global::<Forms>().0.insert(id, form.clone());
    form
}

/// What the stories' harnesses keep.
#[derive(Clone, Default)]
struct Kept {
    when: Option<SharedString>,
    ends: Option<SharedString>,
    review_on: Option<bool>,
    prompt: Option<SharedString>,
    time: Option<AutomationTime>,
    label: Option<AutomationLabel>,
    filters: Option<Vec<AutomationFilter>>,
    picked: HashMap<bool, SharedString>,
    efforts: HashMap<bool, SharedString>,
}

/// Whether the story draws the card through `Card` or `EventCard`, which wire it.
fn harness(story: &str) -> bool {
    // An automation's page gives its card itself.
    if story.starts_with("screens-") {
        return false;
    }
    ![
        "changed",
        "changed-needs-turning-on",
        "changed-throughout",
        "read-only",
        "all-states",
    ]
    .iter()
    .any(|name| story == format!("coordinator-automationcard--{name}"))
}

/// Whether the story draws the card through `EventCard`: on times and events, with its label and what narrows it.
fn on_events(story: &str) -> bool {
    ["as-something-happens", "only-if", "narrowed"]
        .iter()
        .any(|name| story == format!("coordinator-automationcard--{name}"))
}

/// What an event is narrowed by where the card isn't on one yet, as the fixtures have it (`FIELDS`, `MATCHES`).
fn narrowing() -> AutomationOnly {
    let field = |value: &'static str, label: &'static str| SelectOption {
        value: value.into(),
        label: label.into(),
        ..SelectOption::default()
    };
    let compare = |value: &'static str, label: &'static str| AutomationMatch {
        value: value.into(),
        label: label.into(),
        pattern: (value == "matches").then(|| "^(fix|feat)".into()),
    };
    AutomationOnly {
        filters: Vec::new(),
        fields: vec![
            field("title", "Title"),
            field("author", "Author"),
            field("source", "Branch"),
            field("target", "Target branch"),
        ],
        matches: vec![
            compare("contains", "contains"),
            compare("excludes", "doesn’t contain"),
            compare("is", "is"),
            compare("isNot", "isn’t"),
            compare("matches", "matches regex"),
        ],
        most: 10,
    }
}

/// A pattern that doesn't read, as the stories say it.
fn wrong(compared: &AutomationLabel) -> Option<SharedString> {
    (compared.compare == "matches" && regex::Regex::new(&compared.value).is_err())
        .then(|| "This isn’t a valid regex".into())
}

/// The picker of the page that needs the person: Codex, at no effort of its own, for either seat.
fn codex(id: ElementId, pick: AutomationPick) -> AnyElement {
    let codex = (models().into_iter())
        .find(|model| model.id.as_ref() == "gpt-5.2-codex")
        .unwrap_or_default();
    let seat = if pick.role == AutomationRole::Lead {
        "lead"
    } else {
        "review"
    };
    let data = ModelPickProps {
        model: codex.clone(),
        pinned: vec![codex],
        owner: pick.owner,
        variant: ModelPickVariant::Field,
        placement: Opens::Below,
        ..ModelPickProps::default()
    };
    ModelPick::new((id, seat), data).into_any_element()
}

/// The consumer's picker: the composer's own, bordered, for the lead or the reviewer.
fn picker(id: ElementId, pick: AutomationPick, kept: &Entity<Kept>, cx: &mut App) -> AnyElement {
    let lead = pick.role == AutomationRole::Lead;
    let now = kept.read(cx);
    let list = models();
    let find = |id: &str| -> ModelInfo {
        list.iter()
            .find(|x| x.id.as_ref() == id)
            .cloned()
            .unwrap_or_default()
    };
    let first = if lead {
        "claude-opus-5"
    } else {
        "gpt-5.2-codex"
    };
    let agent = find(now.picked.get(&lead).map_or(first, |id| id.as_ref()));
    let default = effort_for(&agent, &HashMap::new());
    let data = ModelPickProps {
        model: agent,
        pinned: DEFAULT_PINS.iter().map(|id| find(id)).collect(),
        effort: now.efforts.get(&lead).cloned().or(default.clone()),
        default_effort: default,
        owner: pick.owner,
        variant: ModelPickVariant::Field,
        placement: Opens::Below,
        count: Some(list.len() as f64),
        ..ModelPickProps::default()
    };
    let (change, effort) = (kept.clone(), kept.clone());
    ModelPick::new((id, if lead { "lead" } else { "review" }), data)
        .on_change(move |next, window, cx| {
            change.update(cx, |kept, _| {
                kept.picked.insert(lead, next);
            });
            window.refresh();
        })
        .on_effort(move |level, window, cx| {
            effort.update(cx, |kept, _| {
                kept.efforts.insert(lead, level);
            });
            window.refresh();
        })
        .into_any_element()
}

fn set(kept: &Entity<Kept>, window: &mut Window, cx: &mut App, change: impl FnOnce(&mut Kept)) {
    kept.update(cx, |kept, _| change(kept));
    window.refresh();
}

fn card(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let story = props.story();
    let wired = harness(story);
    let events = on_events(story);
    let kept = window.use_keyed_state((id.clone(), "automation-story"), cx, |_, _| Kept::default());
    let now = kept.read(cx).clone();
    let mut data = props.de::<AutomationCardProps>();
    let mut time = data.time.clone();
    let paged = story.starts_with("screens-");
    let form = (paged && props.bool("writing")).then(|| form(window, cx));
    if let Some(form) = &form {
        let first = data.prompt.clone();
        let form = form.update(cx, |form, _| {
            form.prompt.get_or_insert(first);
            form.clone()
        });
        data.prompt = form.prompt.unwrap_or_default();
        data.prompt_missing = form.missing;
    }
    if wired {
        if let Some(when) = &now.when {
            data.when_value = when.clone();
        }
        if let Some(ends) = &now.ends {
            data.ends_value = ends.clone();
        }
        if let Some(prompt) = &now.prompt {
            data.prompt = prompt.clone();
        }
        if events {
            data.when_words = data.when_value.clone();
            if let Some(label) = &now.label {
                data.label = Some(label.clone());
            }
            let timed = (data.when.iter())
                .find(|start| start.timed)
                .is_some_and(|start| start.choices.iter().any(|one| one.value == data.when_value));
            data.only = (!timed).then(|| {
                let mut only = data.only.take().unwrap_or_else(narrowing);
                if let Some(filters) = &now.filters {
                    only.filters = filters.clone();
                }
                only
            });
        } else {
            time = now.time.clone().or(time);
            data.time = time.clone();
            let when = data.when_value.clone();
            if let Some(start) = data.when.first_mut() {
                if let Some(time) = &time
                    && start.choices.iter().all(|option| option.value != when)
                {
                    start.choices.push(AutomationChoice {
                        value: when.clone(),
                        label: format!("Every {} days at {}", time.days.len(), time.at).into(),
                        ..AutomationChoice::default()
                    });
                }
                data.when_words = (start.choices.iter())
                    .find(|option| option.value == when)
                    .map_or(when, |option| option.label.clone());
            }
            let was = data.review.as_ref().and_then(|review| review.was.clone());
            let on = now
                .review_on
                .unwrap_or_else(|| data.review.as_ref().is_some_and(|review| review.on));
            data.review = (data.ends_value != "review").then_some(AutomationReview { on, was });
        }
    }
    let starts = data.when.clone();
    let states = kept.clone();
    let pick_id = id.clone();
    let needs = story == "screens-automationpage--needs-attention";
    let throughout = story == "coordinator-automationcard--changed-throughout";
    let mut built = AutomationCard::new(id, data, move |pick, _, cx| {
        if wired {
            picker(pick_id.clone(), pick, &states, cx)
        } else if needs {
            codex(pick_id.clone(), pick)
        } else if throughout {
            div().child("Claude Opus 5, high effort").into_any_element()
        } else {
            div().child("Claude Opus 5").into_any_element()
        }
    });
    let limits: Vec<Vec<SharedString>> = props.get("limits").unwrap_or_default();
    built = built.limits(limits.into_iter().filter_map(|limit| {
        let mut parts = limit.into_iter();
        Some(AutomationLimit {
            name: parts.next()?,
            said: parts.next()?,
            was: parts.next(),
        })
    }));
    if wired && !events {
        let (when, ends, add, skip, prompt, timed) = (
            kept.clone(),
            kept.clone(),
            kept.clone(),
            kept.clone(),
            kept.clone(),
            kept.clone(),
        );
        built = built
            .on_when_change(move |value, window, cx| {
                set(&when, window, cx, |kept| kept.when = Some(value));
            })
            .on_ends_change(move |value, window, cx| {
                set(&ends, window, cx, |kept| kept.ends = Some(value));
            })
            .on_add_reviewer(move |window, cx| {
                set(&add, window, cx, |kept| kept.review_on = Some(true));
            })
            .on_skip_reviewer(move |window, cx| {
                set(&skip, window, cx, |kept| kept.review_on = Some(false));
            })
            .on_time_change(move |chosen, window, cx| {
                set(&timed, window, cx, |kept| {
                    kept.time = Some(chosen);
                    kept.when = Some("own".into());
                });
            });
        if props.handler("onPromptChange").is_some() {
            built = built.on_prompt_change(move |value, window, cx| {
                set(&prompt, window, cx, |kept| kept.prompt = Some(value));
            });
        }
    } else {
        if events {
            let (when, start, labelled, narrowed) =
                (kept.clone(), kept.clone(), kept.clone(), kept.clone());
            built = built
                .on_when_change(move |value, window, cx| {
                    set(&when, window, cx, |kept| kept.when = Some(value));
                })
                .on_start_change(move |value, window, cx| {
                    let first = (starts.iter())
                        .find(|one| one.value == value)
                        .and_then(|one| one.choices.first())
                        .map(|one| one.value.clone());
                    set(&start, window, cx, |kept| kept.when = first);
                })
                .on_time_change(|_, _, _| {})
                .on_label_change(move |chosen, window, cx| {
                    set(&labelled, window, cx, |kept| {
                        kept.label = Some(chosen);
                        kept.when = Some("issueLabeled".into());
                    });
                })
                .on_only_change(move |filters, window, cx| {
                    set(&narrowed, window, cx, |kept| kept.filters = Some(filters));
                })
                .wrong(wrong);
        }
        if let Some(on) = props.handler("onEndsChange") {
            built = built.on_ends_change(move |value, _, _| on.call(value.to_string()));
        }
        if let Some(review) = props.at("review") {
            if let Some(on) = review.handler("onAdd") {
                built = built.on_add_reviewer(move |_, _| on.call(()));
            }
            if let Some(on) = review.handler("onSkip") {
                built = built.on_skip_reviewer(move |_, _| on.call(()));
            }
        }
        if let Some(on) = props.handler("onPromptChange") {
            built = built.on_prompt_change(move |value, _, cx| {
                on.call(value.to_string());
                if let Some(form) = &form {
                    form.update(cx, |form, cx| {
                        form.missing &= value.trim().is_empty();
                        form.prompt = Some(value);
                        cx.notify();
                    });
                }
            });
        }
        if paged {
            if let Some(on) = props.handler("onWhenChange") {
                built = built.on_when_change(move |value, _, _| on.call(value.to_string()));
            }
            if let Some(on) = props.handler("onTimeChange") {
                built = built.on_time_change(move |_, _, _| on.call(()));
            }
            if let Some(on) = props.handler("onLabelChange") {
                built = built.on_label_change(move |_, _, _| on.call(()));
            }
            if let Some(on) = props.handler("onStartChange") {
                built = built.on_start_change(move |value, _, _| on.call(value.to_string()));
            }
            if let Some(on) = props.at("only").and_then(|only| only.handler("onChange")) {
                built = built.on_only_change(move |_, _, _| on.call(()));
            }
        }
    }
    if let Some(on) = props.handler("onTryOnce") {
        built = built.on_try_once(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTurnOn") {
        built = built.on_turn_on(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onUndo") {
        built = built.on_undo(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onOpen") {
        built = built.on_open(move |_, _| on.call(()));
    }
    built.into_any_element()
}

fn note(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut note = AutomationNote::new(props.id(), props.de::<AutomationNoteProps>());
    if let Some(on) = props.handler("onOpen") {
        note = note.on_open(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTurnOff") {
        note = note.on_turn_off(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onTurnOn") {
        note = note.on_turn_on(move |_, _| on.call(()));
    }
    note.into_any_element()
}

fn ask(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let asking = props.story().contains("--asks-to-");
    let done = window.use_keyed_state((props.id(), "asking-story"), cx, |_, _| false);
    let mut data = props.de::<AutomationAskProps>();
    data.done |= asking && *done.read(cx);
    let mut ask = AutomationAsk::new(props.id(), data);
    if let Some(on) = props.handler("onAnswer") {
        ask = ask.on_answer(move |window, cx| {
            on.call(());
            if asking {
                done.update(cx, |done, _| *done = true);
                window.refresh();
            }
        });
    }
    if let Some(on) = props.handler("onOpen") {
        ask = ask.on_open(move |_, _| on.call(()));
    }
    ask.into_any_element()
}
