//! What the stall watch makes of what it is told, held to the TypeScript's
//! (packages/runtime/tests/sessions/stalls/stallVectors.test.ts): each case is a story told to one watch, step by step.

mod common;

use std::sync::Arc;

use althar_agents::connection::{CompactionStatus, SessionEvent};
use althar_kit::time::span_of;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_sessions::stalls::watch::{
    GiveUp, RunningTool, StallAction, StallLimits, StallWatch, Tried,
};
use althar_rt_sessions::stalls::{Finished, carrying_on, redirecting, repeated};
use althar_rt_store::follow_ups::{
    AsideMade, CallClosed, PersonSaid, SessionEnd, TurnEnd, TurnStart,
};
use althar_rt_store::live::{CallOpened, LiveEvent, StreamKind, Streaming};

use common::place::{part, read_as, same};
use common::support::home::list;
use common::support::{Vector, vectors};

fn words(of: &Json, name: &str) -> String {
    of.text_of(name).unwrap_or_default().to_owned()
}

fn number(of: &Json, name: &str) -> i64 {
    part(of, name).unwrap_or_else(|| panic!("no {name} in {}", of.text()))
}

fn session_event(of: &Json) -> SessionEvent {
    match of.text_of("_tag").unwrap() {
        "ToolCall" => SessionEvent::ToolCall(Box::new(read_as(of))),
        "ToolCallUpdate" => SessionEvent::ToolCallUpdate(Box::new(read_as(of))),
        "AgentMessage" => SessionEvent::AgentMessage {
            text: words(of, "text"),
            message_id: None,
            answer: None,
        },
        other => panic!("{other}"),
    }
}

fn live(of: &Json) -> LiveEvent {
    let thread_id = words(of, "threadId");
    match of.text_of("_tag").unwrap() {
        "Agent" => LiveEvent::Agent {
            thread_id,
            event: Arc::new(session_event(of.get("event").unwrap())),
        },
        "Streaming" => LiveEvent::Streaming(Streaming {
            thread_id,
            item_id: words(of, "itemId"),
            sequence: number(of, "sequence"),
            kind: StreamKind::Message,
            agent_id: words(of, "agentId"),
            text: words(of, "text").into(),
        }),
        "Output" => LiveEvent::Output {
            thread_id,
            item_id: words(of, "itemId"),
            text: words(of, "text").into(),
            dropped: 0,
        },
        "SessionStarted" => LiveEvent::SessionStarted {
            thread_id,
            session_id: words(of, "sessionId"),
            agent_id: words(of, "agentId"),
            model: None,
        },
        "SessionEnded" => LiveEvent::SessionEnded(read_as::<SessionEnd>(of)),
        "TurnStarted" => LiveEvent::TurnStarted(read_as::<TurnStart>(of)),
        "TurnEnded" => LiveEvent::TurnEnded(read_as::<TurnEnd>(of)),
        "PersonSaid" => LiveEvent::PersonSaid(read_as::<PersonSaid>(of)),
        "AsideMade" => LiveEvent::AsideMade(read_as::<AsideMade>(of)),
        "AttentionClosed" => LiveEvent::AttentionClosed(read_as::<CallClosed>(of)),
        "AttentionNeeded" => LiveEvent::AttentionNeeded(CallOpened {
            thread_id,
            attention_id: words(of, "attentionId"),
            title: words(of, "title"),
            reason: words(of, "reason"),
        }),
        other => panic!("{other}"),
    }
}

fn action(of: &StallAction) -> Json {
    let thread_id = of.thread_id();
    match of {
        StallAction::CarryOn {
            quiet_for, tool, ..
        } => fields! {
            "_tag" => "CarryOn",
            "threadId" => thread_id,
            "quietFor" => *quiet_for,
            "tool" => tool.as_ref().map(|tool| fields! {
                "title" => tool.title.as_str(),
                "command" => tool.command.clone(),
            }),
        },
        StallAction::Redirect {
            repeated, times, ..
        } => fields! {
            "_tag" => "Redirect",
            "threadId" => thread_id,
            "repeated" => repeated.as_str(),
            "times" => *times as i64,
        },
        StallAction::Restart { ignored_stop, .. } => fields! {
            "_tag" => "Restart",
            "threadId" => thread_id,
            "why" => if *ignored_stop { "ignored_stop" } else { "stalled" },
        },
        StallAction::GiveUp(GiveUp {
            why, detail, tried, ..
        }) => fields! {
            "_tag" => "GiveUp",
            "threadId" => thread_id,
            "why" => why.as_str(),
            "detail" => detail.clone(),
            "tried" => tried.iter().map(|tried: &Tried| tried.as_str()).collect::<Vec<_>>(),
        },
    }
}

