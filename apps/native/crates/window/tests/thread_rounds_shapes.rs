//! `tests/renderer/shared/thread/roundsShapes.test.ts`: a task's thread in rounds (ADR-042), in shapes its screen's tests
//! don't make: reports one after another with nothing between, what the coordinator passed on with no words of its own
//! apart, setup that went through mid-round, and what a lead looked at.

mod thread_fixtures;

use std::collections::HashSet;

use althar_contract::ThreadItem;
use althar_window::shared::thread::blocks::{Streaming, ThreadSource};
use althar_window::shared::thread::model::{Streamed, StreamedKind};
use althar_window::shared::thread::rounds::{
    Round, RoundBlock, WorkStep, rounds_of, shorter, without_shot_list,
};
use serde_json::{Value, json};
use thread_fixtures::*;

fn read_at(thread: &[ThreadItem], running: bool, now: &str) -> Vec<RoundBlock> {
    let source = ThreadSource {
        items: thread,
        turn_running: running,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    rounds_of(&source, &Streaming::new(), &|_| "just now".to_owned(), now)
}

fn read(thread: &[ThreadItem], running: bool) -> Vec<RoundBlock> {
    read_at(thread, running, &at_min(60))
}

fn rounds(blocks: &[RoundBlock]) -> Vec<&Round> {
    blocks.iter().filter_map(RoundBlock::as_round).collect()
}

fn kinds(blocks: &[RoundBlock]) -> Vec<&'static str> {
    use althar_window::shared::thread::lines::fold_lines::Foldable;
    blocks.iter().map(Foldable::kind).collect()
}

fn shot() -> Value {
    json!({ "digest": "c".repeat(64), "mediaType": "image/png", "bytes": 1201, "width": 1440, "height": 900, "name": "home.png", "unkept": null })
}

fn steps_of(round: &Round) -> Vec<&'static str> {
    round
        .work
        .as_ref()
        .map(|work| work.steps.iter().map(WorkStep::kind).collect())
        .unwrap_or_default()
}

#[test]
fn a_tasks_rounds_counts_the_screenshots_its_lead_looked_at_apart_from_the_files_it_read() {
    let thread = [
        you("Check the page"),
        when(
            &tool(
                json!({ "title": "Read home.png", "locations": [{ "path": "/w/kestrel/home.png" }], "pictures": [shot()] }),
            ),
            1,
        ),
        when(
            &tool(
                json!({ "title": "Read app.ts", "locations": [{ "path": "/w/kestrel/src/app.ts" }] }),
            ),
            2,
        ),
        when(&says("It looks right."), 3),
    ];
    let shown = read(&thread, false);
    let round = rounds(&shown)[0];
    assert_eq!(
        round.work.as_ref().unwrap().counts,
        "read 1 file, looked at 1 screenshot"
    );
}

#[test]
fn a_tasks_rounds_closes_a_round_at_each_report_that_follows_another_with_nothing_between_so_none_is_lost()
 {
    let first = step(json!({ "summary": "First." }));
    let second = step(json!({ "summary": "Second." }));
    let third = step(json!({ "summary": "Third." }));
    let thread = [
        you("Go"),
        when(&says("Done."), 1),
        when(&first, 2),
        when(&second, 3),
        when(&third, 4),
    ];
    let shown = read(&thread, false);
    let all = rounds(&shown);
    let said: Vec<&str> = all
        .iter()
        .map(|round| round.report.as_ref().unwrap().result.summary.as_str())
        .collect();
    assert_eq!(said, ["First.", "Second.", "Third."]);
    // The rounds after the first did nothing of their own: they stand by their reports.
    let ids = [
        althar_window::shared::items::model::id_of(&second),
        althar_window::shared::items::model::id_of(&third),
    ];
    for (round, id) in all[1..].iter().zip(ids) {
        assert_eq!(round.id, id);
        assert!(round.work.is_none());
    }
}

#[test]
fn a_tasks_rounds_places_what_the_coordinator_passed_on_by_its_title_alone_where_it_has_no_words_apart()
 {
    let shown = read(
        &[notice(
            json!({ "source": "runtime", "title": "From the coordinator: Also cover the refunds.", "description": null, "role": "relayed" }),
            None,
        )],
        false,
    );
    let RoundBlock::Relayed { title, body, .. } = &shown[0] else {
        panic!("relayed")
    };
    assert_eq!(title, &None);
    assert_eq!(body, "Also cover the refunds.");
}

#[test]
fn a_tasks_rounds_keeps_a_setup_that_went_through_in_the_middle_of_a_round_with_that_rounds_work() {
    let done =
        json!({ "at": at_min(2), "code": 0, "timedOut": false, "stopped": false, "last": null });
    let thread = [
        you("Go"),
        when(&tool(json!({})), 1),
        when(&setup(json!({ "ended": done })), 2),
        when(&says("Done."), 3),
    ];
    let shown = read(&thread, false);
    let round = rounds(&shown)[0];
    assert_eq!(steps_of(round), ["tool", "aside"]);
    let Some(WorkStep::Aside { text, .. }) = round.work.as_ref().unwrap().steps.last() else {
        panic!("an aside")
    };
    assert_eq!(text, "Installed dependencies in kestrel");
    // Its line in the round's work says what it cloned from the person's checkout first.
    let thread = [
        you("Go"),
        when(&tool(json!({})), 1),
        when(
            &setup(json!({ "cloned": ["node_modules"], "ended": done })),
            2,
        ),
    ];
    let shown = read(&thread, false);
    let Some(WorkStep::Aside { text, .. }) = rounds(&shown)[0].work.as_ref().unwrap().steps.last()
    else {
        panic!("an aside")
    };
    assert_eq!(
        text,
        "Installed dependencies in kestrel · cloned node_modules from your checkout"
    );
}

