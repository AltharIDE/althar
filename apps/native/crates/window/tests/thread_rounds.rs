//! `tests/renderer/shared/thread/rounds.test.tsx`: a task's thread in rounds (ADR-042): each ask, then its lead's
//! acknowledgement, its work in one line, and its result with what its report showed; what the coordinator passed on, on
//! the person's side; Althar's housekeeping with the work, and its news a line of its own.
//!
//! Only a view can check the rest of that file, which renders the task's screen (`TaskView`): `a task's lead that is
//! signed out` (3 tests: the sign-in card, Try again, the ways on to a step's call), `what the person said, held for them
//! as its turn failed` (2: its Waiting for you line and its one Try again), and `a task's thread in rounds, on its
//! screen` (10: links to checks and their logs, the coordinator's ask on the person's side, the shots' collection and its
//! lightbox, Althar's news by name, a setup's line, a round at work under its time, the model each round names, the lead
//! thinking under its name). What they show is made of what is checked here.

mod thread_fixtures;

use std::collections::HashSet;

use althar_contract::ThreadItem;
use althar_window::shared::items::handed::Ran;
use althar_window::shared::thread::blocks::{Streaming, ThreadSource};
use althar_window::shared::thread::lines::fold_lines::Foldable;
use althar_window::shared::thread::model::{ToolKind, ToolState};
use althar_window::shared::thread::parts::{Part, ToolPart, ToolSkills};
use althar_window::shared::thread::rounds::{
    Round, RoundBlock, WorkStep, counts_of, rounds_of, shorter, without_shot_list,
};
use serde_json::{Value, json};
use thread_fixtures::*;

fn source(thread: &[ThreadItem], running: bool) -> ThreadSource<'_> {
    ThreadSource {
        items: thread,
        turn_running: running,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    }
}

fn read_at(thread: &[ThreadItem], running: bool, now: &str) -> Vec<RoundBlock> {
    rounds_of(
        &source(thread, running),
        &Streaming::new(),
        &|_| "just now".to_owned(),
        now,
    )
}

fn read(thread: &[ThreadItem], running: bool) -> Vec<RoundBlock> {
    read_at(thread, running, &at_min(60))
}

fn kinds(blocks: &[RoundBlock]) -> Vec<&'static str> {
    blocks.iter().map(Foldable::kind).collect()
}

fn round_at(blocks: &[RoundBlock], index: usize) -> &Round {
    blocks
        .iter()
        .filter_map(RoundBlock::as_round)
        .nth(index)
        .expect("a round")
}

fn first_round(blocks: &[RoundBlock]) -> &Round {
    round_at(blocks, 0)
}

fn steps_of(round: &Round) -> Vec<&'static str> {
    round
        .work
        .as_ref()
        .map(|work| work.steps.iter().map(WorkStep::kind).collect())
        .unwrap_or_default()
}

fn picture(digest: &str, name: &str) -> Value {
    json!({ "digest": digest, "mediaType": "image/png", "bytes": 1201, "width": 1440, "height": 900, "name": name, "unkept": null })
}

#[test]
fn a_tasks_thread_in_rounds_answers_an_ask_with_what_the_lead_said_first_its_work_in_one_line_and_what_it_said_last()
 {
    let thread = [
        when(&you("Add a retry"), 0),
        when(&says("On it: the retry goes in the payment call."), 1),
        when(
            &tool(
                json!({ "title": "Read checkout.ts", "locations": [{ "path": "/w/kestrel/src/checkout.ts" }] }),
            ),
            2,
        ),
        when(&says("Found the call."), 3),
        when(
            &tool(
                json!({ "title": "Edit checkout.ts", "toolKind": "edit", "locations": [{ "path": "/w/kestrel/src/checkout.ts" }] }),
            ),
            4,
        ),
        when(
            &tool(json!({ "title": "npm test", "toolKind": "execute", "command": "npm test" })),
            5,
        ),
        when(&says("Done: it retries once."), 9),
    ];
    let shown = read(&thread, false);
    assert_eq!(kinds(&shown), ["you", "round"]);
    let round = first_round(&shown);
    assert_eq!(
        round.ack.as_ref().unwrap().text,
        "On it: the retry goes in the payment call."
    );
    assert_eq!(
        round.result.as_ref().unwrap().text,
        "Done: it retries once."
    );
    // What it said on the way is with its work.
    assert_eq!(steps_of(round), ["tool", "message", "tool", "tool"]);
    let work = round.work.as_ref().unwrap();
    assert_eq!(work.counts, "edited 1 file, read 1 file, ran 1 command");
    assert_eq!(work.took, "7m 0s");
}

