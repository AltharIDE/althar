//! `tests/renderer/shared/thread/lines/foldLines.test.tsx`: what Althar did between two messages, as one quiet line: what
//! folds, in which words, and above all what doesn't. The sentences are the runtime's, as it writes them.
//!
//! Only a view can check what `a line, drawn` renders (`ThreadBlocks`): that each row opens to the whole of it, the links
//! and their hrefs, Details, the times as `<time>`, Undo (and that it calls `undoSettingChange`), and the Althar line of a
//! warning. Of its tests the one that says the same news once is ported for what the block holds. `holdsItem` reads a
//! block as data (`virtual.rs`) and the native blocks are typed, so `is found by any of what it holds` asks the lines for
//! their ids.

mod thread_fixtures;

use althar_contract::ThreadItem;
use althar_window::shared::items::model::id_of;
use althar_window::shared::thread::blocks::{ThreadSource, blocks_of};
use althar_window::shared::thread::lines::fold_lines::{
    Act, Foldable, LinesBlock, fold_lines, summary_of,
};
use althar_window::shared::thread::rounds::rounds_of;
use indexmap::IndexMap;
use serde_json::{Value, json};
use thread_fixtures::*;

/// `{ ...base, ...more }`, as a spread reads it.
fn spread(base: Value, more: Value) -> Value {
    let mut base = base;
    for (key, value) in more.as_object().into_iter().flatten() {
        base[key] = value.clone();
    }
    base
}

fn said(title: &str, more: Value) -> ThreadItem {
    notice(
        spread(json!({ "source": "runtime", "title": title }), more),
        None,
    )
}

fn kept(number: u32) -> ThreadItem {
    said(
        &format!("Kept your errand: merge #{number} once its checks pass"),
        json!({ "details": "You said: “Merge it.”" }),
    )
}

fn queued(number: u32) -> ThreadItem {
    said(
        &format!(
            "PR #{number} is in main’s merge queue at 4dcbd5e: GitHub merges it once the queue’s checks pass, and it is done once a read shows it."
        ),
        json!({ "links": [{ "label": format!("#{number}"), "url": format!("https://github.com/kestrel/api/pull/{number}") }] }),
    )
}

fn merged(numbers: &[u32]) -> ThreadItem {
    let rows: Vec<Value> = numbers
        .iter()
        .map(|number| {
            json!({ "number": number, "title": "A change", "url": format!("https://github.com/kestrel/api/pull/{number}"), "state": "merged" })
        })
        .collect();
    merge_line(json!({ "rows": rows }))
}

fn compacted(status: &str, more: Value) -> ThreadItem {
    said(
        "Context compacted.",
        spread(
            json!({ "role": "compacted", "compaction": { "status": status, "summary": "We were on the retry." } }),
            more,
        ),
    )
}

fn lost() -> ThreadItem {
    said(
        "Lost the connection to Anthropic.",
        json!({ "description": "No HTTP response." }),
    )
}

fn back() -> ThreadItem {
    said("The connection is back.", json!({}))
}

const API: &str = "https://github.com/kestrel/api/pull/12";
const WEB: &str = "https://github.com/kestrel/web/pull/12";

fn checks(failing: &[&str], more: Value) -> ThreadItem {
    arrival(spread(
        json!({
            "kind": "checks", "from": null, "text": null, "url": API, "passed": 2, "failed": failing.len(),
            "failing": failing,
        }),
        more,
    ))
}

/// A compaction that failed, with why, in its agent's words.
fn failed_for(error: &str) -> ThreadItem {
    compacted(
        "failed",
        json!({ "compaction": { "status": "failed", "error": error } }),
    )
}

fn chat(thread: &[ThreadItem]) -> Vec<althar_window::shared::thread::blocks::Block> {
    let source = ThreadSource {
        items: thread,
        ..ThreadSource::default()
    };
    fold_lines(
        blocks_of(&source, &IndexMap::new(), &|_| "just now".to_owned(), NOW),
        thread,
        None,
    )
}

fn task(
    thread: &[ThreadItem],
    waiting: Option<&str>,
) -> Vec<althar_window::shared::thread::rounds::RoundBlock> {
    let source = ThreadSource {
        items: thread,
        ..ThreadSource::default()
    };
    fold_lines(
        rounds_of(&source, &IndexMap::new(), &|_| "just now".to_owned(), NOW),
        thread,
        waiting,
    )
}

