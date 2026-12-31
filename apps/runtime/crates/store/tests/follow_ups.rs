//! What follows from an end (packages/runtime/tests/store/records/followUps.test.ts): owed in the transaction that makes
//! it, given to each reaction that takes it once it is all done, and done once every reaction, and what each handed on, is
//! over; given again after a launch that stopped before then. What each work item keeps is held to the TypeScript's.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_domain::{MovePolicy, SeededRandom};
use althar_kit::background::{Background, Latch, Scope};
use althar_kit::clock::SteppedClock;
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, Making, Options, Store, WriteError, set, sql};
use althar_rt_store::follow_ups::{
    AsideMade, CallClosed, ChangeClosed, Decision, DraftAbout, DraftTold, End, EndKind, FollowUps,
    Given, HandedOnLate, KEPT_DONE, Outcome, Owed, PersonSaid, SLOW_AGAIN, SessionEnd, SetAside,
    TurnEnd, TurnStart,
};
use althar_rt_store::reads::rows;
use althar_rt_store::redact::redact;
use serde_json::Value;

const NOW: i64 = 1_796_126_400_000;

struct Home {
    follow_ups: FollowUps,
    ledger: Ledger,
    background: Background,
    clock: SteppedClock,
    scope: Scope,
}

fn project() -> String {
    format!("proj_{:032}", 1)
}

/// The `launch`th launch over a profile at `file`, as far as what follows an end needs: made there where there is none.
async fn home(file: &Path, launch: u32) -> Home {
    followed(file, launch, |_, _| &[]).await
}

/// As [`home`], with the reactions each kind of end has.
async fn followed(
    file: &Path,
    launch: u32,
    by: fn(&End, Option<&str>) -> &'static [&'static str],
) -> Home {
    let store = Store::open(Options::file(file)).unwrap();
    let clock = SteppedClock::at(NOW + i64::from(launch));
    let reads = clock.shared();
    let making = Making::random_by(
        Arc::new(move || reads.now_millis()),
        MovePolicy::refusing(),
        SeededRandom::new(launch.into()),
    );
    let ledger = Ledger::new(store, making, || {});
    let launch_id = format!("rt_{launch:032}");
    let id = launch_id.clone();
    let made = ledger.write::<_, WriteError>(None, move |writing| {
        let at = writing.timestamp()?;
        let device = format!("dev_{:032}", 1);
        if launch == 1 {
            let person = format!("act_{:032}", 1);
            writing.insert(&set!("devices"; "id" => device.clone(), "name" => "Mac".to_owned(), "created_at" => at.clone()))?;
            writing.insert(&set!("actors"; "id" => person.clone(), "kind" => "person".to_owned(), "display_name" => "You".to_owned(), "created_at" => at.clone()))?;
            writing.insert(&set!("projects"; "id" => project(), "name" => "Checkout".to_owned(), "slug" => "checkout".to_owned(), "created_by_actor_id" => person, "created_at" => at.clone()))?;
        }
        writing.insert(&set!("runtime_instances"; "id" => id, "device_id" => device, "pid" => 1, "app_version" => "test".to_owned(), "started_at" => at))
    });
    made.await.unwrap();
    let (background, scope) = (Background::new(clock.shared()), Scope::new());
    let follow_ups = FollowUps::followed(
        ledger.clone(),
        background.clone(),
        scope.child(),
        launch_id,
        by,
    );
    Home {
        follow_ups,
        ledger,
        background,
        clock,
        scope,
    }
}

impl Home {
    /// An end owed in a transaction of its own.
    async fn owe(&self, end: End) -> Owed {
        let follow_ups = self.follow_ups.clone();
        let owed = self.ledger.write::<_, WriteError>(None, move |writing| {
            follow_ups.owe(writing, &project(), end)
        });
        owed.await.unwrap()
    }

    /// Owed, then given as the end is said.
    async fn end(&self, end: End) {
        let owed = self.owe(end).await;
        self.follow_ups.release(owed);
    }