#[test]
fn a_tasks_thread_in_rounds_keeps_a_round_from_before_models_were_recorded_without_one_to_be_named_as_it_was()
 {
    let thread = [you("Go"), says("Done.")];
    assert_eq!(first_round(&read(&thread, false)).model, None);
}

#[test]
fn a_tasks_thread_in_rounds_takes_no_acknowledgement_from_what_the_lead_said_only_after_changing_something_or_long_after()
 {
    let late = [
        you("Go"),
        when(&tool(json!({})), 0),
        when(&says("Reading."), 5),
        when(&says("Done."), 6),
    ];
    assert!(first_round(&read(&late, false)).ack.is_none());
    let changed = [
        you("Go"),
        when(&tool(json!({ "toolKind": "edit" })), 0),
        when(&says("Edited."), 1),
        when(&says("Done."), 2),
    ];
    assert!(first_round(&read(&changed, false)).ack.is_none());
}

#[test]
fn a_tasks_thread_in_rounds_makes_its_report_the_result_where_it_came_after_what_it_said_and_keeps_what_it_said_after_a_report_after_it()
 {
    let thread = [
        you("Add a retry"),
        tool(json!({})),
        says("Handing it in."),
        step(json!({ "built": "Checkout retries once." })),
        says("That’s it: try it with the network off."),
    ];
    let shown = read(&thread, false);
    let round = first_round(&shown);
    assert_eq!(
        round.report.as_ref().unwrap().result.built.as_deref(),
        Some("Checkout retries once.")
    );
    assert_eq!(
        round.result.as_ref().unwrap().text,
        "That’s it: try it with the network off."
    );
    let handed = [
        you("Go"),
        tool(json!({})),
        says("Handing it in."),
        step(json!({ "built": "Done." })),
    ];
    let shown = read(&handed, false);
    let round = first_round(&shown);
    assert!(round.result.is_none());
    assert!(steps_of(round).contains(&"message"));
}

#[test]
fn a_tasks_thread_in_rounds_never_loses_a_report_a_second_with_no_ask_between_them_closes_the_firsts_round()
 {
    let thread = [
        you("Prototype it"),
        tool(json!({})),
        step(json!({ "built": "Seven directions." })),
        says("Committing it."),
        tool(json!({ "title": "git commit", "toolKind": "execute", "command": "git commit" })),
        step(json!({ "built": "A switcher." })),
        says("Here it is."),
    ];
    let shown = read(&thread, false);
    let built: Vec<_> = shown
        .iter()
        .filter_map(RoundBlock::as_round)
        .map(|round| round.report.as_ref().unwrap().result.built.clone().unwrap())
        .collect();
    assert_eq!(built, ["Seven directions.", "A switcher."]);
    assert!(round_at(&shown, 0).result.is_none());
    assert_eq!(
        round_at(&shown, 1).ack.as_ref().unwrap().text,
        "Committing it."
    );
    assert_eq!(
        round_at(&shown, 1).result.as_ref().unwrap().text,
        "Here it is."
    );
}

