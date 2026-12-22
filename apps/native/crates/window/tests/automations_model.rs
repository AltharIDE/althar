//! A project's automations as its room and an automation's page change them, and an automation's card in the
//! coordinator's thread (`automations.test.tsx`, the parts of it that are the models').

mod support;

use std::rc::Rc;

use althar_client::Failed;
use althar_client::reads::keys;
use althar_contract::{
    ApiError, AutomationSnapshot, AutomationState, AutomationsSnapshot, ErrorCode,
    ErrorCodeRulesChanged, HeardAutomationCard, HeardAutomationDefinition,
};
use althar_window::features::automations::model::{
    AutomationModel, AutomationsModel, NewAutomationModel, ReviewOptions, review_options,
    review_work,
};
use althar_window::features::automations::thread::{AutomationInThread, Stage};
use althar_window::features::automations::words::{starters, weekly_of};
use serde_json::{Value, json};

use support::{Opened, opened};

fn definition() -> Value {
    json!({
        "name": "Morning review", "prompt": "Review the pull requests opened since yesterday.",
        "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "zone": "Europe/London",
        "lead": { "agentId": "claude-code", "model": null, "effort": null }, "work": { "kind": "review" },
        "allowEverything": true, "minutes": 45, "late": "once",
    })
}

fn summary(id: &str) -> Value {
    json!({
        "id": id, "projectId": "p1", "name": "Morning review", "prompt": "Review.",
        "schedule": { "every": "week", "days": [1, 2, 3, 4, 5], "at": "09:00" }, "work": "review", "state": "on",
        "pausedBy": null, "pauseReason": null, "nextAt": "2026-09-30T09:00:00.000Z", "latest": [], "revision": 4,
    })
}

fn snapshot(ids: &[&str]) -> Value {
    let all: Vec<Value> = ids.iter().map(|id| summary(id)).collect();
    json!({ "cursor": 6, "automations": all, "allPaused": false })
}

fn view(definition: Value) -> Value {
    let mut view = summary("auto1");
    let all = view.as_object_mut().expect("a view");
    all.insert("definition".to_owned(), definition);
    all.insert("postsReviews".to_owned(), json!(false));
    all.insert("runs".to_owned(), json!([]));
    all.insert("allPaused".to_owned(), json!(false));
    json!({ "cursor": 6, "automation": view })
}

/// What `tag` was asked, without its command's id.
fn asked(opened: &Opened, tag: &str) -> Vec<Value> {
    let mut made = opened.calls.made_of(tag);
    for one in &mut made {
        one.as_object_mut().expect("a payload").remove("commandId");
    }
    made
}

/// A refusal with words of its own.
fn refuses(opened: &Opened, tag: &str, why: &'static str) {
    opened.calls.answer(tag, move |_| {
        let mut error = ApiError::request_failed(why);
        error.code = None;
        error.message = why.to_owned();
        Err(Failed::of(error))
    });
}

/* ---- the room ---- */

fn room(ids: &'static [&'static str]) -> (Opened, Rc<AutomationsModel>) {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomations", move |_| Ok(snapshot(ids)));
    let model = AutomationsModel::new(opened.workspace.clone(), "p1", &opened.scope);
    opened.runtime.run();
    (opened, model)
}

fn listed(model: &AutomationsModel) -> Vec<String> {
    let snapshot = model.snapshot().expect("the automations, read");
    snapshot.automations.into_iter().map(|one| one.id).collect()
}

fn all_paused(model: &AutomationsModel) -> bool {
    model.snapshot().is_some_and(|snapshot| snapshot.all_paused)
}

#[test]
fn pauses_every_automation_at_once_and_resumes_them() {
    let (opened, model) = room(&["auto1"]);
    opened.calls.accept("SetAutomationsPaused");
    model.set_all_paused(true);
    // Shown before anything is sent.
    assert!(all_paused(&model));
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "SetAutomationsPaused"),
        [json!({ "paused": true })]
    );
    model.set_all_paused(false);
    assert!(!all_paused(&model));
}

