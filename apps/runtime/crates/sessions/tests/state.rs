//! What a running session keeps and works out with no agent asked, held to the TypeScript's
//! (packages/runtime/tests/sessions/stateVectors.test.ts), and turning an agent off, over what it reaches.

mod common;

use std::sync::Mutex;
use std::time::Duration;

use althar_agents::connection::{CompactionStatus, ConfigOption, OptionKind, SessionEvent};
use althar_agents::failures::{
    AgentError, AgentExited, AgentRequestFailed, AgentStartFailed, Failure, OptionUnavailable,
    TurnInProgress,
};
use althar_agents::registry::{Modes, Options};
use althar_kit::time::TimeTold;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_sessions::briefs::compact::ContextUsed;
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::state::context::{
    ContextKept, LastUse, Occupied, can_compact_while_idle, idle_long_enough,
};
use althar_rt_sessions::state::options::{error_class_of, held_for, option_value};
use althar_rt_sessions::state::thread::ThreadContext;
use althar_rt_sessions::turning_off::{AgentSwitch, turn_agent_off};
use althar_rt_sessions::turns::thread_moves::{HeldForMove, MovedLead, Moves};
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, ready};

use common::place::{json, part, read_as, same};
use common::support::home::{list, text};
use common::support::{Vector, vectors};
use common::threads::thread;

fn event(of: &Json) -> SessionEvent {
    match of.text_of("_tag").unwrap() {
        "ContextUsage" => SessionEvent::ContextUsage {
            used: part(of, "used").unwrap(),
            size: part(of, "size").unwrap(),
            cost: None,
            plan_windows: None,
        },
        "Compaction" => SessionEvent::Compaction {
            compaction_id: "c1".to_owned(),
            status: part::<CompactionStatus>(of, "status").unwrap(),
            summary: None,
            error: None,
        },
        "CommandsSeen" => SessionEvent::CommandsSeen {
            commands: part(of, "commands").unwrap(),
            skills: None,
        },
        _ => SessionEvent::AgentThought {
            text: "Done.".to_owned(),
        },
    }
}

/// What a session was told of, before anything is heard.
fn told() -> ContextKept {
    let mut kept = ContextKept::default();
    kept.time_told = Some(TimeTold {
        at: 1,
        zone: "UTC".to_owned(),
    });
    kept.instructions_told = Some(Some("Be brief.".to_owned()));
    kept
}

fn heard(input: &Json) -> Json {
    let thread = thread(input.get("thread").unwrap());
    let mut kept = told();
    kept.compact_attempted = part(input, "compactAttempted").unwrap();
    let said: Vec<Json> = (list(input.get("events")).iter())
        .map(|of| {
            kept.heard(&thread, &event(of));
            let used = |context: ContextUsed| {
                fields! { "used" => context.used as i64, "size" => context.size as i64 }
            };
            fields! {
                "context" => kept.used.map(used),
                "commands" => kept.commands.as_ref().map(json),
                "compactAttempted" => kept.compact_attempted,
                "nativeCompacting" => kept.native_compacting,
                "owes" => kept.owes_records().is_some(),
                "told" => kept.time_told.is_some() && kept.instructions_told.is_some(),
                "canCompact" => can_compact_while_idle(&thread, &kept, true, Occupied::default()),
            }
        })
        .collect();
    fields! { "said" => said }
}

fn lead() -> ThreadContext {
    thread(&fields! { "role" => "task" })
}

fn full() -> ContextKept {
    let mut kept = ContextKept::default();
    kept.used = Some(ContextUsed {
        used: 900,
        size: 1_000,
    });
    kept
}