    /// Reads the store as it stands.
    async fn read<T: Send + 'static>(&self, read: fn(&Connection) -> T) -> T {
        let read = self.ledger.write::<_, WriteError>(None, move |writing| {
            writing.read(|connection| Ok(read(connection)))
        });
        read.await.unwrap()
    }

    /// Each work item's subject, state, attempts and what failed, in the order owed.
    async fn kept(&self) -> Vec<String> {
        self.read(|connection| {
            rows(
                connection,
                "SELECT subject_id || ' ' || state || ' ' || attempts || coalesce(' ' || last_error, '') FROM work_items
                ORDER BY created_at, rowid",
                [],
                |row| row.get(0),
            )
            .unwrap()
        })
        .await
    }

    /// The runtime stopped as it closes: nothing of it goes on.
    async fn stop(self) {
        self.scope.close().await;
    }
}

/// What reactions were given, in order.
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
    fn say(&self, said: impl Into<String>) {
        self.0.lock().unwrap().push(said.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// What an end is of.
fn of(end: &End) -> String {
    match end {
        End::TurnEnded(end) => end.turn_id.clone(),
        End::SessionEnded(end) => end.session_id.clone(),
        End::PersonSaid(end) => end.input_id.clone(),
        other => format!("{other:?}"),
    }
}

fn ended(turn_id: &str, state: &str) -> TurnEnd {
    TurnEnd {
        thread_id: "thr_1".to_owned(),
        turn_id: turn_id.to_owned(),
        state: state.to_owned(),
        compacting: false,
        error_class: None,
        failure: None,
        stop_reason: None,
        stopped_by: None,
        refused: None,
    }
}

fn turn(turn_id: &str) -> End {
    End::TurnEnded(ended(turn_id, "completed"))
}

fn session(session_id: &str, state: &str) -> End {
    End::SessionEnded(SessionEnd {
        thread_id: "thr_1".to_owned(),
        session_id: session_id.to_owned(),
        state: state.to_owned(),
        reason: None,
        stopped_by: None,
    })
}

fn said(input_id: &str) -> End {
    End::PersonSaid(PersonSaid {
        thread_id: "thr_1".to_owned(),
        input_id: input_id.to_owned(),
    })
}

fn opened() -> Arc<Latch> {
    let latch = Latch::default();
    latch.open();
    Arc::new(latch)
}

/// Listens in a launch, by `name`, each end it is given held until `gate` opens.
fn listen(home: &Home, name: &'static str, takes: &[EndKind], heard: &Heard, gate: &Arc<Latch>) {
    let (heard, gate) = (heard.clone(), gate.clone());
    let react = move |end: End, given: Given| {
        let (heard, gate) = (heard.clone(), gate.clone());
        async move {
            let again = if given.after_restart { " again" } else { "" };
            let what = format!("{}{again}", of(&end));
            heard.say(format!("{what} begins"));
            gate.wait().await;
            heard.say(format!("{what} over"));
            Ok::<_, String>(())
        }
    };
    (home.follow_ups).after(name, takes, &home.scope, react);
}

#[tokio::test]
async fn gives_an_end_to_each_reaction_once_and_is_done_once_all_are_over_one_that_failed_too() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let (well, badly) = (Heard::default(), Heard::default());
    for (name, heard, fails) in [("Test.well", &well, false), ("Test.badly", &badly, true)] {
        let heard = heard.clone();
        let react = move |end: End, given: Given| {
            let (heard, turn) = (heard.clone(), of(&end));
            async move {
                heard.say(format!("{turn} {}", given.after_restart));
                match (fails, turn.as_str()) {
                    (true, "t1") => Err("It failed."),
                    (true, "t2") => panic!("It broke."),
                    _ => Ok(()),
                }
            }
        };
        (home.follow_ups).after(name, &[EndKind::TurnEnded], &home.scope, react);
    }
    let first = home.owe(turn("t1")).await;
    assert_eq!(home.kept().await, ["t1 claimed 1"]);
    home.follow_ups.release(first);
    // Nothing of this launch's runs before what an earlier one owed is given again.
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(well.all().is_empty());
    home.follow_ups.resume().await;
    home.end(turn("t2")).await;
    home.end(turn("t3")).await;
    // One nothing here takes is done at once.
    home.end(session("s1", "lost")).await;
    home.background.settled().await;
    for heard in [&well, &badly] {
        assert_eq!(heard.all(), ["t1 false", "t2 false", "t3 false"]);
    }
    assert_eq!(
        home.kept().await,
        [
            "t1 done 1 Test.badly: It failed.",
            "t2 done 1 Test.badly: It broke.",
            "t3 done 1",
            "s1 done 1"
        ]
    );
    home.stop().await;
}

#[tokio::test]
async fn keeps_what_failed_with_no_credential_in_it_and_only_a_line() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let react = |end: End, _| async move {
        Err::<(), _>(match of(&end).as_str() {
            "t1" => "The host said no to Bearer only-words-here".to_owned(),
            _ => "x".repeat(2000),
        })
    };
    (home.follow_ups).after("Test.leaky", &[EndKind::TurnEnded], &home.scope, react);
    home.follow_ups.resume().await;
    home.end(turn("t1")).await;
    home.end(turn("t2")).await;
    home.background.settled().await;
    assert_eq!(
        home.kept().await,
        [
            "t1 done 1 Test.leaky: The host said no to Bearer [REDACTED]".to_owned(),
            format!("t2 done 1 Test.leaky: {}…", "x".repeat(499)),
        ]
    );
    home.stop().await;
}

