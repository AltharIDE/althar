//! The printer and the following held to what apps/cli's tests say of them (apps/cli/tests/cli.test.ts and
//! tests/local/following.test.ts), on the thread as the API sends it with only what they look at said.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use althar_contract::{ApiError, FeedPositions, HeardEvent, ThreadSnapshot};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::sleep;

use super::following::{Step, Tell, Watched, in_order, watching};
use super::printer::{Printer, Settle};
use crate::failure::Failure;

/// `over` laid on `under`, whole fields at a time but for an object's own.
fn laid(mut under: Value, over: Value) -> Value {
    match (&mut under, over) {
        (Value::Object(under), Value::Object(over)) => {
            for (name, value) in over {
                let was = under.remove(&name).unwrap_or(Value::Null);
                under.insert(name, laid(was, value));
            }
        }
        (under, over) => *under = over,
    }
    under
}

fn item(at: usize, given: &Value) -> Value {
    let content = match given["kind"].as_str() {
        Some("agent_message" | "agent_thought") => {
            json!({ "text": "", "files": [], "pictures": [] })
        }
        Some("tool_call") => json!({
            "title": "", "status": "pending", "declined": false, "toolKind": "execute",
            "files": [], "locations": [], "pictures": [],
        }),
        Some("question") => json!({ "message": "", "fields": [] }),
        _ => json!({}),
    };
    let whole =
        json!({ "sequence": at, "createdAt": "2026-10-01T12:00:00.000Z", "content": content });
    laid(whole, given.clone())
}

fn each(given: &Value, whole: impl Fn(usize, &Value) -> Value) -> Value {
    let all = given.as_array().into_iter().flatten().enumerate();
    all.map(|(at, one)| whole(at, one)).collect()
}

/// The thread as the API reads it.
fn thread(given: Value) -> ThreadSnapshot {
    let call = |_, one: &Value| {
        let whole = json!({ "title": "", "reason": "", "createdAt": "2026-10-01T12:00:00.000Z" });
        laid(whole, one.clone())
    };
    let turn =
        |_, one: &Value| json!({ "id": one, "place": 0, "session": 0, "tools": 0, "work": 0 });
    let mut whole = json!({
        "threadId": "t", "cursor": 0, "earlier": false, "reports": [], "session": null,
        "project": { "id": "p", "name": "p" },
        "task": {
            "id": "k", "slug": "k", "title": "k", "description": "", "state": "running", "commits": 0,
            "allowEverything": { "project": false, "task": false }, "resolveConflicts": { "project": false, "task": false }, "actions": [], "changes": [], "files": [], "here": [],
            "launches": [], "merged": [], "runnables": [], "steps": [],
        },
        "attention": each(&given["attention"], call),
        "items": each(&given["items"], item),
        "turns": each(&given["turns"], turn),
    });
    if let Some(on) = given.get("session") {
        whole["session"] = on.clone();
    }
    if given["retryable"] == true {
        whole["retryable"] = true.into();
    }
    serde_json::from_value(whole).expect("a thread")
}

fn session(more: Value) -> Value {
    let whole = json!({
        "id": "s", "agentId": "codex", "agentName": "Codex", "model": "gpt-6-sol", "models": [], "background": [],
        "state": "running", "turnRunning": false, "held": true,
    });
    laid(whole, more)
}

fn on(given: Value) -> ThreadSnapshot {
    thread(laid(json!({ "session": session(json!({})) }), given))
}

fn heard(given: Value) -> HeardEvent {
    serde_json::from_value(given).expect("an event")
}

fn streaming(item: &str, text: &str, more: Value) -> HeardEvent {
    let whole = json!({
        "_tag": "Streaming", "threadId": "t", "itemId": item, "sequence": 1, "kind": "agent_message", "agentId": "codex",
        "text": text,
    });
    heard(laid(whole, more))
}

fn says(out: &mut Printer, item: &str, text: &str) -> String {
    out.heard(&streaming(item, text, json!({})))
}

fn message(id: &str, text: &str, sequence: usize, turn: &str) -> Value {
    json!({ "id": id, "kind": "agent_message", "sequence": sequence, "turn": turn, "content": { "text": text } })
}

fn notice(id: &str, title: &str, source: &str, more: Value) -> Value {
    let severity = if source == "agent" { "error" } else { "info" };
    let whole = json!({
        "id": id, "kind": "notice", "content": { "source": source, "severity": severity, "title": title, "description": null },
    });
    laid(whole, more)
}

