//! What waits on the person in a task, answered in its conversation (the renderer's `features/task/calls`): permissions
//! as one stack, a stuck step, their checkout before a Local task takes it, a step held for a usage limit.

use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{
    AttentionRequest, AttentionRequestKind, HomeEventStepResultStep, LimitChoice, ThreadSnapshot,
};
use althar_kit::foundations as kit;
use althar_kit::primitives::LinkButton;
use althar_kit::primitives::ModelInfo;
use althar_kit_thread::checkout_ask::{
    CheckoutAsk, CheckoutAskProps, CheckoutHoldup, CheckoutUntracked,
};
use althar_kit_thread::part::Held;
use althar_kit_thread::permission::{
    FocusOnMount, IrreversibleThrough, IrreversibleWords, Permission,
    PermissionAnswer as KitAnswer, PermissionProps, PermissionRequest as KitRequest, Permissions,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div};
use jiff::Timestamp;
use serde_json::Value;

use super::stuck_view::{StuckBy, held_card, stuck_card};
use crate::shared::calls::{
    Asks, Decision, Glance, IrreversibleThrough as Through, PermissionAnswer, PermissionScope,
    permission_of, waited_words,
};
use crate::shared::thread::kit as thread_kit;
use crate::shared::thread::view::id_of;

pub type HandTo = Rc<dyn Fn(ModelInfo, &mut Window, &mut App)>;

/// Hands a step on to a model picked.
#[derive(Clone)]
pub struct Take(pub HandTo);

impl std::fmt::Debug for Take {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Take")
    }
}

impl PartialEq for Take {
    fn eq(&self, other: &Take) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What the person answers.
#[derive(Clone, Debug, PartialEq)]
pub enum CallAct {
    Permission {
        id: String,
        answer: PermissionAnswer,
    },
    Checkout {
        id: String,
        answer: &'static str,
    },
    /// What to do of a stuck step, as the contract says an answer.
    Stuck {
        id: String,
        answer: Value,
    },
    /// Asks the coordinator to fix what stops a step on this computer.
    FixWithCoordinator(String),
    /// Hands a step held for a usage limit on, rather than waiting for the reset.
    HandOverHeld(LimitChoice),
    SkipReview,
    /// Opens Settings where what stops a step is put right.
    Settings(&'static str),
    /// An agent's sign-in, started, in Settings.
    SignIn(String),
    /// An agent's page in Settings, where it is installed.
    Install(String),
    /// The computers in Settings: the worker a step ran on is put right there.
    Computer(String),
    /// Reports a problem with a step, by its name on the card.
    Report(String),
    /// Every model a step can be handed to, over the window: `take` hands it to the one picked.
    Browse {
        without: Option<String>,
        take: Take,
    },
    AllowEverything,
    Rules,
}

pub type OnCall = Rc<dyn Fn(CallAct, &mut Window, &mut App)>;

fn kit_decision(decision: Decision) -> kit::Decision {
    match decision {
        Decision::AllowOnce => kit::Decision::AllowOnce,
        Decision::AllowAlways => kit::Decision::AllowAlways,
        Decision::Deny => kit::Decision::Deny,
        Decision::DenyAlways => kit::Decision::DenyAlways,
    }
}

fn kit_scope(scope: PermissionScope) -> kit::PermissionScope {
    match scope {
        PermissionScope::Exact => kit::PermissionScope::Exact,
        PermissionScope::Prefix => kit::PermissionScope::Prefix,
        PermissionScope::Kind => kit::PermissionScope::Kind,
    }
}

/// What the kit's card answered, as the window sends it. An always with no scope holds for exactly what was asked.
pub fn answer_of(answer: &KitAnswer) -> PermissionAnswer {
    let scope = match answer.scope {
        Some(kit::PermissionScope::Prefix) => PermissionScope::Prefix,
        Some(kit::PermissionScope::Kind) => PermissionScope::Kind,
        Some(kit::PermissionScope::Exact) | None => PermissionScope::Exact,
    };
    match answer.decision {
        kit::Decision::AllowOnce => PermissionAnswer::AllowOnce,
        kit::Decision::AllowAlways => PermissionAnswer::AllowAlways { scope },
        kit::Decision::Deny => PermissionAnswer::Deny {
            note: answer
                .note
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
        },
        kit::Decision::DenyAlways => PermissionAnswer::DenyAlways { scope },
    }
}

/// How a command reads at a glance, as the kit reads it.
fn glance(command: &str) -> Glance {
    let glance = althar_kit::code::command_glance::command_glance(command);
    Glance {
        lines: glance.lines.len(),
        has_summary: glance.summary.is_some(),
    }
}

/// A permission call as the kit's card takes it.
pub fn request_of<'a>(call: impl Into<Asks<'a>>) -> KitRequest {
    let request = permission_of(call, &glance);
    KitRequest {
        id: request.id.into(),
        what: request.what.into(),
        cmd: request.cmd.into(),
        why: request.why.map(Into::into),
        agent: None,
        step: None,
        prefix: request.prefix.map(Into::into),
        kind: request.kind.map(Into::into),
        offers: request
            .offers
            .map(|offers| offers.into_iter().map(kit_decision).collect()),
        scopes: request.scopes.map(|scopes| {
            let all = |scopes: Vec<PermissionScope>| scopes.into_iter().map(kit_scope).collect();
            HashMap::from([
                (kit::Decision::AllowAlways, all(scopes.allow_always)),
                (kit::Decision::DenyAlways, all(scopes.deny_always)),
            ])
        }),
        irreversible: request.irreversible.map(|lasting| IrreversibleWords {
            verb: lasting.verb.into(),
            done: lasting.done.into(),
            stays: lasting.stays.into(),
            words: lasting.words.map(Into::into),
            through: match lasting.through {
                Through::Command { command } => IrreversibleThrough::Command {
                    command: command.into(),
                },
                Through::Server {
                    server,
                    tool,
                    brand,
                } => IrreversibleThrough::Server {
                    server: server.into(),
                    brand: brand.and_then(|brand| thread_kit::brand(&format!("{brand:?}"))),
                    tool: tool.into(),
                },
            },
        }),
        unsent: None,
    }
}

/// Why a call has no "always allow": the project always asks about it, and the ways out of that.
fn held(call: &AttentionRequest, head: &ThreadSnapshot, on: &OnCall) -> AnyElement {
    let text = &words().app.task.permission;
    let settled = head.task.phase == Some(althar_contract::TaskPhase::Settled);
    let way = |name: &str, label: &'static str, act: CallAct| {
        let on = on.clone();
        LinkButton::new(id_of(name, &call.id), label)
            .on_click(move |_, window, cx| on(act.clone(), window, cx))
    };
    let mut row = div()
        .flex()
        .flex_wrap()
        .gap_1()
        .child(SharedString::from(text.held(&head.project.name)));
    if !head.task.allow_everything.task && !settled {
        row = row
            .child(way(
                "allow-everything",
                text.allow_everything,
                CallAct::AllowEverything,
            ))
            .child("·");
    }
    row.child(way("call-rules", text.rules, CallAct::Rules))
        .into_any_element()
}

