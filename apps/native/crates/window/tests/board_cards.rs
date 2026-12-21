//! What each card of the board says (`features/board/BoardView.tsx`'s card makers; the renderer's `board.test.tsx` and
//! `boardCards.test.tsx`, their cases on the words and the data a card is made of: the card as it is drawn is the view's).
#![cfg(feature = "wip-board")]

mod board_fixtures;

use std::collections::{HashMap, HashSet};

use althar_contract::BoardTask;
use althar_window::features::board::cards::{
    Acting, Card, Corner, Fact, FactIcon, Foot, Kind, MarkTone, MergeFeel, Next, Object, Press,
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
    assert_eq!(declined.why.as_deref(), Some("Stopped when you declined a command"));
    assert_eq!(interrupted.why.as_deref(), Some("Stopped when you interrupted it"));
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
            &task(json!({ "phase": "stopped", "startedAt": null, "stopped": { "by": null, "at": null } })),
            NOW,
            None,
        ),
        stopped_card_of(
            &task(json!({ "phase": "stopped", "startedAt": "", "stopped": { "by": "althar", "at": "" } })),
            NOW,
            None,
        ),
        running_of(&task(json!({ "phase": "running", "step": "implement", "startedAt": "" }))),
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
        assert!(!said.contains("Invalid Date") && !said.contains("NaN"), "{said}");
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
    assert_eq!((words, signal, busy, doing), ("Resume", true, false, Some("Resuming")));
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
        Next::Merge { label, press, bypass, .. } => {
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
    assert!(althar_window::shared::tasks::is_folded(folded.stopped.as_ref()));
    assert_eq!(
        folded.stopped.as_ref().and_then(|stopped| stopped.into.as_ref()).map(|into| into.thread_id.as_str()),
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

fn stuck_call(id: &str, step: &str, why: &str, task_id: Option<&str>, agent: Value) -> althar_contract::BoardCall {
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
    assert_eq!(publishing.problem.as_deref(), Some("Couldn't open the pull request."));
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
    assert!(own.title.starts_with("The agent closed before finishing the step"));
}

#[test]
fn says_a_stuck_step_by_the_agent_it_names_and_a_question_with_its_options() {
    let stuck = call_card_of(
        &stuck_call("x1", "implement", "session_ended", Some("t"), json!("claude-code")),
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
    assert_eq!(stopped.why.as_deref(), Some("Stopped when you declined a command"));
    assert_eq!(stopped.at.as_deref(), Some("2h ago"));
    let planless = running_of(&task(json!({
        "taskId": "e", "title": "A conversation", "phase": "running", "plan": null,
        "startedAt": "2026-10-01T09:59:30.000Z",
    })));
    assert_eq!(planless.word, "Conversation");
    let stuck = call_card_of(
        &stuck_call("s-implement", "implement", "session_ended", None, json!("claude-code")),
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
        paused.why.as_deref().is_some_and(|why| why.starts_with("Codex is out of usage until ")),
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
        &stuck_call("s-publish-failed", "publish", "failed_to_start", None, json!("claude-code")),
        &agent_name,
        false,
        NOW,
    );
    assert_eq!(publishing.title, "Couldn't open the pull request.");
    let not_connected = call_card_of(
        &stuck_call("s-publish-nc", "publish", "not_connected", None, json!("claude-code")),
        &agent_name,
        false,
        NOW,
    );
    assert!(not_connected.title.contains("isn't connected to this repository's host"));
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
    assert!(waits.why.as_deref().is_some_and(|why| why.starts_with("grok is out of usage until")));
}

#[test]
fn names_work_in_the_line_as_up_next_and_says_it_waits_for_a_free_agent() {
    let queued = running_of(&task(json!({
        "taskId": "q", "title": "In the line", "phase": "running", "queued": { "busy": 4, "atOnce": 4 }, "inLine": true,
    })));
    assert!(queued.why.as_deref().is_some_and(|why| why.contains("4 agents busy")));
}

#[test]
fn says_a_task_that_waits_on_a_call_by_its_kind_and_why_and_a_signed_out_step_by_signing_it_in_again() {
    let signed_out = waiting_card_of(
        &waiting_on(
            json!({ "taskId": "g", "title": "Signed out", "phase": "waiting" }),
            stuck_call("x", "implement", "signed_out", Some("g"), json!("claude-code")),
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
            call(json!({ "id": "c1", "kind": "question", "title": "Which database?", "command": null })),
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
        "waitsFor": [{ "taskId": "b1", "threadId": "thb", "title": "The base work", "stands": "abandoned" }],
    })));
    assert_eq!(abandoned.word, "Abandoned");
    assert!(abandoned.why.is_some());
}
