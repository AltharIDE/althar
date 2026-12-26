//! The cards of a step that needs the person, and of one a usage limit stopped or holds (the renderer's
//! `features/task/calls/StuckCall.tsx`, `LimitCall.tsx`), over the ways on `stuck.rs` finds. A card shows its answer from
//! the press, and starts afresh, by its round, where the answer didn't go through.

use std::rc::Rc;

use althar_contract::{
    AgentModels, AgentStatus, AttentionRequest, HeldForLimit, HomeEventStepResultStep as Step,
    LimitCall, StuckStep, StuckStepTriedItem, StuckStepWhy as Why,
};
use althar_kit::primitives::Code;
use althar_kit_thread::rate_limit::{RateLimit, RateLimitOption};
use althar_kit_thread::stuck::{Retried, Stuck, StuckAttempt, StuckHandOn, StuckWay, StuckWords};
use althar_words::{Part, words};
use gpui_kit::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::calls_view::{CallAct, OnCall, Refused, Take};
use super::stuck::{
    Fix, HandOn, LimitOption, Way, Ways, handed_to, held_limit, limit_options, limited_of, said_of,
    step_word, ways_for,
};
use crate::shared::models::model_names::ModelNames;
use crate::shared::thread::kit;
use crate::shared::thread::view::{id_of, says_more};
use crate::shared::words::clock;

/// What the cards name and offer by.
pub struct StuckBy {
    pub agents: Vec<AgentStatus>,
    pub known: Rc<Vec<AgentModels>>,
    /// The agents the person turned off, none of which is offered a sign-in.
    pub off: std::collections::BTreeSet<String>,
    pub names: Rc<ModelNames>,
    pub pins: Option<Vec<String>>,
    /// The worker its lead runs on, by its id and name.
    pub worker: Option<(String, String)>,
    /// The computer the agents run on, by the window's name for it.
    pub place: String,
    /// The local causes asked of the coordinator here, before the workspace says so.
    pub asked: Vec<String>,
}

impl StuckBy {
    /// The worker a step ran on: a lead runs on its worker; a review and the pull request, always on the workspace.
    fn worker_of(&self, stuck: &StuckStep) -> Option<&(String, String)> {
        self.worker
            .as_ref()
            .filter(|_| !matches!(stuck.step, Step::Review | Step::Publish))
    }

    /// An agent by its name; its id where it isn't told, and nothing where the step has none.
    fn agent_name(&self, id: Option<&str>) -> String {
        let Some(id) = id else { return String::new() };
        self.agents
            .iter()
            .find(|agent| agent.id == id)
            .map_or_else(|| id.to_owned(), |agent| agent.name.clone())
    }
}

fn kit_way(way: Way) -> StuckWay {
    match way {
        Way::Tell => StuckWay::Tell,
        Way::Retry => StuckWay::Retry,
        Way::Again => StuckWay::Again,
        Way::Abandon => StuckWay::Abandon,
    }
}

/// Answers the step `id` with `answer`.
fn answering(id: &str, answer: Value) -> CallAct {
    CallAct::Stuck {
        id: id.to_owned(),
        answer,
    }
}

/// What went wrong, with the path in a local cause as code.
fn what_of(stuck: &StuckStep, agent: &str, by: &StuckBy, now: Timestamp) -> AnyElement {
    let text = &words().app.task.stuck;
    if stuck.why == Why::LocalCause {
        let detail = stuck.detail.clone().unwrap_or_default();
        let mut row = div().flex().flex_wrap();
        for part in text.local(agent, ()) {
            match part {
                Part::Words(words) => row = row.child(SharedString::from(words.into_owned())),
                Part::Item(()) => {
                    for (at, piece) in detail.split('`').enumerate() {
                        row = if at % 2 == 1 {
                            row.child(Code::new().child(piece.to_owned()))
                        } else {
                            row.child(piece.to_owned())
                        };
                    }
                }
            }
        }
        return row.into_any_element();
    }
    // A provider within the agent refused it: said by its name and the model's.
    let said = match (&stuck.provider, &stuck.model) {
        (Some(provider), Some(model)) if stuck.why == Why::SignedOut => text.refused(
            &by.names
                .provider(stuck.agent_id.as_deref(), Some(model), provider),
            &by.names
                .model(stuck.agent_id.as_deref(), Some(model), None)
                .name,
        ),
        _ => {
            let resets = stuck
                .limit
                .as_ref()
                .and_then(|limit| limit.resets_at.as_deref())
                .map(|at| clock(at, now));
            let place = by.worker_of(stuck).map_or(&by.place, |(_, name)| name);
            text.what(&said_of(stuck), agent, place, resets.as_deref())
        }
    };
    SharedString::from(said).into_any_element()
}

