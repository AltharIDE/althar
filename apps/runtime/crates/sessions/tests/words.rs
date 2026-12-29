//! What a session says, and works out of what it is given, held to the TypeScript's
//! (packages/runtime/tests/sessions/wordVectors.test.ts).

mod common;

use althar_agents::connection::{SessionEvent, ToolCall, ToolCallUpdate};
use althar_agents::registry::Commands;
use althar_record::json::Json;
use althar_rt_place::agents::models::names::{Named as Model, known_model_name};
use althar_rt_place::policy::permissions::Reach;
use althar_rt_sessions::briefs::compact::{ContextUsed, context_full};
use althar_rt_sessions::input::admission::{UnderWay, accepting_of};
use althar_rt_sessions::input::line_comments::{KeptLineComment, with_line_comments};
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::stand_in::StandIn;
use althar_rt_sessions::state::prompt::{
    Disposition, Said, SentWith, as_told, prompt_for, sent_with_words, steered_for,
};
use althar_rt_sessions::state::thread::{
    Brief, Starting, ThreadContext, canvases_folder_of, own_places_of, start_in,
};
use althar_rt_sessions::state::words::{
    asked_for, compacted_words, local_brief, passed_on, passed_on_of, skills_said, up_front_said,
};
use althar_rt_sessions::turns::times::{ToolClock, timings_from};
use althar_rt_sessions::worker_wait::{Named, WorkerSystem, worker_name};
use althar_rt_store::worker_wait::{
    WaitWords, WorkerHeld, WorkerHold, WorkerHolder, away_words, hold_words,
};
use althar_wire::generated::LineComment;
use serde_json::{Value, json};

use common::place::{part, read_as, same};
use common::support::home::list;
use common::support::{Vector, vectors};
use common::threads::thread;

const WORKER: &str = "wrk_0123456789abcdef";

/// A count a vector gives, none where it says nothing.
fn count(of: &Json, name: &str) -> usize {
    part(of, name).unwrap_or(0)
}

fn is(of: &Json, name: &str) -> bool {
    part(of, name).unwrap_or(false)
}

/// The words a vector gives by a name.
fn field(of: &Json, name: &str) -> String {
    of.text_of(name).unwrap_or_default().to_owned()
}

fn said(inputs: Option<&Json>) -> Vec<Said> {
    let input = |input: &Json| Said {
        body: field(input, "body"),
        disposition: Disposition::read(input.text_of("disposition").unwrap()),
        cut_short: input.text_of("cutShort").map(str::to_owned),
        withheld: count(input, "withheld"),
        files_gone: count(input, "filesGone"),
        dictated: count(input, "dictated") == 1,
    };
    list(inputs).iter().map(input).collect()
}

fn prompt(given: &Json) -> Value {
    let brief = given.get("brief").map(|brief| Brief {
        text: field(brief, "text"),
        closing: field(brief, "closing"),
        ..Brief::default()
    });
    let inputs = said(given.get("inputs"));
    json!(prompt_for(&inputs, brief.as_ref(), given.text_of("news")))
}

fn places(given: &Json) -> Value {
    let thread = thread(given);
    let mut places = json!({
        "cwd": thread.cwd(),
        "folders": thread.folders(),
        "onlyReads": thread.only_reads(),
        "toolRole": thread.tool_role().as_str(),
    });
    if let ThreadContext::Task(task) = &thread {
        let own = own_places_of(task);
        places["own"] = json!({
            "worktree": own.worktree, "worktrees": own.worktrees, "canvases": own.canvases, "shared": own.shared,
        });
        places["canvases"] = json!(canvases_folder_of(task));
        places["startIn"] = json!(start_in(&task.repositories));
    }
    places
}

