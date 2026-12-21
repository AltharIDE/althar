//! What each card of the board says (`features/board/BoardView.tsx`'s card makers; the renderer's `board.test.tsx` and
//! `boardCards.test.tsx`, their cases on the words and the data a card is made of: the card as it is drawn is the view's).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use std::collections::{HashMap, HashSet};

use althar_contract::BoardTask;
use althar_window::features::board::cards::{
    Acting, Card, Corner, FactIcon, Foot, Kind, MarkTone, MergeFeel, Next, Object, Press,
    TrackState, abandoned_card_of, call_card_of, issues_card_of, kind_word_of, permission_card_of,
    ready_card_of, running_card_of, stopped_card_of, track_of, waiting_card_of,
};
use althar_window::features::board::lanes::{Waiting, lanes_of};
use althar_window::features::board::work_actions::{Action, ActionFailure};
use althar_window::shared::tasks::TaskStatus;
use althar_window::shared::tasks::standing::Tone;
use althar_window::shared::words::running;
use board_fixtures::{board_of, call, change_json, decoded, permission, task};
use serde_json::{Value, json};

const NOW: &str = "2026-10-01T10:00:00.000Z";

fn nobody(_: Option<&str>) -> String {
    String::new()
}

fn running_of(work: &BoardTask) -> Card {
    running_card_of(work, NOW, &nobody, None)
}

fn ready_of(work: &BoardTask) -> Card {
    ready_card_of(work, None)
}

fn passed(n: u32) -> Value {
    json!({ "outcome": "passed", "passed": n, "failed": 0, "running": 0, "total": n, "failing": [], "list": [] })
}

fn checks(passed: u32, failed: u32) -> Value {
    json!({
        "outcome": if failed > 0 { "failed" } else { "passed" }, "passed": passed, "failed": failed, "running": 0,
        "total": passed + failed, "failing": [], "list": [],
    })
}

/// A ready pull request that isn't a draft, its checks as given.
fn open_change(with: Value) -> Value {
    change_json(over_checks(with))
}

fn over_checks(with: Value) -> Value {
    let mut base = json!({ "draft": false, "checks": passed(5) });
    if let (Some(base), Some(with)) = (base.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    base
}

/// What a card's foot says, fact by fact.
fn facts(card: &Card) -> Vec<String> {
    match &card.foot {
        None => Vec::new(),
        Some(Foot::Fact(fact)) => vec![fact.words.clone()],
        Some(Foot::FactLine(facts)) => facts.iter().map(|fact| fact.words.clone()).collect(),
        Some(Foot::Findings { count, detail }) => {
            vec![
                format!("{count} findings"),
                detail.clone().unwrap_or_default(),
            ]
        }
    }
}

fn object_words(object: &Object) -> Vec<String> {
    match object {
        Object::Pull(pull) => {
            let mut said = vec![match &pull.prefix {
                Some(prefix) => format!("{prefix}{}", pull.number),
                None => format!("#{}", pull.number),
            }];
            said.extend(pull.by.clone());
            said.extend(pull.size.map(|size| format!("+{}", size.add)));
            said
        }
        Object::Branch(branch) => {
            let mut said = vec![branch.name.clone()];
            said.extend(branch.size.map(|size| format!("+{}", size.add)));
            said
        }
        Object::Thumbs(thumbs) => thumbs.iter().map(|thumb| thumb.name.clone()).collect(),
        Object::FileChips(files) => files
            .iter()
            .flat_map(|file| {
                let name = file
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or(&file.path)
                    .to_owned();
                [Some(name), file.add.map(|add| format!("+{add}"))]
            })
            .flatten()
            .collect(),
        Object::Chips(chips) => chips.iter().flat_map(object_words).collect(),
    }
}

fn nexts(card: &Card) -> Vec<String> {
    card.next
        .iter()
        .map(|next| match next {
            Next::Merge { words, .. } | Next::Step { words, .. } => words.clone(),
        })
        .collect()
}

/// All of it, in the order the card reads: what the article's text says.
fn said(card: &Card) -> String {
    let mut said = vec![card.word.clone()];
    said.extend(card.at.clone());
    said.push(card.title.clone());
    said.extend(card.why.clone());
    said.extend(card.problem.clone());
    said.extend(card.command.clone());
    said.extend(card.track.iter().map(|item| item.label.clone()));
    said.extend(card.object.iter().flat_map(object_words));
    said.extend(facts(card));
    said.extend(nexts(card));
    said.join(" ")
}

/// What an action leaves for a card: the sets under way, and what failed.
#[derive(Default)]
struct Sets {
    pushing: HashSet<String>,
    merging: HashSet<String>,
    failed: HashMap<String, ActionFailure>,
    settling: HashSet<String>,
    shipping: HashSet<String>,
    resolving: HashSet<String>,
    sending: HashSet<String>,
    answering: HashSet<String>,
}

impl Sets {
    fn acting(&self) -> Acting<'_> {
        Acting {
            settling: &self.settling,
            shipping: &self.shipping,
            resolving: &self.resolving,
            sending: &self.sending,
            answering_after_merge: &self.answering,
            can_mark_done: true,
            can_keep: true,
            can_resolve_now: true,
            can_send_back: true,
            can_ship: true,
            can_fix_after_merge: true,
            can_leave_after_merge: true,
            ..Acting::new(&self.pushing, &self.merging, &self.failed)
        }
    }
}

fn failure(action: Action, message: &str) -> ActionFailure {
    ActionFailure {
        action,
        message: message.to_owned(),
    }
}