/// What Althar tried before it asked.
fn tried_of(stuck: &StuckStep, agent: &str) -> Vec<StuckAttempt> {
    let text = &words().app.task.stuck;
    let tried = text.tried(agent);
    let attempt = |id: &str, what: &str, result: &str| StuckAttempt {
        id: id.to_owned().into(),
        what: what.to_owned().into(),
        result: result.to_owned().into(),
    };
    let one = |item: &StuckStepTriedItem| {
        let (what, result) = match item {
            StuckStepTriedItem::CarriedOn => (&tried.carried_on.what, &tried.carried_on.result),
            StuckStepTriedItem::Restarted => (&tried.restarted.what, &tried.restarted.result),
            StuckStepTriedItem::Redirected => (&tried.redirected.what, &tried.redirected.result),
            StuckStepTriedItem::HandedOn => (&tried.handed_on.what, &tried.handed_on.result),
        };
        attempt(item.as_str(), what, result)
    };
    let before = stuck.tried.as_deref().unwrap_or_default();
    match stuck.why {
        // Handed on by Althar after the first agent missed too, so the card's agent is the second.
        Why::NoReport => std::iter::once(attempt(
            "reminded",
            text.reminded.what,
            text.reminded.result,
        ))
        .chain(
            before
                .iter()
                .filter(|item| **item == StuckStepTriedItem::HandedOn)
                .map(one),
        )
        .collect(),
        Why::Transient => vec![attempt("waited", text.waited.what, text.waited.result)],
        _ => before.iter().map(one).collect(),
    }
}

/// The words of the ways on, where they aren't the kit's own.
fn words_of(stuck: &StuckStep, agent: &str) -> StuckWords {
    let text = &words().app.task.stuck;
    let own = |again: String, trying: String| StuckWords {
        again: Some(again.into()),
        trying_again: Some(trying.into()),
        ..StuckWords::default()
    };
    if stuck.step == Step::Publish {
        let mut own = StuckWords {
            abandon: Some(text.publish.abandon.into()),
            abandoned: Some(text.publish.abandoned.into()),
            ..StuckWords::default()
        };
        if stuck.queued == Some(true) {
            own.again = Some(text.out_of_queue.again.into());
            own.trying_again = Some(text.out_of_queue.trying_again.into());
        }
        return own;
    }
    // What it says of the person's answer has no place of its own in the kit's card but the way's name.
    if stuck.why == Why::WaitingOnPerson {
        return StuckWords {
            kicker: Some(text.waiting.kicker.into()),
            tell: Some(text.waiting.tell.into()),
            tell_placeholder: Some(text.waiting.tell_placeholder.into()),
            send: Some(text.waiting.send.into()),
            ..StuckWords::default()
        };
    }
    if stuck.step == Step::Review {
        let review = &text.review;
        let last = stuck.why == Why::RoundLimit;
        return StuckWords {
            again: Some(review.again.into()),
            trying_again: Some(review.trying_again.into()),
            retry: Some(review.retry.into()),
            retry_label: Some(review.retry_label.into()),
            retried: Some(Retried(|agent| {
                words().app.task.stuck.review.retried(agent)
            })),
            abandon: Some(if last { review.accept } else { review.skip }.into()),
            abandoned: Some(
                if last {
                    review.accepted
                } else {
                    review.skipped
                }
                .into(),
            ),
            ..StuckWords::default()
        };
    }
    match stuck.why {
        Why::UsageLimit => own(text.out.again(agent), text.out.trying_again(agent)),
        Why::SessionEnded => own(
            text.again.session_ended.again(agent),
            text.again.session_ended.trying_again(agent),
        ),
        Why::OverBudget => own(
            text.again.over_budget.again(agent),
            text.again.over_budget.trying_again(agent),
        ),
        Why::Restarted => own(
            text.again.restarted.again(agent),
            text.again.restarted.trying_again(agent),
        ),
        _ => StuckWords::default(),
    }
}

/// What puts it right elsewhere, and its words.
fn fix_of(
    call: &AttentionRequest,
    stuck: &StuckStep,
    ways: &Ways,
    by: &StuckBy,
) -> Option<(String, CallAct)> {
    let text = &words().app.task.stuck;
    let settings = |section: &'static str| CallAct::Settings(section);
    // On a worker, what stops it is put right on that computer.
    let on_the_computer = matches!(
        stuck.why,
        Why::FailedToStart | Why::SignedOut | Why::SignInEnded | Why::NotInstalled
    );
    if let Some((id, name)) = by.worker_of(stuck).filter(|_| on_the_computer) {
        return Some((text.fix.worker(name), CallAct::Computer(id.clone())));
    }
    match ways.fix? {
        Fix::SignIn => (stuck.agent_id.as_ref())
            .filter(|agent| !by.off.contains(*agent))
            .map(|agent| {
                let label = match (&stuck.provider, &stuck.model) {
                    (Some(provider), Some(model)) if stuck.why == Why::SignedOut => text
                        .fix
                        .provider(&by.names.provider(Some(agent), Some(model), provider)),
                    _ => text.fix.sign_in.to_owned(),
                };
                (label, CallAct::SignIn(agent.clone()))
            }),
        Fix::Install => stuck
            .agent_id
            .as_ref()
            .map(|agent| (text.fix.install.to_owned(), CallAct::Install(agent.clone()))),
        Fix::Connect => Some((text.fix.connect.to_owned(), settings("code-hosts"))),
        Fix::Hosts => Some((text.fix.hosts.to_owned(), settings("code-hosts"))),
        Fix::Coordinator => (!asked_of(call, stuck, by)).then(|| {
            (
                text.coordinator.fix.to_owned(),
                CallAct::FixWithCoordinator(call.id.clone()),
            )
        }),
    }
}