#[test]
fn says_when_pausing_them_could_not_be_done_and_reads_again_what_holds() {
    let (opened, model) = room(&["auto1"]);
    refuses(
        &opened,
        "SetAutomationsPaused",
        "Althar couldn’t pause them.",
    );
    model.set_all_paused(true);
    opened.runtime.run();
    assert_eq!(
        model.error().as_deref(),
        Some("Althar couldn’t pause them.")
    );
    assert!(opened.calls.made_of("GetAutomations").len() > 1);
    assert!(!all_paused(&model));
}

#[test]
fn one_deleted_is_gone_at_once_though_a_read_from_before_lands() {
    let (opened, model) = room(&["auto1", "auto2"]);
    opened.calls.accept("DeleteAutomation");
    opened.calls.hold("DeleteAutomation");
    model.remove("auto1");
    assert_eq!(listed(&model), ["auto2"]);
    // A read begun before it was deleted lands with it still there.
    let before: AutomationsSnapshot =
        serde_json::from_value(snapshot(&["auto1", "auto2"])).expect("a snapshot");
    let key = keys::automations("p1").key;
    let reads = opened.workspace.reads().clone();
    reads.set::<AutomationsSnapshot>(&key, |_| Some(before));
    assert_eq!(listed(&model), ["auto2"]);
    opened
        .calls
        .answer("GetAutomations", |_| Ok(snapshot(&["auto2"])));
    opened.runtime.run();
    assert!(opened.calls.let_go("DeleteAutomation"));
    opened.runtime.run();
    assert_eq!(listed(&model), ["auto2"]);
    assert_eq!(model.error(), None);
}

#[test]
fn comes_back_on_the_tab_where_it_could_not_be_deleted_saying_why() {
    let (opened, model) = room(&["auto1", "auto2"]);
    refuses(&opened, "DeleteAutomation", "Its run is still going.");
    model.remove("auto1");
    assert_eq!(listed(&model), ["auto2"]);
    opened.runtime.run();
    assert_eq!(listed(&model), ["auto1", "auto2"]);
    assert_eq!(model.error().as_deref(), Some("Its run is still going."));
}

/* ---- an automation's page ---- */

fn page() -> (Opened, Rc<AutomationModel>) {
    let opened = opened();
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(definition())));
    opened
        .calls
        .answer("GetAutomations", |_| Ok(snapshot(&["auto1"])));
    let model = AutomationModel::new(opened.workspace.clone(), "auto1", &opened.scope);
    opened.runtime.run();
    (opened, model)
}

fn state(model: &AutomationModel) -> AutomationState {
    model.view().expect("the automation, read").state
}

fn now(model: &AutomationModel) -> HeardAutomationDefinition {
    model.view().expect("the automation, read").definition
}

#[test]
fn turns_off_and_on_at_once_naming_the_revision_it_showed() {
    let (opened, model) = page();
    for tag in ["PauseAutomation", "TurnOnAutomation", "RunAutomationNow"] {
        opened.calls.accept(tag);
    }
    model.pause();
    assert_eq!(state(&model), AutomationState::Paused);
    assert_eq!(model.view().and_then(|view| view.next_at), None);
    assert!(model.pending());
    opened.runtime.run();
    assert!(!model.pending());
    model.turn_on();
    assert_eq!(state(&model), AutomationState::On);
    model.run_now();
    opened.runtime.run();
    let seen = json!({ "automationId": "auto1", "revision": 4 });
    for tag in ["TurnOnAutomation", "RunAutomationNow"] {
        assert_eq!(asked(&opened, tag), std::slice::from_ref(&seen));
    }
    assert_eq!(
        asked(&opened, "PauseAutomation"),
        [json!({ "automationId": "auto1" })]
    );
}

#[test]
fn changes_what_it_does_each_time_the_whole_of_it() {
    let (opened, model) = page();
    opened.calls.accept("ChangeAutomation");
    let friday = weekly_of(&[5], "16:00");
    model.change(HeardAutomationDefinition {
        schedule: friday.clone(),
        ..now(&model)
    });
    // Shown at once, before it is read back.
    assert_eq!(now(&model).schedule, friday);
    opened.runtime.run();
    let mut whole = definition();
    whole["schedule"] = json!({ "every": "week", "days": [5], "at": "16:00" });
    assert_eq!(
        asked(&opened, "ChangeAutomation"),
        [json!({ "automationId": "auto1", "definition": whole })]
    );
}