fn step_of(
    card: &Card,
    at: usize,
) -> (&str, bool, bool, Option<&str>, Option<&str>, Option<&Press>) {
    match &card.next[at] {
        Next::Step {
            words,
            signal,
            busy,
            doing,
            label,
            press,
        } => (
            words.as_str(),
            *signal,
            *busy,
            doing.as_deref(),
            label.as_deref(),
            press.as_ref(),
        ),
        Next::Merge { .. } => panic!("a merge, where a step"),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// A task's track.

#[test]
fn names_a_tasks_steps_and_the_one_it_is_on() {
    let track = |with: Value| track_of(&task(with));
    let steps = vec!["Implement".to_owned(), "Review".to_owned()];
    let of = |at: usize| (steps.clone(), at, false);
    let read = |with: Value| {
        let track = track(with);
        (track.steps, track.at, track.done)
    };
    assert_eq!(read(json!({ "step": "settle" })), of(1));
    assert_eq!(read(json!({ "step": "publish" })), of(1));
    assert_eq!(read(json!({ "step": "implement" })), of(0));
    // A task with no plan is a conversation with its lead.
    assert_eq!(
        read(json!({ "plan": null })),
        (vec!["Conversation".to_owned()], 0, false)
    );
    // Resolving a conflict, or fixing the checks on the merge, comes after the steps.
    assert_eq!(read(json!({ "step": "conflict" })), of(1));
    assert_eq!(read(json!({ "step": "checks" })), of(1));
}

#[test]
fn has_every_step_done_none_on_while_no_agent_is_on_a_task_its_checks_run_its_commits_push_or_it_merges()
 {
    // Its steps are finished; the checks, the push or the merge is what is left, and the words at the top say so.
    let steps = vec!["Implement".to_owned(), "Review".to_owned()];
    for step in ["checks_running", "pushing", "merge_queue", "merging"] {
        let track = track_of(&task(json!({ "step": step, "phase": "running" })));
        assert_eq!(
            (track.steps.clone(), track.at, track.done),
            (steps.clone(), 1, true)
        );
    }
    // Drawn with that flag, no step is left as the one on it.
    for step in ["checks_running", "pushing", "merge_queue"] {
        let card = running_of(&task(json!({ "step": step, "phase": "running" })));
        assert_eq!(
            card.track.iter().map(|item| item.state).collect::<Vec<_>>(),
            [TrackState::Done, TrackState::Done]
        );
    }
    // A checks round is a lead's work: its last step stays on.
    let round = track_of(&task(json!({ "step": "checks", "phase": "running" })));
    assert!(!round.done);
    let card = running_of(&task(json!({ "step": "checks", "phase": "running" })));
    assert_eq!(
        card.track.iter().map(|item| item.state).collect::<Vec<_>>(),
        [TrackState::Done, TrackState::Now]
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// What a permission asks.

#[test]
fn says_what_a_permission_asks_in_a_line_what_cant_be_undone_by_name_no_command_in_the_agents_words()
 {
    let card = permission_card_of(
        &call(json!({ "command": null, "title": "Edit the deploy workflow" })),
        false,
        NOW,
    );
    assert_eq!(card.title, "Ship it");
    assert_eq!(card.why.as_deref(), Some("Edit the deploy workflow"));
    let card = permission_card_of(
        &call(json!({
            "irreversible": {
                "kind": "history", "verb": "Merge #635", "done": "Merged #635", "stays": "It stays on main.",
                "through": { "command": "gh pr merge 635" },
            },
        })),
        false,
        NOW,
    );
    assert_eq!(card.why.as_deref(), Some("Merge #635"));
    let card = permission_card_of(
        &call(json!({ "label": "make deploy", "command": "cd infra && make deploy" })),
        false,
        NOW,
    );
    assert_eq!(card.why.as_deref(), Some("Wants to run"));
    assert_eq!(card.command.as_deref(), Some("make deploy"));
    assert_eq!(
        card.command_whole.as_deref(),
        Some("cd infra && make deploy")
    );
}

#[test]
fn shows_a_permission_no_waiting_task_holds_as_its_tasks_card_saying_what_it_asks_with_nothing_to_press_on_it()
 {
    let asks = call(json!({
        "id": "a9", "taskId": "art", "threadId": "thart", "taskTitle": "Sketch the pricing page",
        "title": "pkill -f vite", "command": "pkill -f vite",
    }));
    // An artifact's chat isn't among the board's tasks; its calls are.
    let lanes = lanes_of(
        &board_of(Vec::new(), vec![asks.clone()]),
        &HashSet::new(),
        &HashSet::new(),
    );
    assert_eq!(lanes.calls.len(), 1);
    let card = permission_card_of(&lanes.calls[0], false, NOW);
    assert_eq!(card.status, Some(TaskStatus::Yours));
    assert_eq!(card.word, "Permission");
    assert_eq!(card.title, "Sketch the pricing page");
    assert_eq!(card.why.as_deref(), Some("Wants to run"));
    assert_eq!(card.command.as_deref(), Some("pkill -f vite"));
    // Nothing to press on it: the card opens its task.
    assert!(card.next.is_empty());
    assert!(card.corner.is_none());
}

// ---------------------------------------------------------------------------------------------------------------------
// Several changes.

#[test]
fn says_one_sentence_across_several_changes_naming_only_the_exception_with_a_mark_for_each_at_its_foot()
 {
    let several = task(json!({
        "taskId": "s1", "threadId": "ths1", "title": "Lanes and cards", "phase": "ready",
        "change": open_change(json!({ "checks": passed(2) })),
        "changeCount": 3,
        "changeMarks": [
            { "name": "Add a retry", "stands": "ready" },
            { "name": "Lane heights", "stands": "failing" },
            { "name": "Card sizes", "stands": "ready" },
        ],
    }));
    let card = ready_of(&several);
    // Said once as the card's fact, and again by its mark, to a screen reader.
    assert_eq!(
        facts(&card)
            .iter()
            .filter(|fact| *fact == "Lane heights: checks failing")
            .count(),
        1
    );
    assert_eq!(
        card.marks
            .iter()
            .filter(|mark| mark.says == "Lane heights: checks failing")
            .count(),
        1
    );
    assert_eq!(card.changes, Some(3));
    assert_eq!(
        card.marks
            .iter()
            .map(|mark| mark.says.as_str())
            .collect::<Vec<_>>(),
        [
            "Add a retry: ready to merge",
            "Lane heights: checks failing",
            "Card sizes: ready to merge"
        ]
    );
    assert_eq!(
        card.marks.iter().map(|mark| mark.tone).collect::<Vec<_>>(),
        [MarkTone::Signal, MarkTone::Danger, MarkTone::Signal]
    );
    // What's alike is counted; merged ones drop out while any is open.
    let said = |stands: &[&str]| {
        let marks: Vec<althar_contract::BoardTaskChangeMark> = stands
            .iter()
            .enumerate()
            .map(|(at, one)| decoded(json!({ "name": format!("C{}", at + 1), "stands": one })))
            .collect();
        althar_window::features::board::cards::several_said(&marks).map(|several| several.words)
    };
    assert_eq!(
        said(&["ready", "ready"]).as_deref(),
        Some("Both ready to merge")
    );
    assert_eq!(
        said(&["checking", "checking", "checking"]).as_deref(),
        Some("Waiting for checks on all 3")
    );
    assert_eq!(
        said(&["merged", "ready"]).as_deref(),
        Some("C2: ready to merge")
    );
    assert_eq!(
        said(&["failing", "failing", "ready"]).as_deref(),
        Some("Checks failing on 2 of 3")
    );
    assert_eq!(
        said(&["unshipped", "unshipped"]).as_deref(),
        Some("Neither shipped yet")
    );
    assert_eq!(said(&["merged", "merged"]).as_deref(), Some("Both merged"));
}

// ---------------------------------------------------------------------------------------------------------------------
// A running change's card.

fn merging(task_id: &str, title: &str, step: &str, summary: Value) -> BoardTask {
    task(json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": title, "phase": "running", "step": step,
        "errands": ["Merges once checks pass"], "change": change_json(json!({ "checks": summary })),
    }))
}

#[test]
fn says_its_merge_once_while_it_merges_its_status_and_no_line_under_its_title_nor_the_checks_that_passed()
 {
    let goes_in = running_of(&merging("m1", "Goes in", "merging", checks(3, 0)));
    let queued = running_of(&merging("m2", "Queued", "merge_queue", checks(3, 0)));
    let failed = running_of(&merging(
        "m3",
        "One failed as it merges",
        "merging",
        checks(2, 1),
    ));
    assert_eq!(goes_in.word, "Merging");
    for card in [&goes_in, &queued] {
        assert!(!said(card).contains("passed"));
        assert!(card.foot.is_none());
    }
    // A check that failed is news still.
    assert_eq!(facts(&failed), ["1 check failed"]);
}

#[test]
fn says_how_its_checks_stand_one_or_all_passed_one_or_more_failed_nothing_where_none_ran() {
    let running_with = |task_id: &str, summary: Value| {
        running_of(&task(json!({
            "taskId": task_id, "threadId": format!("th-{task_id}"), "phase": "running", "step": "implement",
            "change": change_json(json!({ "checks": summary })),
        })))
    };
    assert_eq!(facts(&running_with("c1", checks(1, 0))), ["1 check passed"]);
    assert_eq!(
        facts(&running_with("c2", checks(3, 0))),
        ["All 3 checks passed"]
    );
    assert_eq!(facts(&running_with("c3", checks(2, 1))), ["1 check failed"]);
    assert_eq!(
        facts(&running_with("c4", checks(1, 2))),
        ["2 checks failed"]
    );
    // Its pull request still shows, with no word on checks it has none of.
    for summary in [Value::Null, checks(0, 0)] {
        let card = running_with("c5", summary);
        assert_eq!(
            object_words(&card.object.unwrap_or(Object::Chips(Vec::new())))[0],
            "#12"
        );
        assert!(card.foot.is_none());
    }
}

#[test]
fn has_no_clock_track_or_branch_before_an_agent_has_worked_on_it_as_it_waits_in_the_line() {
    let waiting = task(json!({
        "taskId": "q", "title": "Waiting its turn", "phase": "running", "step": "implement",
        "startedAt": "2026-10-01T09:30:00.000Z", "queued": { "busy": 4, "atOnce": 4 }, "inLine": true,
        "changed": { "files": 1, "add": 3, "del": 1 },
    }));
    let shown = running_of(&waiting);
    assert_eq!(shown.status, Some(TaskStatus::Queued));
    assert_eq!(shown.why.as_deref(), Some("4 agents busy"));
    assert_eq!(shown.at, None);
    assert!(shown.track.is_empty());
    assert_eq!(shown.object, None);
}

#[test]
fn shows_nothing_of_progress_before_its_first_step_has_had_an_agent_in_up_next_no_steps_branch_or_clock()
 {
    let waiting = task(json!({
        "phase": "running", "step": "implement", "queued": { "busy": 4, "atOnce": 4 },
        "startedAt": "2026-10-01T10:00:00.000Z", "title": "Not yet", "branch": "althar/not-yet",
        "changed": { "files": 0, "add": 0, "del": 0 }, "inLine": true, "place": 1,
    }));
    let card = running_of(&waiting);
    assert!(card.track.is_empty());
    assert_eq!(card.object, None);
    assert_eq!(card.at, None);
    assert_eq!(card.why.as_deref(), Some("4 agents busy"));
}

#[test]
fn keeps_the_steps_done_so_far_and_its_real_branch_once_work_was_done_with_no_step_shown_as_under_way()
 {
    let midway = task(json!({
        "phase": "running", "step": "review", "queued": { "busy": 4, "atOnce": 4 }, "title": "Midway",
        "startedAt": "2026-10-01T09:30:00.000Z", "branch": "althar/midway",
        "changed": { "files": 2, "add": 14, "del": 3 },
    }));
    let card = running_of(&midway);
    assert_eq!(card.why.as_deref(), Some("4 agents busy"));
    // The step it waits on isn't drawn as running: the kit's track stands still and empty for a waiting task.
    assert_eq!(card.status, Some(TaskStatus::Queued));
    assert_eq!(card.track.len(), 2);
    assert_eq!(card.track[0].label, "Implement");
    assert_eq!(card.track[0].state, TrackState::Done);
    assert_eq!(
        object_words(&card.object.unwrap_or(Object::Chips(Vec::new()))),
        ["althar/midway", "+14"]
    );
    assert_eq!(card.at.as_deref(), Some("30m"));
}

#[test]
fn shows_no_branch_chip_for_an_empty_diff_on_a_running_or_a_ready_card_and_still_one_whose_size_is_unknown()
 {
    let empty = json!({ "files": 0, "add": 0, "del": 0 });
    let running_empty = running_of(&task(json!({
        "phase": "running", "step": "implement", "branch": "althar/running-empty", "changed": empty,
    })));
    let ready_empty = ready_of(&task(json!({
        "phase": "ready", "branch": "althar/ready-empty", "changed": empty,
    })));
    let unknown = running_of(&task(json!({
        "phase": "running", "step": "implement", "branch": "althar/unknown-size", "changed": null,
    })));
    assert_eq!(running_empty.object, None);
    assert_eq!(ready_empty.object, None);
    assert_eq!(
        object_words(&unknown.object.unwrap_or(Object::Chips(Vec::new()))),
        ["althar/unknown-size"]
    );
}

#[test]
fn says_how_many_findings_it_has_so_far_beside_their_pull_request_with_what_its_host_said_of_its_size()
 {
    let reviewing = json!({
        "product": "github", "repository": "kestrel/api", "number": 1199, "url": "https://github.com/kestrel/api/pull/1199",
        "title": "Send back won’t restart a dead lead session", "author": "ninemate", "outside": true, "additions": 58,
        "deletions": null, "findings": 3, "blocking": 0, "verdict": null, "posted": null,
    });
    let reading = running_of(&task(json!({
        "taskId": "r1", "title": "Review #1199", "phase": "running", "kind": "review", "reviewing": reviewing,
    })));
    assert_eq!(facts(&reading), ["3 findings so far"]);
    // Its host said how much was added but not removed: no size.
    assert_eq!(
        object_words(&reading.object.unwrap_or(Object::Chips(Vec::new()))),
        ["#1199", "ninemate"]
    );
    // Before its pull request is read, it only reads.
    let opening = running_of(&task(json!({
        "taskId": "r2", "title": "Review, still opening", "phase": "running", "kind": "review", "reviewing": null,
    })));
    assert_eq!(opening.word, "Reading");
    assert!(opening.foot.is_none());
}

#[test]
fn says_only_how_many_it_found_once_drafted_where_none_block_it_and_it_has_no_verdict() {
    let reviewing = json!({
        "product": "github", "repository": "kestrel/api", "number": 1199, "url": "https://github.com/kestrel/api/pull/1199",
        "title": "Send back won’t restart a dead lead session", "author": "ninemate", "outside": true, "additions": 58,
        "deletions": null, "findings": 3, "blocking": 0, "verdict": null, "posted": null,
    });
    let drafted = ready_of(&task(json!({
        "taskId": "r3", "title": "Review drafted", "phase": "ready", "kind": "review", "reviewing": reviewing,
    })));
    assert_eq!(
        drafted.foot,
        Some(Foot::Findings {
            count: 3,
            detail: None
        })
    );
}

#[test]
fn says_a_task_whose_folder_is_being_set_up_before_its_lead_starts_is_under_way_and_why_no_step_has_begun()
 {
    let installing = running_of(&task(json!({
        "taskId": "s1", "title": "Installing", "phase": "running", "step": "implement", "settingUp": "install",
    })));
    let own = running_of(&task(json!({
        "taskId": "s2", "title": "Its own setup", "phase": "running", "step": "implement", "settingUp": "kept",
    })));
    assert_eq!(installing.word, "Installing dependencies");
    assert_eq!(own.word, "Setting up");
    assert_eq!(installing.status, Some(TaskStatus::Running));
}

#[test]
fn shows_work_its_lead_is_resolving_a_conflict_for_at_work_and_what_it_couldnt_resolve_as_stuck_with_why()
 {
    let why = "The lead couldn’t resolve the conflict with main, in README.md. The merge of origin/main isn’t committed.";
    let resolving = running_of(&task(json!({
        "taskId": "r1", "title": "Resolving it", "phase": "running", "step": "conflict",
        "startedAt": "2026-10-01T09:30:00.000Z",
    })));
    let fixing = running_of(&task(json!({
        "taskId": "r2", "title": "Fixing its checks", "phase": "running", "step": "checks",
        "startedAt": "2026-10-01T09:30:00.000Z",
    })));
    let handed_back = ready_of(&task(json!({
        "taskId": "r3", "title": "Handed back", "phase": "ready", "handedBack": why,
    })));
    let ready = ready_of(&task(
        json!({ "taskId": "r4", "title": "Ready as ever", "phase": "ready" }),
    ));
    // At work, on the board's running lane, saying what it does where the step count would be.
    assert_eq!(resolving.word, "Resolving a conflict");
    assert_eq!(fixing.word, "Fixing the checks");
    // Handed back, it is a merge conflict, its reason warm at its foot; the other is ready to accept, as ever.
    assert_eq!(handed_back.word, "Merge conflict");
    assert_eq!(facts(&handed_back), [why]);
    assert_eq!(ready.word, "Ready to accept");
}

#[test]
fn says_how_long_work_has_run() {
    assert_eq!(running("2026-10-01T09:59:30.000Z", NOW), "30s");
    assert_eq!(running("2026-10-01T09:54:00.000Z", NOW), "6m");
    assert_eq!(running("2026-10-01T07:56:00.000Z", NOW), "2h 4m");
    assert_eq!(running("2026-09-25T06:56:00.000Z", NOW), "6d 3h");
}

// ---------------------------------------------------------------------------------------------------------------------
// Work whose lead stopped, with no agent on it.

fn stopped(task_id: &str, by: Value, with: Value) -> BoardTask {
    let mut merged = json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": format!("Stopped {task_id}"), "phase": "stopped",
        "startedAt": "2026-09-30T13:00:00.000Z", "stopped": { "by": by, "at": "2026-09-30T14:00:00.000Z" },
    });
    if let (Some(base), Some(with)) = (merged.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    task(merged)
}

#[test]
fn says_what_stopped_it_and_when_not_a_running_time_and_an_automation_run_still_says_where_it_is_from()
 {
    let declined = stopped_card_of(&stopped("d", json!("declined"), json!({})), NOW, None);
    let interrupted = stopped_card_of(&stopped("i", json!("interrupted"), json!({})), NOW, None);
    let nothing = stopped_card_of(&stopped("n", Value::Null, json!({})), NOW, None);
    let from = stopped_card_of(
        &stopped(
            "r",
            json!("declined"),
            json!({ "automation": { "id": "a1", "name": "Nightly dependency check" } }),
        ),
        NOW,
        None,
    );
    assert_eq!(
        declined.why.as_deref(),
        Some("Stopped when you declined a command")
    );
    assert_eq!(
        interrupted.why.as_deref(),
        Some("Stopped when you interrupted it")
    );
    // Where nothing says what stopped it, the word Stopped says it all.
    assert_eq!(nothing.why, None);
    assert_eq!(declined.word, "Stopped");
    assert_eq!(declined.at.as_deref(), Some("20h ago"));
    assert_eq!(from.from.as_deref(), Some("Nightly dependency check"));
    assert_eq!(from.status, Some(TaskStatus::Stopped));
}

#[test]
fn shows_no_time_where_nothing_says_when_it_stopped() {
    let unknown = stopped(
        "u",
        Value::Null,
        json!({ "stopped": { "by": null, "at": null } }),
    );
    let card = stopped_card_of(&unknown, NOW, None);
    assert_eq!(card.word, "Stopped");
    assert_eq!(card.at, None);
    assert!(!said(&card).contains("ago"));
}

#[test]
fn never_says_invalid_date_or_nan_on_any_card_whatever_time_it_has_or_lacks() {
    let cards = [
        stopped_card_of(
            &task(
                json!({ "phase": "stopped", "startedAt": null, "stopped": { "by": null, "at": null } }),
            ),
            NOW,
            None,
        ),
        stopped_card_of(
            &task(
                json!({ "phase": "stopped", "startedAt": "", "stopped": { "by": "althar", "at": "" } }),
            ),
            NOW,
            None,
        ),
        running_of(&task(
            json!({ "phase": "running", "step": "implement", "startedAt": "" }),
        )),
        running_of(&task(json!({
            "phase": "running", "step": "implement", "waits": { "agentId": "codex", "until": "" },
        }))),
        running_of(&task(json!({
            "phase": "running", "step": "implement", "startedAt": "not a time", "settingUp": "install",
        }))),
        permission_card_of(&call(json!({ "createdAt": "" })), false, NOW),
    ];
    for card in &cards {
        let said = said(card);
        assert!(
            !said.contains("Invalid Date") && !said.contains("NaN"),
            "{said}"
        );
    }
    assert_eq!(cards[0].at, None);
}

#[test]
fn carries_a_stopped_task_on_from_the_card_tells_its_lead_to_continue_and_starts_it_again() {
    let sets = Sets::default();
    let card = stopped_card_of(
        &task(json!({
            "taskId": "sd", "threadId": "th-sd", "title": "Stopped d", "phase": "stopped",
            "stopped": { "by": "declined", "at": "2026-09-30T14:00:00.000Z" },
        })),
        NOW,
        Some(&sets.acting()),
    );
    assert_eq!(card.next.len(), 1);
    let (words, signal, busy, doing, _, press) = step_of(&card, 0);
    assert_eq!(
        (words, signal, busy, doing),
        ("Resume", true, false, Some("Telling the lead"))
    );
    assert_eq!(
        press,
        Some(&Press::SendBack {
            task_id: "sd".to_owned(),
            note: "Carry on.".to_owned()
        })
    );
}

#[test]
fn offers_a_stopped_tasks_green_pull_request_to_merge_next_to_carry_on_and_keeps_carry_on_alone_where_it_is_not_ready()
 {
    let sets = Sets::default();
    let acting = sets.acting();
    let green = stopped_card_of(
        &task(json!({
            "taskId": "sm", "threadId": "th-sm", "title": "Stopped with a green pull request", "kind": "change",
            "phase": "stopped", "mergeable": true, "stopped": { "by": "althar", "at": "2026-09-30T14:00:00.000Z" },
            "change": open_change(json!({})),
        })),
        NOW,
        Some(&acting),
    );
    assert_eq!(nexts(&green), ["Accept and merge", "Resume"]);
    assert_eq!(green.merge, Some(MergeFeel::Ready));
    match &green.next[0] {
        Next::Merge {
            label,
            press,
            bypass,
            ..
        } => {
            assert_eq!(label, "Accept and merge #12");
            assert_eq!(
                press,
                &Press::Merge {
                    task_id: "sm".to_owned(),
                    head: "abc123".to_owned(),
                    url: "https://github.com/kestrel/api/pull/12".to_owned(),
                    bypass: false,
                }
            );
            assert_eq!(bypass, &None);
        }
        Next::Step { .. } => panic!("a step, where a merge"),
    }
    // Carry on is the quieter of the two beside it.
    assert!(!step_of(&green, 1).1);
    let failing = stopped_card_of(
        &task(json!({
            "taskId": "sf", "threadId": "th-sf", "title": "Stopped with failing checks", "kind": "change",
            "phase": "stopped", "stopped": { "by": "althar", "at": "2026-09-30T14:00:00.000Z" },
            "change": open_change(json!({
                "checks": { "outcome": "failed", "passed": 4, "failed": 1, "running": 0, "total": 5, "failing": ["test"], "list": [] },
            })),
        })),
        NOW,
        Some(&acting),
    );
    assert_eq!(nexts(&failing), ["Resume"]);
    assert!(step_of(&failing, 0).1);
    assert_eq!(failing.merge, None);
}

#[test]
fn shows_a_stopped_task_in_conflict_as_stopped_what_stopped_it_and_when_the_conflict_a_line_under_it_and_carry_on_settles_both()
 {
    let sets = Sets::default();
    let work = task(json!({
        "taskId": "s9", "threadId": "th-s9", "title": "Nightly dependency check, 27 Oct", "kind": "change",
        "phase": "stopped", "step": null, "branch": "althar/nightly-dependency-check-27-oct",
        "changed": { "files": 3, "add": 287, "del": 375 }, "startedAt": "2026-09-29T08:00:00.000Z",
        "stopped": { "by": "althar", "at": "2026-09-29T09:00:00.000Z" }, "conflictUnsent": "It’s stopped.",
        "automation": { "id": "au1", "name": "Nightly dependency check" },
    }));
    let card = stopped_card_of(&work, NOW, Some(&sets.acting()));
    // Held Up next, with what stopped it and when; never under way, with a step and a running clock.
    assert_eq!(card.word, "Stopped");
    assert_eq!(card.why.as_deref(), Some("Stopped by Althar"));
    assert!(card.at.as_deref().is_some_and(|at| !at.is_empty()));
    // The conflict is one quiet line, not why it waits, and not that the person stopped it.
    assert_eq!(facts(&card), ["Conflicts with the default branch"]);
    assert!(!said(&card).contains("stopped, so Althar"));
    assert!(!nexts(&card).contains(&"Resolve now".to_owned()));
    // One action covers both: the lead is told to merge the default branch in, then go on.
    assert_eq!(
        step_of(&card, 0).5,
        Some(&Press::SendBack {
            task_id: "s9".to_owned(),
            note: "Carry on. Your branch conflicts with the default branch: merge it in and settle the conflict first."
                .to_owned()
        })
    );
}

#[test]
fn says_who_stopped_a_task_and_why_and_keeps_one_folded_into_another_task_as_a_quiet_row_resume_on_it()
 {
    let pairing = json!({ "threadId": "th-pair", "title": "Phone pairs with this Mac over Wi-Fi" });
    let slow = stopped_card_of(
        &task(json!({
            "taskId": "s11", "title": "Slow search", "kind": "change", "phase": "stopped",
            "stopped": {
                "by": "althar", "at": "2026-09-29T09:00:00.000Z", "who": "lead", "lead": pairing,
                "why": "It reads the wrong index.",
            },
        })),
        NOW,
        None,
    );
    let by_hand = stopped_card_of(
        &task(json!({
            "taskId": "s13", "title": "Stopped by hand", "kind": "change", "phase": "stopped",
            "stopped": { "by": null, "at": "2026-09-29T09:00:00.000Z", "who": "person" },
        })),
        NOW,
        None,
    );
    // A lead's stop names its task, and the reason it gave; the person's says so.
    assert_eq!(
        slow.why.as_deref(),
        Some("Stopped by Phone pairs with this Mac over Wi-Fi: It reads the wrong index")
    );
    assert_eq!(by_hand.why.as_deref(), Some("Stopped by you"));
    // Folded into another task: a quiet row, not a card with a track and a violet Resume.
    let folded = task(json!({
        "taskId": "s12", "title": "Crisp pull-to-reload icon", "kind": "change", "phase": "stopped",
        "stopped": {
            "by": "althar", "at": "2026-09-29T09:00:00.000Z", "who": "lead", "lead": pairing,
            "why": "Asked to.", "into": pairing,
        },
    }));
    assert!(althar_window::shared::tasks::is_folded(
        folded.stopped.as_ref()
    ));
    assert_eq!(
        folded
            .stopped
            .as_ref()
            .and_then(|stopped| stopped.into.as_ref())
            .map(|into| into.thread_id.as_str()),
        Some("th-pair")
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// The cards of what waits on a call, and of the calls no task waits on.

fn agent_name(id: Option<&str>) -> String {
    match id {
        Some("claude-code") => "Claude Code".to_owned(),
        Some("codex") => "Codex".to_owned(),
        Some(other) => other.to_owned(),
        None => String::new(),
    }
}

fn stuck_call(
    id: &str,
    step: &str,
    why: &str,
    task_id: Option<&str>,
    agent: Value,
) -> althar_contract::BoardCall {
    call(json!({
        "id": id, "kind": "stuck", "title": "", "reason": "", "command": null, "taskId": task_id,
        "threadId": task_id.map_or("thc".to_owned(), |one| format!("th-{one}")),
        "stuck": { "step": step, "why": why, "detail": null, "agentId": agent, "round": 0, "open": 0 },
    }))
}

fn waiting_on(work: Value, call: althar_contract::BoardCall) -> Waiting {
    Waiting {
        task: std::sync::Arc::new(task(work)),
        call,
    }
}

#[test]
fn says_what_stopped_a_step_publishing_or_with_no_agent_to_name_on_a_task_s_card_and_a_calls_own() {
    let publishing = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "s1", "threadId": "th-s1", "title": "Publishing", "phase": "waiting" }),
            stuck_call("x1", "publish", "failed_to_start", Some("s1"), Value::Null),
        ),
        &nobody,
        false,
        NOW,
    );
    let nobody_named = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "s2", "threadId": "th-s2", "title": "Nobody named", "phase": "waiting" }),
            stuck_call("x2", "implement", "session_ended", Some("s2"), Value::Null),
        ),
        &nobody,
        false,
        NOW,
    );
    // Failed, it is a problem; waiting, it is why.
    assert_eq!(
        publishing.problem.as_deref(),
        Some("Couldn't open the pull request.")
    );
    assert!(
        nobody_named
            .why
            .as_deref()
            .is_some_and(|why| why.starts_with("The agent closed before finishing the step"))
    );
    let own = call_card_of(
        &stuck_call("x3", "implement", "session_ended", None, Value::Null),
        &nobody,
        false,
        NOW,
    );
    assert!(
        own.title
            .starts_with("The agent closed before finishing the step")
    );
}

