//! What an errand says in its thread and in a brief, held to the TypeScript's
//! (packages/runtime/tests/connections/errands/errandVectors.test.ts).

mod common;

use althar_record::json::Json;
use althar_rt_place::errands::labels::{NoteLink, label_of, link_prose};
use althar_rt_place::errands::notes::{
    Happened, OfTask, Standing, after_step, called_off_note, ended_note, held_note, kept_note,
    merges_left, progress_note, resumed_note, settled_note, still_note, yours_note,
};
use althar_rt_place::errands::step_notes::{Failed, StepNote, failed_note, step_note};
use althar_rt_place::errands::step_words::{
    Plain, SaidStep, known_wait, plain_reason, step_words, unwatched, waits_words,
};
use althar_rt_place::errands::{LinesOf, ReceiptState, lines, step_receipt};
use serde_json::{Value, json};

use common::support::home::{Home, PROJECT, list, text};
use common::support::{Vector, vectors};
use common::{read_as, same};

const TASK: &str = "task_00000000000000000000000000000001";

fn links(links: &[NoteLink]) -> Value {
    json!(links)
}

fn note(note: StepNote) -> Value {
    let mut said = json!({ "title": note.title, "links": links(&note.links) });
    if let Some(details) = note.details {
        said["details"] = json!(details);
    }
    said
}

fn string(input: &Json, name: &str) -> String {
    input.text_of(name).unwrap_or_default().to_owned()
}

fn is(input: &Json, name: &str) -> bool {
    input.get(name) == Some(&Json::Bool(true))
}

fn steps(input: &Json) -> Vec<SaidStep> {
    let steps = input.get("steps").or_else(|| input.get("left"));
    list(steps).iter().map(read_as).collect()
}

fn happened(of: &Json) -> Happened {
    let link = |link: &Json| NoteLink {
        label: string(link, "label"),
        url: string(link, "url"),
    };
    Happened {
        said: string(of, "said"),
        links: list(of.get("links")).iter().map(link).collect(),
    }
}

fn standing(of: &Json) -> Standing {
    let task = of.get("task").filter(|task| **task != Json::Null);
    Standing {
        step: read_as(of.get("step").unwrap()),
        done: is(of, "done"),
        task: task.map(|task| OfTask {
            id: string(task, "id"),
            title: task.text_of("title").map(str::to_owned),
        }),
    }
}

/// The notes an errand itself leaves.
fn of_errand(input: &Json) -> Option<StepNote> {
    if input.text_of("does") == Some("left") {
        return None;
    }
    let steps = steps(input);
    let reason = input.text_of("reason");
    let can = input.text_of("can").unwrap_or_default();
    let done: Vec<Happened> = list(input.get("done")).iter().map(happened).collect();
    let came = || happened(input.get("happened").unwrap());
    let plain = input.get("plain").map(|plain| Plain {
        why: string(plain, "why"),
        can: plain.text_of("can").map(str::to_owned),
    });
    let next = || input.get("next").map(read_as::<SaidStep>);
    Some(match input.text_of("does")? {
        "kept" => kept_note(input.text_of("words")?, &steps),
        "resumed" => resumed_note(&steps),
        "held" => held_note(&steps, reason, plain.as_ref()),
        "called off" => called_off_note(&steps, reason, is(input, "byPerson")),
        "still" => {
            let quiet = input.text_of("quiet");
            still_note(is(input, "paused"), reason, &steps, plain.as_ref(), quiet)
        }
        "settled" if input.get("left").is_some() => {
            settled_note(&done, Some((steps.as_slice(), &came())))
        }
        "settled" => settled_note(&done, None),
        "ended" => ended_note(&done, &steps, &came(), can),
        "yours" => yours_note(&steps, &came(), can),
        "progress" => progress_note(&done, &next()?),
        "after" => {
            let note = input.get("note")?;
            let said = happened(&Json::Fields(vec![(
                "links".to_owned(),
                note.get("links")?.clone(),
            )]));
            let note = StepNote {
                title: string(note, "title"),
                links: said.links,
                details: note.text_of("details").map(str::to_owned),
            };
            after_step(note, next().as_ref())
        }
        _ => return None,
    })
}

/// The words a step, a target and an answer have.
fn of_step(input: &Json) -> Value {
    let request: Value = input.get("request").map(read_as).unwrap_or_default();
    let (tool, target) = (string(input, "tool"), string(input, "target"));
    match input.text_of("does").unwrap() {
        "label" => json!(label_of(&target)),
        "prose" => {
            let (text, named) = link_prose(input.text_of("prose").unwrap());
            json!({ "text": text, "links": links(&named) })
        }
        "step" => {
            let step: SaidStep = read_as(input.get("step").unwrap());
            let known: Vec<bool> = step.waits.iter().map(known_wait).collect();
            json!([step_words(&step), waits_words(&step), known])
        }
        "unwatched" => {
            let watched: Vec<&str> = list(input.get("watched")).iter().map(text).collect();
            let plain = unwatched(&steps(input), &watched);
            plain.map_or(
                Value::Null,
                |plain| json!({ "why": plain.why, "can": plain.can }),
            )
        }
        "reason" => json!(plain_reason(input.text_of("reason"))),
        "answer" => note(step_note(
            &tool,
            &target,
            &request,
            input.text_of("answer").unwrap(),
        )),
        "failed" => {
            let step = input.get("step").map(read_as::<SaidStep>);
            note(failed_note(Failed {
                tool: &tool,
                target: &target,
                request: &request,
                message: input.text_of("message").unwrap(),
                uncertain: is(input, "uncertain"),
                step: step.as_ref(),
            }))
        }
        "left" => {
            let steps: Vec<Standing> = list(input.get("steps")).iter().map(standing).collect();
            json!(merges_left(&steps))
        }
        does => panic!("nothing does {does}"),
    }
}

/// An errand's steps as a brief says them, and what became of a step's own action.
fn read(input: &Json) -> Value {
    let home = Home::of(input);
    let receipt = |target: &str| {
        let found = step_receipt(&home.beside, PROJECT, "push_tag", target).unwrap();
        found.map_or(Value::Null, |(id, state)| {
            let state = match state {
                ReceiptState::Intended => "intended",
                ReceiptState::Uncertain => "uncertain",
                ReceiptState::Unsaid => "unsaid",
            };
            json!({ "id": id, "state": state })
        })
    };
    let of_task = LinesOf::Task {
        project: PROJECT,
        task: TASK,
    };
    let receipts = ["v1", "v2", "v3", "v4", "v5", "v6", "v7"].map(receipt);
    json!({
        "ofProject": lines(&home.beside, LinesOf::Project(PROJECT)).unwrap(),
        "ofTask": lines(&home.beside, of_task).unwrap(),
        "receipts": receipts,
    })
}

#[tokio::test]
async fn an_errand_says_what_the_typescript_says_of_it() {
    for Vector {
        name,
        input,
        output,
    } in vectors("errands.json")
    {
        let mine = match of_errand(&input) {
            Some(mine) => note(mine),
            None if input.text_of("does") == Some("read") => read(&input),
            None => of_step(&input),
        };
        same(&name, &Json::parse(&mine.to_string()).unwrap(), &output);
    }
}