#[tokio::test]
async fn is_done_only_once_what_a_reaction_handed_on_is_over() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let gate = Arc::new(Latch::default());
    let kept: Arc<Mutex<Option<Given>>> = Arc::default();
    let react = {
        let (follow_ups, scope) = (home.follow_ups.clone(), Arc::new(home.scope.child()));
        let (gate, kept) = (gate.clone(), kept.clone());
        move |end: End, given: Given| {
            let (follow_ups, scope) = (follow_ups.clone(), scope.clone());
            let (gate, kept) = (gate.clone(), kept.clone());
            async move {
                let fails = of(&end) == "t2";
                let work = async move {
                    gate.wait().await;
                    if fails {
                        Err("It failed late.")
                    } else {
                        Ok(())
                    }
                };
                follow_ups.later(&given, "Test.later", &scope, work)?;
                *kept.lock().unwrap() = Some(given);
                Ok::<_, HandedOnLate>(())
            }
        }
    };
    (home.follow_ups).after("Test.handsOn", &[EndKind::TurnEnded], &home.scope, react);
    home.follow_ups.resume().await;
    home.end(turn("t1")).await;
    while kept.lock().unwrap().is_none() {
        tokio::task::yield_now().await;
    }
    assert!((home.background.running().iter()).any(|work| work.name == "Test.later"));
    assert_eq!(home.kept().await, ["t1 claimed 1"]);
    gate.open();
    home.background.settled().await;
    home.end(turn("t2")).await;
    home.background.settled().await;
    assert_eq!(
        home.kept().await,
        ["t1 done 1", "t2 done 1 Test.later: It failed late."]
    );
    // What kept hold of the end hands nothing on once it is done.
    let given = kept.lock().unwrap().take().unwrap();
    let work = async { Ok::<_, String>(()) };
    let refused = (home.follow_ups).later(&given, "Test.late", &home.scope, work);
    assert_eq!(
        refused.err().unwrap().to_string(),
        "Test.late was handed on once what follows a turn’s end was done: fork it by name, not with FollowUps::later"
    );
    home.stop().await;
}