#[test]
fn a_tasks_thread_in_rounds_keeps_what_the_lead_handed_over_on_the_way_with_its_result_or_under_its_work_while_there_is_none()
 {
    let found = picture(&"e".repeat(64), "found.png");
    let names = |handed: &althar_window::shared::items::handed::Handed| -> Vec<String> {
        handed.pictures.iter().map(|one| one.name.clone()).collect()
    };
    let thread = [
        you("Look"),
        tool(json!({ "toolKind": "edit" })),
        hands(
            "Here is what I found.",
            json!({ "pictures": [found.clone()] }),
        ),
        tool(json!({})),
        says("Reported."),
    ];
    let shown = read(&thread, false);
    let done = first_round(&shown);
    assert_eq!(names(&done.result.as_ref().unwrap().handed), ["found.png"]);
    assert!(done.handed.pictures.is_empty());
    let going = [
        you("Look"),
        tool(json!({ "toolKind": "edit" })),
        hands("Here is what I found.", json!({ "pictures": [found] })),
        tool(json!({})),
    ];
    let shown = read(&going, true);
    let going = first_round(&shown);
    assert!(going.result.is_none());
    assert_eq!(names(&going.handed), ["found.png"]);
}

#[test]
fn a_tasks_thread_in_rounds_says_while_it_works_what_it_is_doing_now_its_latest_step_and_what_it_writes_now_stands_apart_where_its_result_will()
 {
    let thread = [
        you("Go"),
        when(&says("On it."), 0),
        when(&tool(json!({ "toolKind": "edit" })), 1),
        when(&says("Now the tests, then the docs:"), 2),
        when(
            &tool(json!({ "title": "Read checkout.ts", "toolKind": "read" })),
            3,
        ),
    ];
    let shown = read(&thread, true);
    let live = first_round(&shown);
    assert!(live.live);
    assert_eq!(live.ack.as_ref().unwrap().text, "On it.");
    assert!(live.result.is_none() && live.writing.is_none());
    // Its latest call, as it runs, by its kind; what it said on the way is in its work, not on the line.
    let doing = live.work.as_ref().unwrap().doing.as_ref().unwrap();
    assert_eq!(
        (doing.tool, doing.text.as_str()),
        (Some(ToolKind::Read), "Reading checkout.ts")
    );
    assert!(
        live.work
            .as_ref()
            .unwrap()
            .steps
            .iter()
            .any(|step| matches!(
                step,
                WorkStep::Part(Part::Message(message)) if message.text.starts_with("Now the tests")
            ))
    );
    // Thinking, by its latest heading where it has one; else Thinking.
    let thinking = [
        you("Go"),
        when(&thinks("**Finding the poll**\n\nIt is in Follow.ts."), 0),
    ];
    let shown = read(&thinking, true);
    let doing = first_round(&shown)
        .work
        .as_ref()
        .unwrap()
        .doing
        .clone()
        .unwrap();
    assert_eq!(
        (doing.tool, doing.text.as_str()),
        (None, "Finding the poll")
    );
    let plain = [you("Go"), when(&thinks("Where is the poll?"), 0)];
    let shown = read(&plain, true);
    let doing = first_round(&shown)
        .work
        .as_ref()
        .unwrap()
        .doing
        .clone()
        .unwrap();
    assert_eq!((doing.tool, doing.text.as_str()), (None, "Thinking"));
    // Writing: what it writes stands apart, its acknowledgement-to-be among it, and no step is said.
    let started = [you("Go"), when(&says("On it."), 0)];
    let shown = read(&started, true);
    let round = first_round(&shown);
    let work = round.work.as_ref().expect("a line, at work");
    assert!(work.steps.is_empty());
    assert!(round.ack.is_none());
    assert_eq!(round.writing.as_ref().unwrap().text, "On it.");
    assert!(work.doing.is_none());
    assert!(!round.answered);
}

