//! Issues filed on a tracker, one at a time on an account and as its limits let them (packages/runtime/tests/connections/
//! issues/issuePace.test.ts, told here as there).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::Product;
use althar_kit::clock::{Clock as _, SteppedClock, iso_of_millis};
use althar_rt_workflow::drafts::pace::{Filing, IssuePace, PACE};
use althar_rt_workflow::failed::Failed;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

type Log = Arc<Mutex<Vec<String>>>;

/// A filing that writes down what it does, as at what time, and answers each ask with the next of `answers`.
struct Asks {
    name: &'static str,
    log: Log,
    clock: SteppedClock,
    answers: Mutex<VecDeque<ConnectorFailed>>,
    /// Answered only once this is told, where there is one.
    until: Option<Arc<Notify>>,
    goes_on: bool,
}

impl Filing for Asks {
    type Filed = &'static str;

    async fn waiting(&self, until: i64) -> Result<(), Failed> {
        let left = (until - self.clock.now_millis()) / 1000;
        self.says(format!("{} waits {left}s", self.name));
        Ok(())
    }

    async fn start(&self) -> Result<bool, Failed> {
        let at = self.clock.now_millis() / 1000;
        self.says(format!("{} asks at {at}s", self.name));
        Ok(self.goes_on)
    }

    async fn attempt(&self) -> Result<Self::Filed, Failed> {
        if let Some(until) = &self.until {
            until.notified().await;
        }
        let answer = self.answers.lock().unwrap().pop_front();
        answer.map_or(Ok(self.name), |refused| Err(refused.into()))
    }
}

impl Asks {
    fn says(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }
}

/// An account's pace on a clock that stands still, and what its filings did.
struct Stage {
    clock: SteppedClock,
    pace: Arc<IssuePace>,
    log: Log,
}

fn refused(reason: Reason, retry_at: Option<i64>) -> ConnectorFailed {
    let mut failed = ConnectorFailed::new(Product::Linear, reason, "Slow down");
    failed.retry_at = retry_at.map(iso_of_millis);
    failed
}

fn limited(retry_at: Option<i64>) -> ConnectorFailed {
    refused(Reason::RateLimited, retry_at)
}

impl Stage {
    fn new() -> Self {
        let clock = SteppedClock::new();
        Self {
            pace: Arc::new(IssuePace::new(clock.shared(), PACE)),
            clock,
            log: Log::default(),
        }
    }

    fn filing(&self, name: &'static str, answers: Vec<ConnectorFailed>) -> Asks {
        Asks {
            name,
            log: self.log.clone(),
            clock: self.clock.clone(),
            answers: Mutex::new(answers.into()),
            until: None,
            goes_on: true,
        }
    }

    /// A filing begun, and as far as it goes before the clock moves.
    async fn begins(
        &self,
        account: &'static str,
        filing: Asks,
    ) -> JoinHandle<Result<Option<&'static str>, Failed>> {
        let pace = self.pace.clone();
        #[expect(
            clippy::disallowed_methods,
            reason = "filings at once, each on its own"
        )]
        let begun = tokio::spawn(async move { pace.run(account, &filing).await });
        self.clock.advance(Duration::ZERO).await;
        begun
    }

    async fn seconds(&self, seconds: u64) {
        self.clock.advance(Duration::from_secs(seconds)).await;
    }

    #[track_caller]
    fn did(&self, lines: &[&str]) {
        assert_eq!(*self.log.lock().unwrap(), lines);
    }
}

