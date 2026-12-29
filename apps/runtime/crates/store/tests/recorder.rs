//! An agent's events as its thread's items, held to what the TypeScript makes of the same
//! (packages/runtime/tests/store/threads/recorderVectors.test.ts): after each step what a watching client is shown and how
//! much was written, then what the store holds.
#![cfg(unix)]

mod support;

use std::time::Duration;

use althar_agents::connection::{CompactionStatus, SessionEvent, ToolCall, ToolCallUpdate};
use althar_agents::failures::{Classified, Failure, Severity};
use althar_record::json::Json;
use althar_rt_store::acts::ActError;
use althar_rt_store::items::recorder::{
    BetweenTurns, ContextTrail, Place, QUIET, Recorder, TOOL_GATHER, Writes,
};
use althar_rt_store::items::{AltharCall, At, keep_althar_call};
use althar_rt_store::tools::moves::tool_call_moves;
use serde::de::DeserializeOwned;
use serde_json::Value;

use support::home::{Home, PROJECT, SESSION, THREAD, list, text};
use support::{Vector, vectors};

fn of<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}

/// A field as it is, or none.
fn maybe<T: DeserializeOwned>(event: &Value, name: &str) -> Option<T> {
    event.get(name).map(of)
}

/// An event as the vector says it.
fn event_of(event: &Json) -> SessionEvent {
    let event: Value = serde_json::from_str(&event.text()).unwrap();
    let said = |name: &str| of::<String>(&event[name]);
    match said("_tag").as_str() {
        "AgentMessage" => SessionEvent::AgentMessage {
            text: said("text"),
            message_id: maybe(&event, "messageId"),
            answer: maybe(&event, "answer"),
        },
        "AgentThought" => SessionEvent::AgentThought { text: said("text") },
        "AgentContent" => SessionEvent::AgentContent {
            content: of(&event["content"]),
            message_id: maybe(&event, "messageId"),
        },
        "ToolCall" => SessionEvent::ToolCall(Box::new(of::<ToolCall>(&event))),
        "ToolCallUpdate" => SessionEvent::ToolCallUpdate(Box::new(of::<ToolCallUpdate>(&event))),
        "SkillsSeen" => SessionEvent::SkillsSeen {
            skills: of(&event["skills"]),
        },
        "CommandsSeen" => SessionEvent::CommandsSeen {
            commands: of(&event["commands"]),
            skills: maybe(&event, "skills"),
        },
        "Compaction" => SessionEvent::Compaction {
            compaction_id: said("compactionId"),
            status: of(&event["status"]),
            summary: maybe(&event, "summary"),
            error: maybe(&event, "error"),
        },
        "CompactionSummary" => SessionEvent::CompactionSummary {
            compaction_id: said("compactionId"),
            text: said("text"),
        },
        "Plan" => SessionEvent::Plan {
            entries: of(&event["entries"]),
        },
        "ContextUsage" => SessionEvent::ContextUsage {
            used: of(&event["used"]),
            size: of(&event["size"]),
            cost: None,
            plan_windows: None,
        },
        "ModeChanged" => SessionEvent::ModeChanged {
            mode_id: said("modeId"),
            by_agent: of(&event["byAgent"]),
        },
        "Notice" => SessionEvent::Notice {
            severity: said("severity"),
            title: said("title"),
            description: maybe(&event, "description"),
            server: event
                .get("server")
                .map(|server| althar_agents::connection::ServerNotice {
                    name: of(&server["name"]),
                    status: of(&server["status"]),
                    keeper: "claude",
                }),
        },
        "AgentFailure" => {
            assert_eq!(event["severity"], "error");
            assert_eq!(event["classified"]["failure"], "usage_limit");
            SessionEvent::AgentFailure {
                severity: Severity::Error,
                classified: Classified {
                    failure: Failure::UsageLimit,
                    message: of(&event["classified"]["message"]),
                    resets_at: None,
                },
                connection_lost: None,
            }
        }
        "BackgroundStarted" => SessionEvent::BackgroundStarted {
            id: said("id"),
            name: said("name"),
            tool_call_id: maybe(&event, "toolCallId"),
            output_path: None,
        },
        "Resumed" => SessionEvent::Resumed {
            reason: said("reason"),
        },
        "TurnEnded" => SessionEvent::TurnEnded {
            stop_reason: said("stopReason"),
            usage: None,
            failure: None,
            stopped_itself: None,
        },
        other => panic!("{other} isn't read here"),
    }
}

