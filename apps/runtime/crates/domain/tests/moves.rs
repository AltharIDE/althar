//! The edge checks of `move` and `make` under each policy: refused under the tests, told where refusals are heard and
//! to the end-to-end run's file; said in the log in a release, with the fields the TypeScript annotates, and allowed.
//! What each edge's verdict is, and the words of each refusal, lifecycles.rs holds to the TypeScript's.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::process::Command;
use std::sync::{Arc, Mutex};

use althar_domain::*;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id as SpanId, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const BY: &str = "Runs.started";
const ID: &str = "task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b";

/// What a log said: its level, and each field, the message among them.
type Said = (Level, BTreeMap<String, String>);

/// A subscriber that keeps every event, for a test to read what was logged.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<Said>>>);

struct Fields<'a>(&'a mut BTreeMap<String, String>);

impl Visit for Fields<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

impl Subscriber for Kept {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> SpanId {
        SpanId::from_u64(1)
    }

    fn record(&self, _: &SpanId, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &SpanId, _: &SpanId) {}

    fn event(&self, event: &Event<'_>) {
        let mut fields = BTreeMap::new();
        event.record(&mut Fields(&mut fields));
        self.0
            .lock()
            .unwrap()
            .push((*event.metadata().level(), fields));
    }

    fn enter(&self, _: &SpanId) {}

    fn exit(&self, _: &SpanId) {}
}

/// What `run` logged.
fn logged(run: impl FnOnce()) -> Vec<Said> {
    let kept = Kept::default();
    tracing::subscriber::with_default(kept.clone(), run);
    kept.0.lock().unwrap().clone()
}

