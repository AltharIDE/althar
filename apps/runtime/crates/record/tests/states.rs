//! The state of each kind of row, written by its module alone (packages/runtime/tests/store/records/{taskStates,runStates,
//! nodeAttempts,attentionRequests,planStates,linkSnapshots}.test.ts): along its lifecycle with what else changes, and as any
//! change fails, for a row that isn't there or one the store refuses. Each row stands alone, without the task, plan or
//! project it is of: what it names is looked at only as its transaction is kept, and none here is.

use std::io::Write;
use std::sync::{Arc, Mutex};

use althar_domain::{
    AttentionState, Heard, MovePolicy, NodeAttemptState, PlanState, RunState, SeededRandom,
    TaskState,
};
use althar_record::json::Json;
use althar_record::rusqlite::types::Null;
use althar_record::states::attention::{move_attention, open_attention};
use althar_record::states::links::{Seen, keep_snapshot, seen};
use althar_record::states::node_attempts::{Admitted, admit_attempt, move_attempt, reopen_attempt};
use althar_record::states::plans::{PlanFact, move_plan_from, propose_plan};
use althar_record::states::runs::{move_run, new_run};
use althar_record::states::tasks::{move_task, move_task_from, new_task};
use althar_record::states::{Move, MoveFrom};
use althar_record::{Ledger, Making, Options, Set, Store, WriteError, Writing, fields, set, sql};

const AT: &str = "2026-11-30T09:00:00.000Z";
const LATER: &str = "2026-11-30T10:00:00.000Z";

/// How a body that was seen to its end ends its transaction: taken back.
enum Ends {
    Seen,
    Failed(WriteError),
}

impl From<WriteError> for Ends {
    fn from(error: WriteError) -> Self {
        Self::Failed(error)
    }
}

/// Does `body` in a transaction on a store of its own, and takes it all back.
async fn on(
    moves: MovePolicy,
    body: impl FnOnce(&Writing<'_>) -> Result<(), WriteError> + Send + 'static,
) {
    let store = Store::open(Options::memory()).unwrap();
    let making = Making::random_by(Arc::new(|| 0), moves, SeededRandom::new(1));
    let ledger = Ledger::new(store, making, || {});
    let done: Result<(), Ends> = ledger
        .write(None, move |writing| {
            writing.run(sql!("PRAGMA defer_foreign_keys = ON"), [])?;
            body(writing)?;
            Err(Ends::Seen)
        })
        .await;
    if let Err(Ends::Failed(error)) = done {
        panic!("{error}");
    }
}

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032x}")
}

fn project() -> String {
    id("proj", 1)
}

fn at(time: &str) -> String {
    time.to_owned()
}

fn edge<S>(to: S, set: Set) -> Move<S> {
    Move {
        to,
        set,
        by: "states.test",
    }
}

/// A row's columns as text, the words of none `-`.
fn row(writing: &Writing<'_>, sql: &str, id: &str) -> String {
    let said = writing.read(|connection| {
        let mut statement = connection.prepare(sql)?;
        let many = statement.column_count();
        let said = statement.query_row([id], |row| {
            (0..many)
                .map(|at| {
                    Ok(match row.get_ref(at)? {
                        althar_record::rusqlite::types::ValueRef::Null => "-".to_owned(),
                        althar_record::rusqlite::types::ValueRef::Integer(whole) => {
                            whole.to_string()
                        }
                        other => other.as_str()?.to_owned(),
                    })
                })
                .collect::<Result<Vec<_>, althar_record::rusqlite::Error>>()
        })?;
        Ok::<_, WriteError>(said.join(" "))
    });
    said.unwrap()
}

#[track_caller]
fn refused_by_the_store<T: std::fmt::Debug>(moved: Result<T, WriteError>) {
    assert!(matches!(moved, Err(WriteError::Store(_))), "{moved:?}");
}

#[track_caller]
fn not_there<T: std::fmt::Debug>(moved: Result<T, WriteError>) {
    assert!(
        matches!(moved, Err(WriteError::RowNotFound { .. })),
        "{moved:?}"
    );
}