fn failing(id: &str, failure: &str, more: Value) -> Value {
    let title = format!("{id} failed");
    let of = json!({ "content": { "failure": failure } });
    laid(notice(id, &title, "agent", of), more)
}

const ALL: Option<&Settle> = Some(&Settle::All);

#[test]
fn a_message_streams_and_all_else_has_a_line_of_its_own() {
    let mut out = Printer::of("t");
    assert_eq!(out.started("", "codex", None), "");
    assert_eq!(
        out.started("s", "codex", Some("gpt-6-sol")),
        "● codex (gpt-6-sol) started.\n"
    );
    assert_eq!(out.read(&on(json!({})), None), "");
    assert_eq!(says(&mut out, "m1", "First"), "First");
    assert_eq!(
        out.heard(&streaming("m1", " part", json!({ "offset": 5 }))),
        " part"
    );
    assert_eq!(
        out.heard(&streaming("m1", "part", json!({ "offset": 6 }))),
        ""
    );
    assert_eq!(
        out.heard(&streaming("m1", "part!", json!({ "offset": 6 }))),
        "!"
    );
    assert_eq!(says(&mut out, "m2", "Second"), "\nSecond");
    let thought = |item: &str| streaming(item, "Hmm", json!({ "kind": "agent_thought" }));
    assert_eq!(out.heard(&thought("th")), "\n· thinking");
    assert_eq!(out.heard(&thought("th")), "");
    assert_eq!(out.heard(&thought("th2")), "");
    let call = |status: &str, more: Value| {
        let content = laid(json!({ "title": "ls", "status": status }), more);
        json!({ "items": [{ "id": "c", "kind": "tool_call", "content": content }] })
    };
    assert_eq!(out.read(&on(call("pending", json!({}))), None), "\n→ ls\n");
    assert_eq!(
        out.read(
            &on(call(
                "pending",
                json!({ "allowedBy": { "pattern": "ls", "match": "prefix" } })
            )),
            None
        ),
        "  allowed\n"
    );
    assert_eq!(
        out.read(
            &on(call(
                "completed",
                json!({ "allowedBy": { "pattern": "ls", "match": "prefix" } })
            )),
            None
        ),
        "  ✓ ls\n"
    );
    assert_eq!(
        out.read(&on(call("failed", json!({ "declined": true }))), None),
        "  rejected\n"
    );
    let plan = |status: &str| {
        let entries = json!([{ "content": "Read", "status": status }, { "content": "Write", "status": "pending" }]);
        json!({ "items": [{ "id": "p", "kind": "plan", "content": { "entries": entries } }] })
    };
    assert_eq!(
        out.read(&on(plan("completed")), None),
        "Plan:\n  ✓ Read\n  · Write\n"
    );
    assert_eq!(out.read(&on(plan("completed")), None), "");
    let news = json!({ "items": [notice("n", "Model changed", "runtime", json!({})), notice("w", "Careful", "agent", json!({}))] });
    assert_eq!(out.read(&on(news), None), "● Model changed\n! Careful\n");
    let left = |more: Value| {
        let one = laid(
            json!({ "id": "b", "command": "serve", "startedAt": "2026-10-01T12:00:00.000Z", "url": null, "ended": null }),
            more,
        );
        heard(json!({ "_tag": "Background", "threadId": "t", "background": [one] }))
    };
    assert_eq!(out.heard(&left(json!({}))), "");
    let answers = json!({ "url": "http://localhost:3000" });
    assert_eq!(
        out.heard(&left(answers.clone())),
        "● serve answers at http://localhost:3000\n"
    );
    assert_eq!(out.heard(&left(answers)), "");
    let code = |code: Value| json!({ "ended": { "code": code, "at": "2026-10-01T12:00:01.000Z" } });
    assert_eq!(out.heard(&left(code(json!(1)))), "● serve exited 1\n");
    assert_eq!(out.own("Mine"), "Mine\n");
}