/// A call as the kit asks it, with what the person wrote where their answer to it didn't go through.
fn asked_again(call: &AttentionRequest, refused: Option<&Refused>) -> KitRequest {
    KitRequest {
        unsent: refused
            .and_then(|refused| refused.note.clone())
            .map(Into::into),
        ..request_of(call)
    }
}

/// How long a call has waited, and where else it reached the person.
fn waited(call: &AttentionRequest, now: Timestamp) -> Option<SharedString> {
    waited_words(
        &call.created_at,
        call.reached.as_ref(),
        now.as_millisecond(),
    )
    .map(Into::into)
}

/// A call's answers that didn't go through: how many, and what the person wrote with the last, where they did, which its
/// card has again to send.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    pub times: usize,
    pub note: Option<String>,
}

/// The calls waiting, in order: the first permission takes focus where the person was brought here to answer it
/// (`permitting`), else only while nothing else has it. `refused` has the answers that didn't go through, by call: its
/// card starts afresh, to be answered again.
pub fn calls(
    head: &ThreadSnapshot,
    permitting: bool,
    refused: &HashMap<String, Refused>,
    by: &StuckBy,
    now: Timestamp,
    on: &OnCall,
) -> Vec<Held> {
    let mut drawn = Vec::new();
    for call in super::standing::calls_of(head) {
        if let Some(stuck) = &call.stuck {
            let refused = refused.get(&call.id).cloned().unwrap_or_default();
            drawn.push(Held::Any(stuck_card(call, stuck, refused, by, now, on)));
            continue;
        }
        if call.kind != AttentionRequestKind::Checkout {
            continue;
        }
        let Some(ask) = &call.checkout else { continue };
        let (on, id) = (on.clone(), call.id.clone());
        drawn.push(Held::any(
            CheckoutAsk::new(
                id_of("checkout", &call.id),
                CheckoutAskProps {
                    repository: ask.repository.clone().into(),
                    holdup: match ask.holdup.as_str() {
                        "branch" => CheckoutHoldup::Branch,
                        _ => CheckoutHoldup::Changes,
                    },
                    files: ask.files.iter().cloned().map(Into::into).collect(),
                    untracked: ask.untracked.as_ref().map(|untracked| CheckoutUntracked {
                        count: untracked.count as f64,
                        folders: untracked.folders.clone(),
                    }),
                    // A step a newer workspace names that this window doesn't know reads as changes.
                    midway: ask
                        .midway
                        .as_ref()
                        .filter(|midway| midway.is_known())
                        .map(|midway| midway.as_str().to_owned().into()),
                    branch: ask.branch.clone().map(Into::into),
                },
            )
            .on_answer(move |answer, window, cx| {
                on(
                    CallAct::Checkout {
                        id: id.clone(),
                        answer: answer.as_str(),
                    },
                    window,
                    cx,
                )
            }),
        ));
    }
    // Held for a usage limit with nothing asked of the person: another model can carry it on now, or it keeps waiting.
    if let Some(waits) = head
        .task
        .waits
        .as_ref()
        .filter(|_| head.attention.is_empty())
    {
        let step = match head.task.step.as_deref() {
            Some("review") => HomeEventStepResultStep::Review,
            Some("settle") => HomeEventStepResultStep::Settle,
            _ => HomeEventStepResultStep::Implement,
        };
        drawn.push(Held::Any(held_card(waits, step, by, now, on)));
    }
    let permissions: Vec<&AttentionRequest> = super::standing::calls_of(head)
        .filter(|call| call.kind == AttentionRequestKind::Permission)
        .collect();
    let focus = |round: usize| {
        if permitting && round == 0 {
            FocusOnMount::Always(true)
        } else {
            FocusOnMount::Idle("idle".to_owned())
        }
    };
    // Several are one stack, with Allow all.
    if permissions.len() > 1 {
        let round: usize = permissions
            .iter()
            .filter_map(|call| refused.get(&call.id))
            .map(|refused| refused.times)
            .sum();
        let waits: HashMap<String, SharedString> = permissions
            .iter()
            .filter_map(|call| Some((call.id.clone(), waited(call, now)?)))
            .collect();
        let holding: Vec<AttentionRequest> = permissions
            .iter()
            .filter(|call| call.held == Some(true))
            .map(|call| (*call).clone())
            .collect();
        let (ways, of) = (on.clone(), head.clone());
        let on = on.clone();
        drawn.push(Held::any(
            Permissions::new(
                id_of("permissions", &round.to_string()),
                (permissions.iter())
                    .map(|call| asked_again(call, refused.get(&call.id)))
                    .collect(),
                head.project.name.clone(),
            )
            .focus_on_mount(focus(round))
            .waited(move |request| waits.get(request.id.as_ref()).cloned())
            .held(move |request| {
                let call = holding.iter().find(|call| request.id == call.id)?;
                Some(held(call, &of, &ways))
            })
            .on_answer(move |request, answer, window, cx| {
                on(
                    CallAct::Permission {
                        id: request.id.to_string(),
                        answer: answer_of(answer),
                    },
                    window,
                    cx,
                )
            }),
        ));
        return drawn;
    }
    for call in permissions {
        let again = refused.get(&call.id);
        let round = again.map_or(0, |refused| refused.times);
        let props = PermissionProps {
            request: asked_again(call, again),
            project: head.project.name.clone().into(),
            focus_on_mount: Some(focus(round)),
            waited: waited(call, now),
            ..PermissionProps::default()
        };
        let (on_answer, id) = (on.clone(), call.id.clone());
        let mut card = Permission::new(id_of("permission", &format!("{}:{round}", call.id)), props)
            .on_answer(move |answer, window, cx| {
                on_answer(
                    CallAct::Permission {
                        id: id.clone(),
                        answer: answer_of(answer),
                    },
                    window,
                    cx,
                )
            });
        if call.held == Some(true) {
            card = card.held(held(call, head, on));
        }
        drawn.push(Held::any(card));
    }
    drawn
}
