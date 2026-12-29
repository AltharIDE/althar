//! What is read of a thread as a store keeps it, and the small writers beside it, held to the TypeScript's
//! (packages/runtime/tests/store/threads/threadStoreVectors.test.ts).
#![cfg(unix)]

mod support;

use althar_domain::ThreadItemKind;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_store::acts::ActError;
use althar_rt_store::canvas_comments::{Sending, SentComment, keep_comments};
use althar_rt_store::items::last_done::{Ended, Failed, last_done};
use althar_rt_store::items::transcript::{Part, Saying, transcript, transcript_lines};
use althar_rt_store::items::transcript_end::transcript_end;
use althar_rt_store::items::{
    At, Content, Links, add_linked, move_to_end, update_item, update_quietly,
};
use althar_rt_store::missing_mcp::say_missing_mcp;
use althar_rt_store::notes;
use althar_rt_store::reads::ReadError;

use support::home::{Home, PERSON, PROJECT, SESSION, THREAD, left_out, list, text};
use support::vectors;

fn number(of: &Json, name: &str) -> Option<usize> {
    match of.get(name) {
        Some(Json::Number(number)) => Some(*number as usize),
        _ => None,
    }
}

fn saying(part: &Json) -> Saying<'_> {
    Saying {
        agent: part.text_of("agent"),
        waiting: part.get("waiting") != Some(&Json::Bool(false)),
    }
}

/// The thread's end, within each budget.
fn ends_read(home: &Home, input: &Json) -> Json {
    let end = |part: &Json| {
        let budget = number(part, "budget").unwrap();
        let read = transcript_end(&home.beside, THREAD, budget, saying(part)).unwrap();
        fields! { "text" => read.text, "omitted" => read.omitted as i64 }
    };
    Json::List(list(input.get("ends")).iter().map(end).collect())
}

fn part_read(home: &Home, part: &Json) -> Json {
    let kinds: Option<Vec<ThreadItemKind>> = part.get("kinds").map(|kinds| {
        let kinds = list(Some(kinds)).iter();
        kinds.map(|kind| text(kind).parse().unwrap()).collect()
    });
    let asked = Part {
        saying: saying(part),
        before: number(part, "before"),
        kinds: kinds.as_deref(),
        last: number(part, "last"),
    };
    let budget = number(part, "budget").unwrap();
    let read = transcript(&home.beside, THREAD, budget, asked).unwrap();
    fields! { "text" => read.text, "omitted" => read.omitted as i64 }
}

fn read(home: &Home, input: &Json) -> Json {
    let lines = transcript_lines(&home.beside, THREAD, Saying::default()).unwrap();
    let lines = lines
        .iter()
        .map(|line| fields! { "kind" => line.kind.as_str(), "text" => &line.text });
    let lines = Json::List(lines.collect());
    let parts = list(input.get("parts")).iter();
    let parts = Json::List(parts.map(|part| part_read(home, part)).collect());
    fields! { "lines" => lines, "parts" => parts }
}

fn went(home: &Home, input: &Json) -> Json {
    let (failed, turn) = (input.get("failed").unwrap(), input.get("turn").unwrap());
    let failed = Failed {
        attempt_id: failed.text_of("attemptId").unwrap(),
        turn_id: failed.text_of("turnId").unwrap(),
    };
    let turn = Ended {
        error_class: turn.text_of("errorClass"),
        failure: turn.text_of("failure"),
        stop_reason: turn.text_of("stopReason"),
    };
    Json::from(last_done(&home.beside, THREAD, failed, turn).unwrap())
}

/// A refusal as the TypeScript's error says it.
fn refused(error: ActError) -> Json {
    let said = match error {
        ActError::Read(ReadError::NotFound { kind, id }) => {
            fields! { "_tag" => "NotFound", "kind" => kind, "id" => id }
        }
        ActError::Refused(code) => match *code {
            ErrorCode::NoteRefused { why, most } => {
                fields! { "_tag" => "NoteRefused", "why" => why.as_str(), "most" if most }
            }
            other => panic!("{other:?}"),
        },
        other => panic!("{other}"),
    };
    fields! { "refused" => said }
}

/// A list of fields with another's after them.
fn and(mut first: Json, more: Vec<(String, Json)>) -> Json {
    if let Json::Fields(fields) = &mut first {
        fields.extend(more);
    }
    first
}

async fn note_step(home: &Home, step: &Json) -> Json {
    let step = step.clone();
    let done = home.ledger.write::<Json, ActError>(None, move |writing| {
        let what = step.text_of("do").unwrap();
        let envelope = Envelope {
            command_id: format!("cmd_{:032x}", number(&step, "command").unwrap()),
            command_type: match what {
                "keep" => "KeepNote",
                "edit" => "EditNote",
                _ => "DropNote",
            },
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: "dev_00000000000000000000000000000001".to_owned(),
            aggregate_id: None,
            payload: Json::Null,
        };
        let (note, body) = (step.text_of("note"), step.text_of("body"));
        match what {
            "keep" => {
                let kept = notes::keep(writing, &envelope, PROJECT, body.unwrap())?;
                return Ok(fields! { "noteId" => kept.note_id, "kept" => kept.kept });
            }
            "edit" => notes::edit(writing, &envelope, PROJECT, note.unwrap(), body.unwrap())?,
            _ => notes::drop(writing, &envelope, PROJECT, note.unwrap())?,
        }
        Ok(Json::from("done"))
    });
    done.await.unwrap_or_else(refused)
}