#[tokio::test]
async fn owed_by_a_launch_that_stopped_is_given_again_first_in_order_and_once() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let takes = [EndKind::TurnEnded, EndKind::SessionEnded];
    let first = home(&file, 1).await;
    let shut = Arc::new(Latch::default());
    listen(&first, "Test.reacts", &takes, &Heard::default(), &shut);
    first.follow_ups.resume().await;
    first.end(turn("t1")).await;
    first.end(session("s1", "lost")).await;
    // Let go of where it failed before it was said: owed all the same.
    drop(first.owe(turn("t2")).await);
    // Its transaction taken back, nothing is.
    let follow_ups = first.follow_ups.clone();
    let taken_back = first.ledger.write(None, move |writing| {
        let _owed = follow_ups.owe(writing, &project(), turn("t0"))?;
        Err::<(), _>(WriteError::WroteInARead)
    });
    assert!(taken_back.await.is_err());
    let owed = ["t1 claimed 1", "s1 claimed 1", "t2 claimed 1"];
    assert_eq!(first.kept().await, owed);
    first.stop().await;

    let (second, heard) = (home(&file, 2).await, Heard::default());
    listen(&second, "Test.reacts", &takes, &heard, &opened());
    // Of this launch, and given before the earlier one's are.
    second.end(turn("t3")).await;
    second.follow_ups.resume().await;
    second.background.settled().await;
    let order = ["t1 again", "s1 again", "t2 again", "t3"];
    let one_at_a_time: Vec<String> = (order.iter())
        .flat_map(|one| [format!("{one} begins"), format!("{one} over")])
        .collect();
    assert_eq!(heard.all(), one_at_a_time);
    let done = ["t1 done 2", "s1 done 2", "t2 done 2", "t3 done 1"];
    assert_eq!(second.kept().await, done);
    second.stop().await;

    let (third, heard) = (home(&file, 3).await, Heard::default());
    listen(&third, "Test.reacts", &takes, &heard, &opened());
    third.follow_ups.resume().await;
    third.background.settled().await;
    assert!(heard.all().is_empty());
    assert_eq!(third.kept().await, done);
    third.stop().await;
}

#[tokio::test]
async fn what_ends_as_the_runtime_quits_is_owed_to_the_next_launch() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let takes = [EndKind::TurnEnded];
    let by = |_: &End, _: Option<&str>| -> &'static [&'static str] { &["Test.reacts"] };
    let (first, heard) = (followed(&file, 1, by).await, Heard::default());
    let held = Arc::new(Latch::default());
    listen(&first, "Test.reacts", &takes, &heard, &held);
    first.follow_ups.resume().await;
    first.end(turn("t1")).await;
    // One it was at is cut off, and one that ends after is given to nothing.
    first.follow_ups.close().await;
    held.open();
    first.end(turn("t2")).await;
    first.background.settled().await;
    assert!(
        !heard
            .all()
            .iter()
            .any(|said| said.ends_with("over") || said.starts_with("t2"))
    );
    assert_eq!(first.kept().await, ["t1 claimed 1", "t2 claimed 1"]);
    first.stop().await;

    let (second, heard) = (followed(&file, 2, by).await, Heard::default());
    listen(&second, "Test.reacts", &takes, &heard, &opened());
    second.follow_ups.resume().await;
    second.background.settled().await;
    let again = [
        "t1 again begins",
        "t1 again over",
        "t2 again begins",
        "t2 again over",
    ];
    assert_eq!(heard.all(), again);
    assert_eq!(second.kept().await, ["t1 done 2", "t2 done 2"]);
    second.stop().await;
}

/// The person's words are followed by one reaction and turns' ends by two, as far as the next test goes.
fn by_two(end: &End, _: Option<&str>) -> &'static [&'static str] {
    match end.kind() {
        EndKind::TurnEnded => &["Test.here", "Test.elsewhere"],
        _ => &["Test.here"],
    }
}