async fn filed(begun: JoinHandle<Result<Option<&'static str>, Failed>>) -> Option<&'static str> {
    begun.await.unwrap().unwrap()
}

async fn failed(begun: JoinHandle<Result<Option<&'static str>, Failed>>) -> ConnectorFailed {
    match begun.await.unwrap() {
        Err(Failed::Host(failed)) => failed,
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn they_go_one_at_a_time_on_an_account_a_second_apart_while_another_account_files_at_once() {
    let on = Stage::new();
    let release = Arc::new(Notify::new());
    let held = Asks {
        until: Some(release.clone()),
        ..on.filing("first", vec![])
    };
    let first = on.begins("linear:alice", held).await;
    let second = on.begins("linear:alice", on.filing("second", vec![])).await;
    let other = on.begins("github:bob", on.filing("other", vec![])).await;
    // The first is still being asked: the second waits for it, the other account's goes.
    assert_eq!(filed(other).await, Some("other"));
    on.did(&["first asks at 0s", "other asks at 0s"]);
    on.seconds(2).await;
    release.notify_one();
    assert_eq!(filed(first).await, Some("first"));
    on.seconds(0).await;
    // Answered at 2s, the next on its account is asked a second later.
    on.did(&["first asks at 0s", "other asks at 0s"]);
    on.seconds(1).await;
    assert_eq!(filed(second).await, Some("second"));
    on.did(&["first asks at 0s", "other asks at 0s", "second asks at 3s"]);
}

#[tokio::test]
async fn a_reset_a_tracker_says_is_waited_for_and_holds_the_accounts_next_filing_until_then() {
    let on = Stage::new();
    let first = on.filing("first", vec![limited(Some(20_000))]);
    let first = on.begins("linear:alice", first).await;
    let second = on.begins("linear:alice", on.filing("second", vec![])).await;
    on.seconds(19).await;
    on.did(&["first asks at 0s", "first waits 20s"]);
    on.seconds(1).await;
    assert_eq!(filed(first).await, Some("first"));
    on.seconds(1).await;
    assert_eq!(filed(second).await, Some("second"));
    on.did(&[
        "first asks at 0s",
        "first waits 20s",
        "first asks at 20s",
        "second asks at 21s",
    ]);
}

#[tokio::test]
async fn where_the_tracker_says_no_time_each_wait_doubles_and_the_last_says_when_to_try_again() {
    let on = Stage::new();
    let refusals = vec![limited(None), limited(None), limited(None)];
    let card = on.begins("trello:carol", on.filing("card", refusals)).await;
    on.seconds(5).await;
    on.seconds(10).await;
    let last = failed(card).await;
    on.did(&[
        "card asks at 0s",
        "card waits 5s",
        "card asks at 5s",
        "card waits 10s",
        "card asks at 15s",
    ]);
    assert_eq!(last.reason, Reason::RateLimited);
    assert_eq!(last.retry_at, Some(iso_of_millis(35_000)));
}

#[tokio::test]
async fn a_reset_further_off_than_a_wait_is_said_and_nothing_more_asked_of_the_account_until_it() {
    const HOUR: i64 = 60 * 60 * 1000;
    let on = Stage::new();
    let first = on.filing("first", vec![limited(Some(HOUR))]);
    failed(on.begins("linear:alice", first).await).await;
    // Refused for an hour: the next filing on the account is refused with the same, without asking the tracker.
    on.seconds(10 * 60).await;
    let second = on.begins("linear:alice", on.filing("second", vec![])).await;
    assert_eq!(failed(second).await.retry_at, Some(iso_of_millis(HOUR)));
    on.did(&["first asks at 0s"]);
    // Another account is not held by it.
    let other = on.begins("linear:dana", on.filing("other", vec![])).await;
    assert_eq!(filed(other).await, Some("other"));
    // Once it reopens, the account files again.
    on.seconds(50 * 60).await;
    let third = on.begins("linear:alice", on.filing("third", vec![])).await;
    assert_eq!(filed(third).await, Some("third"));
}

#[tokio::test]
async fn any_other_failure_is_never_asked_again_a_refusal_or_an_answer_lost() {
    for reason in [
        Reason::Rejected,
        Reason::Unreachable,
        Reason::InvalidResponse,
    ] {
        let on = Stage::new();
        let one = on.filing("one", vec![refused(reason, None)]);
        assert_eq!(
            failed(on.begins("linear:alice", one).await).await.reason,
            reason
        );
        on.seconds(60).await;
        on.did(&["one asks at 0s"]);
    }
}

#[tokio::test]
async fn one_told_not_to_go_on_asks_nothing_as_a_draft_discarded_while_it_waited() {
    let on = Stage::new();
    let gone = Asks {
        goes_on: false,
        ..on.filing("gone", vec![refused(Reason::Rejected, None)])
    };
    assert_eq!(filed(on.begins("linear:alice", gone).await).await, None);
}

#[tokio::test]
async fn one_stopped_while_it_waits_lets_the_next_on_its_account_go_once_the_tracker_does() {
    let on = Stage::new();
    let first = on.filing("first", vec![limited(Some(30_000))]);
    let first = on.begins("linear:alice", first).await;
    let queued = on.begins("linear:alice", on.filing("queued", vec![])).await;
    first.abort();
    queued.abort();
    // The reset the tracker said still holds the account; the next asks once it is past.
    let next = on.begins("linear:alice", on.filing("next", vec![])).await;
    on.seconds(30).await;
    assert_eq!(filed(next).await, Some("next"));
    on.did(&[
        "first asks at 0s",
        "first waits 30s",
        "next waits 30s",
        "next asks at 30s",
    ]);
}