#[test]
fn a_tasks_thread_in_rounds_folds_its_work_as_it_writes_after_its_report_its_answer_and_stays_one_round_from_its_report_until_then()
 {
    let before = vec![
        you("Go"),
        when(&says("On it."), 0),
        when(&tool(json!({ "toolKind": "edit" })), 1),
        when(
            &step(json!({ "summary": "Done.", "agentId": "claude-code" })),
            2,
        ),
    ];
    // Reported, not yet answering: one round, still at work, its report's words held for its answer.
    let shown = read(&before, true);
    let reported: Vec<&Round> = shown.iter().filter_map(RoundBlock::as_round).collect();
    assert_eq!(reported.len(), 1);
    assert!(reported[0].live && !reported[0].answered);
    assert_eq!(reported[0].report.as_ref().unwrap().result.summary, "Done.");
    // Answering: its work folds, timed until its report.
    let mut answering = before.clone();
    answering.push(when(&says("It works now."), 30));
    let shown = read(&answering, true);
    let round = first_round(&shown);
    assert!(round.live && round.answered);
    assert_eq!(round.writing.as_ref().unwrap().text, "It works now.");
    assert_eq!(round.work.as_ref().unwrap().took, "1m 0s");
}

#[test]
fn a_tasks_thread_in_rounds_times_a_turn_that_has_said_nothing_yet_after_a_restart_from_nothing_before_it_not_from_the_round_althar_stopped()
 {
    // Stopped mid-round, started again the next day: the lead's turn runs, and hasn't said anything yet.
    let day = 24 * 60;
    let thread = [
        you("Go"),
        when(&tool(json!({ "toolKind": "edit" })), 0),
        when(&says("Now the tests."), 5),
        when(
            &notice(
                json!({ "source": "runtime", "title": "Carried on after Althar restarted." }),
                None,
            ),
            day,
        ),
    ];
    let shown = read_at(&thread, true, &at_min(day + 1));
    let stopped = first_round(&shown);
    assert!(!stopped.live);
    assert_eq!(stopped.work.as_ref().unwrap().took, "5m 0s");
    assert!(
        !shown
            .iter()
            .any(|block| matches!(block, RoundBlock::Round(round) if round.live))
    );
    // Housekeeping of Althar's is part of the round, which goes on.
    let aside = [
        you("Go"),
        when(&tool(json!({})), 0),
        when(
            &notice(
                json!({ "source": "runtime", "role": "aside", "title": "Its turn ended before it could do anything." }),
                None,
            ),
            1,
        ),
    ];
    assert!(first_round(&read_at(&aside, true, &at_min(3))).live);
    // What the person said and the lead read starts the turn that runs now.
    let answered = [
        you("Go"),
        when(&tool(json!({})), 0),
        when(&you("And the docs."), 30),
    ];
    assert!(!first_round(&read_at(&answered, true, &at_min(31))).live);
}

fn asked_at(thread: &[ThreadItem], opened_at: Option<&str>) -> Vec<RoundBlock> {
    let started = at_min(50);
    let source = ThreadSource {
        turn_started: Some(&started),
        opened_at,
        ..source(thread, true)
    };
    let now = jiff::Timestamp::from_millisecond(
        started.parse::<jiff::Timestamp>().unwrap().as_millisecond() + 12_000,
    )
    .unwrap()
    .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
    .to_string();
    rounds_of(&source, &Streaming::new(), &|_| "just now".to_owned(), &now)
}