#[tokio::test]
async fn what_a_reaction_not_here_yet_follows_too_stays_owed() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let takes = [EndKind::TurnEnded, EndKind::PersonSaid];
    let first = home(&file, 1).await;
    drop(first.owe(turn("t1")).await);
    drop(first.owe(said("i1")).await);
    first.stop().await;

    let (second, heard) = (followed(&file, 2, by_two).await, Heard::default());
    listen(&second, "Test.here", &takes, &heard, &opened());
    second.follow_ups.resume().await;
    second.background.settled().await;
    // This launch's own is given to what is here, and not called done.
    second.end(turn("t2")).await;
    second.background.settled().await;
    assert_eq!(
        heard.all(),
        ["i1 again begins", "i1 again over", "t2 begins", "t2 over"]
    );
    assert_eq!(
        second.kept().await,
        ["t1 claimed 1", "i1 done 2", "t2 claimed 1"]
    );
    second.stop().await;

    // A launch with both follows them whole.
    let third = followed(&file, 3, by_two).await;
    for name in ["Test.here", "Test.elsewhere"] {
        listen(&third, name, &takes, &Heard::default(), &opened());
    }
    third.follow_ups.resume().await;
    third.background.settled().await;
    assert_eq!(third.kept().await, ["t1 done 2", "i1 done 2", "t2 done 2"]);
    third.stop().await;
}

/// Turns' ends on a coordinator's thread are followed by less than on any other's.
#[tokio::test]
async fn follows_whole_what_ends_on_a_coordinators_thread_with_the_reactions_to_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let first = home(&file, 1).await;
    let made = first.ledger.write::<_, WriteError>(None, |writing| {
        let by: String = writing.read::<_, WriteError>(|connection| {
            Ok(connection.query_row("SELECT id FROM actors", [], |row| row.get(0))?)
        })?;
        let at = writing.timestamp()?;
        writing.insert(&set!("threads"; "id" => "thr_00000000000000000000000000000009".to_owned(), "project_id" => project(), "kind" => "coordinator".to_owned(), "owner_actor_id" => by, "created_at" => at))
    });
    made.await.unwrap();
    let on = |turn_id: &str, why: Option<&str>| {
        End::TurnEnded(TurnEnd {
            thread_id: "thr_00000000000000000000000000000009".to_owned(),
            error_class: why.map(str::to_owned),
            ..ended(turn_id, "completed")
        })
    };
    drop(first.owe(on("c1", None)).await);
    drop(first.owe(on("c2", Some("usage_limit"))).await);
    drop(first.owe(turn("t1")).await);
    first.stop().await;

    let (second, heard) = (followed(&file, 2, End::followed_by).await, Heard::default());
    let takes = [EndKind::TurnEnded];
    listen(&second, "Coordinator.unplanned", &takes, &heard, &opened());
    second.follow_ups.resume().await;
    // This launch's own: out of usage, another agent may be to take the thread over.
    second.end(on("c3", None)).await;
    second.end(on("c4", Some("usage_limit"))).await;
    second.end(session("s1", "completed")).await;
    second.background.settled().await;
    assert_eq!(
        second.kept().await,
        [
            "c1 done 2",
            "c2 claimed 1",
            "t1 claimed 1",
            "c3 done 1",
            "c4 claimed 1",
            "s1 claimed 1",
        ]
    );
    second.stop().await;
}

#[tokio::test]
async fn marks_failed_what_it_cant_read_and_sweeps_what_was_done_a_week_ago() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let first = home(&file, 1).await;
    for one in ["t1", "t2"] {
        drop(first.owe(turn(one)).await);
    }
    let spoilt = first.ledger.write::<_, WriteError>(None, |writing| {
        writing.run(
            sql!("UPDATE work_items SET payload = '{\"threadId\":1}' WHERE subject_id = 't1'"),
            [],
        )
    });
    spoilt.await.unwrap();
    first.stop().await;

    // Whose it is can't be read, so only a runtime with every reaction to a turn's end calls it failed.
    let second = home(&file, 2).await;
    for name in EndKind::TurnEnded.followed_by() {
        let takes = [EndKind::TurnEnded];
        listen(&second, name, &takes, &Heard::default(), &opened());
    }
    second.follow_ups.resume().await;
    second.background.settled().await;
    let unread = "t1 failed 1 What it keeps of what ended couldn’t be read.";
    assert_eq!(second.kept().await, [unread, "t2 done 2"]);
    second.clock.advance(KEPT_DONE).await;
    second.background.settled().await;
    // Done a week to the moment: the next look has it.
    assert_eq!(second.kept().await, [unread, "t2 done 2"]);
    second.clock.advance(Duration::from_secs(3600)).await;
    second.background.settled().await;
    assert_eq!(second.kept().await, [unread]);
    second.stop().await;
}

