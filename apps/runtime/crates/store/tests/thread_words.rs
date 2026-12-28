//! What a thread's words and a coordinator's drafts are, held to the TypeScript's
//! (packages/runtime/tests/store/threads/threadWordVectors.test.ts).

mod support;

use std::collections::HashSet;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::drafts::{
    DraftStep, Drafted, Drafts, Followed, Step, WrittenPick, written_pick,
};
use althar_rt_store::items::change_words::{Entry, change_words, kept_lines_words, lines_of};
use althar_rt_store::items::last_done::clipped;
use althar_rt_store::items::transcript::pieces_of;
use althar_rt_store::last_message::{
    LAST_MESSAGE_COORDINATOR, LAST_MESSAGE_LEAD, LAST_MESSAGE_REVIEWER, LAST_MESSAGE_REVIEWING,
    RESTATE_START, RoundItem, points_back, restate_words, to_restate,
};
use althar_rt_store::missing_mcp::{missing_mcp_key, missing_mcp_line};
use serde::Serialize;

use support::home::{left_out, list, text};
use support::vectors;

fn as_json(value: &impl Serialize) -> Json {
    Json::from(serde_json::to_value(value).unwrap())
}

/// Each of a list's answers.
fn each<T: Into<Json>>(input: &Json, answer: impl Fn(&Json) -> T) -> Json {
    let all = list(Some(input)).iter();
    Json::List(all.map(|one| answer(one).into()).collect())
}

fn sized(one: &Json) -> (&str, usize) {
    let [line, Json::Number(most)] = list(Some(one)) else {
        panic!("{} has no length", one.text())
    };
    (text(line), *most as usize)
}

fn round_item(item: &Json) -> RoundItem<'_> {
    RoundItem {
        report: item.text_of("kind") == Some("report"),
        text: item.text_of("text").unwrap(),
        this_turn: item.get("thisTurn") == Some(&Json::Bool(true)),
    }
}

fn restated(round: &Json) -> Option<String> {
    let round: Vec<RoundItem<'_>> = list(Some(round)).iter().map(round_item).collect();
    to_restate(&round)
}

fn entry(said: &Json) -> Entry<'_> {
    Entry {
        key: said.text_of("key").unwrap(),
        change: said.get("change").unwrap(),
        comment: said.text_of("comment"),
        link: said.get("link").and_then(|link| link.text_of("url")),
        one_assignee: said.text_of("assignees") == Some("one"),
    }
}

fn issue_change(entries: &Json) -> Json {
    let entries: Vec<Entry<'_>> = list(Some(entries)).iter().map(entry).collect();
    let lines = entries.iter().map(|entry| {
        let lines = lines_of(entry);
        Json::List(lines.iter().map(Json::from).collect())
    });
    fields! { "lines" => Json::List(lines.collect()), "words" => change_words(&entries) }
}

fn picked(pick: &WrittenPick) -> Json {
    as_json(pick)
}

/// What a step of a turn of drafting said, where it says anything.
fn told(drafts: &mut Drafts, step: &Json) -> Json {
    let step = list(Some(step));
    let (name, rest) = (text(&step[0]), &step[1..]);
    match name {
        "began" => {
            let tool = match text(&rest[1]) {
                "draft_task" => Followed::DraftTask,
                _ => Followed::ProposePlan,
            };
            drafts.call_began(text(&rest[0]), tool, text(&rest[2]));
            Json::Null
        }
        "written" => {
            let picks = drafts.input_written(text(&rest[0]), &rest[1]);
            let (lead, review) = (picks.lead.as_ref(), picks.review.as_ref());
            let (lead, review) = (lead.map(picked), review.map(picked));
            fields! { "lead" if lead, "review" if review }
        }
        "resolved" => {
            let step = match text(&rest[1]) {
                "lead" => Step::Lead,
                _ => Step::Review,
            };
            let named = |name| rest[2].text_of(name).map(str::to_owned);
            let who = DraftStep {
                agent_id: named("agentId").unwrap(),
                model: named("model"),
                effort: named("effort"),
            };
            drafts.resolved(text(&rest[0]), step, who);
            Json::Null
        }
        "ended" => {
            drafts.call_ended(text(&rest[0]), rest[1] == Json::Bool(true));
            Json::Null
        }
        "drafted" => {
            drafts.drafted(Drafted {
                task_id: rest[0].text_of("taskId").unwrap(),
                slug: rest[0].text_of("slug").unwrap(),
                title: rest[0].text_of("title").unwrap(),
            });
            Json::Null
        }
        "held" => Json::Bool(drafts.held(text(&rest[0]))),
        "anyway" => Json::Bool(drafts.planned_anyway(text(&rest[0]))),
        "discarded" => {
            let all = list(rest.first()).iter();
            let all: HashSet<String> = all.map(|one| text(one).to_owned()).collect();
            Json::Bool(drafts.discarded(&all))
        }
        other => panic!("{other} isn't told here"),
    }
}

fn missing(left: &Json) -> Json {
    let left = left_out(left);
    let line = missing_mcp_line("The “big” one", &left);
    let said = |name| line.get(name).unwrap().clone();
    let (title, description, copy) = (said("title"), said("description"), said("copy"));
    let words = fields! { "title" => title, "description" => description, "copy" => copy };
    fields! { "words" => words, "key" => missing_mcp_key("worker", &left) }
}

#[test]
fn a_threads_words_are_the_typescripts() {
    for vector in vectors("threadWords.json") {
        let input = &vector.input;
        let made = match vector.name.as_str() {
            "last message: told" => fields! {
                "lead" => LAST_MESSAGE_LEAD,
                "reviewing" => LAST_MESSAGE_REVIEWING,
                "reviewer" => LAST_MESSAGE_REVIEWER,
                "coordinator" => LAST_MESSAGE_COORDINATOR,
                "restate" => restate_words("see above"),
                "start" => RESTATE_START,
            },
            "last message: points back" => each(input, |message| points_back(text(message))),
            "last message: to restate" => each(input, restated),
            "issue change: lines kept" => {
                each(input, |lines| kept_lines_words(list(Some(lines)).first()))
            }
            "last done: clipped" => each(input, |one| {
                let (line, most) = sized(one);
                clipped(line, most)
            }),
            "transcript: pieces" => each(input, |one| {
                let (line, budget) = sized(one);
                pieces_of(line, budget)
            }),
            "drafts: picks" => each(input, |pick| written_pick(Some(pick)).as_ref().map(picked)),
            name if name.starts_with("issue change: ") => issue_change(input),
            name if name.starts_with("missing mcp: ") => missing(input),
            name if name.starts_with("drafts: ") => {
                let mut drafts = Drafts::default();
                let after = list(Some(input)).iter().map(|step| {
                    let said = told(&mut drafts, step);
                    fields! { "drafts" => as_json(&drafts.drafts), "said" => said }
                });
                Json::List(after.collect())
            }
            other => panic!("{other} isn't asked here"),
        };
        let (made, theirs) = (made.text(), vector.output.text());
        assert_eq!(made, theirs, "{}", vector.name);
    }
}