#[test]
fn a_tasks_rounds_stands_a_setup_that_exited_0_but_couldnt_copy_a_file_it_names_apart_from_the_round_as_failed()
 {
    let missed = json!({ "at": at_min(2), "code": 0, "timedOut": false, "stopped": false, "last": "Not in the checkout: .env", "missing": [".env"] });
    let thread = [
        you("Go"),
        when(&tool(json!({})), 1),
        when(&setup(json!({ "ended": missed })), 2),
        when(&says("Done."), 3),
    ];
    let shown = read(&thread, false);
    assert_eq!(kinds(&shown), ["you", "round", "setup", "round"]);
    assert!(
        !rounds(&shown)
            .iter()
            .any(|round| steps_of(round).contains(&"aside"))
    );
}

#[test]
fn a_tasks_rounds_reads_streamed_text_the_store_holds_already_from_the_store_not_from_when_it_streamed()
 {
    let said = when(&says("Done."), 5);
    let id = althar_window::shared::items::model::id_of(&said).to_owned();
    let streaming = Streaming::from([(
        id,
        Streamed {
            kind: StreamedKind::AgentMessage,
            agent_id: "claude-code".to_owned(),
            text: "Do".to_owned(),
            sequence: 1.0,
            at: at_min(1),
        },
    )]);
    let thread = [you("Go"), when(&tool(json!({})), 0), said];
    let source = ThreadSource {
        items: &thread,
        worktree: Some("/w/kestrel"),
        ..ThreadSource::default()
    };
    let shown = rounds_of(&source, &streaming, &|_| "just now".to_owned(), &at_min(60));
    assert_eq!(rounds(&shown)[0].work.as_ref().unwrap().took, "5m 0s");
}

fn findings() -> Value {
    json!([{ "severity": "major", "file": null, "line": null, "claim": "The retry never stops." }])
}

fn review(round: u32, minutes: i64) -> ThreadItem {
    when(
        &step(
            json!({ "step": "review", "round": round, "verdict": "changes_requested", "agentId": "codex", "findings": findings() }),
        ),
        minutes,
    )
}

fn settle(round: u32, minutes: i64, said: &str) -> Vec<ThreadItem> {
    vec![
        when(
            &tool(json!({ "title": "Edit retry.ts", "toolKind": "edit" })),
            minutes,
        ),
        when(
            &step(json!({ "step": "settle", "round": round, "summary": said })),
            minutes + 1,
        ),
        when(&says(said), minutes + 1),
    ]
}

fn reviewed_thread() -> Vec<ThreadItem> {
    let mut thread = vec![
        you("Add a retry"),
        when(&tool(json!({})), 1),
        when(
            &step(json!({ "step": "implement", "summary": "Added it." })),
            2,
        ),
        when(&says("Added it."), 2),
        review(0, 5),
    ];
    thread.extend(settle(0, 6, "Capped it."));
    thread.push(review(1, 10));
    thread.extend(settle(1, 11, "Named it better."));
    thread
}

#[test]
fn reviews_and_the_lead_settling_them_folds_the_round_that_settled_a_review_into_the_reviews_line_once_a_later_round_handed_over_and_keeps_the_latest_open()
 {
    let shown = read(&reviewed_thread(), false);
    assert_eq!(
        kinds(&shown),
        ["you", "round", "verdict", "verdict", "round"]
    );
    let verdicts: Vec<_> = shown
        .iter()
        .filter_map(|block| match block {
            RoundBlock::Verdict(verdict) => Some(verdict),
            _ => None,
        })
        .collect();
    let settled = verdicts[0].settle.as_ref().expect("a round settled it");
    assert_eq!(settled.result.as_ref().unwrap().text, "Capped it.");
    assert!(verdicts[1].settle.is_none());
    assert_eq!(
        rounds(&shown).last().unwrap().result.as_ref().unwrap().text,
        "Named it better."
    );
}

#[test]
fn reviews_and_the_lead_settling_them_leaves_a_review_with_no_round_settling_it_after_it_or_one_still_at_work_as_it_is()
 {
    let thread = reviewed_thread();
    let settled = |blocks: &[RoundBlock]| -> Vec<bool> {
        blocks
            .iter()
            .filter_map(|block| match block {
                RoundBlock::Verdict(verdict) => Some(verdict.settle.is_some()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(settled(&read(&thread[..5], false)), [false]);
    // The lead still settling the second review: the first's settling folds, the round at work stands open.
    let mut working = thread[..10].to_vec();
    working.push(when(&tool(json!({ "status": "in_progress" })), 11));
    let shown = read(&working, true);
    assert_eq!(settled(&shown), [false, false]);
    assert!(rounds(&shown).last().unwrap().live);
}

#[test]
fn what_althar_says_said_shorter_counts_a_list_of_files_that_ends_mid_sentence() {
    assert_eq!(
        shorter("It conflicts, in a/b.ts, c/d.ts and more"),
        "It conflicts, in 2 files and more"
    );
}

#[test]
fn what_althar_says_said_shorter_drops_a_table_of_shots_that_opens_a_message_or_that_a_line_ending_in_a_colon_brings_in()
 {
    let names: HashSet<String> = ["A1".to_owned()].into();
    // As the message reads: what follows the table, and nothing of it.
    assert_eq!(
        without_shot_list("| A1 | x |\n|---|---|\n| A1 | y |\n\nTry it.", &names).trim(),
        "Try it."
    );
    assert_eq!(
        without_shot_list(
            "Done.\n\nHere they are:\n\n| A1 | x |\n|---|---|\n| A1 | y |\n\nTry it.",
            &names
        ),
        "Done.\n\nTry it."
    );
}