/// Whether its coordinator was asked to fix what stops it, from the press on.
fn asked_of(call: &AttentionRequest, stuck: &StuckStep, by: &StuckBy) -> bool {
    by.asked.contains(&call.id)
        || stuck
            .cause
            .as_ref()
            .is_some_and(|cause| cause.asked_at.is_some())
}

fn kit_options(options: &[LimitOption]) -> Vec<RateLimitOption> {
    options
        .iter()
        .map(|option| RateLimitOption {
            id: Some(option.id.clone().into()),
            model: kit::model(&option.model),
            note: option.note.clone().into(),
            busy: option.back.is_some(),
        })
        .collect()
}

/// A stuck step's card, afresh after each answer that didn't go through.
pub fn stuck_card(
    call: &AttentionRequest,
    stuck: &StuckStep,
    refused: Refused,
    by: &StuckBy,
    now: Timestamp,
    on: &OnCall,
) -> AnyElement {
    let round = refused.times;
    let text = &words().app.task.stuck;
    // A usage limit that says who could take over asks with them; one raised before it did asks as any stuck step.
    if let (Why::UsageLimit, Some(limit)) = (stuck.why, &stuck.limit) {
        return limit_card(call, stuck, limit, round, by, now, on);
    }
    let named = by.agent_name(stuck.agent_id.as_deref());
    let agent = if named.is_empty() {
        text.the_agent.to_owned()
    } else {
        named
    };
    let ways = ways_for(stuck);
    let act = |answer: Value| {
        let (on, act) = (on.clone(), answering(&call.id, answer));
        move |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| on(act.clone(), window, cx)
    };
    let publish = stuck.step == Step::Publish;
    let what = if publish && stuck.why != Why::NotConnected {
        SharedString::from(text.publishing(&said_of(stuck))).into_any_element()
    } else {
        what_of(stuck, &agent, by, now)
    };
    let id = id_of("stuck", &format!("{}:{round}", call.id));
    let mut card = Stuck::new(id, step_word(stuck.step), what)
        .primary(kit_way(ways.primary))
        .text(words_of(stuck, &agent));
    // The agent's own words under it, where they say more than the headline; or that the coordinator has it.
    if stuck.why == Why::SignedOut {
        if let Some(said) = says_more(Some("signed_out"), stuck.detail.as_deref(), "") {
            card = card.said(said.to_owned());
        }
    } else if stuck.why == Why::LocalCause && asked_of(call, stuck, by) {
        card = card.said(text.coordinator.asked);
    }
    if !publish {
        card = card.tried(tried_of(stuck, &agent));
        if stuck.why == Why::Transient {
            card = card.tries(3.);
        }
    }
    if ways.offers(Way::Retry)
        && let Some(hand_on) = HandOn::of(stuck, &by.known, &by.agents, by.pins.clone())
    {
        let (on, call, step) = (on.clone(), call.id.clone(), stuck.clone());
        let (models, count) = (
            hand_on.models.iter().map(kit::model).collect(),
            hand_on.count,
        );
        let (browses, without) = (on.clone(), hand_on.without.clone());
        card = card.hand_on(StuckHandOn {
            models,
            on_hand_on: Rc::new(move |model, window, cx| {
                on(
                    CallAct::Stuck {
                        id: call.clone(),
                        answer: hand_on.answer(&model.id, &step),
                    },
                    window,
                    cx,
                )
            }),
            on_browse: Some(Rc::new(move |take, window, cx| {
                let (without, take) = (without.clone(), Take(take));
                browses(CallAct::Browse { without, take }, window, cx)
            })),
            count: Some(count as f64),
        });
    }
    if ways.offers(Way::Tell) {
        let (on, id) = (on.clone(), call.id.clone());
        card = (card.unsent(refused.note.map(Into::into))).memory(format!("stuck:{}", call.id));
        card = card.on_tell(move |note, window, cx| {
            on(
                CallAct::Stuck {
                    id: id.clone(),
                    answer: json!({ "kind": "tell", "note": note.to_string() }),
                },
                window,
                cx,
            )
        });
    }
    let again = if publish {
        Some("althar")
    } else {
        stuck.agent_id.as_deref()
    };
    if let Some(agent) = again.filter(|_| ways.offers(Way::Again)) {
        card = card.on_again(act(json!({ "kind": "retry", "agentId": agent })));
    }
    if ways.offers(Way::Abandon) {
        card = card.on_abandon(act(json!({ "kind": "abandon" })));
    }
    let (reports, step) = (on.clone(), step_word(stuck.step).to_owned());
    card = card.on_report(move |window, cx| reports(CallAct::Report(step.clone()), window, cx));
    if let Some((label, fix)) = fix_of(call, stuck, &ways, by) {
        let on = on.clone();
        card = card.fix(label, move |window, cx| on(fix.clone(), window, cx));
    }
    card.into_any_element()
}