fn rests(with: &str) -> Json {
    let (mut kept, mut occupied, mut compacts) = (full(), Occupied::default(), true);
    match with {
        "nothing else" => {}
        "stopping" => occupied.stopping = true,
        "a brief to tell" => occupied.briefed_next = true,
        "another lead next" | "its lead being set" => occupied.changing_lead = true,
        "moved" => occupied.moved = true,
        "being handed over" => occupied.handing_over = true,
        "held" => occupied.held = true,
        "a call open" => occupied.calls_open = true,
        "asked already" => kept.compact_attempted = true,
        "compacting itself" => kept.native_compacting = true,
        "an agent that has no such command" => compacts = false,
        "with room" => {
            kept.used = Some(ContextUsed {
                used: 1,
                size: 1_000,
            });
        }
        "its context not said" => kept.used = None,
        other => panic!("{other}"),
    }
    fields! { "can" => can_compact_while_idle(&lead(), &kept, compacts, occupied) }
}

fn idle(input: &Json) -> Json {
    let last = input.get("idle").unwrap();
    let last = LastUse {
        opened_at: part(last, "openedAt").unwrap(),
        turn_ended_at: read_as(last.get("turnEndedAt").unwrap()),
        worked_at: read_as(last.get("workedAt").unwrap()),
        touched_at: part(last, "idleTouchedAt").unwrap(),
    };
    let idle_for = Duration::from_millis(part(input, "idleFor").unwrap());
    fields! { "due" => idle_long_enough(last, part(input, "now").unwrap(), idle_for) }
}

fn held(input: &Json) -> Json {
    let of = input.get("held").unwrap();
    let modes: Modes = part(of, "modes").unwrap();
    let options: Options = part(of, "options").unwrap();
    fields! { "held" => json(&held_for(&modes, &options, part(input, "reads").unwrap())) }
}

fn option(id: &Json) -> Json {
    use althar_agents::connection::OptionValue::{Switch, Text};
    let option = |id: &str, kind, current_value| ConfigOption {
        id: id.to_owned(),
        name: id.to_owned(),
        category: None,
        kind,
        current_value,
        values: Vec::new(),
        choices: Vec::new(),
    };
    let options = [
        option("model", OptionKind::Select, Text("large".to_owned())),
        option("fast", OptionKind::Boolean, Switch(true)),
    ];
    let id = (*id != Json::Null).then(|| text(id));
    fields! { "value" => option_value(&options, id).map(str::to_owned) }
}

fn failure(of: &str) -> Failure {
    let all = [
        Failure::UsageLimit,
        Failure::ContextFull,
        Failure::SessionLost,
        Failure::AuthRequired,
        Failure::InvalidRequest,
        Failure::Transient,
        Failure::Unknown,
    ];
    let named = |one: &Failure| serde_json::to_value(one).unwrap().as_str() == Some(of);
    all.into_iter().find(named).unwrap()
}

fn class(input: &Json) -> Json {
    let error: AgentError = match input.text_of("failed").unwrap() {
        "request" => AgentRequestFailed {
            method: "session/prompt".to_owned(),
            failure: failure(input.text_of("failure").unwrap()),
            message: "No".to_owned(),
            resets_at: None,
            raw: None,
        }
        .into(),
        "exited" => AgentExited::default().into(),
        "busy" => TurnInProgress {
            session_id: "s1".to_owned(),
        }
        .into(),
        "start" => AgentStartFailed {
            command: "codex".to_owned(),
            reason: "No".to_owned(),
        }
        .into(),
        _ => OptionUnavailable {
            config_id: "model".to_owned(),
            value: "large".to_owned(),
            available: Vec::new(),
        }
        .into(),
    };
    fields! { "class" => error_class_of(&error) }
}