#[test]
fn says_a_stuck_step_by_the_agent_it_names_and_a_question_with_its_options() {
    let stuck = call_card_of(
        &stuck_call(
            "x1",
            "implement",
            "session_ended",
            Some("t"),
            json!("claude-code"),
        ),
        &agent_name,
        false,
        NOW,
    );
    assert_eq!(stuck.title, "Claude Code closed before finishing the step.");
    assert_eq!(stuck.kind, "Stuck");
    let question = call_card_of(
        &call(json!({
            "id": "c1", "kind": "question", "title": "Which database?", "command": null,
            "question": {
                "message": "Which database?", "fields": [{
                    "id": "db", "question": "Which database?", "type": "choice", "multiple": false, "required": true,
                    "options": [{ "label": "Postgres", "value": "pg" }, { "label": "SQLite", "value": "sqlite" }],
                }],
            },
        })),
        &nobody,
        false,
        NOW,
    );
    assert_eq!(question.kind, "Question");
    assert_eq!(question.options, ["Postgres", "SQLite"]);
    assert_eq!(question.decide.as_deref(), Some("Answer"));
}

#[test]
fn draws_plans_waiting_stopped_and_planless_work_stuck_calls_and_what_settled() {
    // Stopped, it waits on the person: it says what stopped it and when, not how long it has run.
    let stopped = stopped_card_of(
        &task(json!({
            "taskId": "d", "title": "Stopped work", "phase": "stopped", "startedAt": "2026-10-01T07:30:00.000Z",
            "stopped": { "by": "declined", "at": "2026-10-01T08:00:00.000Z" },
        })),
        NOW,
        None,
    );
    assert_eq!(
        stopped.why.as_deref(),
        Some("Stopped when you declined a command")
    );
    assert_eq!(stopped.at.as_deref(), Some("2h ago"));
    let planless = running_of(&task(json!({
        "taskId": "e", "title": "A conversation", "phase": "running", "plan": null,
        "startedAt": "2026-10-01T09:59:30.000Z",
    })));
    assert_eq!(planless.word, "Conversation");
    let stuck = call_card_of(
        &stuck_call(
            "s-implement",
            "implement",
            "session_ended",
            None,
            json!("claude-code"),
        ),
        &agent_name,
        false,
        NOW,
    );
    assert_eq!(stuck.title, "Claude Code closed before finishing the step.");
    // A step held for a usage limit says whom it waits for, and when they're back.
    let paused = running_card_of(
        &task(json!({
            "taskId": "w", "title": "Waiting on a reset", "phase": "running", "step": "implement",
            "waits": { "agentId": "codex", "until": "2026-10-01T13:40:00.000Z" },
        })),
        NOW,
        &agent_name,
        None,
    );
    assert!(
        paused
            .why
            .as_deref()
            .is_some_and(|why| why.starts_with("Codex is out of usage until ")),
        "{:?}",
        paused.why
    );
    // One waiting for a free agent says so, and what for.
    let queued = running_of(&task(json!({
        "taskId": "q", "title": "Waiting for a free agent", "phase": "running", "step": "implement",
        "queued": { "busy": 4, "atOnce": 4 },
    })));
    assert_eq!(queued.why.as_deref(), Some("4 agents busy"));
    assert_eq!(queued.word, "Waiting");
    let publishing = call_card_of(
        &stuck_call(
            "s-publish-failed",
            "publish",
            "failed_to_start",
            None,
            json!("claude-code"),
        ),
        &agent_name,
        false,
        NOW,
    );
    assert_eq!(
        publishing.problem.as_deref(),
        Some("Couldn't open the pull request.")
    );
    let not_connected = call_card_of(
        &stuck_call(
            "s-publish-nc",
            "publish",
            "not_connected",
            None,
            json!("claude-code"),
        ),
        &agent_name,
        false,
        NOW,
    );
    assert!(
        not_connected
            .problem
            .as_deref()
            .is_some_and(|problem| problem.contains("isn't connected to this repository's host"))
    );
}

