//! Links that draft a task in a project, as the window follows them.

use althar_store::testing::TestRuntime;
use althar_window::features::tabs::link_drafts::{Drafted, Links, Refusal, Unread, draft_in};
use althar_window::model::Scope;
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::state::Saved;

fn drafts() -> (Drafts, TestRuntime) {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    (Drafts::new(&Saved::in_memory(), &scope), runtime)
}

#[test]
fn drafts_the_task_under_what_the_composer_holds_and_once_where_the_link_comes_again() {
    let (drafts, _runtime) = drafts();
    let key = draft_key::coordinator("prj_1");
    drafts.set_text(&key, |_| "What I was writing".to_owned());
    draft_in(&drafts, "prj_1", "Fix the login page");
    assert_eq!(
        drafts.text(&key),
        "What I was writing\n\nFix the login page"
    );
    draft_in(&drafts, "prj_1", "Fix the login page");
    assert_eq!(
        drafts.text(&key),
        "What I was writing\n\nFix the login page"
    );
    assert!(drafts.wants_focus(&key));
}

#[test]
fn drafts_into_an_empty_composer_as_it_is_and_nothing_for_a_link_with_no_words() {
    let (drafts, _runtime) = drafts();
    let key = draft_key::coordinator("prj_1");
    draft_in(&drafts, "prj_1", "Fix the login page");
    assert_eq!(drafts.text(&key), "Fix the login page");
    draft_in(&drafts, "prj_2", "");
    assert_eq!(drafts.text(&draft_key::coordinator("prj_2")), "");
}

fn link(project: &str) -> Drafted {
    Drafted {
        project: project.into(),
        text: "Fix it".into(),
    }
}

fn said(links: &Links) -> Option<Refusal> {
    links.shown().map(|shown| shown.refusal.clone())
}

#[test]
fn follows_a_link_to_one_project_and_says_why_it_cant_another() {
    let mut links = Links::default();
    let one = links.follow(link("acme/kestrel"));
    assert_eq!(
        links.found(one, Ok(vec!["prj_1".into()])).as_deref(),
        Some("prj_1")
    );
    assert_eq!(said(&links), None);
    let none = links.follow(link("acme/other"));
    assert_eq!(links.found(none, Ok(vec![])), None);
    assert_eq!(said(&links), Some(Refusal::Unknown));
    let ids = vec!["prj_2".to_owned(), "prj_1".to_owned()];
    let several = links.follow(link("acme/both"));
    assert_eq!(links.found(several, Ok(ids.clone())), None);
    assert_eq!(said(&links), Some(Refusal::Several(ids)));
    assert_eq!(links.picked(), Some(link("acme/both")));
    links.refused(Unread::Command);
    assert_eq!(said(&links), Some(Refusal::Unread(Unread::Command)));
}

#[test]
fn says_nothing_of_a_link_closed_or_followed_by_another() {
    let mut links = Links::default();
    let (early, late) = (links.follow(link("a")), links.follow(link("b")));
    links.found(early, Ok(vec![]));
    assert_eq!(
        said(&links),
        None,
        "an earlier link's refusal comes too late"
    );
    links.found(late, Err("Offline".into()));
    let again = links.try_again().expect("it failed");
    assert!(matches!(
        said(&links),
        Some(Refusal::Failed { looking: true, .. })
    ));
    links.close();
    assert_eq!(links.found(again, Ok(vec!["prj_1".into()])), None);
    assert_eq!(said(&links), None);
}