#[tokio::test]
async fn gives_an_end_owed_nothing_and_forgoes_what_nothing_follows() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let heard = Heard::default();
    listen(
        &home,
        "Test.reacts",
        &[EndKind::TurnEnded],
        &heard,
        &opened(),
    );
    home.follow_ups.resume().await;
    home.follow_ups.unowed(&turn("t1"));
    let owed = home.owe(turn("t2")).await;
    home.follow_ups.forgo(owed);
    home.background.settled().await;
    assert_eq!(heard.all(), ["t1 begins", "t1 over"]);
    assert_eq!(home.kept().await, ["t2 done 1"]);
    home.stop().await;
}

#[tokio::test]
async fn this_launchs_wait_however_long_an_earlier_ones_take() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.sqlite");
    let first = home(&file, 1).await;
    drop(first.owe(turn("t1")).await);
    first.stop().await;

    let (second, heard) = (home(&file, 2).await, Heard::default());
    let gate = Arc::new(Latch::default());
    listen(&second, "Test.reacts", &[EndKind::TurnEnded], &heard, &gate);
    second.follow_ups.resume().await;
    second.end(turn("t2")).await;
    second.end(turn("t3")).await;
    // The sweep sleeps, and each of this launch's until it says the wait is long.
    while heard.all().is_empty() || second.clock.sleeping() < 3 {
        tokio::task::yield_now().await;
    }
    second.clock.advance(SLOW_AGAIN * 2).await;
    assert_eq!(heard.all(), ["t1 again begins"]);
    gate.open();
    second.background.settled().await;
    assert_eq!(second.kept().await, ["t1 done 2", "t2 done 1", "t3 done 1"]);
    second.stop().await;
}