#[test]
fn changes_nothing_on_a_schedule_of_a_newer_kind() {
    let (opened, model) = page();
    let mut newer = definition();
    newer["schedule"] = json!({ "every": "moon" });
    opened
        .calls
        .answer("GetAutomation", move |_| Ok(view(newer.clone())));
    opened.workspace.reads().read_over(
        &keys::automation("auto1").key,
        althar_contract::Lane::Immediate,
    );
    opened.runtime.run();
    model.change(HeardAutomationDefinition {
        minutes: 90,
        ..now(&model)
    });
    opened.runtime.run();
    assert_eq!(now(&model).minutes, 45);
    assert!(asked(&opened, "ChangeAutomation").is_empty());
}

#[test]
fn shows_the_review_s_choices_at_once_and_holds_them_across_an_older_read() {
    let (opened, model) = page();
    opened.calls.accept("ChangeAutomation");
    opened.calls.hold("ChangeAutomation");
    let requested = ReviewOptions {
        requested: true,
        pushes: false,
    };
    model.change(HeardAutomationDefinition {
        work: review_work(requested),
        ..now(&model)
    });
    opened.runtime.run();
    // A read from before the change lands.
    let before: AutomationSnapshot =
        serde_json::from_value(view(definition())).expect("a snapshot");
    let key = keys::automation("auto1").key;
    let reads = opened.workspace.reads().clone();
    reads.set::<AutomationSnapshot>(&key, |_| Some(before));
    assert_eq!(review_options(&now(&model).work), requested);
    // Kept, it is what is read from then.
    opened.calls.answer("GetAutomation", move |_| {
        let mut kept = definition();
        kept["work"] = json!({ "kind": "review", "reviewRequested": true });
        Ok(view(kept))
    });
    assert!(opened.calls.let_go("ChangeAutomation"));
    opened.runtime.run();
    assert_eq!(review_options(&now(&model).work), requested);
    // Changed elsewhere since, it says what was read, held by nothing.
    opened
        .calls
        .answer("GetAutomation", |_| Ok(view(definition())));
    reads.read_over(&key, althar_contract::Lane::Immediate);
    opened.runtime.run();
    assert_eq!(review_options(&now(&model).work), ReviewOptions::default());
}

#[test]
fn says_what_it_cannot_do_keeping_what_the_runtime_kept() {
    let (opened, model) = page();
    refuses(&opened, "PauseAutomation", "Althar couldn’t pause it.");
    model.pause();
    assert_eq!(state(&model), AutomationState::Paused);
    opened.runtime.run();
    assert_eq!(model.error().as_deref(), Some("Althar couldn’t pause it."));
    assert!(!model.pending());
    assert_eq!(state(&model), AutomationState::On);
}

/* ---- a new automation ---- */

fn lead() -> althar_contract::AutomationStep {
    serde_json::from_value(json!({ "agentId": "claude-code", "model": null, "effort": null }))
        .expect("a step")
}

#[test]
fn a_new_one_says_what_it_needs_and_is_made_off_or_on() {
    let opened = opened();
    opened
        .calls
        .answer("MakeAutomation", |_| Ok(json!({ "automationId": "auto9" })));
    let new = NewAutomationModel::new(opened.workspace.clone(), "p1", lead(), None, &opened.scope);
    assert!(!new.check());
    assert!(new.missing());
    new.change(HeardAutomationDefinition {
        name: " Bumps ".to_owned(),
        prompt: "Bump the dependencies.".to_owned(),
        ..new.definition()
    });
    // Said no more once it has something to do.
    assert!(!new.missing());
    assert!(new.check());
    let made: support::Log = Rc::default();
    let log = made.clone();
    new.make(false, move |id| log.borrow_mut().push(id));
    assert!(new.pending());
    opened.runtime.run();
    assert_eq!(*made.borrow(), ["auto9"]);
    let sent = &asked(&opened, "MakeAutomation")[0];
    assert_eq!(sent["on"], json!(false));
    assert_eq!(sent["definition"]["name"], json!("Bumps"));
    assert_eq!(sent["projectId"], json!("p1"));
}