#[test]
fn each_turns_end_is_said_once_as_far_as_the_thread_tells_it() {
    let mut out = Printer::of("t");
    out.read(&on(json!({})), None);
    // The one whose items came first ended first; the next waits for the thread to say how it went, or to be settled.
    let first = on(
        json!({ "items": [message("a", "One", 0, "u1"), message("b", "Two", 1, "u2")], "turns": ["u2", "u1"] }),
    );
    assert_eq!(out.read(&first, None), "One\n— completed\nTwo");
    assert_eq!(out.holding(), ["u2"]);
    assert_eq!(
        out.read(&first, Some(&Settle::These(vec!["u2".into()]))),
        "\n— completed\n"
    );
    assert_eq!(out.read(&first, ALL), "");
    let stopped = notice(
        "i",
        "Interrupted by you.",
        "runtime",
        json!({ "turn": "u3", "content": { "role": "interrupted" } }),
    );
    let stopped = on(json!({ "items": [stopped], "turns": ["u3"] }));
    assert_eq!(
        out.read(&stopped, None),
        "● Interrupted by you.\n— interrupted\n"
    );
    let failed = on(
        json!({ "items": [failing("f", "auth_required", json!({ "turn": "u4" }))], "turns": ["u4"] }),
    );
    assert_eq!(
        out.read(&failed, None),
        "! f failed\n— failed (auth_required)\n"
    );
    let again = on(json!({ "turns": ["u5"], "retryable": true }));
    assert_eq!(out.read(&again, ALL), "— failed\n");
    // Asked here to stop while a turn ran, its end says only that it ended; with none running, or where the ask failed, nothing.
    let running = on(json!({ "session": { "turnRunning": true } }));
    let ends = |turn: &str| on(json!({ "turns": [turn] }));
    out.read(&running, None);
    out.stopping(true);
    assert_eq!(out.read(&ends("u6"), ALL), "— ended\n");
    out.read(&running, None);
    out.stopping(true);
    out.stopping(false);
    assert_eq!(out.read(&ends("u7"), ALL), "— completed\n");
    out.stopping(true);
    assert_eq!(out.read(&ends("u8"), ALL), "— completed\n");
    // The turn that holds what it said last was stopped, whichever turn's end is read first.
    says(&mut out, "m9", "Done");
    says(&mut out, "m10", "Working");
    out.stopping(true);
    let both = json!({ "items": [message("m9", "Done", 9, "u9"), message("m10", "Working", 10, "u10")], "turns": ["u10", "u9"] });
    assert_eq!(out.read(&on(both.clone()), None), "\n— completed\n");
    assert_eq!(out.read(&on(both), ALL), "— ended\n");
    // A failure is said a moment after the turn's end: read in between, the end waits for it.
    let done = message("x", "Done", 11, "u11");
    assert_eq!(
        out.read(
            &on(json!({ "items": [done.clone()], "turns": ["u11"] })),
            None
        ),
        "Done"
    );
    let why = failing("g", "usage_limit", json!({ "turn": "u11", "sequence": 12 }));
    let why = on(json!({ "items": [done, why], "turns": ["u11"] }));
    assert_eq!(
        out.read(&why, None),
        "\n! g failed\n— failed (usage_limit)\n"
    );
}

#[test]
fn what_a_later_turn_says_waits_for_the_end_before_it() {
    let mut out = Printer::of("t");
    let next = on(json!({ "items": [message("c", "Next", 4, "u3")], "turns": ["u3"] }));
    out.read(&next, None);
    let at = |item: &str, sequence: i64, more: Value| {
        streaming(item, "After", laid(json!({ "sequence": sequence }), more))
    };
    assert!(out.holds(&at("d", 5, json!({}))));
    assert!(!out.holds(&at("c", 4, json!({}))));
    assert!(!out.holds(&at("d", 5, json!({ "threadId": "other" }))));
    out.read(&next, ALL);
    // The first of a message no read has had waits for one, whatever it follows; what it has written of one doesn't.
    assert!(out.holds(&at("e", 6, json!({}))));
    out.heard(&at("e", 6, json!({})));
    assert!(!out.holds(&at("e", 6, json!({ "offset": 5 }))));
}