/// The recorders `who` says, and what comes between turns where one of them records that.
fn recorders(home: &Home, who: &Json) -> Vec<(Recorder, Option<BetweenTurns>)> {
    let trail = ContextTrail::default();
    let one = |who: &Json| {
        let owned = |name| who.text_of(name).map(str::to_owned);
        let place = Place {
            at: At {
                project_id: PROJECT.to_owned(),
                thread_id: THREAD.to_owned(),
                session_id: owned("session").or(Some(SESSION.to_owned())),
                delivery_id: None,
            },
            folders: vec![home.folder.to_string_lossy().into_owned()],
            sandboxed: who.get("sandboxed").is_some(),
            lead: owned("lead"),
            lead_id: owned("leadId"),
        };
        let writes = Writes {
            ledger: home.ledger.clone(),
            artifacts: home.artifacts.clone(),
            background: home.background.clone(),
            scope: home.scope.clone(),
            gather: TOOL_GATHER,
        };
        let items = Recorder::new(place, writes, trail.clone());
        let between = who.get("between").is_some();
        let between = between.then(|| BetweenTurns::new(items.clone(), QUIET));
        (items, between)
    };
    list(Some(who)).iter().map(one).collect()
}

async fn step(home: &Home, who: &[(Recorder, Option<BetweenTurns>)], step: &Json) -> usize {
    let to = match step.get("to") {
        Some(Json::Number(to)) => *to as usize,
        _ => 0,
    };
    let (items, between) = &who[to];
    let Some((what, value)) = step
        .fields()
        .and_then(|fields| fields.iter().find(|(name, _)| name != "to"))
    else {
        panic!("a step says nothing")
    };
    match what.as_str() {
        "event" => match between {
            Some(between) => between.record(&event_of(value)).await.unwrap(),
            None => items.record(&event_of(value)).await.unwrap(),
        },
        "advance" => {
            let Json::Number(millis) = value else {
                panic!("no time")
            };
            home.background.settled().await;
            home.clock
                .advance(Duration::from_millis(*millis as u64))
                .await;
            home.background.settled().await;
        }
        "do" => match text(value) {
            "flush" => items.flush().await.unwrap(),
            "end" => items.end().await.unwrap(),
            _ => between.as_ref().unwrap().close().await,
        },
        "settle" => {
            let status = match text(value) {
                "completed" => CompactionStatus::Completed,
                _ => CompactionStatus::Cancelled,
            };
            items.settle_compaction(status).await.unwrap();
        }
        "describe" => items.describe_compaction(text(value)).await.unwrap(),
        "althar" => {
            let call = value.clone();
            let kept = home.ledger.write::<_, ActError>(None, move |writing| {
                let call = AltharCall {
                    tool: call.text_of("tool").unwrap(),
                    input: call.get("input").unwrap(),
                    error: call.text_of("error"),
                };
                keep_althar_call(writing, PROJECT, THREAD, SESSION, call)
            });
            kept.await.unwrap();
        }
        "sql" => home.beside.execute_batch(text(value)).unwrap(),
        other => panic!("{other} isn't done here"),
    }
    to
}

/// What a client watching a recorder is shown now, and how much was written so far.
fn shown(home: &Home, items: &Recorder, moves_before: u64) -> Json {
    let length = |text: &str| Json::from(text.encode_utf16().count() as i64);
    let Json::List(changes) = home.read("SELECT count(*) FROM change_log") else {
        panic!("no count")
    };
    let changes = list(changes.first()).first().unwrap().clone();
    let current = items.current().map(|open| {
        let kind = Json::from(open.kind.as_str());
        Json::List(vec![kind, Json::from(open.sequence), length(&open.text)])
    });
    let outputs = items.outputs_so_far().into_iter().map(|output| {
        let start: String = output.text.chars().take(40).collect();
        let dropped = Json::from(output.dropped as i64);
        Json::List(vec![length(&output.text), Json::from(start), dropped])
    });
    let compaction = items.compaction().map(|status| {
        let word = serde_json::to_value(status).unwrap();
        Json::from(word)
    });
    Json::List(vec![
        changes,
        Json::from((tool_call_moves(THREAD) - moves_before) as i64),
        current.unwrap_or(Json::Null),
        Json::List(outputs.collect()),
        compaction.unwrap_or(Json::Null),
    ])
}

async fn case(vector: Vector) {
    let Vector {
        name,
        input,
        output,
    } = vector;
    let home = Home::of(&input);
    let who = recorders(&home, input.get("who").unwrap());
    let moves_before = tool_call_moves(THREAD);
    let steps = home.placed(input.get("steps").unwrap());
    let mut after = Vec::new();
    for one in list(Some(&steps)) {
        let to = step(&home, &who, one).await;
        after.push(shown(&home, &who[to].0, moves_before));
    }
    let mut left = vec![("after".to_owned(), Json::List(after))];
    left.extend(home.rows(input.get("reads").unwrap()));
    home.scope.close().await;
    let made = home.said(&Json::Fields(left));
    for (part, theirs) in output.fields().unwrap() {
        let ours = made.get(part).unwrap();
        for (at, (theirs, ours)) in list(Some(theirs)).iter().zip(list(Some(ours))).enumerate() {
            assert_eq!(ours.text(), theirs.text(), "{name}: {part} {at}");
        }
        assert_eq!(ours.text(), theirs.text(), "{name}: {part}");
    }
}

/// One after another: how often a thread's calls moved is counted for the whole process.
#[tokio::test]
async fn an_agents_events_become_the_items_the_typescript_makes() {
    for vector in vectors("recorder.json") {
        case(vector).await;
    }
}
