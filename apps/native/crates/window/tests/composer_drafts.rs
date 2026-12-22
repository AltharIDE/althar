//! The renderer's `tests/renderer/shared/composer/drafts.test.tsx`: what the person writes in a composer stays with its
//! thread: they go to the home or another tab, come back, and it is there, its images too. Sending clears it.
//!
//! The renderer's tests drive the project's and the task's screens; those are the screens' own tests here, and what they
//! show of a draft is asserted on the draft. The dictation cases belong to the dictation area.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::composer::attachments::Waiting;
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::state::Saved;
use serde_json::{Value, json};

fn drafts_on(runtime: &TestRuntime, saved: &Saved) -> Drafts {
    let (scope, _) = Scope::counted(runtime.runtime());
    Drafts::new(saved, &scope)
}

fn kept(saved: &Saved) -> BTreeMap<String, String> {
    saved
        .get_json::<BTreeMap<String, String>>("althar.drafts")
        .unwrap_or_default()
}

fn image(id: &str) -> Waiting {
    Waiting {
        id: id.to_owned(),
        name: "shot.png".to_owned(),
        ready: None,
    }
}

#[test]
fn a_draft_is_there_again_after_going_elsewhere_and_coming_back() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    drafts.set_text(&draft_key::coordinator("p1"), |_| {
        "Why is checkout slow".into()
    });
    // To the home, and back: the same drafts are there.
    assert_eq!(
        drafts.text(&draft_key::coordinator("p1")),
        "Why is checkout slow"
    );
}

#[test]
fn a_draft_keeps_its_images_while_the_person_is_away() {
    let runtime = TestRuntime::new();
    let drafts = drafts_on(&runtime, &Saved::in_memory());
    let key = draft_key::task("th1");
    drafts.set_images(&key, |_| vec![image("image-1")]);
    drafts.set_text(&key, |_| "Look at this".into());
    let back = drafts.draft_of(&key);
    assert_eq!(back.text, "Look at this");
    assert_eq!(
        back.images
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["shot.png"]
    );
}

#[test]
fn a_draft_is_cleared_once_it_is_sent_and_stays_cleared() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::task("th1");
    drafts.set_images(&key, |_| vec![image("image-1")]);
    drafts.set_text(&key, |_| "Look at this".into());
    drafts.write();
    assert_eq!(
        kept(&saved).get(&key).map(String::as_str),
        Some("Look at this")
    );
    drafts.sent(&key);
    drafts.set_images(&key, |_| Vec::new());
    assert_eq!(drafts.draft_of(&key), Default::default());
    drafts.write();
    assert_eq!(saved.get("althar.drafts"), None);
}

#[test]
fn a_draft_outlives_a_restart_its_words_if_not_its_images() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::coordinator("p1");
    drafts.set_text(&key, |_| "Before you go".into());
    drafts.set_images(&key, |_| vec![image("image-1")]);
    // The window goes, writing what it held; a new one has nothing held but what storage kept.
    drafts.write();
    let after = drafts_on(&runtime, &saved);
    let back = after.draft_of(&key);
    assert_eq!(back.text, "Before you go");
    assert!(back.images.is_empty());
}

#[test]
fn a_draft_is_each_threads_own_the_coordinators_and_each_tasks_never_mix() {
    let runtime = TestRuntime::new();
    let drafts = drafts_on(&runtime, &Saved::in_memory());
    drafts.set_text(&draft_key::coordinator("p1"), |_| {
        "For the coordinator".into()
    });
    assert_eq!(drafts.text(&draft_key::task("th1")), "");
    drafts.set_text(&draft_key::task("th1"), |_| "For the first task".into());
    assert_eq!(drafts.text(&draft_key::task("th2")), "");
    drafts.set_text(&draft_key::task("th2"), |_| "For the second".into());
    assert_eq!(drafts.text(&draft_key::task("th1")), "For the first task");
    assert_eq!(
        drafts.text(&draft_key::coordinator("p1")),
        "For the coordinator"
    );
}

#[test]
fn a_draft_keeps_what_was_dictated_through_a_restart_and_forgets_it_with_its_words() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::task("th1");
    drafts.set_text(&key, |_| "Read this".into());
    drafts.set_dictated(&key, true);
    assert_eq!(
        saved.get("althar.drafts.dictated").as_deref(),
        Some(r#"["thread:th1"]"#)
    );
    drafts.write();
    assert!(drafts_on(&runtime, &saved).draft_of(&key).dictated);
    // No words, nothing dictated.
    drafts.set_text(&key, |_| String::new());
    assert!(!drafts.draft_of(&key).dictated);
    assert_eq!(saved.get("althar.drafts.dictated"), None);
}

#[test]
fn a_drafts_words_are_written_behind_the_person_typing_once_they_pause_not_on_each_key() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let writes = Rc::new(Cell::new(0));
    let counted = writes.clone();
    saved.listen(move |key| {
        if key == "althar.drafts" {
            counted.set(counted.get() + 1);
        }
    });
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::task("th1");
    for typed in ["B", "Be", "Bef", "Befo", "Befor", "Before"] {
        drafts.set_text(&key, |_| typed.into());
    }
    // The window has them at once.
    assert_eq!(drafts.text(&key), "Before");
    assert_eq!(writes.get(), 0);
    runtime.adjust(300);
    assert_eq!(kept(&saved), BTreeMap::from([(key, "Before".to_owned())]));
    assert_eq!(writes.get(), 1);
}