#[tokio::test]
async fn a_task_is_settled_where_its_caller_read_it_and_fails_as_a_change_does() {
    // Off an edge of its lifecycle too, the store has the last word, as in a release.
    on(MovePolicy::release(), |writing| {
        let made = |number, state| {
            let columns = set!("tasks";
                "id" => id("task", number),
                "project_id" => project(),
                "title" => "Fix the login page".to_owned(),
                "slug" => format!("fix-the-login-page-{number}"),
                "created_by_actor_id" => id("act", 1),
                "created_at" => at(AT),
            );
            new_task(writing, state, columns, "tests").map(|()| id("task", number))
        };
        let settled = |time: &str| edge(TaskState::Done, set!("tasks"; "settled_at" => at(time)));
        let reads = "SELECT state, settled_at, revision FROM tasks WHERE id = ?1";

        let one = made(1, TaskState::Draft)?;
        assert_eq!(
            move_task(writing, &one, edge(TaskState::Open, set!("tasks";)))?,
            2
        );
        assert_eq!(move_task(writing, &one, settled(LATER))?, 3);
        assert_eq!(row(writing, reads, &one), format!("done {LATER} 3"));
        // Settled again where it stood, it takes no edge.
        assert_eq!(move_task(writing, &one, settled(AT))?, 4);

        // Reopened as a draft since it was read abandoned, it is left where it is.
        let drafted = made(2, TaskState::Draft)?;
        let from = |from: &'static [TaskState]| MoveFrom {
            from,
            edge: settled(LATER),
        };
        let since = move_task_from(writing, &drafted, from(&[TaskState::Abandoned]))?;
        assert_eq!(since, None);
        assert_eq!(row(writing, reads, &drafted), "draft - 1");

        let gone = move_task(
            writing,
            &id("task", 9),
            edge(TaskState::Open, set!("tasks";)),
        );
        not_there(gone);
        let open = made(3, TaskState::Open)?;
        refused_by_the_store(move_task(writing, &open, settled("now")));
        let off = edge(TaskState::Draft, set!("tasks"; "settled_at" => at("now")));
        refused_by_the_store(move_task(writing, &open, off));
        assert_eq!(row(writing, reads, &open), "open - 1");
        Ok(())
    })
    .await;
}

fn run(writing: &Writing<'_>, number: u32) -> Result<String, WriteError> {
    let columns = set!("runs";
        "id" => id("run", number),
        "project_id" => project(),
        "task_id" => id("task", 1),
        "plan_id" => id("plan", 1),
        "workflow_version_id" => id("wver", 1),
        "policy_id" => id("pol", 1),
        "created_at" => at(AT),
    );
    new_run(writing, RunState::Running, columns, "tests")?;
    Ok(id("run", number))
}

const RUN: &str = "SELECT state, plan_id, ended_at, revision FROM runs WHERE id = ?1";

#[tokio::test]
async fn a_run_moves_with_what_else_changes() {
    let heard = Heard::new();
    let policy = MovePolicy::refusing().heard_by(heard.clone());
    on(policy, |writing| {
        let one = run(writing, 1)?;
        let to = |state| edge(state, set!("runs";));
        assert_eq!(move_run(writing, &one, to(RunState::Suspended))?, 2);
        let failed = || edge(RunState::Failed, set!("runs"; "ended_at" => at(LATER)));
        let refused = move_run(writing, &one, failed());
        assert!(
            matches!(refused, Err(WriteError::Forbidden(_))),
            "{refused:?}"
        );
        let plan = id("plan", 1);
        assert_eq!(row(writing, RUN, &one), format!("suspended {plan} - 2"));
        assert_eq!(move_run(writing, &one, to(RunState::Running))?, 3);
        let cancelled = set!("runs"; "ended_at" => at(LATER), "plan_id" => Null);
        assert_eq!(
            move_run(writing, &one, edge(RunState::Cancelled, cancelled))?,
            4
        );
        assert_eq!(row(writing, RUN, &one), format!("cancelled - {LATER} 4"));
        Ok(())
    })
    .await;
    assert_eq!(
        heard.take(),
        [format!(
            "A run may not move from suspended to failed, which its lifecycle doesn't draw: by states.test ({})",
            id("run", 1)
        )]
    );
}