fn lines_in<B: Foldable>(blocks: &[B]) -> Vec<&LinesBlock> {
    blocks.iter().filter_map(B::as_lines).collect()
}

/// What each line of a thread says, and the kind of every other block.
fn reads<B: Foldable>(blocks: &[B]) -> Vec<String> {
    blocks
        .iter()
        .map(|block| match block.as_lines() {
            Some(lines) => summary_of(&lines.lines, lines.now.as_deref()),
            None => block.kind().to_owned(),
        })
        .collect()
}

#[test]
fn what_stands_between_two_messages_is_one_line_in_the_order_it_happened_the_same_in_the_coordinators_chat_and_a_tasks_thread()
 {
    let thread = [
        says("They go in one after the other."),
        merged(&[1571, 1572]),
        kept(1571),
        compacted("completed", json!({})),
        says("In."),
    ];
    let line = "Kept an errand, compacted the context, merged #1571 and #1572";
    assert_eq!(reads(&chat(&thread)), ["turn", line, "turn"]);
    assert_eq!(reads(&task(&thread, None)), ["round", line, "round"]);
}

#[test]
fn what_stands_between_two_messages_says_each_thing_once_with_all_it_was_done_to_and_leaves_out_what_a_later_one_made_old_news()
 {
    assert_eq!(
        reads(&chat(&[kept(1), kept(2), queued(1), queued(2)])),
        ["Kept 2 errands, queued #1 and #2"]
    );
    assert_eq!(
        reads(&chat(&[queued(1), queued(2), merged(&[1])])),
        ["Queued #2, merged #1"]
    );
    // Another repository's #12 being merged says nothing of this one's.
    let elsewhere = arrival(json!({ "kind": "merged", "from": null, "text": null, "url": WEB }));
    assert_eq!(
        reads(&task(&[checks(&[], json!({})), elsewhere], None)),
        ["Checks passed on #12, merged #12"]
    );
    assert_eq!(reads(&task(&[lost(), back()], None)), ["Reconnected"]);
    // Each is still a row of what it opens to.
    let both = task(&[lost(), back()], None);
    let acts: Vec<Act> = lines_in(&both)[0]
        .lines
        .iter()
        .map(|line| line.act)
        .collect();
    assert_eq!(acts, [Act::Lost, Act::Reconnected]);
}

#[test]
fn what_stands_between_two_messages_reads_what_the_runtime_says_of_a_release_a_conflict_and_the_checks_its_lead_has()
 {
    let released = [
        said("Pushed tag v0.12.0 to origin.", json!({})),
        said(
            "Approved release for kestrel on v0.12.0: it goes on now.",
            json!({}),
        ),
        said(
            "Published v0.12.0. Everyone who can see the repository has it now, and its updaters find it. Errand done",
            json!({}),
        ),
    ];
    assert_eq!(
        reads(&chat(&released)),
        ["Pushed v0.12.0, approved the run on v0.12.0, published v0.12.0"]
    );
    let conflict = said(
        "PR #12 conflicts with main, in src/a.ts.",
        json!({ "description": "The lead is resolving it." }),
    );
    assert_eq!(
        reads(&task(std::slice::from_ref(&conflict), None)),
        ["Hit a conflict on #12"]
    );
    let resolved = said(
        "The lead resolved the conflict with main, and pushed the merge to PR #12.",
        json!({}),
    );
    assert_eq!(
        reads(&task(&[conflict, resolved], None)),
        ["Resolved the conflict"]
    );
    assert_eq!(
        reads(&task(
            &[said(
                "2 checks failed on PR #12.",
                json!({ "description": "The lead is fixing them." })
            )],
            None
        )),
        ["Gave the failed checks to the lead"]
    );
}

#[test]
fn what_stands_between_two_messages_keeps_its_id_as_more_happens_so_it_stays_open_under_the_person()
{
    let first = kept(1);
    let more = [first.clone(), queued(1)];
    assert_eq!(chat(&[first])[0].id(), chat(&more)[0].id());
    // A merge is said last, and still names the line it began.
    let card = merged(&[1]);
    let with_card = [card.clone(), more[0].clone(), more[1].clone()];
    assert_eq!(chat(&with_card)[0].id(), chat(&[card])[0].id());
}

#[test]
fn what_stands_between_two_messages_is_found_by_any_of_what_it_holds() {
    let second = queued(1);
    let shown = chat(&[kept(1), second.clone()]);
    let lines = lines_in(&shown);
    assert!(lines[0].lines.iter().any(|line| line.id == id_of(&second)));
}