#[test]
fn a_session_ends_as_the_thread_tells_it() {
    let mut out = Printer::of("t");
    let started = |id: &str| on(json!({ "session": { "id": id } }));
    out.read(&started("s"), None);
    let gone = thread(json!({ "items": [failing("gone", "agent_exited", json!({}))] }));
    assert_eq!(
        out.read(&gone, None),
        "! gone failed\n● The session ended: lost.\n"
    );
    out.read(&started("again"), None);
    let turned = failing("turned", "agent_exited", json!({ "turn": "u1" }));
    let turned = thread(json!({ "items": [turned], "turns": ["u1"] }));
    let said = "! turned failed\n— failed (agent_exited)\n● The session ended: completed.\n";
    assert_eq!(out.read(&turned, None), said);
    out.read(&started("third"), None);
    let next =
        on(json!({ "session": { "id": "fourth", "agentId": "claude-code", "model": null } }));
    assert_eq!(
        out.read(&next, None),
        "● The session ended: superseded.\n● claude-code started.\n"
    );
    let mut other = thread(json!({}));
    other.thread_id = "other".into();
    assert_eq!(out.read(&other, None), "");
}

#[test]
fn a_call_is_answered_here_where_it_is_a_permission_and_named_where_it_isnt() {
    let mut out = Printer::of("t");
    let permission = |id: &str| json!({ "id": id, "kind": "permission", "title": format!("Check {id}"), "reason": "It asks." });
    let calls = |calls: Value| thread(json!({ "attention": calls }));
    let asked =
        |id: &str| format!("? Check {id}\n  It asks. Answer with /allow or /reject [reason].\n");
    const WITHDRAWN: &str = "? The question was withdrawn.\n";
    assert_eq!(out.read(&calls(json!([permission("a")])), None), asked("a"));
    assert_eq!(out.read(&calls(json!([permission("a")])), None), "");
    assert_eq!(out.waits().as_deref(), Some("a"));
    assert_eq!(out.read(&calls(json!([])), None), WITHDRAWN);
    assert_eq!(out.waits(), None);
    // Answered here, it isn't withdrawn, though the thread is read without it first; an answer that failed leaves it as it was.
    out.read(&calls(json!([permission("b"), permission("c")])), None);
    out.answering("c", true);
    assert_eq!(out.waits().as_deref(), Some("b"));
    assert_eq!(out.read(&calls(json!([permission("b")])), None), asked("b"));
    assert_eq!(
        (out.answered(true).as_str(), out.answered(false).as_str()),
        ("  allowed\n", "")
    );
    out.answering("b", true);
    out.answering("b", false);
    assert_eq!(out.read(&calls(json!([])), None), WITHDRAWN);
    // Allowed while the thread was being read, it is said before what that read brings of it, and once.
    out.read(&calls(json!([permission("d")])), None);
    out.answering("d", true);
    out.allows();
    let read = out.read(&calls(json!([permission("e")])), None);
    assert_eq!(read, format!("  allowed\n{}", asked("e")));
    assert_eq!(out.answered(true), "");
    assert_eq!(out.answered(true), "  allowed\n");
    out.answering("e", true);
    assert_eq!(out.read(&calls(json!([])), None), "");

    let stuck = |id: &str, why: &str, detail: Value| {
        let stuck =
            json!({ "step": "implement", "why": why, "detail": detail, "open": 0, "round": 0 });
        json!({ "id": id, "kind": "stuck", "stuck": stuck })
    };
    let question = json!({ "message": "Which?", "fields": [], "why": "It sets up the store." });
    let others = json!([
        { "id": "q", "kind": "question", "title": "Which?", "question": question },
        { "id": "o", "kind": "checkout", "title": "meridian has uncommitted changes" },
        stuck("s", "stalled", json!("Codex has gone quiet.")),
        stuck("l", "usage_limit", Value::Null),
        stuck("w", "waiting_on_person", json!("Which port?")),
    ]);
    let elsewhere = "Answer it in the Althar window: this terminal can’t.\n";
    let said = [
        format!("? Question: Which?\n  It sets up the store. {elsewhere}"),
        format!("? Local: meridian has uncommitted changes\n  {elsewhere}"),
        format!("? Stuck: Codex has gone quiet.\n  {elsewhere}"),
        format!("? Out of usage\n  {elsewhere}"),
        format!("? Waiting on you: Which port?\n  {elsewhere}"),
    ];
    assert_eq!(out.read(&calls(others), None), said.concat());
    assert_eq!(out.waits(), None);
    // The question goes as its item says; a step or a checkout that goes was put right there.
    let item = json!({ "id": "i", "kind": "question", "content": { "attentionId": "q", "state": "answered" } });
    assert_eq!(out.read(&thread(json!({ "items": [item] })), None), "");
}