fn moves(input: &Json, steps: &Json) -> Json {
    let is = |name: &str| part(input, name).unwrap_or(false);
    let mut moves = Moves {
        next_lead: part::<LeadChoice>(input, "nextLead"),
        ..Moves::default()
    };
    let mut said: Vec<Json> = Vec::new();
    for step in list(Some(steps)) {
        let step = list(Some(step));
        match text(&step[0]) {
            "moved" => {
                let picked = step.get(1).map(|lead| MovedLead {
                    model: lead.text_of("model").map(str::to_owned),
                    effort: lead.text_of("effort").map(str::to_owned),
                });
                moves.moved("codex", picked);
            }
            "hold" => said.push(match moves.hold(is("turnRunning") || is("leadHeld")) {
                HeldForMove::NoSession => "none".into(),
                HeldForMove::Turn => "turn".into(),
                HeldForMove::Held => "held".into(),
            }),
            _ => said.push(moves.done().into()),
        }
    }
    let chosen = |model: Option<String>, effort: Option<String>, agent: Option<String>| {
        fields! { "agentId" if agent, "model" if model, "effort" if effort }
    };
    fields! {
        "said" => said,
        "moved" => moves.moved,
        "moving" => moves.moving,
        "movedLead" => moves.moved_lead.map(|lead| chosen(lead.model, lead.effort, None)),
        "nextLead" => moves.next_lead.map(|lead| chosen(lead.model, lead.effort, Some(lead.agent_id))),
    }
}

#[test]
fn a_session_keeps_and_works_out_what_the_typescript_does() {
    for Vector {
        name,
        input,
        output,
    } in vectors("state.json")
    {
        let of = |name: &str| input.get(name);
        let mine = if of("events").is_some() {
            heard(&input)
        } else if of("marked").is_some() {
            let mut kept = told();
            kept.mark_compacted(&lead());
            let first = kept.owes_records();
            kept.mark_compacted(&lead());
            // Its records told as the first left it are owed for the second still.
            let same = kept.owes_records() == first;
            kept.told_records(first.unwrap());
            fields! { "same" => same, "owes" => kept.owes_records().is_some() }
        } else if let Some(with) = of("rests") {
            rests(text(with))
        } else if of("idle").is_some() {
            idle(&input)
        } else if of("held").is_some() {
            held(&input)
        } else if let Some(id) = of("option") {
            option(id)
        } else if of("failed").is_some() {
            class(&input)
        } else if let Some(steps) = of("moves") {
            moves(&input, steps)
        } else {
            // With no session there is nothing to ask: the sessions say so.
            assert!(of("noSession").is_some(), "{name}");
            continue;
        };
        same(&name, &mine, &output);
    }
}

#[test]
fn records_told_after_the_latest_compaction_are_owed_no_more() {
    let mut kept = told();
    kept.mark_compacted(&lead());
    let owed = kept.owes_records().unwrap();
    kept.told_records(owed);
    assert_eq!(kept.owes_records(), None);
}

/// What turning an agent off reaches, in order, and at which it fails.
#[derive(Default)]
struct Reached {
    order: Mutex<Vec<String>>,
    fails_at: Option<&'static str>,
}

impl Reached {
    fn at(&self, what: &str) -> BoxFuture<'static, Result<(), String>> {
        self.order.lock().unwrap().push(what.to_owned());
        let failed = self.fails_at == Some(what);
        ready(if failed { Err(what.to_owned()) } else { Ok(()) }).boxed()
    }
}

impl AgentSwitch for Reached {
    type Error = String;

    fn set_off<'a>(&'a self, agent_id: &'a str, off: bool) -> BoxFuture<'a, Result<(), String>> {
        assert_eq!(agent_id, "codex");
        self.at(if off { "off" } else { "on" })
    }

    fn leave<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        assert_eq!(agent_id, "codex");
        self.at("leave")
    }

    fn retell(&self) -> BoxFuture<'_, Result<(), String>> {
        self.at("retell")
    }
}

#[tokio::test]
async fn an_agent_turned_off_hands_its_threads_on_and_the_plan_is_told_again_either_way() {
    for (off, fails_at, order) in [
        (true, None, vec!["off", "leave", "retell"]),
        (false, None, vec!["on", "retell"]),
        (true, Some("off"), vec!["off"]),
    ] {
        let reached = Reached {
            fails_at,
            ..Reached::default()
        };
        let done = turn_agent_off(&reached, "codex", off).await;
        assert_eq!(done.is_err(), fails_at.is_some());
        assert_eq!(*reached.order.lock().unwrap(), order);
    }
}