#[test]
fn a_new_one_from_a_starter_is_filled_in_and_one_that_could_not_be_made_stays() {
    let opened = opened();
    let starters = starters();
    let reviews = starters.iter().find(|one| one.id == "reviews");
    let new = NewAutomationModel::new(
        opened.workspace.clone(),
        "p1",
        lead(),
        reviews,
        &opened.scope,
    );
    let filled = new.definition();
    assert_eq!(
        Some(filled.name.as_str()),
        reviews.map(|starter| starter.name)
    );
    assert_eq!(
        json!(filled.schedule),
        json!({ "every": "pullRequestOpened" })
    );
    assert!(review_options(&filled.work).requested);
    refuses(&opened, "MakeAutomation", "The disk is full.");
    new.make(true, |_| panic!("it wasn't made"));
    opened.runtime.run();
    assert_eq!(new.error().as_deref(), Some("The disk is full."));
    assert!(!new.pending());
    assert_eq!(new.definition(), filled);
}

/* ---- its card in the coordinator's thread ---- */

fn card(over: Value) -> HeardAutomationCard {
    let mut card = json!({
        "ask": null, "automationId": "auto1", "definition": definition(), "nextAt": null, "revision": 4,
        "state": "proposed", "was": null,
    });
    let all = card.as_object_mut().expect("a card");
    all.extend(over.as_object().expect("a card").clone());
    serde_json::from_value(card).expect("a card the contract reads")
}

fn in_thread(over: Value) -> (Opened, Rc<AutomationInThread>) {
    let opened = opened();
    let shown = AutomationInThread::new(
        opened.workspace.clone(),
        "p1",
        "it1",
        card(over),
        &opened.scope,
    );
    (opened, shown)
}

#[test]
fn a_proposed_one_folds_to_its_line_as_it_is_turned_on_and_holds_until_its_card_says_so() {
    let (opened, shown) = in_thread(json!({}));
    opened.calls.accept("TurnOnAutomation");
    assert_eq!(shown.stage(), Stage::Proposed);
    shown.turn_on();
    assert_eq!(shown.stage(), Stage::Line);
    // A card that comes back before the answer changes nothing of it.
    shown.set_card(&card(json!({ "nextAt": "2026-09-30T09:00:00.000Z" })));
    assert_eq!(shown.stage(), Stage::Line);
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "TurnOnAutomation"),
        [json!({ "automationId": "auto1", "itemId": "it1", "revision": 4 })]
    );
    assert_eq!(shown.stage(), Stage::Line);
    // The first after the answer says it from then.
    shown.set_card(&card(json!({ "state": "paused" })));
    assert_eq!(shown.card().state, AutomationState::Paused);
}

#[test]
fn one_refused_goes_back_to_what_it_was_saying_why() {
    let (opened, shown) = in_thread(json!({}));
    opened.calls.refuse(
        "TurnOnAutomation",
        ErrorCode::RulesChanged(ErrorCodeRulesChanged::default()),
    );
    shown.turn_on();
    opened.runtime.run();
    assert_eq!(shown.stage(), Stage::Proposed);
    assert!(shown.error().is_some());
    // The next press says nothing of the last.
    opened.calls.accept("RunAutomationNow");
    shown.try_once();
    assert_eq!(shown.error(), None);
    // What can't be foreseen stays pressed until the card comes back.
    opened.runtime.run();
    assert!(shown.busy());
    shown.set_card(&card(json!({ "revision": 5 })));
    assert!(!shown.busy());
}

#[test]
fn one_changed_by_the_coordinator_is_undone_and_one_asked_for_is_answered() {
    let mut was = definition();
    was["minutes"] = json!(90);
    let (opened, shown) = in_thread(json!({ "state": "on", "was": was }));
    opened.calls.accept("UndoAutomationChange");
    assert_eq!(shown.stage(), Stage::Changed);
    shown.undo();
    assert_eq!(shown.stage(), Stage::Line);
    assert_eq!(shown.card().definition.minutes, 90);
    opened.runtime.run();
    assert_eq!(
        asked(&opened, "UndoAutomationChange"),
        [json!({ "itemId": "it1" })]
    );

    let (opened, shown) =
        in_thread(json!({ "state": "paused", "ask": { "what": "resume", "done": false } }));
    opened.calls.accept("TurnOnAutomation");
    assert_eq!(shown.stage(), Stage::Asks);
    shown.answer();
    assert!(shown.card().ask.is_some_and(|ask| ask.done));
    opened.runtime.run();
    assert_eq!(asked(&opened, "TurnOnAutomation").len(), 1);
}
