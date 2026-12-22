//! Report a problem (`features/report`, tests/renderer/features/report/report.test.tsx): where a report is asked from, what
//! goes with it, and the report as it opens, is sent and closes. The dialog is the kit's own; what the window doesn't
//! handle goes to the log by the shell's crash reports.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_store::testing::TestRuntime;
use althar_window::features::report::model::{Draft, Opened, ReportHost, ReportModel, Sent};
use althar_window::features::report::report_words::{
    ProblemAbout, With, context_of, items_of, place_of,
};
use althar_window::model::Scope;
use althar_window::navigation::At;
use althar_window::shared::words::device;
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::{Value, json};

const INSTALL: &str = "3f0c9a52-6b1e-4f7d-9a0e-2c5b8d71e4aa";

fn thread(id: &str) -> At {
    At::Thread {
        thread_id: id.to_owned(),
    }
}

fn settings() -> At {
    At::Settings {
        section: "about".to_owned(),
    }
}

fn asked(from_settings: bool) -> ProblemAbout {
    ProblemAbout::Asked { from_settings }
}

fn previewed(over: Value) -> Value {
    let mut preview = json!({
        "app": { "version": "0.4.0", "electron": "44.5.0", "os": "macOS 26.5", "arch": "arm64" },
        "installId": INSTALL,
        "context": {
            "screen": "task", "projectId": "proj_1", "taskId": "task_1", "threadId": "thr_1", "about": null,
        },
        "agents": [
            {
                "id": "claude-code", "name": "Claude Code", "version": "2.1.263", "adapter": "0.88.0",
                "signIn": "signed_in",
            },
            { "id": "opencode", "name": "OpenCode", "version": null, "adapter": null, "signIn": "not_installed" },
        ],
        "migrations": { "count": 18, "last": "questions" },
        "screenshot": true,
        "errors": 3,
        "logs": [{ "name": "runtime", "bytes": 41_000 }],
    });
    preview
        .as_object_mut()
        .unwrap()
        .extend(over.as_object().unwrap().clone());
    preview
}

fn listed(preview: &Value) -> Vec<(String, String)> {
    items_of(preview)
        .into_iter()
        .map(|item| (item.label, item.value))
        .collect()
}