#[tokio::test]
async fn a_run_fails_as_a_change_does() {
    on(MovePolicy::release(), |writing| {
        let to = |state| edge(state, set!("runs"; "ended_at" => at("now")));
        not_there(move_run(writing, &id("run", 9), to(RunState::Cancelled)));
        let one = run(writing, 1)?;
        refused_by_the_store(move_run(writing, &one, to(RunState::Succeeded)));
        refused_by_the_store(move_run(writing, &one, to(RunState::Admitted)));
        assert_eq!(
            row(writing, RUN, &one),
            format!("running {} - 1", id("plan", 1))
        );
        Ok(())
    })
    .await;
}

/// An attempt at a node of its own, admitted.
fn attempt(writing: &Writing<'_>, number: u32, node: (u32, i64)) -> Result<String, WriteError> {
    let its = id("natt", number);
    admit_attempt(
        writing,
        Admitted {
            id: &its,
            project_id: &project(),
            node_id: &id("node", node.0),
            attempt_number: node.1,
            run_attempt_id: &id("ratt", 1),
            input: r#"{"start":"now"}"#,
            admitted_at: AT,
        },
    )?;
    Ok(its)
}

const ATTEMPT: &str =
    "SELECT state, hold_reason, ended_at, revision FROM node_attempts WHERE id = ?1";