#[test]
fn says_whom_work_waits_for_by_its_id_where_the_agent_isnt_on_this_mac() {
    let waits = running_card_of(
        &task(json!({
            "taskId": "w", "title": "Waiting on a reset", "phase": "running", "step": "implement",
            "waits": { "agentId": "grok", "until": NOW },
        })),
        NOW,
        &agent_name,
        None,
    );
    assert!(
        waits
            .why
            .as_deref()
            .is_some_and(|why| why.starts_with("grok is out of usage until"))
    );
}

#[test]
fn names_work_in_the_line_as_up_next_and_says_it_waits_for_a_free_agent() {
    let queued = running_of(&task(json!({
        "taskId": "q", "title": "In the line", "phase": "running", "queued": { "busy": 4, "atOnce": 4 }, "inLine": true,
    })));
    assert!(
        queued
            .why
            .as_deref()
            .is_some_and(|why| why.contains("4 agents busy"))
    );
}

#[test]
fn says_a_task_that_waits_on_a_call_by_its_kind_and_why_and_a_signed_out_step_by_signing_it_in_again()
 {
    let signed_out = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "g", "title": "Signed out", "phase": "waiting" }),
            stuck_call(
                "x",
                "implement",
                "signed_out",
                Some("g"),
                json!("claude-code"),
            ),
        ),
        &agent_name,
        true,
        NOW,
    );
    assert_eq!(signed_out.status, Some(TaskStatus::Yours));
    assert!(signed_out.problem.is_some());
    assert_eq!(
        step_of(&signed_out, 0).5,
        Some(&Press::SignIn {
            agent_id: "claude-code".to_owned()
        })
    );
    let asks = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "t3", "title": "Ship it", "phase": "waiting" }),
            permission(),
        ),
        &nobody,
        false,
        NOW,
    );
    assert_eq!(asks.word, "Permission");
    assert_eq!(asks.why.as_deref(), Some("Wants to run"));
    assert_eq!(asks.command.as_deref(), Some("make deploy"));
    assert_eq!(asks.at.as_deref(), Some("50m ago"));
    assert!(asks.next.is_empty());
    let question = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "k12", "title": "Asked a question", "phase": "waiting", "kind": "plain" }),
            call(
                json!({ "id": "c1", "kind": "question", "title": "Which database?", "command": null }),
            ),
        ),
        &nobody,
        false,
        NOW,
    );
    assert_eq!(question.word, "Question");
    assert_eq!(question.why.as_deref(), Some("Which database?"));
    assert_eq!(nexts(&question), ["Answer"]);
}

