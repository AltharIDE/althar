//! Merge when checks pass, and the window's own record of a press: waiting from the press, Don't merge at once, and why
//! one came back (`data/whenGreen.test.tsx`, the record's part; the Change card's own is the task screen's).

use std::cell::Cell;
use std::rc::Rc;

use althar_client::Failed;
use althar_client::testing::FakeCalls;
use althar_contract::{ApiError, ChangeSummary};
use althar_store::testing::TestRuntime;
use althar_window::data::when_green::WhenGreen;
use serde_json::{Value, json};

const URL: &str = "https://github.com/kestrel/api/pull/12";

/// A pull request as a read gives it, with what its read says of the merge line.
fn pr(state: &str, when_green: Value) -> ChangeSummary {
    let mut change = json!({
        "additions": null, "changedFiles": null, "checks": null, "conflicts": null, "deletions": null,
        "diverged": null, "draft": false, "head": "head-12", "listening": false, "localHead": null,
        "noun": "pull request", "number": 12, "prefix": "#", "product": "github", "screenshots": null,
        "short": "api#12", "slug": "api", "repository": "kestrel/api", "state": state, "title": "Fix it", "unpushed": 0, "url": URL,
    });
    if !when_green.is_null() {
        change["whenGreen"] = when_green;
    }
    serde_json::from_value(change).expect("a pull request")
}

fn open(when_green: Value) -> ChangeSummary {
    pr("open", when_green)
}

struct Bed {
    rt: TestRuntime,
    fake: FakeCalls,
    green: WhenGreen,
    told: Rc<Cell<usize>>,
}

fn bed() -> Bed {
    let rt = TestRuntime::new();
    let fake = FakeCalls::new();
    fake.accept("MergeWhenGreen");
    fake.accept("LeaveMergeLine");
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    let green = WhenGreen::new(fake.calls(), rt.runtime(), move || into.set(into.get() + 1));
    Bed {
        rt,
        fake,
        green,
        told,
    }
}

impl Bed {
    fn press(&self) {
        self.green.press("t1", URL, "head-12");
        self.rt.run();
    }

    fn leave(&self, read: &ChangeSummary) {
        self.green.leave("t1", URL, std::slice::from_ref(read));
        self.rt.run();
    }

    fn last_press(&self) -> String {
        let made = self.fake.made_of("MergeWhenGreen");
        made.last().expect("a press")["press"]
            .as_str()
            .expect("an id")
            .to_owned()
    }
}

#[test]
fn waits_from_the_press_and_lets_older_reads_not_take_it_back_a_read_of_this_very_press_says_why_it_came_back()
 {
    let bed = bed();
    let read = open(Value::Null);
    assert!(!bed.green.waiting(Some(&read)));
    bed.press();
    assert!(bed.green.waiting(Some(&read)));
    let sent = bed.fake.made_of("MergeWhenGreen");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["taskId"], "t1");
    assert_eq!(sent[0]["url"], URL);
    assert_eq!(sent[0]["head"], "head-12");
    // A read of before the press, sent back then: not this press's answer.
    let before = open(json!({"state": "sent_back", "reason": "Not merged: its checks failed."}));
    assert!(bed.green.waiting(Some(&before)));
    assert_eq!(bed.green.back(Some(&before)), None);
    // This press's own answer, sent back at once: said, not held as waiting.
    let answered = open(json!({
        "state": "sent_back",
        "reason": "Not merged: new commits were pushed after you pressed.",
        "press": bed.last_press(),
    }));
    assert!(!bed.green.waiting(Some(&answered)));
    assert_eq!(
        bed.green.back(Some(&answered)).as_deref(),
        Some("Not merged: new commits were pushed after you pressed.")
    );
    // Merged: nothing of it any more.
    let merged = pr("merged", Value::Null);
    assert!(!bed.green.waiting(Some(&merged)));
    assert_eq!(bed.green.back(Some(&merged)), None);
}

#[test]
fn dont_merge_stops_waiting_at_once_and_a_press_the_runtime_refused_says_why() {
    let bed = bed();
    bed.fake.answer("MergeWhenGreen", |_| {
        Err(Failed::of(ApiError::new(
            "RequestFailed",
            "That pull request isn’t this task’s.",
        )))
    });
    let waiting = open(json!({"state": "waiting", "head": "head-12"}));
    assert!(bed.green.waiting(Some(&waiting)));
    bed.leave(&waiting);
    assert!(!bed.green.waiting(Some(&waiting)));
    assert_eq!(bed.fake.made_of("LeaveMergeLine").len(), 1);
    // The read still says waiting, from before Don't merge: not taken back by it.
    assert!(!bed.green.waiting(Some(&waiting)));
    assert!(!bed.green.waiting(Some(&open(Value::Null))));
    bed.press();
    // Refused: said, whatever the words the runtime gives.
    let nothing = open(Value::Null);
    assert!(bed.green.back(Some(&nothing)).is_some());
    assert!(!bed.green.waiting(Some(&nothing)));
}

#[test]
fn dont_merge_names_the_merge_it_calls_off_and_one_waiting_in_another_too_is_said_to_wait_as_soon_as_a_read_says_so()
 {
    let bed = bed();
    let own = open(json!({"state": "waiting", "head": "head-12", "errand": "its own"}));
    bed.leave(&own);
    let left = bed.fake.made_of("LeaveMergeLine");
    assert_eq!(left[0]["errand"], "its own");
    // A read of before the press: not taken back by it.
    assert!(!bed.green.waiting(Some(&own)));
    // The other goes on, with a Don't merge of its own.
    let other = open(json!({"state": "waiting", "head": "head-12", "errand": "the whole task’s"}));
    assert!(bed.green.waiting(Some(&other)));
    bed.leave(&other);
    assert!(!bed.green.waiting(Some(&other)));
    let left = bed.fake.made_of("LeaveMergeLine");
    assert_eq!(left.last().unwrap()["errand"], "the whole task’s");
}

#[test]
fn shows_nothing_for_a_pull_request_that_isnt_open() {
    let bed = bed();
    let closed = pr("closed", json!({"state": "waiting"}));
    assert!(!bed.green.waiting(Some(&closed)));
    assert!(!bed.green.waiting(None));
    assert_eq!(bed.green.back(None), None);
}

#[test]
fn lets_a_press_go_once_a_while_has_passed_without_a_read_saying_so_and_tells_when() {
    let bed = bed();
    let read = open(Value::Null);
    bed.press();
    assert!(bed.green.waiting(Some(&read)));
    let told = bed.told.get();
    bed.rt.adjust(althar_window::data::when_green::HOLDS_FOR);
    assert!(
        bed.told.get() > told,
        "told again as it stops holding its place"
    );
    assert!(!bed.green.waiting(Some(&read)));
}