#[test]
fn a_tasks_thread_in_rounds_holds_the_leads_reply_while_it_has_said_nothing_since_it_was_asked_and_leaves_the_round_before_it_over()
 {
    let answered = vec![
        when(&you("Go"), 0),
        when(&tool(json!({})), 1),
        when(&says("Done."), 2),
    ];
    let plus = |more: Vec<ThreadItem>| {
        let mut thread = answered.clone();
        thread.extend(more);
        thread
    };
    let again = asked_at(&plus(vec![when(&you("And the docs?"), 50)]), None);
    assert_eq!(kinds(&again), ["you", "round", "you", "waiting"]);
    let over = first_round(&again);
    assert!(!over.live);
    assert_eq!(over.result.as_ref().unwrap().text, "Done.");
    let work = over.work.as_ref().unwrap();
    assert!(!work.live);
    assert_eq!(work.took, "1m 0s");
    let RoundBlock::Block(althar_window::shared::thread::blocks::Block::Waiting(waiting)) =
        again.last().unwrap()
    else {
        panic!("waiting")
    };
    assert_eq!(
        (waiting.took.as_deref(), waiting.slow),
        (Some("12s"), false)
    );
    // A step's note keeps its raw answer apart from its line, and its links by label: both reach the line that draws it.
    let note = notice(
        json!({
            "source": "runtime", "title": "Asked ana to review #698",
            "links": [{ "label": "#698", "url": "https://github.com/a/b/pull/698" }],
            "details": "{\n  \"status\": 200\n}",
        }),
        None,
    );
    let shown = asked_at(&plus(vec![step(json!({})), when(&note, 50)]), None);
    let line = shown
        .iter()
        .find_map(|block| match block {
            RoundBlock::Althar(line) => Some(line),
            _ => None,
        })
        .expect("a line");
    assert_eq!(line.text, "Asked ana to review #698");
    let links = line.links.as_ref().unwrap();
    assert_eq!(
        (links[0].label.as_str(), links[0].url.as_str()),
        ("#698", "https://github.com/a/b/pull/698")
    );
    assert_eq!(line.details.as_deref(), Some("{\n  \"status\": 200\n}"));
    // A merge-queue send-back's failed jobs' logs reach its line too, to fold under it; its words stay one short line.
    let logs = json!([{ "name": "test", "url": "https://ci/1", "log": "FAIL limit.test.ts", "missing": null }]);
    let taken = notice(
        json!({ "source": "runtime", "title": "The merge queue took PR #1 out: test failed.", "logs": logs }),
        None,
    );
    let shown = asked_at(&plus(vec![step(json!({})), when(&taken, 50)]), None);
    let line = shown
        .iter()
        .find_map(|block| match block {
            RoundBlock::Althar(line) => Some(line),
            _ => None,
        })
        .expect("a line");
    assert_eq!(line.text, "The merge queue took PR #1 out: test failed.");
    assert_eq!(
        serde_json::to_value(line.logs.as_ref().unwrap()).unwrap(),
        logs
    );
    // What the coordinator passed on is waited on as well, after a report too.
    let passed = notice(
        json!({ "source": "runtime", "title": "From the coordinator:", "description": "Ship it.", "role": "relayed" }),
        None,
    );
    assert_eq!(
        kinds(&asked_at(
            &plus(vec![step(json!({})), when(&passed, 50)]),
            None
        )),
        ["you", "round", "relayed", "waiting"]
    );
    // Writing on after its report, the lead's round is at work, with nothing waited for.
    let reported = asked_at(&plus(vec![step(json!({}))]), None);
    assert!(!kinds(&reported).contains(&"waiting"));
    assert!(first_round(&reported).live);
    // The task's request, above its items, is what its first turn answers; once a report is in, it has been answered.
    let opened = at_min(50);
    let branch = [when(
        &notice(
            json!({ "source": "runtime", "title": "On a branch of its own" }),
            None,
        ),
        0,
    )];
    assert_eq!(
        asked_at(&branch, Some(&opened)).last().unwrap().kind(),
        "waiting"
    );
    assert_eq!(
        kinds(&asked_at(&[step(json!({}))], Some(&opened))),
        ["round"]
    );
}