/// What the person reads of a line the thread leaves in the open: in the coordinator's chat, a divider; in a task's thread,
/// Althar's own line.
fn stays_open(item: ThreadItem) {
    let between = [kept(1), item, kept(2)];
    assert_eq!(
        reads(&chat(&between)),
        ["Kept an errand", "divider", "Kept an errand"]
    );
    assert_eq!(
        reads(&task(&between, None)),
        ["Kept an errand", "althar", "Kept an errand"]
    );
}

#[test]
fn what_stays_in_the_open_a_warning() {
    stays_open(said(
        "PR #12 came back from main’s merge queue: 2 checks failed.",
        json!({ "severity": "warning" }),
    ));
}

#[test]
fn what_stays_in_the_open_an_errand_on_hold() {
    stays_open(said(
        "Errand on hold: merge #12 — there was a new objection. Say go ahead to continue.",
        json!({}),
    ));
}

#[test]
fn what_stays_in_the_open_an_errand_that_waits_on_the_person() {
    stays_open(said(
        "Errand waits on you: publish v0.9.0 — its run waits for you. Press it on GitHub.",
        json!({}),
    ));
}

#[test]
fn what_stays_in_the_open_a_step_that_didnt_go_through() {
    stays_open(said(
        "Couldn’t do this: merge #12 — failed: a review is required",
        json!({}),
    ));
}

#[test]
fn what_stays_in_the_open_a_conflict_no_lead_has() {
    stays_open(said(
        "PR #12 conflicts with main.",
        json!({ "description": "Resolve it from its card." }),
    ));
}

#[test]
fn what_stays_in_the_open_a_resolved_conflict_that_wasnt_pushed() {
    stays_open(said(
        "The lead resolved the conflict with main.",
        json!({ "description": "Not pushed to PR #12." }),
    ));
}

#[test]
fn what_stays_in_the_open_a_task_its_lead_started() {
    stays_open(said(
        "Started “Docs”",
        json!({ "task": { "taskId": "t2", "slug": "docs", "title": "Docs", "threadId": "th2" } }),
    ));
}

#[test]
fn what_stays_in_the_open_a_sentence_it_doesnt_know() {
    stays_open(said(
        "Something the runtime learned to say since.",
        json!({}),
    ));
}

#[test]
fn what_stays_in_the_open_a_comment_a_review_and_a_setting_the_person_is_asked_about() {
    let asked = setting(json!({ "state": "asked" }), None);
    assert_eq!(
        reads(&chat(&[
            arrival(json!({})),
            arrival(json!({ "kind": "review", "verdict": "approved" })),
            asked
        ])),
        ["arrival", "arrival", "setting"]
    );
}

#[test]
fn what_stays_in_the_open_failed_checks_until_they_pass_before_the_next_message() {
    assert_eq!(
        reads(&task(&[checks(&["test"], json!({})), kept(1)], None)),
        ["arrival", "Kept an errand"]
    );
    assert_eq!(
        reads(&task(
            &[
                checks(&["test"], json!({})),
                checks(&[], json!({})),
                kept(1)
            ],
            None
        )),
        ["Checks passed on #12, kept an errand"]
    );
    assert_eq!(
        reads(&task(
            &[
                checks(&["test"], json!({})),
                says("Fixed."),
                checks(&[], json!({}))
            ],
            None
        )),
        ["arrival", "round", "Checks passed on #12"]
    );
}

#[test]
fn what_stays_in_the_open_failed_checks_whatever_another_repositorys_pull_request_of_the_same_number_did()
 {
    let web = || checks(&[], json!({ "url": WEB }));
    assert_eq!(
        reads(&task(&[checks(&["test"], json!({})), web()], None)),
        ["arrival", "Checks passed on #12"]
    );
    assert_eq!(
        reads(&task(
            &[checks(&["test"], json!({})), web(), checks(&[], json!({}))],
            None
        )),
        ["Checks passed on #12"]
    );
    // Whose they are isn't known: they stay.
    assert_eq!(
        reads(&task(
            &[
                checks(&["test"], json!({ "url": null })),
                checks(&[], json!({}))
            ],
            None
        )),
        ["arrival", "Checks passed on #12"]
    );
    assert_eq!(
        reads(&task(
            &[
                checks(&["test"], json!({})),
                checks(&[], json!({ "url": null }))
            ],
            None
        )),
        ["arrival", "Checks passed on #12"]
    );
}