/// The ends the vectors are of, by their names there.
fn ends() -> Vec<(&'static str, End)> {
    let text = |text: &str| Some(text.to_owned());
    let call = |answer: Option<Decision>| {
        End::AttentionClosed(CallClosed {
            thread_id: "thr_1".to_owned(),
            attention_id: "attn_1".to_owned(),
            outcome: match answer {
                None => Outcome::Withdrawn,
                Some(_) => Outcome::Answered,
            },
            set_aside: answer.map(|decision| SetAside {
                title: "Push to main".to_owned(),
                decision,
            }),
        })
    };
    let aside = |attention_id| {
        End::AsideMade(AsideMade {
            thread_id: "thr_1".to_owned(),
            command_id: "cmd_1".to_owned(),
            attention_id,
        })
    };
    let whole = TurnEnd {
        compacting: true,
        error_class: text("rate_limit"),
        failure: text("Too many requests: “wait”, it said.\n"),
        stop_reason: text("max_tokens"),
        stopped_by: text("agent"),
        refused: text("It won’t."),
        ..ended("turn_1", "interrupted")
    };
    let start = TurnStart {
        thread_id: "thr_1".to_owned(),
        turn_id: "turn_1".to_owned(),
        by_person: Some(false),
        persons_word: Some(true),
    };
    let closed = ChangeClosed {
        thread_id: "thr_1".to_owned(),
        task_id: "task_1".to_owned(),
        link_id: "link_1".to_owned(),
    };
    vec![
        ("a turn’s end", turn("turn_1")),
        ("a turn’s end, with all it says", End::TurnEnded(whole)),
        ("a session’s end", session("sess_1", "superseded")),
        (
            "a session’s end, let go at rest",
            End::SessionEnded(SessionEnd {
                thread_id: "thr_1".to_owned(),
                session_id: "sess_1".to_owned(),
                state: "completed".to_owned(),
                reason: text("idle"),
                stopped_by: None,
            }),
        ),
        (
            "a session’s end, stopped by Althar as it stalled",
            End::SessionEnded(SessionEnd {
                thread_id: "thr_1".to_owned(),
                session_id: "sess_1".to_owned(),
                state: "completed".to_owned(),
                reason: text("stopped"),
                stopped_by: text("stall"),
            }),
        ),
        ("a call taken back", call(None)),
        ("a call set aside, allowed", call(Some(Decision::Allow))),
        ("a call set aside, declined", call(Some(Decision::Reject))),
        ("the person’s words", said("input_1")),
        ("a turn’s start", End::TurnStarted(start)),
        ("a pull request closed", End::ChangeClosed(closed)),
        ("an aside made a task", aside(None)),
        (
            "an aside made a task, its call answered",
            aside(text("attn_1")),
        ),
        (
            "what became of a lead’s draft",
            End::DraftTold(DraftTold {
                thread_id: "thr_1".to_owned(),
                about: DraftAbout::IssueChanges,
                draft_id: "ich_1".to_owned(),
                command_id: "cmd_1".to_owned(),
                words: "The person discarded “it”.".to_owned(),
            }),
        ),
    ]
}

fn vectors(kept: &str) -> Vec<Value> {
    serde_json::from_str(kept).unwrap()
}

#[tokio::test]
async fn keeps_each_end_as_the_typescript_does() {
    let folder = tempfile::tempdir().unwrap();
    let home = home(&folder.path().join("a.sqlite"), 1).await;
    let kept = vectors(include_str!("vectors/followUps.json"));
    let ends = ends();
    assert_eq!(kept.len(), ends.len());
    for ((name, end), vector) in ends.into_iter().zip(&kept) {
        assert_eq!(name, vector["name"]);
        drop(home.owe(end).await);
        let made: String = home
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT json_object('kind', kind, 'subjectType', subject_type, 'subjectId', subject_id,
                          'payload', payload, 'state', state, 'attempts', attempts) FROM work_items ORDER BY rowid DESC LIMIT 1",
                        [],
                        |row| row.get(0),
                    )
                    .unwrap()
            })
            .await;
        let made: Value = serde_json::from_str(&made).unwrap();
        assert_eq!(made, vector["output"], "{name}");
    }
    home.stop().await;
}

#[test]
fn reads_what_was_kept_where_the_typescript_does() {
    for vector in vectors(include_str!("vectors/followUpsRead.json")) {
        let kind = EndKind::of_str(vector["input"]["kind"].as_str().unwrap()).unwrap();
        let read = End::read(kind, vector["input"]["payload"].as_str().unwrap());
        let kept = read.ok().map(|end| end.kept().text());
        assert_eq!(
            kept.as_deref(),
            vector["output"].as_str(),
            "{}",
            vector["name"]
        );
    }
}

#[test]
fn takes_out_what_the_typescript_does() {
    for vector in vectors(include_str!("vectors/redact.json")) {
        let text = vector["input"].as_str().unwrap();
        assert_eq!(redact(text), vector["output"], "{}", vector["name"]);
    }
}

#[test]
fn names_every_reaction_the_typescript_has() {
    for vector in vectors(include_str!("vectors/followedBy.json")) {
        let kind = EndKind::of_str(vector["name"].as_str().unwrap()).unwrap();
        let mut names = kind.followed_by().to_vec();
        names.sort_unstable();
        assert_eq!(
            serde_json::json!(names),
            vector["output"],
            "{}",
            vector["name"]
        );
    }
}