#[tokio::test]
async fn an_attempt_starts_admitted_waits_for_its_place_and_is_admitted_again() {
    on(MovePolicy::refusing(), |writing| {
        let one = attempt(writing, 1, (1, 1))?;
        let made =
            "SELECT state, controller_generation, input, revision FROM node_attempts WHERE id = ?1";
        assert_eq!(row(writing, made, &one), r#"admitted 1 {"start":"now"} 1"#);
        let held = |why: &str| {
            let why = why.to_owned();
            edge(
                NodeAttemptState::Held,
                set!("node_attempts"; "hold_reason" => why),
            )
        };
        assert_eq!(move_attempt(writing, &one, held("machine_busy"))?, 2);
        let placed = edge(
            NodeAttemptState::Admitted,
            set!("node_attempts"; "hold_reason" => Null),
        );
        assert_eq!(move_attempt(writing, &one, placed)?, 3);
        let running = || edge(NodeAttemptState::Running, set!("node_attempts";));
        assert_eq!(move_attempt(writing, &one, running())?, 4);
        assert_eq!(move_attempt(writing, &one, held("usage_limit"))?, 5);
        assert_eq!(row(writing, ATTEMPT, &one), "held usage_limit - 5");

        not_there(move_attempt(writing, &id("natt", 9), running()));
        // Held, an attempt says why.
        let two = attempt(writing, 2, (2, 1))?;
        let unsaid = || edge(NodeAttemptState::Held, set!("node_attempts";));
        refused_by_the_store(move_attempt(writing, &two, unsaid()));
        move_attempt(writing, &two, running())?;
        refused_by_the_store(move_attempt(writing, &two, unsaid()));
        assert_eq!(row(writing, ATTEMPT, &two), "running - - 2");
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn an_attempt_a_hand_over_ended_waits_on_the_person_again_unless_its_node_went_on() {
    on(MovePolicy::refusing(), |writing| {
        let failed = |number: u32| {
            let one = attempt(writing, number, (number, 1))?;
            writing.insert(&set!("nodes";
                "id" => id("node", number),
                "project_id" => project(),
                "execution_id" => id("wexe", number),
                "node_key" => "review".to_owned(),
                "type" => "review".to_owned(),
                "added_in_revision" => 1,
                "state" => "failed".to_owned(),
                "created_at" => at(AT),
            ))?;
            let held = set!("node_attempts"; "hold_reason" => "usage_limit".to_owned());
            move_attempt(writing, &one, edge(NodeAttemptState::Held, held))?;
            let ended = set!("node_attempts"; "hold_reason" => Null, "ended_at" => at(LATER));
            move_attempt(writing, &one, edge(NodeAttemptState::Failed, ended))?;
            Ok::<_, WriteError>(one)
        };
        let node = |number| {
            row(
                writing,
                "SELECT state FROM nodes WHERE id = ?1",
                &id("node", number),
            )
        };
        let one = failed(1)?;
        assert_eq!(reopen_attempt(writing, &one, "Runs.stuckAsked")?, Some(4));
        assert_eq!(row(writing, ATTEMPT, &one), "waiting_attention - - 4");
        assert_eq!(node(1), "running");
        // Waiting already, it is no hand-over's to open.
        assert_eq!(
            reopen_attempt(writing, &one, "runRecovery.reopenStuck")?,
            None
        );
        // Another attempt of its node took its place.
        let taken = failed(2)?;
        attempt(writing, 3, (2, 2))?;
        assert_eq!(reopen_attempt(writing, &taken, "Runs.stuckAsked")?, None);
        assert_eq!(row(writing, ATTEMPT, &taken), format!("failed - {LATER} 3"));
        assert_eq!(node(2), "failed");
        // Its node moved on meanwhile, as a review skipped.
        let skipped = failed(4)?;
        writing.change(
            &id("node", 4),
            &set!("nodes"; "state" => "cancelled".to_owned()),
        )?;
        assert_eq!(reopen_attempt(writing, &skipped, "Runs.stuckAsked")?, None);
        assert_eq!(
            row(writing, ATTEMPT, &skipped),
            format!("failed - {LATER} 3")
        );
        assert_eq!(node(4), "cancelled");
        Ok(())
    })
    .await;
}

fn call(writing: &Writing<'_>, number: u32) -> Result<String, WriteError> {
    let columns = set!("attention_requests";
        "id" => id("attn", number),
        "project_id" => project(),
        "task_id" => id("task", 1),
        "kind" => "stuck".to_owned(),
        "payload" => r#"{"step":"implement"}"#.to_owned(),
        "created_at" => at(AT),
    );
    open_attention(writing, columns, "tests")?;
    Ok(id("attn", number))
}

const CALL: &str =
    "SELECT state, answered_at, payload, revision FROM attention_requests WHERE id = ?1";

#[tokio::test]
async fn a_call_is_answered_opened_again_and_withdrawn() {
    on(MovePolicy::refusing(), |writing| {
        let one = call(writing, 1)?;
        let answer = set!("attention_requests"; "answered_at" => at(LATER), "payload" => r#"{"answer":"tell"}"#.to_owned());
        assert_eq!(move_attention(writing, &one, edge(AttentionState::Answered, answer))?, 2);
        assert_eq!(row(writing, CALL, &one), format!(r#"answered {LATER} {{"answer":"tell"}} 2"#));
        // Its answer failed to carry on: the call is open again, to answer anew.
        let again = set!("attention_requests"; "answered_at" => Null);
        assert_eq!(move_attention(writing, &one, edge(AttentionState::Open, again))?, 3);
        let withdrawn = || edge(AttentionState::Withdrawn, set!("attention_requests";));
        assert_eq!(move_attention(writing, &one, withdrawn())?, 4);
        assert_eq!(row(writing, CALL, &one), r#"withdrawn - {"answer":"tell"} 4"#);
        not_there(move_attention(writing, &id("attn", 9), withdrawn()));
        Ok(())
    })
    .await;
    on(MovePolicy::release(), |writing| {
        // Its payload is JSON, along an edge or off one.
        let unread = |state| {
            edge(
                state,
                set!("attention_requests"; "payload" => "open".to_owned()),
            )
        };
        let one = call(writing, 1)?;
        refused_by_the_store(move_attention(
            writing,
            &one,
            unread(AttentionState::Withdrawn),
        ));
        let expired = edge(AttentionState::Expired, set!("attention_requests";));
        move_attention(writing, &one, expired)?;
        refused_by_the_store(move_attention(writing, &one, unread(AttentionState::Open)));
        assert_eq!(
            row(writing, CALL, &one),
            r#"expired - {"step":"implement"} 2"#
        );
        Ok(())
    })
    .await;
}

#[tokio::test]
async fn a_plan_moves_only_from_where_it_was_read_with_the_fact_that_says_it() {
    let heard = Heard::new();
    let policy = MovePolicy::refusing().heard_by(heard.clone());
    on(policy, |writing| {
        let (one, project, actor) = (id("plan", 1), project(), id("act", 1));
        let fact = |kind| PlanFact {
            project_id: &project,
            kind,
            actor_id: &actor,
            command_id: None,
        };
        let columns = set!("task_plans";
            "project_id" => project.clone(),
            "task_id" => id("task", 1),
            "workflow_version_id" => id("wver", 1),
            "proposed_by_actor_id" => actor.clone(),
            "proposed_at" => at(AT),
        );
        propose_plan(writing, &one, columns, fact("task_plan.proposed"), fields! {})?;
        let facts = "SELECT group_concat(type || ' ' || aggregate_revision, ', ' ORDER BY sequence) FROM record_events WHERE aggregate_id = ?1";
        let moved = |from: &'static [PlanState], to, kind| {
            let edge = edge(to, set!("task_plans";));
            move_plan_from(writing, &one, MoveFrom { from, edge }, fact(kind))
        };
        // Read accepted where it stands proposed: nothing moves, and nothing is said.
        let declined = "task_plan.declined";
        assert_eq!(moved(&[PlanState::Accepted], PlanState::Declined, declined)?, None);
        assert_eq!(row(writing, facts, &one), "task_plan.proposed 1");
        assert_eq!(moved(&[PlanState::Proposed], PlanState::Declined, declined)?, Some(2));
        // Declined stays so.
        let back = moved(&[PlanState::Declined], PlanState::Proposed, "task_plan.held");
        assert!(matches!(back, Err(WriteError::Forbidden(_))), "{back:?}");
        assert_eq!(row(writing, facts, &one), "task_plan.proposed 1, task_plan.declined 2");
        assert_eq!(row(writing, "SELECT state, revision FROM task_plans WHERE id = ?1", &one), "declined 2");
        Ok(())
    })
    .await;
    assert_eq!(heard.take().len(), 1);
}

/// What is logged, as a thread's lines.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, said: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(said)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn a_links_state_is_kept_beside_what_was_seen_and_a_merge_undone_is_said() {
    let log = Log::default();
    let writes = log.clone();
    on(MovePolicy::refusing(), move |writing| {
        // The store writes on a thread of its own, whose lines these are.
        let lines = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || writes.clone())
            .finish();
        let _heard = tracing::subscriber::set_default(lines);
        let one = id("xlink", 1);
        let columns = set!("external_links";
            "id" => one.clone(),
            "project_id" => project(),
            "task_id" => id("task", 1),
            "product" => "github".to_owned(),
            "kind" => "change".to_owned(),
            "external_id" => "12".to_owned(),
            "ref" => "meridian/api#12".to_owned(),
            "key" => "#12".to_owned(),
            "url" => "https://github.test/meridian/api/pull/12".to_owned(),
            "created_at" => at(AT),
            "updated_at" => at(AT),
        );
        writing.insert(&seen(
            columns,
            &fields! { "number" => 12, "state" => "open" },
        ))?;
        let link = "SELECT state, snapshot, listening, revision FROM external_links WHERE id = ?1";
        assert_eq!(
            row(writing, link, &one),
            r#"open {"number":12,"state":"open"} 0 1"#
        );
        let keeps =
            |snapshot: Json, set: Set, by| keep_snapshot(writing, &one, Seen { snapshot, set, by });
        // One that says no state, as an issue's, keeps none.
        let bare = fields! { "number" => 12 };
        assert_eq!(keeps(bare, set!("external_links";), "changeHost.edit")?, 2);
        assert_eq!(row(writing, link, &one), r#"- {"number":12} 0 2"#);
        let merged = fields! { "number" => 12, "state" => "merged" };
        let listening = set!("external_links"; "listening" => 1);
        assert_eq!(keeps(merged.clone(), listening, "changeListening.poll")?, 3);
        assert_eq!(
            keeps(merged, set!("external_links";), "changeHost.edit")?,
            4
        );
        assert_eq!(
            row(writing, link, &one),
            r#"merged {"number":12,"state":"merged"} 1 4"#
        );
        // Merged, it never opens again: kept as it is told, and said.
        let open = fields! { "number" => 12, "state" => "open" };
        assert_eq!(
            keeps(open, set!("external_links";), "changeHost.markReady")?,
            5
        );
        assert_eq!(
            row(writing, link, &one),
            r#"open {"number":12,"state":"open"} 1 5"#
        );
        Ok(())
    })
    .await;
    let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert_eq!(said.matches("no longer merged").count(), 1, "{said}");
    let whose = said.contains("changeHost.markReady") && said.contains(&id("xlink", 1));
    assert!(whose, "{said}");
}