#[test]
fn a_drafts_words_are_written_a_little_later_while_the_person_goes_on() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::task("th1");
    // Keys 200 ms apart never pause for 300, yet what is typed is written within two seconds of the first.
    for step in 0..12 {
        drafts.set_text(&key, |_| format!("word {step}"));
        runtime.adjust(200);
    }
    assert!(kept(&saved).contains_key(&key));
}

#[test]
fn a_drafts_words_are_written_over_what_another_window_kept_for_other_threads_and_gone_once_the_draft_is()
 {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::task("th1");
    drafts.set_text(&key, |_| "Mine".into());
    saved.set(
        "althar.drafts",
        json!({ "thread:other": "Theirs" }).to_string(),
    );
    runtime.adjust(300);
    assert_eq!(
        kept(&saved),
        BTreeMap::from([
            ("thread:other".to_owned(), "Theirs".to_owned()),
            (key.clone(), "Mine".to_owned()),
        ])
    );
    drafts.set_text(&key, |_| String::new());
    runtime.adjust(300);
    assert_eq!(
        kept(&saved),
        BTreeMap::from([("thread:other".to_owned(), "Theirs".to_owned())])
    );
}

#[test]
fn a_drafts_words_are_written_at_once_as_the_window_goes() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let drafts = drafts_on(&runtime, &saved);
    let key = draft_key::coordinator("p1");
    drafts.set_text(&key, |_| "Before you go".into());
    assert_eq!(saved.get("althar.drafts"), None);
    drafts.write();
    assert_eq!(
        kept(&saved),
        BTreeMap::from([(key, "Before you go".to_owned())])
    );
}

#[test]
fn a_draft_kept_by_the_renderer_reads_back_as_it_wrote_it() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    // What Electron's profile held: words by key, a non-string and an empty one ignored, and the dictated list.
    saved.set(
        "althar.drafts",
        r#"{"thread:th9":"From Electron","thread:odd":3,"thread:empty":""}"#,
    );
    saved.set("althar.drafts.dictated", r#"["thread:th9", 4]"#);
    let drafts = drafts_on(&runtime, &saved);
    let back = drafts.draft_of("thread:th9");
    assert_eq!((back.text.as_str(), back.dictated), ("From Electron", true));
    assert_eq!(drafts.text("thread:odd"), "");
    assert_eq!(drafts.text("thread:empty"), "");
    // A change to another thread is written over, keeping the rest.
    drafts.set_text("thread:new", |_| "New".into());
    drafts.write();
    let all: Value = serde_json::from_str(&saved.get("althar.drafts").unwrap_or_default())
        .unwrap_or(Value::Null);
    assert_eq!(all["thread:th9"], "From Electron");
    assert_eq!(all["thread:new"], "New");
}

#[test]
fn a_draft_names_its_images_by_ids_that_are_never_the_same_twice() {
    let runtime = TestRuntime::new();
    let drafts = drafts_on(&runtime, &Saved::in_memory());
    let (first, second) = (drafts.next_image_id(), drafts.next_image_id());
    assert_ne!(first, second);
}

#[test]
fn a_drafts_composer_takes_the_focus_once_asked_with_its_caret_where_it_is_asked() {
    let runtime = TestRuntime::new();
    let drafts = drafts_on(&runtime, &Saved::in_memory());
    let key = draft_key::task("th1");
    assert_eq!(drafts.take_focus(&key), None);
    drafts.focus_draft(&key, Some(7));
    assert!(drafts.wants_focus(&key));
    assert_eq!(drafts.take_focus(&key), Some(Some(7)));
    // Asked once, taken once.
    assert_eq!(drafts.take_focus(&key), None);
    drafts.focus_draft(&key, None);
    assert_eq!(drafts.take_focus(&key), Some(None));
}

#[test]
fn one_store_serves_every_screen_and_outlives_the_one_that_wrote() {
    let runtime = TestRuntime::new();
    let saved = Saved::in_memory();
    let (scope, _) = Scope::counted(runtime.runtime());
    let key = draft_key::coordinator("p1");
    let open = Drafts::of(&saved, &scope);
    let heard = Rc::new(Cell::new(0));
    let hears = heard.clone();
    let _listening = open.subscribe(&key, move || hears.set(hears.get() + 1));
    // A link's words, or a message refused after its screen went: written through another hold on it, let go at once.
    Drafts::of(&saved, &scope).set_text(&key, |_| "Look at this".into());
    assert_eq!(heard.get(), 1);
    assert_eq!(open.text(&key), "Look at this");
    // What is left to write is written as the app quits.
    assert_eq!(kept(&saved).get(&key), None);
    Drafts::of(&saved, &scope).write();
    assert_eq!(kept(&saved)[&key], "Look at this");
}