#[test]
fn puts_what_waits_on_issues_and_on_an_abandoned_blocker_in_the_cards_of_needs_you() {
    let issues = issues_card_of(&task(json!({
        "phase": "waiting", "issues": { "drafts": 2, "changes": 0 },
    })));
    assert_eq!(issues.word, "Issues to file");
    assert_eq!(issues.status, Some(TaskStatus::Yours));
    let abandoned = abandoned_card_of(&task(json!({
        "phase": "planned",
        "waitsFor": [{ "taskId": "b1", "threadId": "thb", "slug": "the-base-work", "title": "The base work", "stands": "abandoned" }],
    })));
    assert_eq!(abandoned.word, "Blocker abandoned");
    assert!(abandoned.why.is_some());
}

// ---------------------------------------------------------------------------------------------------------------------
// Each kind's card.

fn reviewing(with: Value) -> Value {
    let mut base = json!({
        "product": "github", "repository": "kestrel/api", "number": 1199, "url": "https://github.com/kestrel/api/pull/1199",
        "title": "Send back won’t restart a dead lead session", "author": "ninemate", "outside": true, "additions": 58,
        "deletions": 20, "findings": 3, "blocking": 1, "verdict": "changes", "posted": null,
    });
    if let (Some(base), Some(with)) = (base.as_object_mut(), with.as_object()) {
        base.extend(with.clone());
    }
    base
}

fn pictures_url(digest: &str) -> String {
    format!("althar-picture://shot/{digest}?w=1120")
}

