//! `screens/ProjectRules`' `ProjectTaskRules`, as its stories' `Live` draws it: each value kept as it is changed, and each
//! change also given to its spy.

use std::{collections::HashMap, rc::Rc};

use althar_kit::foundations::{LimitPolicy, TaskEnd};
use althar_kit_screens::project_task_rules::{AgentAccounts, Limits, Naming, ProjectTaskRules};
use gpui_kit::{AnyElement, App, Entity, IntoElement, SharedString, Window};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.local(
        "src/screens/ProjectRules/ProjectTaskRules.stories.tsx",
        "Live",
        live,
    );
}

#[derive(Clone, Default)]
struct Kept {
    end: Option<TaskEnd>,
    limit: Option<LimitPolicy>,
    rotate: Option<bool>,
    allowed: HashMap<SharedString, Vec<SharedString>>,
    branch: Option<SharedString>,
}

/// The fixtures' `exampleName`: what a pattern makes for Kestrel's example task.
fn example_name(pattern: &str) -> String {
    pattern
        .replacen("{key}", "KES-128", 1)
        .replacen("{slug}", "refund-banner", 1)
        .replacen("{title}", "Show the refund banner", 1)
}

fn set(kept: &Entity<Kept>, cx: &mut App, change: impl FnOnce(&mut Kept)) {
    kept.update(cx, |kept, cx| {
        change(kept);
        cx.notify();
    });
}

fn live(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let first = Kept {
        end: props.get("end"),
        limit: props.get("limit"),
        rotate: props.get("rotate"),
        allowed: props.get("allowed").unwrap_or_default(),
        branch: props.at("branches").and_then(|rule| rule.get("value")),
    };
    let kept = window.use_keyed_state((props.id(), "live"), cx, |_, _| first);
    let now = kept.read(cx).clone();
    let naming = |key: &str| {
        let rule = props.at(key);
        let given = rule.as_ref().and_then(|rule| rule.handler("onChange"));
        let value = rule.as_ref().and_then(|rule| rule.get("value"));
        let own = (key == "branches").then(|| kept.clone());
        Naming {
            value: if own.is_some() {
                now.branch.clone()
            } else {
                value
            },
            error: None,
            example_of: Rc::new(example_name),
            fallback: (rule.as_ref())
                .map_or_else(SharedString::default, |rule| rule.text("fallback")),
            repositories: (rule.as_ref())
                .and_then(|rule| rule.get("repositories"))
                .unwrap_or_default(),
            on_change: Rc::new(move |pattern, _, cx| {
                if let Some(own) = &own {
                    set(own, cx, |kept| kept.branch = pattern);
                } else if let Some(given) = &given {
                    given.call((pattern.map(|pattern| pattern.to_string()),));
                }
            }),
        }
    };
    let (ends, limits, rotates, allows) = (
        props.handler("onEndChange"),
        props.handler("onLimitChange"),
        props.handler("onRotateChange"),
        props.handler("onAllowedChange"),
    );
    let (ended, limited, rotated, allowed) =
        (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    let rules = ProjectTaskRules::new(
        props.id(),
        now.end.unwrap_or(TaskEnd::DraftPr),
        naming("branches"),
        naming("titles"),
        props.get("templates").unwrap_or_default(),
    )
    .on_end_change(move |end, _, cx| {
        set(&ended, cx, |kept| kept.end = Some(end));
        if let Some(on) = &ends {
            on.call(end.as_str());
        }
    })
    .limits(Limits {
        limit: now.limit.unwrap_or(LimitPolicy::Move),
        on_limit: Rc::new(move |limit, _, cx| {
            set(&limited, cx, |kept| kept.limit = Some(limit));
            if let Some(on) = &limits {
                on.call(limit.as_str());
            }
        }),
        agents: props
            .get::<Vec<AgentAccounts>>("agentAccounts")
            .unwrap_or_default(),
        rotate: now.rotate.unwrap_or_default(),
        on_rotate: Rc::new(move |rotate, _, cx| {
            set(&rotated, cx, |kept| kept.rotate = Some(rotate));
            if let Some(on) = &rotates {
                on.call(rotate);
            }
        }),
        allowed: now.allowed,
        on_allowed: Rc::new(move |agent, ids, _, cx| {
            if let Some(on) = &allows {
                let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
                on.call((agent.to_string(), ids));
            }
            set(&allowed, cx, |kept| {
                kept.allowed.insert(agent, ids);
            });
        }),
    });
    rules.into_any_element()
}