/// A step a usage limit stopped, where the project asks or the agent didn't say when it resets (ADR-013).
fn limit_card(
    call: &AttentionRequest,
    stuck: &StuckStep,
    limit: &LimitCall,
    round: usize,
    by: &StuckBy,
    now: Timestamp,
    on: &OnCall,
) -> AnyElement {
    let text = &words().app.task.limit;
    let resets = limit.resets_at.as_deref().map(|at| clock(at, now));
    let runtime = limited(by, stuck.agent_id.as_deref(), limit);
    let options = limit_options(&limit.choices, &by.agents, &by.names, now);
    let act = |answer: Value| {
        let (on, act) = (on.clone(), answering(&call.id, answer));
        move |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| on(act.clone(), window, cx)
    };
    let id = id_of("limit", &format!("{}:{round}", call.id));
    let mut card = RateLimit::new(id, runtime.clone(), resets.clone().map(Into::into))
        .step(step_word(stuck.step))
        .what(text.what(
            &runtime,
            resets.as_deref(),
            limit.left.map(|left| left.get()),
        ))
        .options(kit_options(&options));
    let (swap, id) = (on.clone(), call.id.clone());
    card = card.on_swap(move |picked, window, cx| {
        if let Some(option) = options.iter().find(|option| option.id == *picked) {
            swap(
                CallAct::Stuck {
                    id: id.clone(),
                    answer: handed_to(&option.choice),
                },
                window,
                cx,
            )
        }
    });
    if resets.is_some() {
        card = card.on_wait(act(json!({ "kind": "wait" })));
    } else if let Some(agent) = &stuck.agent_id {
        card = card.on_again(act(json!({ "kind": "retry", "agentId": agent })));
    }
    // A review can be gone on without, as any stuck review can.
    if stuck.step == Step::Review {
        card = card.on_skip(act(json!({ "kind": "abandon" })));
    }
    card.into_any_element()
}

/// Whose limit it is.
fn limited(by: &StuckBy, agent_id: Option<&str>, limit: &LimitCall) -> String {
    let named = by.agent_name(agent_id);
    let named = if named.is_empty() {
        words().app.task.limit.the_agent
    } else {
        named.as_str()
    };
    limited_of(&by.agents, named, limit.account_id.as_deref())
}

/// What a step held is known by, among the calls answered.
pub fn held_as(waits: &HeldForLimit) -> String {
    format!("{}:{}", waits.agent_id, waits.until)
}

/// A step held for a usage limit, waiting for the reset on its own: the models that could carry it on now, keeping it
/// waiting, and, for a review, skipping it.
pub fn held_card(
    waits: &HeldForLimit,
    step: Step,
    round: usize,
    by: &StuckBy,
    now: Timestamp,
    on: &OnCall,
) -> AnyElement {
    let limit = held_limit(waits, &by.agents);
    let at = clock(&waits.until, now);
    let runtime = limited(by, Some(&waits.agent_id), &limit);
    let options = limit_options(&limit.choices, &by.agents, &by.names, now);
    let id = id_of("held", &format!("{}:{round}", held_as(waits)));
    let swap = on.clone();
    let shown = kit_options(&options);
    let card = RateLimit::new(id, runtime.clone(), Some(at.clone().into()))
        .held(true)
        .step(step_word(step))
        .what(
            words()
                .app
                .task
                .limit
                .held(&runtime, &at, waits.left.map(|left| left.get())),
        )
        .options(shown)
        .on_swap(move |picked, window, cx| {
            if let Some(option) = options.iter().find(|option| option.id == *picked) {
                swap(CallAct::HandOverHeld(option.choice.clone()), window, cx)
            }
        })
        // It waits already: keeping it so only folds the card.
        .on_wait(|_, _| {});
    if step != Step::Review {
        return card.into_any_element();
    }
    let on = on.clone();
    card.on_skip(move |window, cx| on(CallAct::SkipReview, window, cx))
        .into_any_element()
}
