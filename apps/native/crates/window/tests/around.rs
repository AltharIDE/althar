//! What is round the whole window: Report a problem (`useReport.test.ts`, `reportWords.test.ts`), Quit's question
//! (`QuitDialog.test.tsx`), the Feature flags menu (`FeatureFlagsMenu.test.tsx`), and Althar's own update
//! (`useUpdate.test.ts`).

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_window::features::feature_flags::FlagsModel;
use althar_window::features::quit::{QuitAsked, QuitModel, QuitSaid};
use althar_window::features::report::model::{Done, ReportModel};
use althar_window::features::report::words::{About, With, context_of, items_of};
use althar_window::host::{FakeHost, Feature, OpenedReport, ReportChoices, SentReport};
use althar_window::navigation::Place;
use althar_window::shared::window::update::{UpdateGlance, UpdateModel};
use serde_json::{Value, json};

use support::opened;

fn preview(agents: Value) -> Value {
    json!({
        "app": { "version": "0.11.0", "electron": "0", "os": "Linux 6.8", "arch": "x64" },
        "installId": "install-1",
        "context": { "screen": "task", "projectId": null, "taskId": "t1", "threadId": "th1", "about": null },
        "agents": agents,
        "migrations": { "count": 12, "last": "0012_automations" },
        "screenshot": false,
        "errors": 2,
        "logs": [{ "name": "main", "bytes": 2048 }],
    })
}

fn host() -> FakeHost {
    FakeHost {
        report: Some(OpenedReport {
            report_id: "r1".into(),
            email: Some("ana@example.com".into()),
            by_mail: false,
            screenshot: None,
        }),
        report_preview: Some(preview(Value::Null)),
        ..FakeHost::default()
    }
}

#[test]
fn says_where_the_window_is_and_what_went_wrong() {
    let task = Place::thread("th1".to_owned());
    let here = context_of(&About::Asked, &task);
    assert_eq!(
        (here.screen.as_str(), here.thread_id.as_deref()),
        ("task", Some("th1"))
    );
    let project = Place::parse("#/projects/p1?room=board").unwrap();
    let on = context_of(&About::Asked, &project);
    assert_eq!(
        (on.screen.as_str(), on.project_id.as_deref()),
        ("project", Some("p1"))
    );
    // An update that stopped is about itself, wherever the window was.
    let update = context_of(
        &About::Update {
            reason: "no room".into(),
        },
        &task,
    );
    assert_eq!((update.screen.as_str(), update.thread_id), ("update", None));
    assert!(update.about.unwrap().contains("no room"));
    let failed = About::Failed {
        what: "the stuck Implement step".into(),
        project_id: Some("p1".into()),
        task_id: Some("t1".into()),
        thread_id: Some("th1".into()),
    };
    let failed = context_of(&failed, &Place::parse("#/").unwrap());
    assert_eq!(
        (failed.screen.as_str(), failed.task_id.as_deref()),
        ("task", Some("t1"))
    );
}

#[test]
fn lists_everything_that_goes_each_with_its_switch() {
    let ids = |agents: Value| {
        items_of(&serde_json::from_value(preview(agents)).unwrap())
            .into_iter()
            .map(|item| (item.id, item.with))
            .collect::<Vec<_>>()
    };
    let logs = Some(With::Logs);
    let expected = |agents: &[&str]| {
        ["app", "system"]
            .iter()
            .chain(agents)
            .chain(&["screen", "profile", "install"])
            .map(|id| ((*id).to_owned(), None))
            .chain([("errors".to_owned(), logs), ("log-main".to_owned(), logs)])
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(Value::Null), expected(&["agents"]));
    let agent = |id: &str, sign_in: &str| json!({ "id": id, "name": id, "version": "1.2", "adapter": null, "signIn": sign_in });
    assert_eq!(
        ids(json!([
            agent("a", "signed_in"),
            agent("b", "not_installed")
        ])),
        expected(&["agent-a", "agent-b"])
    );
}

#[test]
fn sends_a_report_once_and_keeps_what_was_written_where_it_didnt_go() {
    let on = opened();
    let host = host();
    *host.sends.borrow_mut() = vec![
        SentReport::Sent,
        SentReport::Failed(Some("Offline.".into())),
    ];
    let model = ReportModel::new(Rc::new(host.clone()), &on.scope);
    let home = Place::parse("#/").unwrap();
    model.ask(About::Asked, &home);
    // Asked twice before the app answers, one opens.
    model.ask(About::Asked, &home);
    on.runtime.run();
    assert!(model.open().unwrap().preview.is_some());
    // Asked again, it stays on the one open.
    model.ask(
        About::Update {
            reason: "no".into(),
        },
        &home,
    );
    assert_eq!(model.open().unwrap().about, About::Asked);

    let written = ReportChoices {
        text: "It stopped".into(),
        ..ReportChoices::default()
    };
    model.send(written.clone());
    model.send(written.clone());
    assert!(model.open().unwrap().sending);
    on.runtime.run();
    assert_eq!(host.sent.borrow().len(), 1);
    let failed = model.open().unwrap();
    assert_eq!(
        (failed.sending, failed.error.as_deref()),
        (false, Some("Offline."))
    );
    model.send(written);
    on.runtime.run();
    assert_eq!(model.open().unwrap().done, Some(Done::Sent));
    model.close();
    assert_eq!(model.open(), None);
    assert_eq!(*host.closed.borrow(), ["r1"]);
}