/// What is told and printed of a thread whose reads are `reads`, one after another: none never answers.
struct Following {
    out: Mutex<Printer>,
    reads: RefCell<VecDeque<Option<Result<ThreadSnapshot, Failure>>>>,
    read: Cell<usize>,
    said: RefCell<String>,
}

impl Following {
    fn of(out: Printer, reads: Vec<Option<Result<ThreadSnapshot, Failure>>>) -> Self {
        Self {
            out: Mutex::new(out),
            reads: RefCell::new(reads.into()),
            read: Cell::new(0),
            said: RefCell::default(),
        }
    }

    /// Follows while `doing` tells it things; the last read goes on being what it reads.
    async fn while_told<T>(&self, doing: impl AsyncFnOnce(Tell) -> T) -> T {
        let (tell, steps) = mpsc::unbounded_channel();
        let read = async || {
            self.read.set(self.read.get() + 1);
            let next = {
                let mut reads = self.reads.borrow_mut();
                let next = reads.pop_front();
                if reads.is_empty() {
                    reads.extend(next.clone());
                }
                next
            };
            match next.flatten() {
                Some(read) => read,
                None => std::future::pending().await,
            }
        };
        let write = async |text: &str| {
            self.said.borrow_mut().push_str(text);
            Ok(())
        };
        tokio::select! {
            ended = in_order(&self.out, read, write, (tell.clone(), steps)) => panic!("It ended: {ended:?}"),
            done = doing(tell) => done,
        }
    }

    fn said(&self) -> String {
        self.said.borrow().clone()
    }
}

fn hears(event: HeardEvent) -> Step {
    Step::Heard(Box::new(event))
}

fn tells(tell: &Tell, step: Step) {
    tell.send(step).expect("someone hears");
}

fn refused(reason: &str) -> Box<ApiError> {
    ApiError::new(reason, "It can’t.")
}

fn fails() -> Option<Result<ThreadSnapshot, Failure>> {
    Some(Err(Failure::Call(refused("RequestFailed"))))
}

const MOMENT: Duration = Duration::from_millis(1);

