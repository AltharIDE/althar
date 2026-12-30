//! An agent's own log of a session, read for a cause on this computer: Codex's, as it keeps it.

use std::path::Path;

use althar_agents::failures::{LocalCauseKind, Now, classify, local_cause_of, reset_time};
use althar_agents::registry::Agent;
use althar_agents::system::{Computer, Place, Variables};
use rusqlite::Connection;
use serde_json::json;

use crate::support::{agents, computer};

/// The row its log keeps on each try, its spans cut short.
const RETRY: &str = "session_loop{thread_id=x}:turn{otel.name=\"session_task.turn\"}: stream disconnected - retrying sampling request (5/5 in 3.219s)... retries=5 max_retries=5 sampling_error=failed to load workspace requirements: not a directory";
/// And the turn it ended on.
const TURN: &str = "session_loop{thread_id=x}:turn{otel.name=\"session_task.turn\"}: Turn error: failed to load workspace requirements: not a directory";
const RETRIES: &str = "codex_core::responses_retry";

/// A line of the log: when, how grave, who said it, of which thread, and what.
type Line<'a> = (i64, &'a str, &'a str, &'a str, &'a str);

/// A log as Codex keeps it: the columns it is read by, the rest left out.
fn log(lines: &[Line]) -> tempfile::TempDir {
    let home = tempfile::tempdir().expect("a folder");
    let log = Connection::open(home.path().join("logs_2.sqlite")).expect("a log");
    log.execute_batch(
        "CREATE TABLE logs (id INTEGER PRIMARY KEY AUTOINCREMENT, ts INTEGER NOT NULL, ts_nanos INTEGER NOT NULL,
         level TEXT NOT NULL, target TEXT NOT NULL, feedback_log_body TEXT, thread_id TEXT)",
    )
    .expect("its table");
    for line in lines {
        log.execute(
            "INSERT INTO logs (ts, ts_nanos, level, target, thread_id, feedback_log_body) VALUES (?, 0, ?, ?, ?, ?)",
            *line,
        )
        .expect("a line");
    }
    home
}

fn named(home: &Path) -> Variables {
    Variables::from_iter([("CODEX_HOME", home.to_str().expect("text"))])
}

/// The one agent that keeps a log, and a computer whose own is in `home`.
fn keeps_one(home: &Path) -> (Agent, Computer) {
    let mut keep: Vec<_> = agents()
        .into_iter()
        .filter(|agent| agent.strategy.has_session_log())
        .collect();
    assert_eq!(keep.len(), 1);
    let agent = keep.remove(0);
    (agent, computer(Place::Linux, named(home), "/no/home"))
}

#[test]
fn a_threads_lines_since_its_turn_began_are_read_newest_first() {
    let own = log(&[
        (
            98,
            "WARN",
            RETRIES,
            "it",
            "sampling_error=an earlier turn's",
        ),
        (100, "WARN", RETRIES, "it", RETRY),
        (101, "INFO", "codex_core::session::turn", "it", TURN),
        (102, "WARN", RETRIES, "another", "sampling_error=another's"),
        (
            103,
            "ERROR",
            "codex_core::exec",
            "it",
            "Permission denied (os error 13)",
        ),
        (
            104,
            "DEBUG",
            RETRIES,
            "it",
            "sampling_error=more than was asked",
        ),
    ]);
    let usual = log(&[(100, "WARN", RETRIES, "it", "sampling_error=status 500")]);
    let (agent, computer) = keeps_one(usual.path());
    let read = |env: &Variables, since| agent.strategy.session_log(&computer, env, "it", since);
    let said = read(&named(own.path()), 99_000);
    let once = "failed to load workspace requirements: not a directory";
    assert_eq!(said, format!("{once}\n{once}"));
    assert_eq!(
        local_cause_of(&said).map(|cause| cause.kind),
        Some(LocalCauseKind::NotAFolder)
    );
    assert_eq!(read(&named(own.path()), 101_001), "");
    // Where the account's sessions are pointed at no home, the usual one's.
    assert_eq!(read(&Variables::none(), 0), "status 500");
}

#[test]
fn no_log_or_one_that_cannot_be_read_says_nothing() {
    let home = tempfile::tempdir().expect("a folder");
    let (agent, computer) = keeps_one(home.path());
    let read = || {
        agent
            .strategy
            .session_log(&computer, &Variables::none(), "it", 0)
    };
    assert_eq!(read(), "");
    std::fs::write(home.path().join("logs_2.sqlite"), "no database").expect("written");
    assert_eq!(read(), "");
}

#[test]
fn a_time_no_calendar_has_is_no_reset() {
    // The TypeScript throws on these (`Invalid time value`), in the middle of saying why a turn failed.
    let now = Now::at(1_790_625_600_000);
    for text in [
        "usage limit: try again in 999999999999999 days",
        "usage limit until 2026-13-45T10:00:00Z",
    ] {
        assert_eq!(reset_time(text, &now), None, "{text}");
        assert_eq!(classify(&json!(text), &now).resets_at, None, "{text}");
    }
}

/// As git names one on Windows, with `/`, and as a card there keeps one, from its `~` with a `\`.
#[test]
fn a_file_in_the_way_is_found_however_its_path_is_written() {
    use althar_agents::failures::{local_cause_of, still_there, stray_in};

    let home = tempfile::tempdir().expect("a folder");
    let stray = home.path().join("worktrees");
    std::fs::write(&stray, "left here by something else\n").expect("written");
    let within = stray.join("one").join(".git");
    let within = within.to_str().expect("text").replace('\\', "/");
    let said =
        format!("fatal: could not create leading directories of '{within}': Not a directory");
    let cause = local_cause_of(&said).expect("a cause on this computer");
    assert_eq!(cause.path.as_deref(), Some(within.as_str()));
    let found = stray_in(&[], None, cause.path.as_deref(), home.path());
    assert_eq!(found.as_deref(), Some(stray.as_path()));
    for path in ["~/worktrees", "~\\worktrees"] {
        let kept = althar_agents::failures::LocalCause {
            path: Some(path.to_owned()),
            ..cause.clone()
        };
        assert_eq!(still_there(&kept, home.path()), Some(true), "{path}");
        let found = stray_in(&[], None, Some(&format!("{path}/one")), home.path());
        assert_eq!(found.as_deref(), Some(stray.as_path()), "{path}");
    }
}