#[test]
fn opens_none_where_the_app_cant_and_tries_again_when_asked_again() {
    let on = opened();
    let mut host = host();
    let report = host.report.take();
    let home = Place::parse("#/").unwrap();
    let model = ReportModel::new(Rc::new(host.clone()), &on.scope);
    model.ask(About::Asked, &home);
    on.runtime.run();
    assert_eq!(model.open(), None);
    host.report = report;
    let model = ReportModel::new(Rc::new(host), &on.scope);
    model.ask(About::Asked, &home);
    on.runtime.run();
    assert!(model.open().is_some());
}

#[test]
fn keeps_a_late_answer_off_a_report_that_closed_and_lists_nothing_it_cant_read() {
    let on = opened();
    let mut host = host();
    host.report_preview = None;
    let model = ReportModel::new(Rc::new(host), &on.scope);
    model.ask(About::Asked, &Place::parse("#/").unwrap());
    on.runtime.run();
    assert_eq!(model.open().unwrap().preview, None);
    model.send(ReportChoices::default());
    model.close();
    on.runtime.run();
    assert_eq!(model.open(), None);
}

#[test]
fn answers_quits_question_once_and_cancels_one_that_goes_unanswered() {
    let on = opened();
    let said: Rc<RefCell<Vec<(u8, QuitSaid)>>> = Rc::default();
    let hears = |which: u8| {
        let said = said.clone();
        move |answer| said.borrow_mut().push((which, answer))
    };
    let model = QuitModel::new(&on.scope);
    model.ask(QuitAsked::default(), hears(1));
    // Asked again before an answer: the first is a cancel.
    model.ask(QuitAsked::default(), hears(2));
    model.answer(QuitSaid::Background);
    model.answer(QuitSaid::Quit);
    assert_eq!(model.asked(), None);
    model.ask(QuitAsked::default(), hears(3));
    drop(model);
    assert_eq!(
        *said.borrow(),
        [
            (1, QuitSaid::Cancel),
            (2, QuitSaid::Background),
            (3, QuitSaid::Cancel)
        ]
    );
}

#[test]
fn turns_a_flag_on_at_once_and_back_where_it_wasnt_kept() {
    let on = opened();
    let packaged = FlagsModel::new(Rc::new(FakeHost::default()), &on.scope);
    assert!(!packaged.toggle() && !packaged.is_open());

    let host = FakeHost {
        dev: true,
        ..FakeHost::default()
    };
    let model = FlagsModel::new(Rc::new(host.clone()), &on.scope);
    assert!(model.toggle() && model.is_open());
    model.set(Feature::Accounts, true);
    assert!(model.on(Feature::Accounts));
    on.runtime.run();
    assert!(model.on(Feature::Accounts) && host.features.get());
    host.keeps_nothing.set(true);
    model.set(Feature::Accounts, false);
    assert!(!model.on(Feature::Accounts));
    on.runtime.run();
    assert!(model.on(Feature::Accounts) && model.failed());
    assert!(model.toggle() && !model.is_open());
}

#[test]
fn offers_a_restart_into_an_update_only_while_no_work_runs() {
    let on = opened();
    let host = FakeHost::default();
    let model = UpdateModel::new(Rc::new(host.clone()), &on.scope);
    // An app that doesn't update offers nothing.
    assert!(model.ready().is_none() && !model.checks());
    model.check();
    let glance = UpdateGlance {
        ready: Some("0.12.0".into()),
        working: true,
        ..UpdateGlance::default()
    };
    *host.update.borrow_mut() = Some(glance.clone());
    assert!(!model.ready().unwrap().restarts);
    model.restart();
    assert!(host.update_asked.borrow().is_empty());
    *host.update.borrow_mut() = Some(UpdateGlance {
        working: false,
        ..glance.clone()
    });
    model.restart();
    assert!(model.ready().unwrap().restarting);
    *host.update.borrow_mut() = Some(UpdateGlance {
        working: false,
        failed: Some("It didn't close.".into()),
        ..glance
    });
    on.runtime.run();
    let ready = model.ready().unwrap();
    assert_eq!(
        (ready.restarting, ready.error.as_deref()),
        (false, Some("It didn't close."))
    );
    model.check();
    model.check();
    assert!(model.checking());
    on.runtime.run();
    assert!(!model.checking());
    assert_eq!(*host.update_asked.borrow(), ["restart", "check"]);
}