#[test]
fn a_tasks_thread_in_rounds_places_what_the_coordinator_passed_on_as_an_ask_by_its_role_or_before_roles_its_title()
 {
    let thread = [
        notice(
            json!({
                "source": "runtime", "title": "From the coordinator:",
                "description": "One more round, from the person: they want it live.", "role": "relayed",
            }),
            None,
        ),
        says("Got it."),
        notice(
            json!({ "source": "runtime", "title": "From the coordinator:", "description": "Leave the server running." }),
            None,
        ),
    ];
    let shown = read(&thread, false);
    let RoundBlock::Relayed { title, body, .. } = &shown[0] else {
        panic!("relayed")
    };
    assert_eq!(title.as_deref(), Some("One more round"));
    assert_eq!(body, "they want it live.");
    let RoundBlock::Relayed { title, body, .. } = &shown[2] else {
        panic!("relayed")
    };
    assert_eq!(title, &None);
    assert_eq!(body, "Leave the server running.");
}

#[test]
fn a_tasks_thread_in_rounds_keeps_althars_housekeeping_with_the_work_and_says_its_news_in_a_line_files_counted()
 {
    let thread = [
        you("Go"),
        tool(json!({})),
        notice(
            json!({ "source": "runtime", "title": "Branch made.", "role": "aside" }),
            None,
        ),
        notice(
            json!({ "source": "runtime", "title": "This task’s work is on a branch of its own now, althar/x." }),
            None,
        ),
        tool(json!({})),
        notice(
            json!({
                "source": "runtime", "title": "PR #157 conflicts with main, in a/b.ts, c/d.ts, e.tsx.",
                "description": "Althar asked the lead to resolve it.",
            }),
            None,
        ),
        notice(
            json!({ "source": "runtime", "severity": "warning", "title": "The lead couldn’t resolve the conflict with main." }),
            None,
        ),
    ];
    let shown = read(&thread, false);
    let round = first_round(&shown);
    assert_eq!(
        steps_of(round)
            .iter()
            .filter(|kind| **kind == "aside")
            .count(),
        2
    );
    let news: Vec<_> = shown
        .iter()
        .filter_map(|block| match block {
            RoundBlock::Althar(line) => Some(line),
            _ => None,
        })
        .collect();
    assert_eq!(
        news.iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>(),
        [
            "PR #157 conflicts with main, in 3 files. Althar asked the lead to resolve it.",
            "The lead couldn’t resolve the conflict with main."
        ]
    );
    assert_eq!(
        news.iter()
            .map(|line| line.tone.as_str())
            .collect::<Vec<_>>(),
        ["info", "warning"]
    );
    // Housekeeping before any round goes in the next one's work.
    let first = [
        notice(
            json!({ "source": "runtime", "title": "Branch.", "role": "aside" }),
            None,
        ),
        tool(json!({})),
    ];
    assert_eq!(steps_of(first_round(&read(&first, false)))[0], "aside");
}

#[test]
fn a_tasks_thread_in_rounds_says_in_the_open_the_error_a_turn_ended_with_and_keeps_the_agents_other_notices_with_its_work()
 {
    let thread = [
        you("Go"),
        tool(json!({})),
        notice(
            json!({ "title": "Context is filling up", "severity": "warning" }),
            Some("claude-code"),
        ),
        notice(
            json!({ "title": "Claude Code couldn’t answer.", "severity": "error" }),
            Some("claude-code"),
        ),
    ];
    let shown = read(&thread, false);
    let round = first_round(&shown);
    assert_eq!(
        round.failed.as_ref().unwrap().text,
        "Claude Code couldn’t answer."
    );
    let Some(WorkStep::Aside { text, .. }) = round.work.as_ref().unwrap().steps.last() else {
        panic!("an aside")
    };
    assert_eq!(text, "Context is filling up");
}