fn fields(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn refuses_a_move_its_lifecycle_does_not_draw_under_the_tests_and_tells_its_listeners() {
    let heard = Heard::new();
    let policy = MovePolicy::refusing().heard_by(heard.clone());
    assert!(policy.refuses());
    let moved = "A task may not move from done to draft, which its lifecycle doesn't draw: by Runs.started (task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b)";
    let made =
        "An issue draft may not be made filed, where its lifecycle doesn't start: by Runs.started";
    let said = logged(|| {
        let refused = policy
            .check_move(&TASK_LIFECYCLE, "done", TaskState::Draft, BY, ID)
            .unwrap_err();
        assert_eq!(refused.to_string(), moved);
        let refused = policy
            .check_make(
                &ISSUE_DRAFT_LIFECYCLE,
                "issue_drafts",
                IssueDraftState::Filed,
                BY,
            )
            .unwrap_err();
        assert_eq!(refused.message(), made);
    });
    assert!(said.is_empty(), "refused, nothing is logged: {said:?}");
    assert_eq!(heard.take(), [moved, made]);
    assert!(heard.take().is_empty());
}

#[test]
fn allows_what_its_lifecycle_draws_and_staying_where_a_row_stands() {
    let heard = Heard::new();
    let policy = MovePolicy::refusing().heard_by(heard.clone());
    assert_eq!(
        policy.check_move(&TASK_LIFECYCLE, "open", TaskState::Done, BY, ID),
        Ok(())
    );
    assert_eq!(
        policy.check_move(&TASK_LIFECYCLE, "done", TaskState::Done, BY, ID),
        Ok(())
    );
    assert_eq!(
        policy.check_make(&TASK_LIFECYCLE, "tasks", TaskState::Draft, BY),
        Ok(())
    );
    // A state a newer release wrote draws no edge: but staying is none.
    assert!(
        policy
            .check_move(&TASK_LIFECYCLE, "archived", TaskState::Open, BY, ID)
            .is_err()
    );
    assert_eq!(heard.take().len(), 1);
}

#[test]
fn says_a_forbidden_move_in_the_log_in_a_release_and_makes_it_all_the_same() {
    let heard = Heard::new();
    let policy = MovePolicy::release().heard_by(heard.clone());
    assert!(!policy.refuses());
    let said = logged(|| {
        assert_eq!(
            policy.check_move(&TASK_LIFECYCLE, "done", TaskState::Draft, BY, ID),
            Ok(())
        );
        assert_eq!(
            policy.check_make(
                &ISSUE_DRAFT_LIFECYCLE,
                "issue_drafts",
                IssueDraftState::Filed,
                BY
            ),
            Ok(())
        );
        assert_eq!(
            policy.check_move(&TASK_LIFECYCLE, "open", TaskState::Done, BY, ID),
            Ok(())
        );
    });
    assert_eq!(
        said,
        [
            (
                Level::ERROR,
                fields(&[
                    (
                        "message",
                        "A task moved along an edge its lifecycle forbids"
                    ),
                    ("id", ID),
                    ("from", "done"),
                    ("to", "draft"),
                    ("by", BY),
                ])
            ),
            (
                Level::ERROR,
                fields(&[
                    (
                        "message",
                        "An issue draft was made where its lifecycle doesn't start"
                    ),
                    ("table", "issue_drafts"),
                    ("state", "filed"),
                    ("by", BY),
                ])
            ),
        ]
    );
    assert!(
        heard.take().is_empty(),
        "a release refuses none, so tells none"
    );
}

#[test]
fn never_refuses_in_a_release_whatever_the_environment_says() {
    assert!(!MovePolicy::for_runtime(true).refuses());
    assert!(!MovePolicy::release().refuses());
}

#[test]
fn writes_each_refusal_as_a_line_to_the_file_the_end_to_end_run_names() {
    let file = std::env::temp_dir().join(format!("althar-refused-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let policy = MovePolicy::refusing()
        .heard_by(Heard::new())
        .with_refused_file(&file);
    assert!(
        policy
            .check_move(&RUN_LIFECYCLE, "cancelled", RunState::Running, BY, ID)
            .is_err()
    );
    assert!(
        policy
            .check_make(&RUN_LIFECYCLE, "runs", RunState::Suspended, BY)
            .is_err()
    );
    let written = std::fs::read_to_string(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    assert_eq!(
        written,
        "A run may not move from cancelled to running, which its lifecycle doesn't draw: by Runs.started (task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b)\n\
         A run may not be made suspended, where its lifecycle doesn't start: by Runs.started\n"
    );
    // A file it can't write is no matter: the move is refused all the same.
    let unwritable = MovePolicy::refusing()
        .heard_by(Heard::new())
        .with_refused_file(
            std::env::temp_dir()
                .join("no-such-folder-of-althar")
                .join("refused.log"),
        );
    assert!(
        unwritable
            .check_make(&RUN_LIFECYCLE, "runs", RunState::Failed, BY)
            .is_err()
    );
}

#[test]
fn hears_on_the_process_list_unless_told_otherwise() {
    // The only test that refuses on the process's list, so nothing else takes from it as it runs.
    let refused =
        MovePolicy::refusing().check_make(&PLAN_LIFECYCLE, "task_plans", PlanState::Accepted, BY);
    assert!(refused.is_err());
    assert_eq!(
        take_refused(),
        ["A plan may not be made accepted, where its lifecycle doesn't start: by Runs.started"]
    );
    assert!(take_refused().is_empty());
}

/// Reads the environment as the tests' setup and an end-to-end run set it: run on its own, by the test below, in a
/// process of its own, since a test can't change its own process's environment while others read it.
#[test]
#[ignore = "run by reads_the_environment_as_the_tests_set_it, with the environment it sets"]
fn from_the_environment() {
    let policy = MovePolicy::for_runtime(false);
    assert!(policy.refuses());
    assert!(
        policy
            .check_move(&TASK_LIFECYCLE, "done", TaskState::Draft, BY, ID)
            .is_err()
    );
    assert!(!MovePolicy::for_runtime(true).refuses());
}

#[test]
fn reads_the_environment_as_the_tests_set_it() {
    let file = std::env::temp_dir().join(format!("althar-refused-env-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let run = |refuse: &str| {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "from_the_environment",
                "--exact",
                "--ignored",
                "--test-threads=1",
            ])
            .env("ALTHAR_REFUSE_FORBIDDEN_MOVES", refuse)
            .env("ALTHAR_REFUSED_MOVES", &file)
            .output()
            .unwrap()
    };
    let refusing = run("1");
    assert!(
        refusing.status.success(),
        "{}",
        String::from_utf8_lossy(&refusing.stdout)
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "A task may not move from done to draft, which its lifecycle doesn't draw: by Runs.started (task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b)\n"
    );
    let _ = std::fs::remove_file(&file);
    // Anything but 1 refuses nothing, so the run's first assertion fails.
    assert!(!run("true").status.success());
    assert!(!file.exists());
}
