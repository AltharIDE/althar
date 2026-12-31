//! What a launch left being sent, settled as the next starts. What it says of each draft is held to the TypeScript's by the
//! harness's scenario (packages/runtime-conformance/scenarios/waiting.ts); here is a review posted whose task was never
//! settled, and that one draft that can't be settled keeps no other back.

#[path = "../../store/tests/support/mod.rs"]
mod support;

use althar_record::json::Json;
use althar_rt_place::going::NothingGoes;
use althar_rt_workflow::drafts::settle_left;

use support::home::{Home, PERSON, PROJECT};

const AT: &str = "2026-11-02T08:00:00.000Z";
const SYSTEM: &str = "act_00000000000000000000000000000002";

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

/// A home with one project, and one removed from Althar.
fn home() -> Home {
    let home = Home::of(&Json::Null);
    home.beside
        .pragma_update(None, "foreign_keys", false)
        .unwrap();
    let run = |sql: String| home.beside.execute_batch(&sql).unwrap();
    run(format!(
        "INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
           ('{SYSTEM}', 'system', 'Althar', '{AT}');
         INSERT INTO projects (id, slug, name, created_by_actor_id, created_at, archived_at)
           VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{AT}', NULL),
             ('{gone}', 'gone', 'Gone', '{PERSON}', '{AT}', '{AT}');",
        gone = id("proj", 9),
    ));
    home
}

/// A review of task `number` in `project`, its draft as `state` says.
fn review(home: &Home, number: u32, project: &str, state: &str) {
    let (task, thread, draft) = (id("task", number), id("thr", number), id("rdr", number));
    let posted_as = match state {
        "posted" => "'7'",
        _ => "NULL",
    };
    let sql = format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           VALUES ('{task}', '{project}', 'Read {number}', 'read-{number}', 'open', '{PERSON}', '{AT}');
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('{thread}', '{project}', 'task', '{task}', '{AT}');
         INSERT INTO review_drafts (id, project_id, task_id, thread_id, connection_id, product, repository, number, url, title,
             author, outside, head_commit, account, suggested, verdict, summary, comments, state, review_ref, review_url, decided_at,
             drafted_by_actor_id, created_at, updated_at)
           VALUES ('{draft}', '{project}', '{task}', '{thread}', '{connection}', 'github', 'people/ledger', {number},
             'https://github.com/people/ledger/pull/{number}', 'Round up', 'someone', 0, '{head}', 'person', 'comment', 'comment', 'Fine.',
             '[]', '{state}', {posted_as}, 'https://github.com/people/ledger/pull/{number}#7', '{AT}', '{PERSON}', '{AT}', '{AT}');
         INSERT INTO record_events (id, project_id, aggregate_type, aggregate_id, aggregate_revision, type, actor_id, occurred_at)
           VALUES ('{posted}', '{project}', 'review_draft', '{draft}', 1, 'review_draft.{state}', '{PERSON}', '{AT}');",
        connection = id("conn", 1),
        head = "a".repeat(40),
        posted = id("evt", number),
    );
    home.beside.execute_batch(&sql).unwrap();
}

async fn settle(home: &Home) {
    settle_left(&home.ledger, &NothingGoes, SYSTEM).await;
}

#[tokio::test]
async fn a_review_posted_settles_its_task_unless_it_was_reopened_since_or_has_work_of_its_own() {
    let home = home();
    for number in 1..=3 {
        review(&home, number, PROJECT, "posted");
    }
    home.beside
        .execute_batch(&format!(
            "INSERT INTO record_events (id, project_id, aggregate_type, aggregate_id, aggregate_revision, type, actor_id, occurred_at)
               VALUES ('{event}', '{PROJECT}', 'task', '{reopened}', 1, 'task.reopened', '{PERSON}', '{AT}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at)
               VALUES ('{folder}', '{PROJECT}', '{works}', '{binding}', '{device}', 'write', '/nowhere', 'main', 'its', 'ready', '{AT}');",
            event = id("evt", 20),
            reopened = id("task", 2),
            folder = id("ws", 3),
            works = id("task", 3),
            binding = id("repo", 1),
            device = id("dev", 1),
        ))
        .unwrap();
    settle(&home).await;
    let states = "SELECT state, settled_at IS NOT NULL FROM tasks ORDER BY id";
    assert_eq!(
        home.read(states).text(),
        r#"[["done",1],["open",0],["open",0]]"#
    );
    let said = "SELECT aggregate_id, payload, actor_id FROM record_events WHERE type = 'task.done'";
    let url = r#"{\"reviewed\":\"https://github.com/people/ledger/pull/1#7\"}"#;
    assert_eq!(
        home.read(said).text(),
        format!(r#"[["{}","{url}","{SYSTEM}"]]"#, id("task", 1))
    );
}

/// The TypeScript stops at the first it can't settle, one of a project since removed: here the next is settled all the same.
#[tokio::test]
async fn a_draft_of_a_removed_project_keeps_no_other_back() {
    let home = home();
    review(&home, 1, &id("proj", 9), "posting");
    review(&home, 2, PROJECT, "posting");
    settle(&home).await;
    let states = "SELECT state FROM review_drafts ORDER BY id";
    assert_eq!(home.read(states).text(), r#"[["posting"],["uncertain"]]"#);
}

/// A card Althar closed while applying says to look first for a comment whose answer it can't tell: one that went through, or
/// was never sent, is safe to apply again, as a change is.
#[tokio::test]
async fn changes_left_being_applied_say_to_look_for_a_comment_that_may_be_there() {
    let home = home();
    let card = |number: u32, comment: &str| {
        let (card, thread) = (id("ich", number), id("thr", 1));
        let (receipt, work) = (id("mut", number), id("work", number));
        let entry = |key: &str, its: &str| {
            let on = r#""product":"github","tracker":"GitHub","url":"https://github.com/people/ledger","title":"Round up""#;
            format!(
                r#"{{{on},"key":"{key}","applied":null,"error":null,"assignees":"many",{its}}}"#
            )
        };
        let comments = entry("#1", r#""change":{},"comment":"Done.""#);
        let closes = entry("#2", r#""change":{"close":true}"#);
        let changes = format!("[{comments},{closes}]");
        let sql = format!(
            "INSERT INTO issue_changes (id, project_id, thread_id, changes, state, proposed_by, proposed_by_actor_id, created_at, updated_at)
               VALUES ('{card}', '{PROJECT}', '{thread}', '{changes}', 'applying', 'lead', '{PERSON}', '{AT}', '{AT}');
             INSERT INTO mutation_receipts (id, project_id, work_item_id, target, operation, idempotency_key, state, created_at)
               VALUES ('{receipt}', '{PROJECT}', '{work}', 'github:#1', 'comment_issue', 'issue_change:{card}:0', '{comment}', '{AT}'),
                 ('{other}', '{PROJECT}', '{work}', 'github:#2', 'change_issue', 'issue_change:{card}:1', 'uncertain', '{AT}');",
            other = id("mut", number + 10),
        );
        home.beside.execute_batch(&sql).unwrap();
    };
    for (number, comment) in [(1, "intended"), (2, "uncertain"), (3, "confirmed")] {
        card(number, comment);
    }
    settle(&home).await;
    let look = "Althar closed while applying these, so it can’t tell whether the comment on #1 went through. Look on GitHub before you apply them again.";
    let safe = "Althar closed while applying these. Applying them again is safe.";
    let read = home.read("SELECT state, error FROM issue_changes ORDER BY id");
    assert_eq!(
        read.text(),
        format!(r#"[["failed","{look}"],["failed","{look}"],["failed","{safe}"]]"#)
    );
}