#[test]
fn a_tasks_thread_in_rounds_gives_a_review_its_own_voice_a_pull_request_a_line_and_a_report_with_no_round_its_own()
 {
    let thread = [
        step(json!({ "step": "review", "verdict": "changes_requested", "agentId": "codex" })),
        step(json!({ "step": "settle", "summary": "Settled.", "agentId": "claude-code" })),
        step(json!({ "step": "publish", "summary": "" })),
    ];
    let shown = read(&thread, false);
    assert_eq!(kinds(&shown), ["verdict", "round", "published"]);
    let round = first_round(&shown);
    assert_eq!(round.agent_id.as_deref(), Some("claude-code"));
    assert_eq!(round.report.as_ref().unwrap().result.summary, "Settled.");
}

#[test]
fn a_tasks_thread_in_rounds_draws_no_fold_for_a_turn_that_said_and_did_nothing_a_person_could_see()
{
    let empty = [
        you("Catch me up"),
        when(&says("  "), 1),
        when(&thinks(""), 1),
    ];
    assert_eq!(kinds(&read(&empty, false)), ["you"]);
    // Its reply, as a turn of its own, is the round: on its own agent, and the fold counts from there.
    let replied = [
        when(&you("Catch me up"), 0),
        when(&says_as("", "codex"), 1),
        when(&thinks_as("", "codex"), 1),
        when(&says("You asked for a leaner card."), 5),
    ];
    let shown = read(&replied, false);
    assert_eq!(kinds(&shown), ["you", "round"]);
    let round = first_round(&shown);
    assert_eq!(round.agent_id.as_deref(), Some("claude-code"));
    assert!(round.work.is_none());
    assert_eq!(
        round.result.as_ref().unwrap().text,
        "You asked for a leaner card."
    );
    // An empty message among a turn's real work isn't a step of it.
    let mixed = [
        when(&you("Go"), 0),
        when(&says(""), 1),
        when(&tool(json!({})), 2),
        when(&says("Done."), 3),
    ];
    let shown = read(&mixed, false);
    assert_eq!(steps_of(first_round(&shown)), ["tool"]);
    assert_eq!(first_round(&shown).work.as_ref().unwrap().took, "1m 0s");
}

#[test]
fn a_tasks_thread_in_rounds_keeps_the_turn_at_work_as_a_round_while_it_has_said_nothing_yet() {
    let thread = [when(&you("Go"), 0), when(&says(""), 1)];
    assert!(first_round(&read(&thread, true)).live);
}

#[test]
fn a_tasks_thread_in_rounds_says_one_line_of_a_task_its_lead_started_and_none_of_another_tasks_news()
 {
    let thread = [
        when(&you("Split it"), 0),
        when(&tool(json!({})), 1),
        when(
            &notice(
                json!({
                    "source": "runtime", "title": "Started “Retry the checkout”",
                    "task": { "taskId": "t2", "slug": "retry-the-checkout", "title": "Retry the checkout", "threadId": "th2" },
                }),
                Some("claude-code"),
            ),
            2,
        ),
        when(&says("Started it."), 3),
    ];
    let shown = read(&thread, false);
    let lines: Vec<_> = shown
        .iter()
        .filter_map(|block| match block {
            RoundBlock::Althar(line) => Some(line),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].task,
        Some(("th2".to_owned(), "Retry the checkout".to_owned()))
    );
}

fn skill_step(
    id: &str,
    tool_kind: ToolKind,
    names: &[&str],
    reported: bool,
    state: ToolState,
) -> WorkStep {
    WorkStep::Part(Part::Tool(Box::new(ToolPart {
        id: id.to_owned(),
        tool_kind,
        verb: String::new(),
        target: id.to_owned(),
        state,
        command: None,
        label: None,
        skills: Some(ToolSkills {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            reported,
        }),
        why: None,
        refused: None,
        server: None,
        allowed_by: None,
        answered_from: None,
        ran: None::<Ran>,
        exit: None,
        touches: Vec::new(),
        mcp: None,
        web: None,
        sub_agent: None,
        parent: None,
        pictures: Vec::new(),
        files: Vec::new(),
    })))
}

