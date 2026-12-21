//! The renderer's `tests/renderer/shared/composer/openCoordinator.test.tsx`: words said to a project's coordinator from
//! elsewhere (the workspace's ask, a chat made a task): taken by its view, which says whether the coordinator took them,
//! or given back unsaid where no view of the project could take them, and then never said later.
//!
//! A screen's effects are its hearing (`Coordinators::shown_screen`, held while it is shown and let go as it is hidden or
//! left) and its claim (`Coordinators::claim`, made as its conversation is read).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::composer::open_coordinator::{Coordinators, Said, UNSHOWN};
use futures_lite::future::FutureExt;

/// What a project's screen did with the words it was given.
type Heard = Rc<RefCell<Vec<Option<String>>>>;

fn coordinators() -> (TestRuntime, Coordinators) {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    (runtime, Coordinators::new(&scope))
}

/// The screen's claim as its conversation is read: it takes the words, which the coordinator takes or not.
fn read(coordinators: &Coordinators, project: &str, heard: &Heard, takes: bool) {
    let heard = heard.clone();
    coordinators.claim(Some(project), move |words| {
        heard.borrow_mut().push(words);
        Some(async move { takes }.boxed_local())
    });
}

/// The answer to words said, as it comes.
fn answered(
    runtime: &TestRuntime,
    said: impl std::future::Future<Output = Said> + 'static,
) -> Rc<Cell<Option<Said>>> {
    let answer = Rc::new(Cell::new(None));
    let kept = answer.clone();
    let (scope, _) = Scope::counted(runtime.runtime());
    scope.detach(async move { kept.set(Some(said.await)) });
    runtime.run();
    answer
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_taken_by_its_projects_view_once_its_conversation_is_read_and_answered_whether_the_coordinator_took_them()
 {
    let (runtime, coordinators) = coordinators();
    let heard = Heard::default();
    let _shown = coordinators.shown_screen("p1", false);
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    assert!(heard.borrow().is_empty());
    read(&coordinators, "p1", &heard, true);
    runtime.run();
    assert_eq!(said.get(), Some(Said::Taken));
    assert_eq!(*heard.borrow(), [Some("Make it a task.".to_owned())]);
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_answered_refused_where_the_coordinator_didnt_take_them()
 {
    let (runtime, coordinators) = coordinators();
    let _shown = coordinators.shown_screen("p1", false);
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    read(&coordinators, "p1", &Heard::default(), false);
    runtime.run();
    assert_eq!(said.get(), Some(Said::Refused));
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_given_back_where_the_projects_screen_is_left_before_its_conversation_is_read_and_never_said_when_it_is_shown_again()
 {
    let (runtime, coordinators) = coordinators();
    let heard = Heard::default();
    let shown = coordinators.shown_screen("p1", false);
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    drop(shown);
    runtime.run();
    assert_eq!(said.get(), Some(Said::Unclaimed));
    let _again = coordinators.shown_screen("p1", false);
    read(&coordinators, "p1", &heard, true);
    runtime.run();
    assert!(heard.borrow().is_empty());
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_given_back_where_the_projects_kept_screen_is_hidden_the_person_gone_elsewhere_before_it_took_them()
 {
    let (runtime, coordinators) = coordinators();
    let heard = Heard::default();
    // A kept screen hidden is one whose hearing is let go.
    let visible = coordinators.shown_screen("p1", false);
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    drop(visible);
    runtime.run();
    assert_eq!(said.get(), Some(Said::Unclaimed));
    let _visible = coordinators.shown_screen("p1", false);
    read(&coordinators, "p1", &heard, true);
    runtime.run();
    assert!(heard.borrow().is_empty());
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_still_wait_where_the_projects_screen_shows_again_at_once_as_its_effects_run_again()
 {
    let (runtime, coordinators) = coordinators();
    let heard = Heard::default();
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    // Its effects run twice as it is shown: left and shown again in the same moment.
    let first = coordinators.shown_screen("p1", false);
    drop(first);
    let _second = coordinators.shown_screen("p1", false);
    runtime.run();
    read(&coordinators, "p1", &heard, true);
    runtime.run();
    assert_eq!(said.get(), Some(Said::Taken));
    assert_eq!(*heard.borrow(), [Some("Make it a task.".to_owned())]);
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_given_back_where_the_projects_conversation_couldnt_be_read()
 {
    let (runtime, coordinators) = coordinators();
    let _shown = coordinators.shown_screen("p1", false);
    let said = answered(
        &runtime,
        coordinators.say_to_coordinator("p1", "Make it a task."),
    );
    assert!(coordinators.shown_screen("p1", true).is_none());
    runtime.run();
    assert_eq!(said.get(), Some(Said::Unclaimed));
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_wait_for_a_screen_of_their_project_to_be_shown_and_are_given_back_where_none_is_in_time()
 {
    let (runtime, coordinators) = coordinators();
    let heard = Heard::default();
    let first = answered(&runtime, coordinators.say_to_coordinator("later", "First."));
    runtime.adjust(UNSHOWN - 1);
    assert_eq!(first.get(), None);
    runtime.adjust(1);
    assert_eq!(first.get(), Some(Said::Unclaimed));
    // Shown in time, they wait for its conversation however long it takes to read.
    let _shown = coordinators.shown_screen("later2", false);
    let second = answered(
        &runtime,
        coordinators.say_to_coordinator("later2", "Second."),
    );
    runtime.adjust(UNSHOWN * 2);
    read(&coordinators, "later2", &heard, true);
    runtime.run();
    assert_eq!(second.get(), Some(Said::Taken));
    assert_eq!(*heard.borrow(), [Some("Second.".to_owned())]);
}

#[test]
fn words_said_to_a_coordinator_from_elsewhere_are_given_back_unsaid_where_others_are_said_before_a_view_took_them()
 {
    let (runtime, coordinators) = coordinators();
    let first = answered(&runtime, coordinators.say_to_coordinator("p1", "First."));
    let second = answered(&runtime, coordinators.say_to_coordinator("p1", "Second."));
    let heard = Heard::default();
    let _shown = coordinators.shown_screen("p1", false);
    read(&coordinators, "p1", &heard, true);
    runtime.run();
    assert_eq!(first.get(), Some(Said::Unclaimed));
    assert_eq!(second.get(), Some(Said::Taken));
    assert_eq!(*heard.borrow(), [Some("Second.".to_owned())]);
}

#[test]
fn a_coordinator_asked_for_with_no_words_is_taken_once_and_answers_nobody() {
    let (_runtime, coordinators) = coordinators();
    coordinators.open_coordinator("p1");
    assert_eq!(coordinators.wanted(), Some(("p1".to_owned(), None)));
    let heard = Heard::default();
    read(&coordinators, "p2", &heard, true);
    assert!(heard.borrow().is_empty());
    read(&coordinators, "p1", &heard, true);
    assert_eq!(*heard.borrow(), [None]);
    assert_eq!(coordinators.wanted(), None);
}
