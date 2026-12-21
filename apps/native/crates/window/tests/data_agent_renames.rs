//! The title an agent last gave a task, as the feed tells it, and who clears it (`data/agentRenames.test.tsx`).

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::Reads;
use althar_client::reads::feed::Renamed;
use althar_client::reads::{Feed, Heard, Touching};
use althar_client::testing::FakeCalls;
use althar_store::testing::TestRuntime;
use althar_window::data::agent_renames::AgentRenames;

#[test]
fn is_the_title_an_agent_gave_that_task_and_no_other_tasks() {
    let renames = AgentRenames::new();
    renames.heard("task_a", "Repair sessions", true);
    assert_eq!(
        renames.of(Some("task_a")).as_deref(),
        Some("Repair sessions")
    );
    assert_eq!(renames.of(Some("task_b")), None);
}

#[test]
fn is_cleared_by_a_persons_rename_in_this_window_or_another() {
    let renames = AgentRenames::new();
    let told = Rc::new(Cell::new(0));
    let into = told.clone();
    renames.listen(move || into.set(into.get() + 1));
    renames.heard("task_c", "By agent", true);
    renames.heard("task_c", "By person", false);
    assert_eq!(renames.of(Some("task_c")), None);
    assert_eq!(told.get(), 2);
    // Nothing changed: nobody is told.
    renames.heard("task_c", "By person", false);
    assert_eq!(told.get(), 2);
}

#[test]
fn knows_nothing_of_a_task_not_given() {
    assert_eq!(AgentRenames::new().of(None), None);
}

#[test]
fn hears_the_renames_the_feed_says() {
    let rt = TestRuntime::new();
    let reads = Reads::new(FakeCalls::new().calls(), rt.runtime());
    let feed = Feed::new(&reads, &rt.runtime());
    let renames = AgentRenames::new();
    renames.follow(&feed);
    let said = |to: &str, by_agent: bool| Heard::Changed {
        touching: Touching::new("task", "t1", Some("th1"), Some("p1")),
        renamed: Some(Renamed {
            to: to.to_owned(),
            by_agent,
        }),
    };
    feed.heard(&said("Fix login", true));
    assert_eq!(
        renames.all().get("t1").map(String::as_str),
        Some("Fix login")
    );
    feed.heard(&said("Mine", false));
    assert!(renames.all().is_empty());
}