fn pairs(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter()
        .map(|(label, value)| ((*label).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn reads_the_screen_and_its_ids_from_where_the_window_is() {
    assert_eq!(place_of(&thread("thr_1")), ("task", None, Some("thr_1")));
    assert_eq!(place_of(&settings()), ("settings", None, None));
    assert_eq!(place_of(&At::Home { chat: None }), ("home", None, None));
}

#[test]
fn says_what_it_is_about_the_place_for_the_menu_a_stuck_step_by_its_task_or_an_update() {
    let task = json!({
        "screen": "task", "projectId": null, "taskId": null, "threadId": "thr_1", "about": null,
    });
    assert_eq!(context_of(&asked(false), &thread("thr_1")), task);
    // From the quick settings, over a task, it is the task; from the Settings tab, Settings.
    assert_eq!(context_of(&asked(true), &thread("thr_1")), task);
    assert_eq!(context_of(&asked(true), &settings())["screen"], "settings");
    let failed = ProblemAbout::Failed {
        project_id: "proj_1".into(),
        task_id: "task_1".into(),
        thread_id: "thr_1".into(),
        what: "the stuck Implement step".into(),
    };
    assert_eq!(
        context_of(&failed, &At::Home { chat: None }),
        json!({
            "screen": "task", "projectId": "proj_1", "taskId": "task_1", "threadId": "thr_1",
            "about": "the stuck Implement step",
        })
    );
    let update = ProblemAbout::Update {
        reason: "no such table".into(),
    };
    let said = context_of(&update, &At::Home { chat: None });
    assert_eq!(said["screen"], "update");
    assert_eq!(
        said["about"],
        "an update that couldn’t move your data: no such table"
    );
}

#[test]
fn lists_every_item_that_goes_each_saying_what_it_is() {
    let not_here = format!("Not on {}", device().this);
    let items = items_of(&previewed(json!({})));
    assert_eq!(
        listed(&previewed(json!({}))),
        pairs(&[
            ("Althar", "0.4.0, Electron 44.5.0"),
            ("System", "macOS 26.5, arm64"),
            ("Claude Code", "2.1.263, adapter 0.88.0, signed in"),
            ("OpenCode", &not_here),
            ("Screen", "Task, task_1, thr_1, proj_1"),
            ("Profile", "18 migrations, the last questions"),
            ("Install id", INSTALL),
            ("Screenshot", "This window, as it was"),
            ("Last errors", "3 lines"),
            ("runtime.log", "Its last 41 KB"),
        ])
    );
    let with: Vec<_> = items.iter().filter_map(|item| item.with).collect();
    assert_eq!(with, [With::Screenshot, With::Logs, With::Logs]);
    let less = previewed(json!({ "agents": null, "migrations": null, "screenshot": false }));
    let labels: Vec<_> = items_of(&less).into_iter().map(|item| item.label).collect();
    assert_eq!(
        labels,
        [
            "Althar",
            "System",
            "Agents",
            "Screen",
            "Install id",
            "Last errors",
            "runtime.log"
        ]
    );
}

#[test]
fn says_what_isn_t_known_and_counts_in_words_as_the_items_go() {
    let preview = previewed(json!({
        "context": { "screen": "elsewhere", "projectId": null, "taskId": null, "threadId": null, "about": null },
        "agents": [{ "id": "codex", "name": "Codex", "version": null, "adapter": null, "signIn": "unknown" }],
        "migrations": { "count": 1, "last": null },
        "errors": 1,
        "logs": [{ "name": "main", "bytes": 640 }],
    }));
    assert_eq!(
        listed(&preview)[2..],
        pairs(&[
            ("Codex", "Version not known, sign-in not known"),
            ("Screen", "elsewhere"),
            ("Profile", "1 migration"),
            ("Install id", INSTALL),
            ("Screenshot", "This window, as it was"),
            ("Last errors", "One line"),
            ("main.log", "Its last 640 bytes"),
        ])
    );
    let none = previewed(json!({ "migrations": { "count": 0, "last": null }, "errors": 0 }));
    let value = |id: &str| {
        items_of(&none)
            .into_iter()
            .find(|item| item.id == id)
            .map(|item| item.value)
    };
    assert_eq!(value("profile").as_deref(), Some("No migrations"));
    assert_eq!(value("errors").as_deref(), Some("None"));
}

/// The shell's reports, as each test answers them, and what they were asked.
struct FakeReports {
    opened: Option<Opened>,
    preview: Option<Value>,
    sent: Sent,
    asked: RefCell<Vec<(&'static str, Value)>>,
}

impl ReportHost for FakeReports {
    fn open(&self, context: Value) -> BoxedLocal<Option<Opened>> {
        self.asked.borrow_mut().push(("open", context));
        let opened = self.opened.clone();
        async move { opened }.boxed_local()
    }

    fn preview(&self, id: &str) -> BoxedLocal<Option<Value>> {
        self.asked.borrow_mut().push(("preview", json!(id)));
        let preview = self.preview.clone();
        async move { preview }.boxed_local()
    }

    fn send(&self, _: &str, choices: Value) -> BoxedLocal<Sent> {
        self.asked.borrow_mut().push(("send", choices));
        let sent = self.sent.clone();
        async move { sent }.boxed_local()
    }

    fn close(&self, id: &str) {
        self.asked.borrow_mut().push(("close", json!(id)));
    }
}

struct Reporting {
    runtime: TestRuntime,
    host: Rc<FakeReports>,
    model: ReportModel,
}

fn reporting(by_mail: bool, preview: Option<Value>, sent: Sent) -> Reporting {
    reporting_with(
        Some(Opened {
            report_id: "rep_1".into(),
            email: Some("lena@kestrel.dev".into()),
            by_mail,
            screenshot: None,
        }),
        preview,
        sent,
    )
}

fn reporting_with(opened: Option<Opened>, preview: Option<Value>, sent: Sent) -> Reporting {
    let runtime = TestRuntime::new();
    let host = Rc::new(FakeReports {
        opened,
        preview,
        sent,
        asked: RefCell::default(),
    });
    let (scope, _) = Scope::counted(runtime.runtime());
    Reporting {
        model: ReportModel::new(host.clone(), &scope),
        runtime,
        host,
    }
}

impl Reporting {
    fn asked(&self) -> Vec<&'static str> {
        self.host
            .asked
            .borrow()
            .iter()
            .map(|(what, _)| *what)
            .collect()
    }
}

fn draft(text: &str) -> Draft {
    Draft {
        text: text.into(),
        email: String::new(),
        screenshot: true,
        logs: false,
    }
}

#[test]
fn opens_where_it_is_asked_from_once_the_window_settled_and_sends_what_the_person_wrote() {
    let on = reporting(false, Some(previewed(json!({}))), Sent::Sent);
    on.model.open(asked(true), thread("thr_1"));
    // The quick settings' panel closes before the window's picture is taken.
    on.runtime.adjust(200);
    assert!(on.asked().is_empty() && on.model.report().is_none());
    on.runtime.adjust(200);
    assert_eq!(on.asked(), ["open", "preview"]);
    assert_eq!(on.host.asked.borrow()[0].1["threadId"], "thr_1");
    let report = on.model.report().unwrap();
    assert_eq!(report.opened.email.as_deref(), Some("lena@kestrel.dev"));
    assert_eq!(report.items.map(|items| items.len()), Some(10));
    on.model.send(&draft("It stopped"));
    // Under way before the shell answers, and not sent twice.
    assert!(on.model.report().unwrap().sending);
    on.model.send(&draft("It stopped"));
    on.runtime.run();
    assert_eq!(on.asked(), ["open", "preview", "send"]);
    assert_eq!(
        on.host.asked.borrow()[2].1,
        json!({ "text": "It stopped", "email": null, "screenshot": true, "logs": false })
    );
    let (title, _) = on.model.report().unwrap().done.unwrap();
    assert_eq!(title, words().app.projects.report.sent.title);
    on.model.close();
    assert_eq!(on.asked().last(), Some(&"close"));
    assert!(on.model.report().is_none());
}

#[test]
fn says_it_goes_by_mail_first_and_where_it_was_saved_after() {
    let saved = Sent::Saved {
        file: "althar-report.zip".into(),
    };
    let on = reporting(true, None, saved);
    on.model.open(asked(false), At::Home { chat: None });
    on.runtime.adjust(100);
    let by_mail = words().app.projects.report.by_mail;
    assert_eq!(
        on.model.report().unwrap().description().as_deref(),
        Some(by_mail)
    );
    on.model.send(&draft("It stopped"));
    on.runtime.run();
    let (title, line) = on.model.report().unwrap().done.unwrap();
    assert!(format!("{title} {line}").contains("althar-report.zip"));
}

#[test]
fn keeps_the_report_open_when_it_didn_t_go_and_says_why() {
    let failed = Sent::Failed {
        reason: "No connection".into(),
    };
    let on = reporting(false, None, failed);
    on.model.open(asked(false), At::Home { chat: None });
    on.runtime.adjust(100);
    on.model.send(&draft("It stopped"));
    on.runtime.run();
    let report = on.model.report().unwrap();
    assert_eq!(report.error.as_deref(), Some("No connection"));
    assert!(!report.sending && report.done.is_none());
}

#[test]
fn opens_one_report_at_a_time_and_none_when_it_can_t_be_opened() {
    let on = reporting(false, None, Sent::Sent);
    on.model.open(asked(false), At::Home { chat: None });
    on.model.open(asked(false), thread("thr_1"));
    on.runtime.adjust(100);
    on.model.open(asked(false), thread("thr_1"));
    on.runtime.adjust(100);
    assert_eq!(on.asked(), ["open", "preview"]);
    let on = reporting_with(None, None, Sent::Sent);
    on.model.open(asked(false), At::Home { chat: None });
    on.runtime.adjust(100);
    assert!(on.model.report().is_none());
    // Asked again, it tries again.
    on.model.open(asked(false), At::Home { chat: None });
    on.runtime.adjust(100);
    assert_eq!(on.asked(), ["open", "open"]);
}

#[test]
fn says_it_is_about_an_update_and_lists_nothing_more_when_what_goes_can_t_be_read() {
    let on = reporting(false, None, Sent::Sent);
    let about = ProblemAbout::Update {
        reason: "no such table".into(),
    };
    on.model.open(about, At::Home { chat: None });
    on.runtime.adjust(100);
    let report = on.model.report().unwrap();
    assert!(report.description().is_some());
    assert_eq!(report.items, None);
}

#[test]
fn keeps_a_late_answer_off_a_report_that_closed() {
    let on = reporting(false, None, Sent::Sent);
    on.model.open(asked(false), At::Home { chat: None });
    on.runtime.adjust(100);
    on.model.send(&draft("It stopped"));
    on.model.close();
    on.runtime.run();
    assert!(on.model.report().is_none());
}