fn timings(given: &Json) -> Value {
    let json = match given {
        Json::Text(text) => Some(text.as_str()),
        _ => None,
    };
    let Some(timings) = timings_from(json) else {
        return Value::Null;
    };
    let mut said = json!({
        "place": timings.place,
        "session": timings.session,
        "starting": timings.starting.map(|starting| match starting {
            Starting::Start => "start",
            Starting::Handover => "handover",
        }),
        "work": timings.work,
        "tools": timings.tools,
    });
    let times = [
        ("ready", timings.ready),
        ("copies", timings.copies),
        ("first", timings.first),
    ];
    for (name, time) in times {
        if let Some(time) = time {
            said[name] = json!(time);
        }
    }
    if let Some(changes) = timings.changes {
        let change = |(name, commits): &(String, i64)| json!({ "name": name, "commits": commits });
        said["changes"] = changes.iter().map(change).collect();
    }
    said
}

fn tools(given: &Json) -> Value {
    let mut clock = ToolClock::default();
    for event in list(given.get("events")) {
        let (tag, id, status, at): (String, String, Option<String>, i64) = read_as(event);
        let event = match tag.as_str() {
            "ToolCall" => {
                let call = json!({ "toolCallId": id, "title": "Run it", "kind": "execute", "status": status });
                SessionEvent::ToolCall(Box::new(serde_json::from_value::<ToolCall>(call).unwrap()))
            }
            "ToolCallUpdate" => {
                let call = match status {
                    None => json!({ "toolCallId": id }),
                    Some(status) => json!({ "toolCallId": id, "status": status }),
                };
                let call = serde_json::from_value::<ToolCallUpdate>(call).unwrap();
                SessionEvent::ToolCallUpdate(Box::new(call))
            }
            _ => SessionEvent::SkillsSeen { skills: Vec::new() },
        };
        clock.heard(&event, at);
    }
    json!(clock.total(read_as(given.get("until").unwrap())))
}

fn worker_wait(given: &Json) -> Value {
    let hold = given.get("hold").unwrap();
    let hold = match hold.text_of("kind").unwrap() {
        "away" => WorkerHold::Away {
            never: is(hold, "never"),
        },
        "busy" => WorkerHold::Busy,
        "updating" => WorkerHold::Updating,
        "full" => WorkerHold::Full {
            running: part(hold, "running").unwrap(),
            at_once: part(hold, "atOnce").unwrap(),
        },
        other => panic!("no hold is {other}"),
    };
    let holder = (given.text_of("held")).map(|title| match is(given, "own") {
        true => WorkerHolder::Own,
        false => WorkerHolder::Other(title.to_owned()),
    });
    let uses = given.get("uses").map(|uses| WorkerHeld {
        agents: part(uses, "agents").unwrap(),
        commands: part(uses, "commands").unwrap(),
    });
    let WaitWords { title, description } = hold_words("Studio", &hold, holder.as_ref(), uses);
    json!({ "title": title, "description": description })
}

fn named(given: &Json) -> Value {
    let system = given.text_of("platform").map(|system| match system {
        "macos" => WorkerSystem::Mac,
        "windows" => WorkerSystem::Windows,
        _ => WorkerSystem::Linux,
    });
    let named = Named {
        enrolled: given.text_of("enrolled"),
        listed: given.text_of("listed"),
        system,
    };
    json!(worker_name(WORKER, named))
}

fn choice(of: &Json) -> LeadChoice {
    read_as(of)
}

fn for_task(given: &Json) -> Value {
    let last = |one: &LeadChoice| {
        let model = one.model.as_deref()?;
        model.rsplit('/').next().map(str::to_owned)
    };
    let stands_in: StandIn = part(given, "standsIn").unwrap();
    let lead = given.get("lead").map(choice);
    let on = choice(given.get("on").unwrap());
    json!(stands_in.for_task(&on, lead.as_ref(), |a, b| last(a) == last(b)))
}

fn context(given: &Json) -> Option<ContextUsed> {
    let context = given
        .get("context")
        .filter(|context| **context != Json::Null)?;
    Some(ContextUsed {
        used: part(context, "used").unwrap(),
        size: part(context, "size").unwrap(),
    })
}

