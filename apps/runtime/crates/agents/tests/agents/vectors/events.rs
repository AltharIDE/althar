//! What an agent's updates become (`provider-adapters/tests/vectors/eventVectors.test.ts`), byte for byte as JSON.

use std::collections::BTreeMap;

use agent_client_protocol_schema::v1::{ContentBlock, SessionConfigOption, ToolKind};
use althar_agents::connection::{self as connection, FieldAnswer, Question, QuestionField, Taken};
use althar_agents::json::{Fields, stringify};
use althar_agents::servers;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{cases, text};

/// An argument as the function's own type.
fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|error| panic!("{error}: {value}"))
}

fn said(answer: impl Serialize) -> Value {
    serde_json::to_value(answer).expect("an answer")
}

/// What a function answers of what the TypeScript's was asked.
fn answered(what: &str, args: &[Value]) -> Value {
    let arg = |at: usize| args.get(at).filter(|arg| !arg.is_null());
    let words = |at: usize| arg(at).and_then(Value::as_str);
    let title = |at: usize| words(at).unwrap_or_default();
    let meta = |at: usize| -> Option<&Fields> { arg(at).and_then(Value::as_object) };
    let field = |at: usize| read::<QuestionField>(&args[at]);
    let answers = |at: usize| read::<BTreeMap<String, FieldAnswer>>(&args[at]);
    match what {
        "handedOf" => said(connection::handed_of(&read::<ContentBlock>(&args[0]))),
        "changeOf" => said(connection::change_of(words(0), title(1))),
        "normalizeOptions" => {
            let options: Vec<SessionConfigOption> = arg(0).map(read).unwrap_or_default();
            said(connection::normalize_options(&options))
        }
        "normalizeUsage" => said(connection::normalize_usage(arg(0))),
        "terminalOf" => said(connection::terminal_of(meta(0))),
        "answerOf" => said(connection::answer_of(meta(0))),
        "pageOf" => said(connection::page_of(title(0))),
        "pagesIn" => said(connection::pages_in(title(0))),
        "parentOf" => said(connection::parent_of(meta(0))),
        "subAgentOf" => said(connection::sub_agent_of(title(0), arg(1), meta(2))),
        "webCallOf" => {
            let kind = arg(0).map(read::<ToolKind>);
            said(connection::web_call_of(kind, arg(1), meta(2), words(3)))
        }
        "questionFields" => said(connection::question_fields(arg(0), title(1))),
        "questionContent" => {
            let question: Question = read(&args[0]);
            said(connection::question_content(&question, &answers(1)))
        }
        "saidOf" => said(connection::said_of(&field(0), &read(&args[1]))),
        "takesWords" => said(connection::takes_words(&field(0))),
        "answerWords" => {
            let fields: Vec<QuestionField> = read(&args[0]);
            said(connection::answer_words(&fields, &answers(1)))
        }
        "serverOfCall" => said(servers::server_of_call(title(0), meta(1))),
        "serverStatusOf" => match servers::server_status_of(meta(0)) {
            Some((server, status)) => json!({ "server": server, "status": status }),
            None => Value::Null,
        },
        "altharToolOf" => said(servers::althar_tool_of(title(0), meta(1), arg(2))),
        "mcpCallOf" => said(servers::mcp_call_of(title(0), meta(1), arg(2))),
        "anyMcpCallOf" => said(servers::any_mcp_call_of(title(0), meta(1), arg(2))),
        "mcpCallInInput" => said(servers::mcp_call_in_input(arg(0))),
        "mcpArgumentsOf" => said(servers::mcp_arguments_of(arg(0))),
        "skillLoadedBy" => {
            let update = args[0].as_object().expect("an update");
            let title = update.get("title").and_then(Value::as_str);
            let meta = update.get("_meta").and_then(Value::as_object);
            said(servers::skill_loaded_by(
                title,
                update.get("rawInput"),
                meta,
            ))
        }
        "skillsAmong" | "commandsAmong" => {
            let commands = args[0].as_array().expect("commands").iter().map(|one| {
                let meta = one.get("_meta").and_then(Value::as_object);
                (text(one, "name"), one["description"].as_str(), meta)
            });
            if what == "commandsAmong" {
                said(servers::commands_among(commands))
            } else {
                said(servers::skills_among(
                    commands.map(|(name, _, meta)| (name, meta)),
                ))
            }
        }
        other => panic!("no way to ask {other}"),
    }
}

/// An update made an event: one Althar doesn't know keeps the whole of what came beside its name.
fn normalized(update: &Value) -> Value {
    let mut event = said(connection::normalize(update.clone()));
    if event["_tag"] == "Other" {
        let raw = event
            .as_object_mut()
            .and_then(|event| event.shift_remove("raw"));
        assert_eq!(raw.as_ref().map(stringify), Some(stringify(update)));
    }
    event
}

fn background(params: &Value) -> Value {
    match connection::take_background(Some(params)) {
        Taken::NotIt => json!({ "passed": true, "told": [] }),
        Taken::Unheard => json!({ "passed": false, "told": [] }),
        Taken::Heard(session, event) => {
            json!({ "passed": false, "told": [{ "session": session, "event": event }] })
        }
    }
}

#[test]
fn an_update_becomes_what_the_typescript_makes_it_byte_for_byte() {
    let mut differ = Vec::new();
    let cases = cases(include_str!("../../vectors/events.json"));
    for case in &cases {
        let input = &case["input"];
        let made = match text(input, "what") {
            "update" => normalized(&input["update"]),
            "background" => background(&input["params"]),
            what => answered(what, input["args"].as_array().expect("arguments")),
        };
        // What the TypeScript's SDK drops is kept here, by its name and with all of it.
        let dropped = case["output"] == "dropped" && made["_tag"] == "Other";
        let (made, theirs) = (stringify(&made), stringify(&case["output"]));
        if made != theirs && !dropped {
            differ.push(format!(
                "{}\n  input:      {input}\n  TypeScript: {theirs}\n  Rust:       {made}",
                case["name"]
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        cases.len(),
        differ
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