async fn noted(home: &Home, input: &Json) -> Json {
    let mut after = Vec::new();
    for step in list(input.get("steps")) {
        after.push(note_step(home, step).await);
    }
    let said = notes::say_notes(&notes::notes_of(&home.beside, PROJECT).unwrap());
    fields! { "after" => Json::List(after), "said" => said }
}

async fn commented(home: &Home, input: &Json) -> Json {
    let sent = |comment: &Json| SentComment {
        canvas_id: comment.text_of("canvasId").unwrap().to_owned(),
        version: number(comment, "version").unwrap() as i64,
        anchor: comment.get("anchor").unwrap().clone(),
        body: comment.text_of("body").unwrap().to_owned(),
    };
    let comments: Vec<SentComment> = list(input.get("comments")).iter().map(sent).collect();
    let kept = home.ledger.write::<_, ActError>(None, move |writing| {
        let sending = Sending {
            project_id: PROJECT,
            thread_id: THREAD,
            input_id: "input_00000000000000000000000000000001",
            actor_id: PERSON,
        };
        keep_comments(writing, sending, &comments)
    });
    let done = kept.await.map_or_else(refused, |()| Json::from("kept"));
    fields! { "done" => done }
}

async fn missing(home: &Home, input: &Json) -> Json {
    for step in list(input.get("steps")) {
        let worker = step.text_of("worker").map(str::to_owned);
        let left = left_out(step.get("left").unwrap());
        let said = home.ledger.write::<_, ActError>(None, move |writing| {
            let at = At {
                project_id: PROJECT.to_owned(),
                thread_id: THREAD.to_owned(),
                ..At::default()
            };
            say_missing_mcp(writing, &at, worker.as_deref(), "Studio", &left)
        });
        said.await.unwrap();
    }
    Json::Fields(Vec::new())
}

/// One of the writes of [`written`], each in a transaction of its own.
async fn write_item(home: &Home, step: &Json) {
    let step = step.clone();
    let wrote = home.ledger.write::<_, ActError>(None, move |writing| {
        let id = step.text_of("id").unwrap_or_default();
        let content = || {
            let kind = step.text_of("kind").unwrap().parse().unwrap();
            Content::read(kind, &step.get("content").unwrap().text()).unwrap()
        };
        match step.text_of("do").unwrap() {
            "add" => {
                let at = At {
                    project_id: PROJECT.to_owned(),
                    thread_id: THREAD.to_owned(),
                    session_id: Some(SESSION.to_owned()),
                    delivery_id: Some("turn_00000000000000000000000000000001".to_owned()),
                };
                let linked = |name| step.get("links")?.text_of(name).map(str::to_owned);
                let links = Links {
                    tool_call_id: linked("toolCallId"),
                    user_input_id: linked("userInputId"),
                    id: linked("id"),
                };
                add_linked(writing, &at, &content(), links).map(|_| ())
            }
            "update" if step.get("quiet").is_some() => {
                update_quietly(writing, id, &content()).map(|_| ())
            }
            "update" => update_item(writing, PROJECT, id, &content()).map(|_| ()),
            _ => {
                let after: Vec<&str> = list(step.get("after")).iter().map(text).collect();
                move_to_end(writing, PROJECT, THREAD, id, &after)
            }
        }
    });
    wrote.await.unwrap();
}

async fn written(home: &Home, input: &Json) -> Json {
    for step in list(input.get("steps")) {
        write_item(home, step).await;
    }
    Json::Fields(Vec::new())
}

#[tokio::test]
async fn a_thread_is_read_and_written_beside_as_the_typescript_does() {
    for vector in vectors("threadStore.json") {
        let input = &vector.input;
        let home = Home::of(input);
        let made = match vector.name.as_str() {
            "transcript" => read(&home, input),
            name if name.starts_with("its end: ") => ends_read(&home, input),
            "items" => written(&home, input).await,
            "missing servers" => missing(&home, input).await,
            name if name.starts_with("last done: ") => went(&home, input),
            name if name.starts_with("notes: ") => noted(&home, input).await,
            name if name.starts_with("canvas comments ") => commented(&home, input).await,
            other => panic!("{other} isn't asked here"),
        };
        let left = input.get("reads").map(|reads| home.rows(reads));
        let made = home.said(&and(made, left.unwrap_or_default()));
        let Some(parts) = vector.output.fields() else {
            assert_eq!(made.text(), vector.output.text(), "{}", vector.name);
            continue;
        };
        for (part, theirs) in parts {
            let ours = made.get(part).unwrap();
            for (theirs, ours) in list(Some(theirs)).iter().zip(list(Some(ours))) {
                assert_eq!(ours.text(), theirs.text(), "{}: {part}", vector.name);
            }
            assert_eq!(ours.text(), theirs.text(), "{}: {part}", vector.name);
        }
    }
}