#[test]
fn a_tasks_thread_in_rounds_counts_work_in_the_words_a_person_uses_and_says_what_it_is_on_shortly()
{
    assert_eq!(counts_of(&[]), "");
    let done = ToolState::Done;
    assert_eq!(
        counts_of(&[
            skill_step("a", ToolKind::Skill, &["mine"], true, done),
            skill_step("b", ToolKind::Skill, &["mine"], true, done),
            skill_step("c", ToolKind::Skill, &["stopped"], true, ToolState::Failed),
            skill_step("d", ToolKind::Skill, &["read-one"], false, done),
            skill_step("e", ToolKind::Run, &["read-two"], false, done),
        ]),
        "loaded 1 skill, read 2 skills, ran 1 command"
    );
    assert_eq!(
        shorter("Conflicts, in one/file.ts. Asked."),
        "Conflicts, in one/file.ts. Asked."
    );
}

#[test]
fn a_tasks_thread_in_rounds_keeps_pictures_the_lead_showed_open_in_its_round_where_it_showed_them_never_in_its_work()
 {
    let light =
        json!({ "caption": "Settings, light", "picture": picture(&"a".repeat(64), "light.png") });
    let dark =
        json!({ "caption": "Settings, dark", "picture": picture(&"b".repeat(64), "dark.png") });
    // With no step open, after its plan: shown, then said.
    let thread = [
        when(&you("Can I see more screenshots?"), 0),
        when(
            &tool(json!({ "title": "npx playwright test", "toolKind": "execute" })),
            1,
        ),
        when(
            &tool(json!({ "title": "show_pictures", "toolKind": "other" })),
            2,
        ),
        when(&shows(json!([light.clone(), dark])), 2),
        when(&says("Those are the six states."), 3),
    ];
    let shown = read(&thread, false);
    let before = first_round(&shown);
    let captions = |parts: &[Part]| -> Vec<Vec<String>> {
        parts
            .iter()
            .filter_map(|part| match part {
                Part::Pictures { pictures, .. } => Some(
                    pictures
                        .iter()
                        .map(|one| one.caption.clone())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        captions(&before.shown.before),
        [["Settings, light", "Settings, dark"]]
    );
    assert!(before.shown.after.is_empty());
    assert_eq!(steps_of(before), ["tool", "tool"]);
    // Said, then shown: after what it said.
    let after = [
        when(&you("Show me"), 0),
        when(&says("Here they are:"), 1),
        when(&shows(json!([light])), 2),
    ];
    let shown = read(&after, false);
    let round = first_round(&shown);
    assert_eq!(round.result.as_ref().unwrap().text, "Here they are:");
    assert!(round.shown.before.is_empty());
    assert_eq!(
        captions(&round.shown.after)
            .iter()
            .map(Vec::len)
            .collect::<Vec<_>>(),
        [1]
    );
}

#[test]
fn a_tasks_thread_in_rounds_drops_a_table_of_the_shots_shown_under_a_message_with_the_line_that_brings_it_in_and_keeps_any_other_table()
 {
    let listed = [
        "Here it is.",
        "",
        "**Screenshots** (in `.althar/shots/`)",
        "",
        "| # | Caption |",
        "|---|---|",
        "| A1 | The first |",
        "| A2 | The second |",
        "",
        "Try it.",
    ]
    .join("\n");
    let names: HashSet<String> = ["A1".to_owned(), "A2".to_owned()].into();
    assert_eq!(
        without_shot_list(&listed, &names),
        ["Here it is.", "", "Try it."].join("\n")
    );
    let real = "| Setting | Where |\n|---|---|\n| Keep awake | Work on this Mac |";
    let a1: HashSet<String> = ["A1".to_owned()].into();
    assert_eq!(without_shot_list(real, &a1), real);
    assert_eq!(without_shot_list(&listed, &HashSet::new()), listed);
    assert_eq!(
        without_shot_list("Shots below:\n| A1 | x |\n|---|---|\n| A1 | y |", &a1),
        ""
    );
}