#[test]
fn what_stays_in_the_open_a_compaction_that_failed_until_one_goes_through() {
    let failed = || failed_for("The context is too long.");
    assert_eq!(
        reads(&task(&[failed(), compacted("completed", json!({}))], None)),
        ["Compacted the context"]
    );
    assert_eq!(
        reads(&task(
            &[failed(), compacted("in_progress", json!({}))],
            None
        )),
        ["compacted", ""]
    );
}

fn failed_whatever_came_back(error: &str, gone: &str) {
    let shown = reads(&task(
        &[lost(), failed_for(error), said(gone, json!({}))],
        None,
    ));
    let [first, second, rest @ ..] = shown.as_slice() else {
        panic!("two")
    };
    assert_eq!(first, "compacted");
    // The connection lost and back is one line still, after it.
    assert!(matches!(second.as_str(), "Reconnected" | "Carried on"));
    assert!(rest.is_empty());
}

#[test]
fn what_stays_in_the_open_a_compaction_that_failed_as_the_connection_was_lost_whatever_came_back_since()
 {
    failed_whatever_came_back(
        "API Error: Unable to connect to API",
        "The connection is back.",
    );
}

#[test]
fn what_stays_in_the_open_a_compaction_that_failed_for_the_context_itself_naming_the_connection_whatever_came_back_since()
 {
    failed_whatever_came_back(
        "The context is too long. Check your connection and try again.",
        "The connection is back.",
    );
}

#[test]
fn what_stays_in_the_open_a_compaction_that_failed_as_something_here_stopped_it_whatever_came_back_since()
 {
    failed_whatever_came_back(
        "API Error: Unable to connect to API",
        "What stopped it is gone: carrying on.",
    );
}

#[test]
fn what_stays_in_the_open_a_compaction_that_failed_though_another_tasks_lead_compacted() {
    let other = said("Compacted the context of “Docs”", json!({}));
    assert_eq!(
        reads(&chat(&[failed_for("The context is too long."), other])),
        ["compacted", "divider"]
    );
}

#[test]
fn what_stays_in_the_open_one_change_to_a_setting_alone_with_its_undo_among_others_a_row_that_has_it()
 {
    assert_eq!(reads(&chat(&[setting(json!({}), None)])), ["setting"]);
    assert_eq!(
        reads(&chat(&[setting(json!({}), None), kept(1)])),
        ["Changed Review rounds, kept an errand"]
    );
}

#[test]
fn what_goes_on_now_is_the_context_compacting_at_the_lines_end() {
    let shown = chat(&[queued(1), compacted("in_progress", json!({}))]);
    let line = lines_in(&shown)[0];
    assert_eq!(line.now.as_deref(), Some("Compacting the context"));
    assert_eq!(summary_of(&line.lines, line.now.as_deref()), "Queued #1");
}

#[test]
fn what_goes_on_now_is_what_a_held_task_waits_for_only_where_its_last_lines_led_to_it() {
    let waits = "Waiting for the connection";
    let now = |thread: &[ThreadItem], waiting: Option<&str>| {
        lines_in(&task(thread, waiting))[0].now.clone()
    };
    assert_eq!(now(&[lost()], Some(waits)).as_deref(), Some(waits));
    assert_eq!(now(&[lost(), back()], None), None);
    assert_eq!(now(&[lost(), says("On.")], Some(waits)), None);
    assert_eq!(now(&[kept(1)], Some(waits)), None);
    // Said after a compaction that failed meanwhile, too.
    assert_eq!(
        now(&[lost(), failed_for("Unable to connect")], Some(waits)).as_deref(),
        Some(waits)
    );
}

#[test]
fn a_line_drawn_says_the_same_news_once_as_it_last_came_with_how_often() {
    let first = checks(&[], json!({}));
    let last = with(
        &checks(&[], json!({ "optional": ["e2e (windows)"] })),
        json!({ "createdAt": "2026-12-16T21:07:00.000Z" }),
    );
    let shown = task(&[first.clone(), last], None);
    let line = &lines_in(&shown)[0].lines;
    assert_eq!(line.len(), 1);
    assert_eq!(line[0].id, id_of(&first));
    assert_eq!(line[0].at.as_deref(), Some("2026-12-16T21:07:00.000Z"));
    assert_eq!(line[0].times, 2);
}
