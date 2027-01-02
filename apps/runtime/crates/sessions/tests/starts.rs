//! What a start that failed says and whether it is made again, and what is read of a command an agent left running, held to
//! the TypeScript by the vectors its tests write (packages/runtime/tests/sessions/startVectors.test.ts).

mod common;

use std::time::Duration;

use althar_agents::failures::{
    AgentError, AgentExited, AgentRequestFailed, AgentStartFailed, Failure, OptionUnavailable,
    TurnInProgress,
};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_sessions::sessions::left_running::{
    InHand, LeftEnded, LeftRunning, command_of_call, exit_code_in, printed_more, serving_at,
    still_busy,
};
use althar_rt_sessions::sessions::sent_words;
use althar_rt_sessions::sessions::start_words::{agent_said, starts_again, while_words};
use althar_rt_workers::execution::WentThere;

use common::place::{part, same};
use common::support::home::{list, text};
use common::support::{Vector, vectors};

fn failure_of(words: &str) -> Failure {
    match words {
        "auth_required" => Failure::AuthRequired,
        "usage_limit" => Failure::UsageLimit,
        "context_full" => Failure::ContextFull,
        "session_lost" => Failure::SessionLost,
        "transient" => Failure::Transient,
        "invalid_request" => Failure::InvalidRequest,
        "unknown" => Failure::Unknown,
        other => panic!("no failure {other}"),
    }
}

fn error_of(input: &Json) -> AgentError {
    let said = |field: &str| input.text_of(field).unwrap_or_default().to_owned();
    match input.text_of("of").unwrap() {
        "start" => AgentStartFailed {
            command: said("command"),
            reason: said("reason"),
        }
        .into(),
        "exited" => AgentExited {
            code: Some(1),
            stderr: said("stderr"),
            ..AgentExited::default()
        }
        .into(),
        "option" => OptionUnavailable {
            config_id: "model".to_owned(),
            value: "large".to_owned(),
            available: vec!["small".to_owned()],
        }
        .into(),
        "busy" => TurnInProgress {
            session_id: "s1".to_owned(),
        }
        .into(),
        failure => AgentRequestFailed {
            method: "session/new".to_owned(),
            failure: failure_of(failure),
            message: said("message"),
            resets_at: input.text_of("resetsAt").map(str::to_owned),
            raw: None,
        }
        .into(),
    }
}

/// Words with what this computer is called said the same on each system.
fn placed(words: &str) -> String {
    ["this computer", "this Mac", "this PC"]
        .into_iter()
        .fold(words.to_owned(), |words, device| {
            words.replace(device, "$DEVICE")
        })
}

fn failed(input: &Json) -> Json {
    let error = error_of(input);
    fields! {
        "said" => placed(&agent_said(&error, false)),
        "bundled" => placed(&agent_said(&error, true)),
        "again" => starts_again(&error),
    }
}

/// Characters as JavaScript counts them.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn output(name: &str, input: &Json) -> Json {
    if name == "kept to its end" {
        let more = printed_more(&"é".repeat(16_380), input.text_of("more").unwrap());
        let ends: Vec<char> = more.chars().rev().take(9).collect();
        return fields! {
            "units" => i64::try_from(units(&more)).unwrap(),
            "ends" => ends.into_iter().rev().collect::<String>(),
        };
    }
    let output = input.text_of("output").unwrap();
    fields! { "url" => serving_at(output), "code" => exit_code_in(output) }
}

fn ended(of: Option<&Json>) -> Option<LeftEnded> {
    let of = of.filter(|of| !matches!(of, Json::Null))?;
    Some(LeftEnded {
        at: of.text_of("at").unwrap().to_owned(),
        code: part::<Option<i64>>(of, "code").flatten(),
    })
}

/// One as a case says it: what it doesn't say is as a command just begun.
fn left(of: &Json) -> LeftRunning {
    let said = |field: &str| of.text_of(field).map(str::to_owned);
    LeftRunning {
        id: "bg1".to_owned(),
        command: said("command").unwrap_or_else(|| "bun dev".to_owned()),
        name: said("name").unwrap_or_default(),
        url: said("url"),
        started_at: "2026-11-02T09:00:00.000Z".to_owned(),
        ended: ended(of.get("ended")),
        ..LeftRunning::default()
    }
}

fn shown(input: &Json) -> Json {
    let shown = left(input).shown();
    fields! {
        "id" => shown.id,
        "command" => shown.command,
        "name" if shown.name,
        "label" => shown.label,
        "url" => shown.url,
        "startedAt" => shown.started_at,
        "ended" => shown.ended.map(|(at, code)| fields! { "at" => at, "code" => code }),
    }
}

fn sent(input: &Json) -> Json {
    let is = |name: &str| input.get(name) == Some(&Json::Bool(true));
    let went = WentThere {
        bytes: part(input, "bytes").unwrap(),
        is_thin: is("thin"),
        keeps: is("keeps"),
    };
    Json::from(sent_words(went, "Studio"))
}

fn busy(input: &Json) -> Json {
    let background: Vec<LeftRunning> = list(input.get("background")).iter().map(left).collect();
    let hand = InHand {
        turn_running: input.get("turnRunning").is_some(),
        background: &background,
        calls_open: usize::from(input.get("callsOpen").is_some()),
        worked_at: part::<Option<i64>>(input, "workedAt").flatten(),
        wake_at: part::<Option<i64>>(input, "wakeAt").flatten(),
    };
    let quiet = Duration::from_secs(30);
    Json::from(still_busy(
        hand,
        1_000_000,
        quiet,
        Duration::from_secs(5 * 60),
    ))
}

#[test]
fn it_says_and_reads_what_the_typescript_does() {
    for Vector {
        name,
        input,
        output: kept,
    } in vectors("starts.json")
    {
        let (kind, case) = name.split_once(": ").unwrap();
        let gave = match kind {
            "failed" => failed(&input),
            "output" => output(case, &input),
            "command" => {
                let call = input.get("call").filter(|call| !matches!(call, Json::Null));
                Json::from(command_of_call(call, text(input.get("name").unwrap())))
            }
            "shown" => shown(&input),
            "sent" => sent(&input),
            _ => busy(&input),
        };
        same(&name, &gave, &kept);
    }
}

#[test]
fn a_while_is_said_as_a_person_reads_it() {
    let said = [0, 1_000, 59_600, 90_000, 120_000, 360_000]
        .map(|span| while_words(Duration::from_millis(span)));
    let words = [
        "a second",
        "a second",
        "a minute",
        "90 seconds",
        "2 minutes",
        "6 minutes",
    ];
    assert_eq!(said, words);
}