#[tokio::test(start_paused = true)]
async fn what_was_heard_after_a_change_comes_after_what_it_brought() {
    let mut out = Printer::of("t");
    out.read(
        &thread(json!({ "items": [message("m1", "", 0, "u")] })),
        None,
    );
    let call = json!({ "id": "c", "kind": "tool_call", "turn": "u", "sequence": 2, "content": { "title": "ls", "status": "completed" } });
    let read = thread(json!({ "items": [call], "turns": ["u"] }));
    let following = Following::of(out, vec![Some(Ok(read))]);
    following
        .while_told(async |tell| {
            tells(&tell, hears(streaming("m1", "Before", json!({}))));
            tells(&tell, Step::Answered(true));
            tells(&tell, Step::Changed);
            tells(&tell, Step::Changed);
            tells(
                &tell,
                hears(streaming("m2", "After", json!({ "sequence": 3 }))),
            );
            tells(&tell, Step::Said("● Mine.".into()));
            sleep(MOMENT).await;
        })
        .await;
    assert_eq!(
        following.said(),
        "Before\n  allowed\n→ ls\n  ✓ ls\n— completed\nAfter\n● Mine.\n"
    );
    assert_eq!(following.read.get(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_turns_end_that_waits_is_settled_once_its_time_is_up_though_a_read_fails() {
    let done = || {
        Some(Ok(thread(
            json!({ "items": [message("a", "Done.", 1, "u1")], "turns": ["u1"] }),
        )))
    };
    let following = Following::of(Printer::of("t"), vec![done(), fails(), done()]);
    let after = following
        .while_told(async |tell| {
            tells(&tell, Step::Changed);
            let mut after = Vec::new();
            for wait in [999, 2, 1_000] {
                sleep(Duration::from_millis(wait)).await;
                after.push(following.said());
            }
            after
        })
        .await;
    let failed = "Done.\n! RequestFailed: It can’t.\n";
    assert_eq!(after, ["Done.", failed, &format!("{failed}— completed\n")]);
}

#[tokio::test(start_paused = true)]
async fn what_a_later_turn_says_waits_while_reads_fail_and_no_longer_than_it_may() {
    let done = || {
        Some(Ok(thread(
            json!({ "items": [message("a", "Done.", 1, "u1")], "turns": ["u1"] }),
        )))
    };
    let next = || hears(streaming("n", "Next", json!({ "sequence": 2 })));
    let following = Following::of(Printer::of("t"), vec![done(), fails()]);
    following
        .while_told(async |tell| {
            tells(&tell, Step::Changed);
            sleep(MOMENT).await;
            tells(&tell, next());
            tells(
                &tell,
                hears(streaming(
                    "n",
                    " words",
                    json!({ "sequence": 2, "offset": 4 }),
                )),
            );
            sleep(Duration::from_secs(4)).await;
            assert!(!following.said().contains("Next"));
            sleep(Duration::from_secs(2)).await;
            assert!(
                following.said().ends_with("Next words"),
                "{}",
                following.said()
            );
            // About a read a second, while it waited.
            assert!(following.read.get() <= 8);
        })
        .await;

    // One that goes through lets it go.
    let following = Following::of(Printer::of("t"), vec![fails(), done()]);
    following
        .while_told(async |tell| {
            tells(&tell, next());
            sleep(MOMENT).await;
            assert!(!following.said().contains("Next"));
            sleep(Duration::from_secs(1)).await;
        })
        .await;
    assert!(
        following.said().ends_with("Done.\n— completed\nNext"),
        "{}",
        following.said()
    );

    // A change taken with it reads for it.
    let following = Following::of(Printer::of("t"), vec![Some(Ok(thread(json!({}))))]);
    following
        .while_told(async |tell| {
            tells(&tell, next());
            tells(&tell, Step::Changed);
            sleep(MOMENT).await;
        })
        .await;
    assert_eq!(
        (following.said().as_str(), following.read.get()),
        ("Next", 1)
    );
}

#[tokio::test(start_paused = true)]
async fn what_waited_is_written_as_the_person_leaves_though_no_read_answers() {
    let following = Following::of(Printer::of("t"), vec![fails(), fails(), None]);
    following
        .while_told(async |tell| {
            tells(&tell, Step::Changed);
            tells(
                &tell,
                hears(streaming("n", "Waiting words", json!({ "sequence": 2 }))),
            );
            sleep(Duration::from_millis(1_100)).await;
            let (done, settled) = oneshot::channel();
            tells(&tell, Step::Settled(done));
            tokio::time::timeout(Duration::from_secs(5), settled)
                .await
                .unwrap()
                .unwrap();
        })
        .await;
    assert!(
        following.said().ends_with("Waiting words"),
        "{}",
        following.said()
    );
}

/// A watch that hears these, then breaks as it says, or hears no more.
struct Hears(VecDeque<HeardEvent>, Option<Box<ApiError>>);

impl Watched for Hears {
    async fn next(&mut self) -> Option<Result<Vec<HeardEvent>, Box<ApiError>>> {
        match (self.0.pop_front(), self.1.take()) {
            (Some(event), breaks) => {
                self.1 = breaks;
                Some(Ok(vec![event]))
            }
            (None, Some(error)) => Some(Err(error)),
            (None, None) => std::future::pending().await,
        }
    }
}

const WORKSPACE: &str = "home_11111111111111111111111111111111";
const PROJECT: &str = "proj_22222222222222222222222222222222";

fn positions(at: &[(&str, i64)]) -> FeedPositions {
    let logs: Vec<Value> = (at.iter())
        .map(|(log, sequence)| json!({ "log": log, "sequence": sequence, "checkpoint": "1".repeat(32) }))
        .collect();
    serde_json::from_value(json!({ "workspaceId": WORKSPACE, "logs": logs })).expect("positions")
}

fn changed(log: &str, sequence: i64, thread: &str) -> HeardEvent {
    heard(json!({
        "_tag": "Changed", "cursor": sequence, "log": log, "sequence": sequence, "checkpoint": "1".repeat(32),
        "aggregateType": "thread_item", "aggregateId": "x", "projectId": null, "threadId": thread,
    }))
}

/// What is told by the watches one after another, for as long; and where each stood, by log.
async fn watched(
    runs: Vec<Hears>,
    from: FeedPositions,
    afresh: Option<FeedPositions>,
    within: Duration,
) -> (Vec<String>, Vec<Vec<(String, i64)>>) {
    let (tell, mut steps) = mpsc::unbounded_channel();
    let (runs, stood) = (RefCell::new(VecDeque::from(runs)), RefCell::new(Vec::new()));
    let watch = |from: FeedPositions| {
        let mut at: Vec<(String, i64)> = from
            .logs
            .into_iter()
            .map(|place| (place.log, place.sequence))
            .collect();
        at.sort();
        stood.borrow_mut().push(at);
        let next = runs.borrow_mut().pop_front();
        next.unwrap_or(Hears(VecDeque::new(), None))
    };
    tokio::select! {
        never = watching(watch, from, async || afresh.clone(), "t", &tell) => never,
        () = sleep(within) => {}
    }
    let mut told = Vec::new();
    while let Ok(step) = steps.try_recv() {
        told.push(match step {
            Step::Changed => "changed".to_owned(),
            Step::Said(text) => text,
            _ => "heard".to_owned(),
        });
    }
    (told, stood.into_inner())
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_breaks_goes_on_from_the_last_it_heard_in_each_log() {
    let required = heard(json!({
        "_tag": "SnapshotRequired", "log": PROJECT, "why": "too_old",
        "position": { "log": PROJECT, "sequence": 9, "checkpoint": "1".repeat(32) },
    }));
    let events = vec![
        required,
        changed(WORKSPACE, 4, "other"),
        changed(WORKSPACE, 7, "other"),
        changed(PROJECT, 10, "other"),
        changed("proj_archived", 6, "other"),
        changed(PROJECT, 10, "t"),
        changed(PROJECT, 11, "t"),
        streaming("m", "Said", json!({})),
    ];
    let runs = vec![
        Hears(events.into(), Some(refused("ConnectionClosed"))),
        Hears(vec![changed(PROJECT, 12, "other")].into(), None),
    ];
    let from = positions(&[(WORKSPACE, 3), (PROJECT, 2)]);
    let (told, stood) = watched(runs, from, None, Duration::from_secs(2)).await;
    let (stopped, back) = (told[4].clone(), told[5].clone());
    assert_eq!(told[..4], ["changed", "changed", "changed", "heard"]);
    assert!(
        stopped.starts_with("! The watch of the thread stopped ("),
        "{stopped}"
    );
    assert_eq!(back, "● Watching the thread again.");
    let last =
        [(WORKSPACE, 7), ("proj_archived", 6), (PROJECT, 11)].map(|(log, at)| (log.to_owned(), at));
    let mut last = last.to_vec();
    last.sort();
    assert_eq!(stood[1], last);
}

#[tokio::test(start_paused = true)]
async fn a_watch_refused_whole_is_made_again_from_where_each_log_stands_now() {
    let code = json!({ "_tag": "SnapshotRequired", "why": "moved" });
    let code = serde_json::from_value(code).expect("a code");
    let required = ApiError::coded(code, "It can’t.");
    let refuses = || Hears(VecDeque::new(), Some(required.clone()));
    let runs = vec![
        refuses(),
        refuses(),
        Hears(vec![changed(WORKSPACE, 2, "t")].into(), None),
    ];
    let (from, afresh) = (positions(&[(WORKSPACE, 30)]), positions(&[(WORKSPACE, 1)]));
    let (told, stood) = watched(runs, from, Some(afresh), Duration::from_secs(2)).await;
    assert_eq!(
        told,
        [
            "changed",
            "changed",
            "! The watch of the thread stopped (SnapshotRequired: It can’t.); watching it again.",
            "● Watching the thread again.",
            "changed",
        ]
    );
    let at: Vec<i64> = stood.iter().map(|places| places[0].1).collect();
    assert_eq!(at, [30, 1, 1]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_keeps_breaking_waits_longer_each_time_and_one_that_stays_up_is_back() {
    let drafting = || streaming("m", "Draft", json!({}));
    let breaks = || Hears(vec![drafting()].into(), Some(refused("HostUnavailable")));
    // Watched at once, then after 1, 2 and 4 seconds: what is being drafted says nothing of whether the changes come.
    let (told, stood) = watched(
        (0..9).map(|_| breaks()).collect(),
        positions(&[]),
        None,
        Duration::from_millis(7_500),
    )
    .await;
    assert_eq!(stood.len(), 4);
    assert_eq!(
        told.iter()
            .filter(|said| said.contains("The watch"))
            .count(),
        1
    );
    let still = Hears(VecDeque::new(), None);
    let (told, _) = watched(
        vec![breaks(), still],
        positions(&[]),
        None,
        Duration::from_millis(31_500),
    )
    .await;
    assert_eq!(
        told.last().map(String::as_str),
        Some("● Watching the thread again.")
    );
}