fn limits(of: &Json) -> StallLimits {
    StallLimits {
        quiet: number(of, "quiet"),
        quiet_in_tool: number(of, "quietInTool"),
        cancel_grace: number(of, "cancelGrace"),
        asleep_after: number(of, "asleepAfter"),
        work: number(of, "work"),
        turns: part(of, "turns").unwrap(),
        busy_share: part(of, "busyShare").unwrap(),
    }
}

/// What the watch says to do about a step of the story.
fn told(watch: &mut StallWatch, step: &Json) -> Json {
    if let Some(event) = step.get("hears") {
        let said = watch.observe(&live(event), number(step, "at"));
        return Json::List(said.iter().map(action).collect());
    }
    if let Some(thread) = step.text_of("fresh") {
        watch.fresh(thread, number(step, "at"));
        return Json::List(Vec::new());
    }
    let mut said = Vec::new();
    let mut now = number(step, "from");
    while now <= number(step, "to") {
        let used = step.get("used").map(|used| {
            let of = |name| part::<f64>(used, name).unwrap();
            (of("base") + (now as f64 - of("from")) * of("per")).floor() as u64
        });
        for one in watch.look(now, |_| used) {
            said.push(fields! { "now" => now, "action" => action(&one) });
        }
        now += 30;
    }
    Json::List(said)
}

fn finished(of: &Json) -> Finished {
    Finished {
        key: words(of, "key"),
        shown: words(of, "shown"),
        failed: part(of, "failed").unwrap(),
        output: words(of, "output"),
    }
}

#[test]
fn a_stall_is_what_the_typescript_makes_of_it() {
    for Vector {
        name,
        input,
        output,
    } in vectors("stalls.json")
    {
        let mine = if let Some(steps) = input.get("steps") {
            let mut watch = StallWatch::new(limits(input.get("limits").unwrap()));
            let said: Vec<Json> = (list(Some(steps)).iter())
                .map(|step| told(&mut watch, step))
                .collect();
            fields! {
                "said" => said,
                "turning" => watch.turning(),
                "size" => watch.size() as i64,
            }
        } else if let Some(calls) = input.get("finished") {
            let calls: Vec<Finished> = list(Some(calls)).iter().map(finished).collect();
            let found = repeated(&calls).map(|found| {
                fields! { "shown" => found.shown, "times" => found.times as i64 }
            });
            fields! { "repeated" => found }
        } else if let Some(carry_on) = input.get("carryOn") {
            let tool = (carry_on.get("tool"))
                .filter(|tool| **tool != Json::Null)
                .map(|tool| RunningTool {
                    title: words(tool, "title"),
                    command: tool.text_of("command").map(str::to_owned),
                });
            fields! { "said" => carrying_on(number(carry_on, "quietFor"), tool.as_ref()) }
        } else if let Some(redirect) = input.get("redirect") {
            let times = number(redirect, "times") as usize;
            fields! { "said" => redirecting(&words(redirect, "repeated"), times) }
        } else {
            fields! { "said" => span_of(number(&input, "span")) }
        };
        same(&name, &mine, &output);
    }
}

#[test]
fn what_an_agent_says_that_is_no_tools_news_is_life_alone() {
    let mut watch = StallWatch::new(StallLimits {
        quiet: 100,
        quiet_in_tool: 100,
        cancel_grace: 10,
        asleep_after: 1_000,
        work: i64::MAX,
        turns: 1,
        busy_share: 0.05,
    });
    let compacting = LiveEvent::Agent {
        thread_id: "t1".to_owned(),
        event: Arc::new(SessionEvent::Compaction {
            compaction_id: "c".to_owned(),
            status: CompactionStatus::InProgress,
            summary: None,
            error: None,
        }),
    };
    let turn = LiveEvent::TurnStarted(TurnStart {
        thread_id: "t1".to_owned(),
        turn_id: "u1".to_owned(),
        by_person: None,
        persons_word: None,
    });
    assert_eq!(watch.observe(&turn, 0), None);
    assert_eq!(watch.observe(&compacting, 90), None);
    assert!(watch.look(150, |_| None).is_empty());
    assert_eq!(watch.look(190, |_| None).len(), 1);
}