fn passed_by(told: &str) -> Value {
    match passed_on_of(told) {
        None => Value::Null,
        Some((from, words)) => json!({ "from": from, "words": words }),
    }
}

/// What the Rust answers where the TypeScript's function `does` was given this.
fn answered(does: &str, given: &Json) -> Value {
    let words = || match given {
        Json::Text(text) => text.as_str(),
        _ => panic!("{does} is given words"),
    };
    match does {
        "prompt" => prompt(given),
        "steered" => json!(steered_for(&said(Some(given)))),
        "sent with" => json!(sent_with_words(SentWith {
            images: count(given, "images"),
            files: count(given, "files"),
            withheld: count(given, "withheld"),
            gone: count(given, "gone"),
        })),
        "as told" => {
            let commands =
                (given.text_of("commands") == Some("althar")).then_some(Commands::Althar);
            json!(as_told(commands, field(given, "prompt")))
        }
        "passed on" => {
            let told = passed_on(given.text_of("body").unwrap(), given.text_of("from"));
            json!({ "told": told, "by": passed_by(&told) })
        }
        "passed on by" => passed_by(words()),
        "compacted" => {
            let used = |name: &str| given.get(name).and_then(|context| part(context, "used"));
            json!(compacted_words(
                &field(given, "name"),
                used("before"),
                used("after")
            ))
        }
        "local" => json!(local_brief(*given == Json::Bool(true))),
        "asked for" => json!(
            asked_for(&common::threads::asked(given))
                .into_iter()
                .collect::<Vec<_>>()
        ),
        "up front" => json!(up_front_said(&Reach {
            commands: part(given, "commands").unwrap(),
            writes: part(given, "writes").unwrap(),
            ..Reach::default()
        })),
        "skills" => {
            let given: Vec<String> = read_as(given);
            json!(skills_said(
                &given.iter().map(String::as_str).collect::<Vec<_>>()
            ))
        }
        "comments" => {
            let comments: Vec<LineComment> = part(given, "comments").unwrap();
            let kept = comments.into_iter().map(|comment| KeptLineComment {
                comment,
                tree: None,
                head: None,
            });
            let kept: Vec<_> = kept.collect();
            json!(with_line_comments(&field(given, "body"), &kept))
        }
        "full" => json!(context_full(context(given), is(given, "lead"))),
        "places" => places(given),
        "timings" => timings(given),
        "tools" => tools(given),
        "accepting" => json!(
            accepting_of(UnderWay {
                turn_running: is(given, "turnRunning"),
                handing_over: is(given, "handingOver"),
                next_lead: is(given, "nextLead"),
                moved: is(given, "moved"),
                claimed: is(given, "claimed"),
                compact_queued: is(given, "compactQueued"),
                waiting_for_place: is(given, "waitingForPlace"),
            })
            .as_str()
        ),
        "worker name" => named(given),
        "worker wait" => worker_wait(given),
        "worker away" => json!(away_words("Studio", *given == Json::Bool(true))),
        "for task" => for_task(given),
        "model name" => {
            let one = |name: &str| {
                let one = given.get(name).unwrap();
                (field(one, "id"), field(one, "name"))
            };
            let (agent, model) = (one("agent"), one("model"));
            json!(known_model_name(
                Model {
                    id: &agent.0,
                    name: &agent.1
                },
                Model {
                    id: &model.0,
                    name: &model.1
                },
            ))
        }
        other => panic!("no vector asks {other}"),
    }
}

#[test]
fn what_a_session_says_is_the_typescripts() {
    for Vector {
        name,
        input,
        output,
    } in vectors("words.json")
    {
        let does = input.text_of("does").unwrap();
        // The paths of these are Unix's, which Windows joins another way.
        if does == "places" && cfg!(windows) {
            continue;
        }
        let mine = answered(does, input.get("given").unwrap());
        same(&name, &Json::parse(&mine.to_string()).unwrap(), &output);
    }
}