#[test]
fn says_where_each_stands_in_a_word_its_kinds_word_and_at_most_one_card_in_the_card_and_one_fact() {
    let object_of = |card: &Card| card.object.as_ref().map(object_words).unwrap_or_default();
    // A change at work: its step, its track, its branch with how big it is so far; a change is the usual kind, so unsaid.
    let on_branch = task(json!({
        "taskId": "k1", "title": "On its branch", "phase": "running", "step": "implement",
        "changed": { "files": 2, "add": 84, "del": 6 },
    }));
    let card = running_of(&on_branch);
    assert_eq!(card.word, "Implement");
    assert_eq!(
        card.track
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        ["Implement", "Review"]
    );
    assert_eq!(kind_word_of(&on_branch), None);
    assert_eq!(card.kind, Some(Kind::Change));
    assert_eq!(object_of(&card), ["althar/add-a-retry", "+84"]);
    // With its pull request open: the pull request, and its checks so far.
    let card = running_of(&task(json!({
        "taskId": "k2", "title": "With its pull request", "phase": "running", "step": "implement", "followUp": true,
        "change": change_json(json!({
            "checks": { "outcome": "running", "passed": 6, "failed": 0, "running": 2, "total": 8, "failing": [], "list": [] },
        })),
    })));
    assert_eq!(card.word, "Follow-up");
    assert_eq!(card.track[0].label, "Follow-up");
    assert_eq!(object_of(&card)[0], "#12");
    assert_eq!(facts(&card), ["6 of 8 checks passed"]);
    // A plain task at work says only that it works.
    let plain = task(json!({
        "taskId": "k3", "title": "Just looking", "phase": "running", "kind": "plain", "plan": null, "branch": null,
    }));
    let card = running_of(&plain);
    assert_eq!(card.word, "Working");
    assert_eq!(kind_word_of(&plain), None);
    assert!(card.track.is_empty());
    // A review reads someone else's pull request: its number, whose, and what it found so far.
    let review = task(json!({
        "taskId": "k4", "title": "Review #1202", "phase": "running", "kind": "review",
        "reviewing": reviewing(json!({ "number": 1202, "findings": 1 })),
    }));
    let card = running_of(&review);
    assert_eq!(card.word, "Reading");
    assert_eq!(kind_word_of(&review).as_deref(), Some("Review"));
    assert_eq!(object_of(&card)[..2], ["#1202", "ninemate"]);
    assert_eq!(facts(&card), ["1 finding so far"]);
    // Ready to accept: how its checks went, or which failed, and the next thing to do. A draft isn't in the way:
    // accepting marks it ready.
    let card = ready_of(&task(json!({
        "taskId": "k5", "title": "Ready with checks", "phase": "ready", "change": change_json(json!({ "checks": passed(8) })),
    })));
    assert_eq!(facts(&card), ["All 8 checks passed"]);
    assert_eq!(nexts(&card), ["Accept and merge"]);
    let card = ready_of(&task(json!({
        "taskId": "k6", "title": "Checks failed", "phase": "ready", "change": change_json(json!({})),
    })));
    assert_eq!(facts(&card), ["test failed"]);
    assert_eq!(nexts(&card), ["Ask the lead to fix it"]);
    let card = ready_of(&task(json!({
        "taskId": "k7", "title": "Unchecked", "phase": "ready", "change": change_json(json!({ "checks": null })),
    })));
    assert_eq!(facts(&card), ["No checks ran"]);
    // A review drafted: its findings, louder, then what they come to.
    let card = ready_of(&task(json!({
        "taskId": "k8", "title": "Review #1199", "phase": "ready", "kind": "review", "reviewing": reviewing(json!({})),
    })));
    assert_eq!(card.word, "Review drafted");
    assert_eq!(
        card.foot,
        Some(Foot::Findings {
            count: 3,
            detail: Some("1 blocking · request changes".to_owned())
        })
    );
    // A plain task that finished: its pictures, small, drawn from the store; or else its files.
    let card = ready_of(&task(json!({
        "taskId": "k9", "title": "Prototype the empty state", "phase": "ready", "kind": "plain",
        "handed": {
            "pictures": [
                { "digest": "a".repeat(64), "mediaType": "image/png", "bytes": 9, "width": 4, "height": 3, "name": "one.png", "unkept": null },
                { "digest": null, "mediaType": "image/png", "bytes": 9, "width": null, "height": null, "name": "big.png", "unkept": "too_large" },
                { "digest": "b".repeat(64), "mediaType": "image/png", "bytes": 9, "width": 4, "height": 3, "name": null, "unkept": null },
            ],
            "files": [{ "path": "/tmp/notes.md", "add": null }],
        },
    })));
    assert_eq!(card.word, "Finished");
    // One that wasn't kept isn't drawn; one with no name is called as the thread calls it.
    // Beside its branch, never in place of it.
    let thumbs = match &card.object {
        Some(Object::Chips(chips)) => chips.first(),
        other => other.as_ref(),
    };
    match thumbs {
        Some(Object::Thumbs(thumbs)) => assert_eq!(
            thumbs
                .iter()
                .map(|thumb| (thumb.src.clone(), thumb.name.clone()))
                .collect::<Vec<_>>(),
            [
                (pictures_url(&"a".repeat(64)), "one.png".to_owned()),
                (pictures_url(&"b".repeat(64)), "Image 3".to_owned()),
            ]
        ),
        other => panic!("not pictures: {other:?}"),
    }
    let card = ready_of(&task(json!({
        "taskId": "k10", "title": "Draft the notes", "phase": "ready", "kind": "plain",
        "handed": { "pictures": [], "files": [{ "path": "docs/releases/notes-0.4.md", "add": 64 }] },
    })));
    assert_eq!(object_of(&card)[..2], ["notes-0.4.md", "+64"]);
    let card = ready_of(&task(json!({
        "taskId": "k11", "title": "Which partners call v1?", "phase": "ready", "kind": "plain", "branch": null,
    })));
    assert_eq!(card.word, "Finished");
    assert_eq!(card.object, None);
    // One that handed nothing back but wrote in the repository: its branch, which stays on this Mac, and how big it is.
    let sketched = task(json!({
        "taskId": "k19", "title": "Sketch the settings", "phase": "ready", "kind": "plain",
        "branch": "althar/sketch-the-settings", "changed": { "files": 1, "add": 31, "del": 0 },
    }));
    let card = ready_of(&sketched);
    assert_eq!(card.word, "Finished");
    assert_eq!(object_of(&card), ["althar/sketch-the-settings", "+31"]);
    assert_eq!(kind_word_of(&sketched), None);
    // Merged, with commits after it: its branch, with what is in no pull request yet.
    let card = ready_of(&task(json!({
        "taskId": "k16", "title": "Merged, then more", "phase": "ready", "change": change_json(json!({ "state": "merged" })),
        "unshipped": { "commits": 2, "add": 395, "del": 383 },
    })));
    assert_eq!(card.word, "Ready for a new pull request");
    assert_eq!(object_of(&card), ["althar/add-a-retry", "+395"]);
    // One repository's pull request open, another's commits in none: both.
    let card = ready_of(&task(json!({
        "taskId": "k17", "title": "Two repositories", "phase": "ready",
        "change": change_json(json!({ "checks": passed(2) })), "unshipped": { "commits": 1, "add": 7, "del": 1 },
    })));
    assert_eq!(card.word, "Ready to accept");
    assert_eq!(object_of(&card)[0], "#12");
    assert!(object_of(&card).contains(&"+7".to_owned()));
    // A review whose pull request isn't read yet says only where it stands.
    let card = ready_of(&task(
        json!({ "taskId": "k18", "title": "Review, read", "phase": "ready", "kind": "review" }),
    ));
    assert_eq!(card.word, "Review drafted");
    // Rows say their kind's word, and a plain task's none.
    assert_eq!(
        kind_word_of(&task(json!({ "kind": "plain", "phase": "settled" }))),
        None
    );
    assert_eq!(kind_word_of(&task(json!({ "phase": "held" }))), None);
    // A task in the person's own checkout says so with its kind's word (ADR-091).
    assert_eq!(
        kind_word_of(&task(json!({ "kind": "change", "local": true }))).as_deref(),
        Some("Local")
    );
    assert_eq!(
        kind_word_of(&task(json!({ "kind": "review", "local": true }))).as_deref(),
        Some("Review · Local")
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// What stands between a ready change and merging.

#[test]
fn says_it_in_one_line_the_most_pressing_first_with_the_one_next_thing_to_do_at_its_end() {
    let list = |states: &[&str]| -> Vec<Value> {
        states
            .iter()
            .enumerate()
            .map(|(at, state)| json!({ "name": format!("check {}", at + 1), "state": state, "summary": null }))
            .collect()
    };
    let with = |with: Value| {
        said(&ready_of(&task(
            json!({ "phase": "ready", "change": open_change(with) }),
        )))
    };
    let good = with(json!({}));
    assert!(
        good.contains("All 5 checks passed Accept and merge"),
        "{good}"
    );
    assert!(with(json!({ "draft": true })).contains("All 5 checks passed Accept and merge"));
    // Checks running: nothing to do but wait.
    let running_checks = with(json!({
        "checks": { "outcome": "running", "passed": 3, "failed": 0, "running": 2, "total": 5, "failing": [], "list": [] },
    }));
    assert!(
        running_checks.contains("Checks running, 3 of 5 passed"),
        "{running_checks}"
    );
    assert!(!running_checks.contains("Accept and merge") && !running_checks.contains("Push"));
    let conflict = with(json!({ "conflicts": true, "target": "main" }));
    assert!(
        conflict.contains("Conflicts with main Ask the lead to resolve it"),
        "{conflict}"
    );
    // A conflict or a failed check in the way: not ready to accept.
    assert!(conflict.contains("Not ready to accept"));
    let two = with(
        json!({ "localHead": "def456", "unpushed": 2, "checks": change_json(json!({}))["checks"].clone() }),
    );
    assert!(two.contains("Not ready to accept"), "{two}");
    let to_push = with(json!({ "localHead": "def456", "unpushed": 3 }));
    assert!(to_push.contains("Ready to accept"), "{to_push}");
    assert!(
        to_push.contains("checks passed Push 3 commits"),
        "{to_push}"
    );
    let clears = with(json!({
        "localHead": "def456", "unpushed": 5, "conflicts": true, "target": "main", "checks": passed(5),
    }));
    // Commits beside a conflict: pushing them is what clears it.
    assert!(clears.contains("Ready once pushed"), "{clears}");
    assert!(
        clears.contains("The push should resolve the conflict with main"),
        "{clears}"
    );
    assert!(two.contains("test failed Push 2 commits"), "{two}");
    // Commits counted before the branch's head here is known aren't said.
    assert!(with(json!({ "unpushed": 2 })).contains("All 5 checks passed Accept and merge"));
    // Cancelled: said in place of a pass, and nothing to do from here but open the task.
    let cancelled = with(json!({
        "checks": {
            "outcome": "passed", "passed": 3, "failed": 0, "running": 0, "total": 5, "failing": [],
            "list": list(&["passed", "passed", "passed", "cancelled", "skipped"]),
        },
    }));
    assert!(cancelled.contains("check 4 cancelled"), "{cancelled}");
    assert!(!cancelled.contains("checks passed") && !cancelled.contains("Accept and merge"));
    let skipped = with(json!({
        "checks": {
            "outcome": "passed", "passed": 4, "failed": 0, "running": 0, "total": 5, "failing": [],
            "list": list(&["passed", "passed", "passed", "passed", "skipped"]),
        },
    }));
    assert!(
        skipped.contains("All 4 checks passed Accept and merge"),
        "{skipped}"
    );
    // Closed after it was ready: nothing is in its way, and nothing to do to it.
    let closed = with(json!({ "state": "closed" }));
    assert!(
        !closed.contains("checks passed") && !closed.contains("Accept and merge"),
        "{closed}"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// A ready card's next step, done from the card.

fn ready_change(task_id: &str, title: &str, with: Value) -> BoardTask {
    task(json!({
        "taskId": task_id, "threadId": format!("th-{task_id}"), "title": title, "phase": "ready",
        "change": open_change(with),
    }))
}

#[test]
fn pushes_right_there_and_does_not_open_the_task() {
    let work = ready_change(
        "s5",
        "Commits to push",
        json!({ "localHead": "def456", "unpushed": 3 }),
    );
    let mut sets = Sets::default();
    let card = ready_card_of(&work, Some(&sets.acting()));
    // A button of its own, named for what it does and to which pull request.
    let (words, signal, busy, doing, label, press) = step_of(&card, 0);
    assert_eq!(
        (words, signal, busy, doing, label),
        (
            "Push 3 commits",
            true,
            false,
            Some("Pushing 3 commits"),
            Some("Push 3 commits to #12")
        )
    );
    assert_eq!(
        press,
        Some(&Press::Push {
            task_id: "s5".to_owned(),
            head: "def456".to_owned(),
            url: "https://github.com/kestrel/api/pull/12".to_owned(),
        })
    );
    // While it runs, it says so.
    sets.pushing.insert("s5".to_owned());
    let card = ready_card_of(&work, Some(&sets.acting()));
    assert!(step_of(&card, 0).2);
}

#[test]
fn updates_the_card_by_itself_once_the_runtime_reports_the_push_the_unpushed_line_goes_the_next_thing_is_to_merge()
 {
    let sets = Sets::default();
    let before = ready_card_of(
        &ready_change(
            "s5",
            "Commits to push",
            json!({ "localHead": "def456", "unpushed": 3 }),
        ),
        Some(&sets.acting()),
    );
    assert_eq!(step_of(&before, 0).4, Some("Push 3 commits to #12"));
    let after = ready_card_of(
        &ready_change(
            "s5",
            "Commits to push",
            json!({ "localHead": "def456", "head": "def456", "unpushed": 0, "additions": 20, "deletions": 5 }),
        ),
        Some(&sets.acting()),
    );
    // It was pushed and nothing is left to push: what is next is to merge, at the new head.
    assert_eq!(nexts(&after), ["Accept and merge"]);
    match &after.next[0] {
        Next::Merge { label, press, .. } => {
            assert_eq!(label, "Accept and merge #12");
            assert!(matches!(press, Press::Merge { head, .. } if head == "def456"));
        }
        Next::Step { .. } => panic!("a step"),
    }
    assert!(
        object_words(after.object.as_ref().unwrap_or(&Object::Chips(Vec::new())))
            .contains(&"+20".to_owned())
    );
}

#[test]
fn keeps_each_cards_own_state_when_two_push_at_once_one_finishing_does_not_free_the_other() {
    let mut sets = Sets::default();
    let a = ready_change(
        "s5",
        "Commits to push",
        json!({ "localHead": "def456", "unpushed": 3 }),
    );
    let b = ready_change(
        "s6",
        "More commits to push",
        json!({ "localHead": "def456", "unpushed": 2 }),
    );
    sets.pushing.insert("s5".to_owned());
    sets.pushing.insert("s6".to_owned());
    let acting = sets.acting();
    assert!(step_of(&ready_card_of(&a, Some(&acting)), 0).2);
    assert!(step_of(&ready_card_of(&b, Some(&acting)), 0).2);
    // B finishes first; A is still pushing.
    sets.pushing.remove("s6");
    let acting = sets.acting();
    assert!(!step_of(&ready_card_of(&b, Some(&acting)), 0).2);
    assert!(step_of(&ready_card_of(&a, Some(&acting)), 0).2);
    assert_eq!(
        step_of(&ready_card_of(&b, Some(&acting)), 0).4,
        Some("Push 2 commits to #12")
    );
}

#[test]
fn says_why_a_push_failed_in_a_line_and_offers_to_try_again_another_cards_push_does_not_clear_it() {
    let mut sets = Sets::default();
    sets.failed.insert(
        "s5".to_owned(),
        failure(Action::Push, "GitHub says: the branch is protected"),
    );
    let a = ready_change(
        "s5",
        "Commits to push",
        json!({ "localHead": "def456", "unpushed": 3 }),
    );
    let b = ready_change(
        "s6",
        "More commits to push",
        json!({ "localHead": "def456", "unpushed": 2 }),
    );
    let card = ready_card_of(&a, Some(&sets.acting()));
    match &card.foot {
        Some(Foot::FactLine(line)) => {
            assert_eq!(
                line[0].words,
                "Push failed: GitHub says: the branch is protected"
            );
            assert_eq!(
                (line[0].icon, line[0].tone, line[0].alert),
                (Some(FactIcon::Close), Tone::Danger, true)
            );
        }
        other => panic!("not a line: {other:?}"),
    }
    // The commits are still not on it, and the button now tries again.
    let (words, _, _, _, label, _) = step_of(&card, 0);
    assert_eq!(words, "Try again");
    assert_eq!(label, Some("Try pushing 3 commits to #12 again"));
    // The other card's push is its own.
    let other = ready_card_of(&b, Some(&sets.acting()));
    assert!(
        !facts(&other)
            .iter()
            .any(|fact| fact.contains("Push failed"))
    );
}

#[test]
fn merges_right_there_at_the_head_the_card_showed() {
    let sets = Sets::default();
    let card = ready_card_of(
        &ready_change("s1", "Good to merge", json!({})),
        Some(&sets.acting()),
    );
    match &card.next[0] {
        Next::Merge {
            words,
            label,
            busy,
            press,
            bypass,
        } => {
            assert_eq!(
                (words.as_str(), label.as_str(), *busy),
                ("Accept and merge", "Accept and merge #12", false)
            );
            assert_eq!(
                press,
                &Press::Merge {
                    task_id: "s1".to_owned(),
                    head: "abc123".to_owned(),
                    url: "https://github.com/kestrel/api/pull/12".to_owned(),
                    bypass: false,
                }
            );
            assert_eq!(bypass, &None);
        }
        Next::Step { .. } => panic!("a step"),
    }
}

#[test]
fn merges_a_pull_request_whose_head_its_host_didnt_say_as_the_card_showed_it() {
    let sets = Sets::default();
    let card = ready_card_of(
        &task(json!({
            "taskId": "m1", "threadId": "thm1", "title": "Good to merge", "phase": "ready",
            "change": change_json(json!({ "draft": false, "head": null, "checks": checks(2, 0) })),
        })),
        Some(&sets.acting()),
    );
    match &card.next[0] {
        Next::Merge { label, press, .. } => {
            assert_eq!(label, "Accept and merge #12");
            assert_eq!(
                press,
                &Press::Merge {
                    task_id: "m1".to_owned(),
                    head: String::new(),
                    url: "https://github.com/kestrel/api/pull/12".to_owned(),
                    bypass: false,
                }
            );
        }
        Next::Step { .. } => panic!("a step"),
    }
}

#[test]
fn offers_a_bypass_of_the_merge_queue_only_where_its_host_allows_it() {
    let sets = Sets::default();
    let card = ready_card_of(
        &ready_change("s1", "Queued", json!({ "canBypassQueue": true })),
        Some(&sets.acting()),
    );
    match &card.next[0] {
        Next::Merge {
            bypass: Some(Press::Merge { bypass, .. }),
            ..
        } => assert!(*bypass),
        other => panic!("no bypass: {other:?}"),
    }
}

#[test]
fn says_a_merge_is_under_way_in_the_strips_words() {
    let mut sets = Sets::default();
    sets.merging.insert("s1".to_owned());
    let card = ready_card_of(
        &ready_change("s1", "Good to merge", json!({})),
        Some(&sets.acting()),
    );
    match &card.next[0] {
        Next::Merge { words, busy, .. } => assert_eq!((words.as_str(), *busy), ("Merging", true)),
        Next::Step { .. } => panic!("a step"),
    }
}

#[test]
fn leaves_what_needs_the_lead_to_the_task_words_that_open_it_not_a_button_of_their_own() {
    let sets = Sets::default();
    for (title, with) in [
        (
            "In conflict",
            json!({ "conflicts": true, "target": "main" }),
        ),
        (
            "Checks failed",
            json!({ "checks": change_json(json!({}))["checks"].clone() }),
        ),
    ] {
        let card = ready_card_of(&ready_change("s4", title, with), Some(&sets.acting()));
        assert_eq!(card.next.len(), 1);
        assert_eq!(step_of(&card, 0).5, None);
    }
    let card = ready_card_of(
        &ready_change(
            "s4",
            "In conflict",
            json!({ "conflicts": true, "target": "main" }),
        ),
        Some(&sets.acting()),
    );
    assert_eq!(nexts(&card), ["Ask the lead to resolve it"]);
}

#[test]
fn says_why_the_lead_couldnt_resolve_a_conflict_and_opens_its_task_rather_than_asking_the_lead_again_dev_173()
 {
    let why = "The lead couldn’t resolve the conflict with main. change.txt still conflicts.";
    let sets = Sets::default();
    let mut work = serde_json::to_value(ready_change(
        "s10",
        "Handed back",
        json!({ "conflicts": true, "target": "main" }),
    ))
    .unwrap_or_default();
    work["handedBack"] = json!(why);
    let card = ready_card_of(&decoded(work), Some(&sets.acting()));
    assert_eq!(card.word, "Merge conflict");
    assert_eq!(facts(&card), [why]);
    // Nothing offers to resolve it again.
    assert!(card.next.is_empty());
}

#[test]
fn shows_only_what_fails_where_its_lead_brought_its_failing_checks_to_the_person() {
    let why = "Fails on main too: test times out in limit.test.ts. Fixing it on main brings this one green.";
    let sets = Sets::default();
    let mut work = serde_json::to_value(ready_change(
        "s13",
        "Broken on main",
        json!({ "checks": change_json(json!({}))["checks"].clone() }),
    ))
    .unwrap_or_default();
    work["checksBack"] = json!(why);
    let card = ready_card_of(&decoded(work), Some(&sets.acting()));
    // One fact, with its glyph: the lead's line is in its task, not on the card.
    assert!(!said(&card).contains(why));
    match &card.foot {
        Some(Foot::FactLine(line)) => {
            assert_eq!(line.len(), 1);
            assert!(line[0].words.ends_with(" failed"));
            assert_eq!(line[0].icon, Some(FactIcon::Close));
        }
        other => panic!("not a line: {other:?}"),
    }
    // Not a conflict: nothing offers to resolve one; nor to ask the lead to fix what it said isn't the change's.
    assert!(!said(&card).contains("Ask the lead to fix it"));
    assert_ne!(card.word, "Merge conflict");
    assert!(card.next.is_empty());
}

#[test]
fn says_where_althar_couldnt_look_for_a_conflict_and_keeps_its_next_step() {
    let why = "Its folder isn’t on this computer, so Althar can’t merge main into it here.";
    let sets = Sets::default();
    let mut work =
        serde_json::to_value(ready_change("s12", "Not looked at", json!({}))).unwrap_or_default();
    work["conflictUnchecked"] = json!(why);
    let card = ready_card_of(&decoded(work), Some(&sets.acting()));
    assert_eq!(facts(&card)[0], why);
    // Not said to conflict: Althar doesn't know.
    assert_ne!(card.word, "Merge conflict");
    assert_eq!(nexts(&card), ["Accept and merge"]);
    // Its glyph is the branch's, once; the first fact carries none after it.
    match &card.foot {
        Some(Foot::FactLine(line)) => {
            assert_eq!(line[0].icon, Some(FactIcon::Branch));
            assert_eq!(line[1].icon, None);
        }
        other => panic!("not a line: {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// A ready card's own ways.

fn corner_of(card: &Card) -> Option<(Option<Press>, Option<Press>, bool)> {
    card.corner.as_ref().map(|corner| match corner {
        Corner::SettleWays { done, keep, busy } => (
            done.as_ref().map(|(press, _)| press.clone()),
            keep.as_ref().map(|(press, _)| press.clone()),
            *busy,
        ),
    })
}

fn done(task_id: &str) -> Option<Press> {
    Some(Press::MarkDone {
        task_id: task_id.to_owned(),
    })
}

fn keep(task_id: &str) -> Option<Press> {
    Some(Press::Keep {
        task_id: task_id.to_owned(),
    })
}

#[test]
fn offers_done_and_keep_for_later_in_a_finished_cards_corner_where_it_isnt_a_change() {
    let sets = Sets::default();
    let acting = sets.acting();
    let corner = |with: Value| corner_of(&ready_card_of(&task(with), Some(&acting)));
    // A finished plain task: both. A review drafted: Keep for later alone. A change: neither.
    assert_eq!(
        corner(json!({ "taskId": "p1", "phase": "ready", "kind": "plain", "branch": null })),
        Some((done("p1"), keep("p1"), false))
    );
    assert_eq!(
        corner(json!({ "taskId": "r1", "phase": "ready", "kind": "review", "branch": null })),
        Some((None, keep("r1"), false))
    );
    // A review posted and answered since: Finished, with both.
    let answered = task(json!({
        "taskId": "r2", "phase": "ready", "kind": "review", "branch": null,
        "reviewing": reviewing(json!({
            "number": 1200, "findings": 0, "blocking": 0, "verdict": "comment", "outside": false,
            "posted": { "url": "https://github.com/kestrel/api/pull/1200#pullrequestreview-1", "at": "2026-10-14T09:00:00.000Z" },
            "waiting": false,
        })),
    }));
    let card = ready_card_of(&answered, Some(&acting));
    assert_eq!(card.word, "Finished");
    assert_eq!(corner_of(&card), Some((done("r2"), keep("r2"), false)));
    assert_eq!(
        corner(json!({ "taskId": "t4", "phase": "ready", "change": change_json(json!({})) })),
        None
    );
    // Where the place offers neither, the card has no corner.
    assert_eq!(
        ready_card_of(&task(json!({ "phase": "ready", "kind": "plain" })), None).corner,
        None
    );
}

#[test]
fn says_done_is_under_way_and_keeps_keep_for_later_from_being_pressed_meanwhile() {
    let mut sets = Sets::default();
    sets.settling.insert("f1".to_owned());
    let card = ready_card_of(
        &task(
            json!({ "taskId": "f1", "title": "Prototype the tabs", "phase": "ready", "kind": "plain", "branch": null }),
        ),
        Some(&sets.acting()),
    );
    assert_eq!(corner_of(&card), Some((done("f1"), keep("f1"), true)));
}

#[test]
fn offers_keep_for_later_on_a_prototype_that_ended_on_its_branch_and_not_on_a_change_with_its_pull_request_open()
 {
    let sets = Sets::default();
    let acting = sets.acting();
    let sketch = ready_card_of(
        &task(json!({ "taskId": "p1", "phase": "ready", "kind": "change", "change": null })),
        Some(&acting),
    );
    assert_eq!(corner_of(&sketch), Some((None, keep("p1"), false)));
    let opened = ready_card_of(
        &task(
            json!({ "taskId": "p2", "phase": "ready", "kind": "change", "change": change_json(json!({})) }),
        ),
        Some(&acting),
    );
    assert_eq!(corner_of(&opened), None);
}

#[test]
fn offers_keep_for_later_on_a_prototype_whose_commits_wait_to_be_accepted_beside_ship() {
    let sets = Sets::default();
    let held = ready_card_of(
        &task(json!({
            "taskId": "p3", "title": "Prototype the lanes", "phase": "ready", "kind": "change", "change": null,
            "held": { "since": NOW, "commits": 2 },
        })),
        Some(&sets.acting()),
    );
    assert_eq!(step_of(&held, 0).4, Some("Ship 2 commits"));
    assert_eq!(corner_of(&held), Some((None, keep("p3"), false)));
}

#[test]
fn says_what_waits_for_ship_and_ships_it_from_the_card_whatever_its_pull_requests_checks_say() {
    let sets = Sets::default();
    let card = ready_card_of(
        &task(json!({
            "taskId": "h1", "threadId": "thh1", "title": "Retry twice", "phase": "ready",
            "change": change_json(json!({ "draft": false, "localHead": "def456", "unpushed": 2, "checks": checks(1, 1) })),
            "held": { "since": NOW, "commits": 2 },
        })),
        Some(&sets.acting()),
    );
    assert_eq!(card.word, "Not shipped");
    // Its checks are the pushed head's, which Ship replaces: said beside it, and no Push of its own.
    assert_eq!(facts(&card), ["2 commits not shipped", "1 check failed"]);
    assert_eq!(nexts(&card), ["Ship"]);
    assert_eq!(step_of(&card, 0).4, Some("Ship 2 commits"));
    assert_eq!(
        step_of(&card, 0).5,
        Some(&Press::Ship {
            task_id: "h1".to_owned()
        })
    );
}

#[test]
fn says_ship_is_under_way_and_why_it_failed_offering_it_again() {
    let held = task(json!({
        "taskId": "h2", "threadId": "thh2", "title": "Retry twice", "phase": "ready",
        "held": { "since": NOW, "commits": 1 },
    }));
    let mut sets = Sets::default();
    sets.shipping.insert("h2".to_owned());
    let busy = ready_card_of(&held, Some(&sets.acting()));
    assert_eq!(step_of(&busy, 0).4, Some("Ship 1 commit"));
    assert!(step_of(&busy, 0).2);
    assert_eq!(step_of(&busy, 0).3, Some("Shipping"));
    sets.shipping.clear();
    sets.failed.insert(
        "h2".to_owned(),
        failure(Action::Ship, "GitHub refused the push"),
    );
    let failed = ready_card_of(&held, Some(&sets.acting()));
    match &failed.foot {
        Some(Foot::FactLine(line)) => {
            assert_eq!(line[0].words, "Ship failed: GitHub refused the push");
            assert!(line[0].alert);
        }
        other => panic!("not a line: {other:?}"),
    }
    assert_eq!(step_of(&failed, 0).4, Some("Try shipping 1 commit again"));
}

#[test]
fn says_what_a_review_after_a_merge_found_for_that_merge_with_fix_it_and_leave_it() {
    let sets = Sets::default();
    let merged = change_json(json!({ "state": "merged", "draft": false, "checks": checks(2, 0) }));
    let found = task(json!({
        "taskId": "m1", "threadId": "thm1", "title": "Rename the setting", "phase": "ready", "state": "done",
        "change": merged,
        "afterMerge": { "url": "https://github.com/kestrel/api/pull/12", "words": "#715", "state": "found", "findings": 2 },
    }));
    let card = ready_card_of(&found, Some(&sets.acting()));
    assert_eq!(card.word, "Review found 2");
    assert_eq!(facts(&card), ["After #715 merged"]);
    match &card.foot {
        Some(Foot::FactLine(line)) => assert_eq!(line[0].icon, Some(FactIcon::Pr)),
        other => panic!("not a line: {other:?}"),
    }
    assert_eq!(nexts(&card), ["Leave it", "Fix it"]);
    // Leave it, quiet, before it; Fix it, the violet one, last.
    assert!(!step_of(&card, 0).1 && step_of(&card, 1).1);
    assert!(
        step_of(&card, 1)
            .4
            .is_some_and(|label| label.contains("new pull request after #715"))
    );
    assert!(
        step_of(&card, 0)
            .4
            .is_some_and(|label| label.contains("Close the findings"))
    );
    assert_eq!(
        step_of(&card, 1).5,
        Some(&Press::FixAfterMerge {
            task_id: "m1".to_owned()
        })
    );
    assert_eq!(
        step_of(&card, 0).5,
        Some(&Press::LeaveAfterMerge {
            task_id: "m1".to_owned()
        })
    );
    // Where the place can't answer it, the card says Fix it as words, and opens its task.
    let words = ready_card_of(&found, None);
    assert_eq!(nexts(&words), ["Fix it"]);
    assert_eq!(step_of(&words, 0).5, None);
}

#[test]
fn says_a_settled_changes_lead_replied_until_the_person_reads_it() {
    let card = ready_of(&task(json!({
        "taskId": "r1", "threadId": "thr1", "title": "Add a retry", "phase": "ready", "state": "done",
        "change": change_json(json!({ "state": "merged", "draft": false, "checks": checks(2, 0) })),
        "replied": NOW,
    })));
    assert_eq!(card.word, "Replied");
}

fn handed_pictures() -> Value {
    json!({
        "pictures": [
            { "digest": "a".repeat(64), "mediaType": "image/png", "bytes": 9, "width": 4, "height": 3, "name": "one.png", "unkept": null },
            { "digest": "b".repeat(64), "mediaType": "image/png", "bytes": 9, "width": 4, "height": 3, "name": "two.png", "unkept": null },
        ],
        "files": [{ "path": "notes.md", "add": null }],
    })
}

fn chips(card: &Card) -> Vec<Object> {
    match &card.object {
        Some(Object::Chips(chips)) => chips.clone(),
        other => other.iter().cloned().collect(),
    }
}

#[test]
fn shows_them_above_its_branch_where_it_has_a_branch_and_no_pull_request() {
    let card = ready_of(&task(json!({
        "phase": "ready", "branch": "althar/prototype-a-few-designs", "changed": { "files": 3, "add": 1126, "del": 0 },
        "handed": handed_pictures(),
    })));
    let chips = chips(&card);
    // Pictures are what it shows of what was handed back, not its files too.
    assert!(matches!(&chips[0], Object::Thumbs(thumbs) if thumbs.len() == 2));
    assert_eq!(
        object_words(&chips[1]),
        ["althar/prototype-a-few-designs", "+1126"]
    );
    assert_eq!(chips.len(), 2);
}

#[test]
fn shows_them_with_its_pull_request_chip() {
    let card = ready_of(&task(json!({
        "phase": "ready", "change": change_json(json!({ "draft": false, "checks": null })), "handed": handed_pictures(),
    })));
    let chips = chips(&card);
    assert!(matches!(&chips[0], Object::Thumbs(thumbs) if thumbs.len() == 2));
    assert!(matches!(&chips[1], Object::Pull(pull) if pull.number == 12));
}

#[test]
fn shows_them_on_a_replied_card() {
    let card = ready_of(&task(json!({
        "phase": "ready", "replied": "th1", "branch": "althar/prototype-a-few-designs",
        "changed": { "files": 3, "add": 1126, "del": 0 }, "handed": handed_pictures(),
    })));
    assert_eq!(card.word, "Replied");
    let chips = chips(&card);
    assert!(matches!(&chips[0], Object::Thumbs(thumbs) if thumbs.len() == 2));
    assert_eq!(object_words(&chips[1])[0], "althar/prototype-a-few-designs");
}

#[test]
fn shows_its_files_with_its_branch_where_it_handed_back_no_pictures() {
    let card = ready_of(&task(json!({
        "phase": "ready", "branch": "althar/notes", "changed": { "files": 1, "add": 4, "del": 0 },
        "handed": { "pictures": [], "files": [{ "path": "docs/notes.md", "add": 4 }] },
    })));
    let chips = chips(&card);
    assert_eq!(object_words(&chips[0]), ["notes.md", "+4"]);
    assert_eq!(object_words(&chips[1])[0], "althar/notes");
}

#[test]
fn says_it_isnt_ready_to_accept_with_nothing_to_press_until_the_work_comes_back_and_leaves_why_to_the_task()
 {
    let away = "hermes-box isn’t connected, so the task’s last work there hasn’t come back. Ship and Merge wait for it.";
    let passed_one = json!({ "outcome": "passed", "passed": 1, "failed": 0, "running": 0, "total": 1, "failing": [], "list": [] });
    let change = change_json(json!({ "draft": false, "checks": passed_one }));
    let here = ready_of(&task(json!({ "phase": "ready", "change": change })));
    assert_eq!(here.word, "Ready to accept");
    assert_eq!(nexts(&here), ["Accept and merge"]);
    let gone = ready_of(&task(
        json!({ "phase": "ready", "change": change, "notInWorkspace": away }),
    ));
    assert_eq!(gone.word, "Not ready to accept");
    assert!(!said(&gone).contains(away));
    assert!(gone.next.is_empty());
    assert_eq!(gone.why, None);
}

#[test]
fn holds_what_waits_for_ship_the_same_and_says_nothing_of_it_on_a_task_with_nothing_to_ship() {
    let away = "hermes-box isn’t connected, so the task’s last work there hasn’t come back. Ship and Merge wait for it.";
    let held = json!({ "phase": "ready", "branch": "althar/add-a-retry", "held": { "since": NOW, "commits": 2 } });
    let ships = ready_of(&task(held.clone()));
    assert_eq!(nexts(&ships), ["Ship"]);
    let mut away_held = held;
    away_held["notInWorkspace"] = json!(away);
    let waits = ready_of(&task(away_held));
    assert_eq!(waits.word, "Not ready to accept");
    assert!(!said(&waits).contains(away));
    assert!(waits.next.is_empty());
    let plain = ready_of(&task(
        json!({ "phase": "ready", "kind": "plain", "notInWorkspace": away }),
    ));
    assert!(!said(&plain).contains(away));
}
