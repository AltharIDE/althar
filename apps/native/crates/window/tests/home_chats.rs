#![recursion_limit = "512"]
//! The person's chats at the home's side (`tests/renderer/features/home/homeChats.test.tsx`): the cases that ask what the
//! model lists, shows at once and says on failure. The chats are given as the board of their place has them (the model's
//! `from_source`); the cases that draw the home (its bar, its menu, Escape) are the view's, and `Make it a task`, which
//! waits on a project's own screen to take the words (`Coordinators::claim`), is left out here.
mod board_fixtures;
mod support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{BoardTask, ErrorCode, ErrorCodeNotFound, PlanStep, TaskSummary};
use althar_window::features::home::chats::{ChatRow, ChatsModel, OpenChat, Ways};
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::shared::composer::open_coordinator::Coordinators;
use althar_window::state::Saved;
use jiff::Timestamp;
use serde_json::{Value, json};
use support::{Opened, opened};

const HERE: &str = "proj_here";

fn chat(task_id: &str, title: &str, over: Value) -> BoardTask {
    let mut base = json!({
        "taskId": task_id, "title": title, "state": "open", "createdAt": "2026-12-01T09:00:00.000Z",
        "settledAt": null, "scratch": true, "phase": "ready", "threadId": format!("th_{task_id}"),
    });
    for (key, value) in over.as_object().expect("an object") {
        base[key] = value.clone();
    }
    board_fixtures::task(base)
}

fn said(at: &str) -> Value {
    json!({ "at": at, "by": "lead", "said": "An answer." })
}

fn chats() -> Vec<BoardTask> {
    vec![
        chat(
            "c1",
            "Why is my Mac slow?",
            json!({ "latest": said("2026-12-05T10:00:00.000Z") }),
        ),
        chat(
            "c2",
            "Rename the photos",
            json!({ "latest": said("2026-12-01T10:00:00.000Z") }),
        ),
        chat(
            "c3",
            "What does this error mean?",
            json!({ "phase": "running", "latest": said("2026-12-08T10:00:00.000Z") }),
        ),
        chat(
            "c4",
            "Sort my downloads",
            json!({ "phase": "waiting", "latest": said("2026-12-03T10:00:00.000Z") }),
        ),
        chat(
            "c5",
            "An old question",
            json!({ "phase": "settled", "state": "done", "settledAt": "2026-11-20T10:00:00.000Z" }),
        ),
        // Opened, and nothing said in it yet: not listed.
        chat("c6", "", json!({ "phase": "running", "unsaid": true })),
    ]
}

struct Home {
    opened: Opened,
    model: ChatsModel,
    drafts: Drafts,
    board: Rc<RefCell<Vec<BoardTask>>>,
    opens: Rc<RefCell<Vec<String>>>,
    backs: Rc<Cell<u32>>,
}

fn home() -> Home {
    let opened = opened();
    opened.calls.answer("GetPins", |_| Ok(json!(["c2"])));
    opened.calls.accept("PinTask");
    opened.calls.accept("MarkTaskDone");
    opened.calls.accept("RenameTask");
    let saved = Saved::in_memory();
    let drafts = Drafts::new(&saved, &opened.scope);
    let coordinators = Coordinators::new(&opened.scope);
    let board = Rc::new(RefCell::new(chats()));
    let (opens, backs) = (Rc::new(RefCell::new(Vec::new())), Rc::new(Cell::new(0)));
    let source = {
        let board = board.clone();
        Rc::new(move || board.borrow().iter().cloned().map(Arc::new).collect())
    };
    let ways = Ways {
        on_open: {
            let opens = opens.clone();
            Rc::new(move |id| opens.borrow_mut().push(id.to_owned()))
        },
        on_back: {
            let backs = backs.clone();
            Rc::new(move || backs.set(backs.get() + 1))
        },
    };
    let model = ChatsModel::from_source(
        opened.workspace.clone(),
        &drafts,
        &coordinators,
        Some(HERE.to_owned()),
        ways,
        &opened.scope,
        source,
    );
    let home = Home {
        opened,
        model,
        drafts,
        board,
        opens,
        backs,
    };
    home.settle();
    home
}

impl Home {
    fn settle(&self) {
        for _ in 0..30 {
            self.opened.runtime.run();
            self.model.refresh();
            self.opened.runtime.adjust(1);
        }
    }

    fn now() -> Timestamp {
        "2026-12-10T12:00:00Z".parse().expect("a time")
    }

    fn rows(&self) -> Vec<String> {
        self.model
            .listing(Self::now())
            .chats
            .iter()
            .map(label)
            .collect()
    }

    fn archived(&self) -> usize {
        self.model.listing(Self::now()).archived.len()
    }
}

/// A row as it is read out, without when.
fn label(row: &ChatRow) -> String {
    let state = if row.pinned {
        ", pinned"
    } else if row.live {
        ", at work"
    } else if row.waiting {
        ", needs you"
    } else {
        ""
    };
    format!("{}{state}", row.title)
}

fn lead() -> PlanStep {
    serde_json::from_value(
        json!({ "key": "implement", "agentId": "claude-code", "model": null, "skipped": false }),
    )
    .expect("a lead")
}

fn refused() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

#[test]
fn lists_the_pinned_first_then_the_latest_says_which_work_or_wait_on_the_person_and_folds_the_archived_apart()
 {
    let home = home();
    assert_eq!(
        home.rows(),
        [
            "Rename the photos, pinned",
            "What does this error mean?, at work",
            "Why is my Mac slow?",
            "Sort my downloads, needs you",
        ]
    );
    assert_eq!(home.archived(), 1);
}

#[test]
fn pins_and_unpins_at_once_and_takes_a_pin_back_with_why_where_the_runtime_refuses_it() {
    let home = home();
    home.opened.calls.refuse("PinTask", refused());
    home.model.pin("c1", true);
    // At once, before the runtime has answered.
    assert_eq!(
        home.rows()[..2],
        ["Why is my Mac slow?, pinned", "Rename the photos, pinned"]
    );
    assert_eq!(
        home.opened
            .calls
            .made_of("PinTask")
            .last()
            .map(|one| (one["taskId"].clone(), one["pinned"].clone())),
        None
    );
    home.settle();
    assert_eq!(
        home.opened.calls.made_of("PinTask")[0]["pinned"],
        json!(true)
    );
    let failed = home.model.failed().expect("a line");
    assert!(
        failed.starts_with("Couldn’t pin “Why is my Mac slow?”."),
        "{failed}"
    );
    assert_eq!(home.rows()[0], "Rename the photos, pinned");

    // Again, kept: it stays, as the pins read after say.
    home.opened.calls.accept("PinTask");
    home.opened
        .calls
        .answer("GetPins", |_| Ok(json!(["c1", "c2"])));
    home.model.pin("c1", true);
    assert_eq!(home.rows()[0], "Why is my Mac slow?, pinned");
    home.settle();
    assert_eq!(
        home.rows()[..2],
        ["Why is my Mac slow?, pinned", "Rename the photos, pinned"]
    );

    // Unpinned, it goes back among the rest at once.
    home.opened.calls.answer("GetPins", |_| Ok(json!(["c1"])));
    home.model.pin("c2", false);
    assert_eq!(home.opened.calls.made_of("PinTask").len(), 2);
    assert_eq!(
        home.rows().last().map(String::as_str),
        Some("Rename the photos")
    );
    home.settle();
    assert_eq!(
        home.rows().last().map(String::as_str),
        Some("Rename the photos")
    );
}

#[test]
fn archives_at_once_and_brings_it_back_with_why_where_the_runtime_refuses_it() {
    let home = home();
    home.opened.calls.refuse("MarkTaskDone", refused());
    home.model.archive("c1", None);
    assert!(!home.rows().contains(&"Why is my Mac slow?".to_owned()));
    assert_eq!(home.archived(), 2);
    home.settle();
    let failed = home.model.failed().expect("a line");
    assert!(
        failed.starts_with("Couldn’t archive “Why is my Mac slow?”."),
        "{failed}"
    );
    assert!(home.rows().contains(&"Why is my Mac slow?".to_owned()));
    assert_eq!(home.archived(), 1);

    home.opened.calls.accept("MarkTaskDone");
    home.model.archive("c1", None);
    assert!(!home.rows().contains(&"Why is my Mac slow?".to_owned()));
    assert_eq!(home.archived(), 2);
    home.settle();
    assert_eq!(home.model.failed(), None);
}

#[test]
fn opens_a_chat_in_the_middle_with_its_title_and_pin() {
    let home = home();
    home.model.set_open(Some("c1"));
    let open = home.model.opened().expect("a chat");
    assert_eq!(
        open,
        OpenChat::Chat {
            task_id: "c1".to_owned(),
            thread_id: "th_c1".to_owned(),
            title: "Why is my Mac slow?".to_owned(),
            pinned: false,
            archived: false,
        }
    );
    home.opened
        .calls
        .answer("GetPins", |_| Ok(json!(["c1", "c2"])));
    home.model.pin("c1", true);
    home.settle();
    assert!(matches!(
        home.model.opened(),
        Some(OpenChat::Chat { pinned: true, .. })
    ));
}

#[test]
fn renames_the_chat_open_in_its_row_too_at_once_and_takes_it_back_with_why_where_the_runtime_refuses()
 {
    let home = home();
    home.model.set_open(Some("c1"));
    home.opened.calls.refuse("RenameTask", refused());
    home.model.rename("c1", "Spotlight indexing");
    assert_eq!(home.opened.calls.made_of("RenameTask").len(), 0);
    assert!(home.rows().contains(&"Spotlight indexing".to_owned()));
    assert!(matches!(
        home.model.opened(),
        Some(OpenChat::Chat { title, .. }) if title == "Spotlight indexing"
    ));
    home.settle();
    assert_eq!(
        home.opened.calls.made_of("RenameTask")[0]["title"],
        json!("Spotlight indexing")
    );
    let failed = home.model.failed().expect("a line");
    assert!(
        failed.starts_with("Couldn’t rename “Why is my Mac slow?”."),
        "{failed}"
    );
    assert!(matches!(
        home.model.opened(),
        Some(OpenChat::Chat { title, .. }) if title == "Why is my Mac slow?"
    ));
    let unsent = home.model.title_unsent("c1");
    assert_eq!(
        unsent.as_deref(),
        Some("Spotlight indexing"),
        "to rename it from"
    );
}

#[test]
fn archives_the_chat_open_from_its_options_and_goes_back_home() {
    let home = home();
    home.model.set_open(Some("c1"));
    home.model.archive("c1", None);
    assert_eq!(home.backs.get(), 1);
    home.settle();
    assert_eq!(
        home.opened.calls.made_of("MarkTaskDone")[0]["taskId"],
        json!("c1")
    );
    assert!(!home.rows().contains(&"Why is my Mac slow?".to_owned()));
}

#[test]
fn starts_a_chat_from_the_ask_at_once_and_opens_it_on_its_thread_once_it_has_the_words() {
    let home = home();
    let started = |id: &str, thread: &str| {
        let mut summary = serde_json::to_value(TaskSummary::default()).expect("a summary");
        summary["id"] = json!(id);
        summary["threadId"] = json!(thread);
        summary
    };
    home.opened.calls.answer("StartTask", move |payload| {
        Ok(started(payload["taskId"].as_str().unwrap_or(""), "th_new"))
    });
    home.opened.calls.accept("Send");
    home.opened.calls.refuse("GetThread", refused());
    home.model.start("  Which file is biggest?  ", lead());
    // From the press: listed after the pinned, open in the middle with the person's words.
    let id = home.opens.borrow()[0].clone();
    assert!(id.starts_with("task_"));
    assert_eq!(home.rows()[1], "Which file is biggest?, at work");
    home.model.set_open(Some(&id));
    assert!(matches!(
        home.model.opened(),
        Some(OpenChat::Starting { title, items, .. }) if title == "Which file is biggest?" && items.len() == 1
    ));
    home.settle();
    let made = home.opened.calls.made_of("StartTask");
    assert_eq!(made[0]["chat"], json!(true));
    assert_eq!(made[0]["projectId"], json!(HERE));
    assert_eq!(
        home.opened.calls.made_of("Send")[0]["body"],
        json!("Which file is biggest?")
    );
    assert!(matches!(
        home.model.opened(),
        Some(OpenChat::Chat { thread_id, .. }) if thread_id == "th_new"
    ));
    assert_eq!(home.model.start_failed(), None);
    let _ = &home.board;
}

#[test]
fn brings_the_home_back_with_the_words_in_its_composer_and_says_why_where_a_chat_did_not_start() {
    let home = home();
    home.opened.calls.refuse("StartTask", refused());
    home.model.start("Which file is biggest?", lead());
    let id = home.opens.borrow()[0].clone();
    home.model.set_open(Some(&id));
    home.settle();
    let failed = home.model.start_failed().expect("a line");
    assert!(failed.contains("start"), "{failed}");
    assert_eq!(home.backs.get(), 1);
    assert!(home.rows().iter().all(|row| !row.starts_with("Which file")));
    assert!(
        home.drafts
            .text(draft_key::HOME)
            .contains("Which file is biggest?")
    );
    home.model.dismiss_start();
    assert_eq!(home.model.start_failed(), None);
}

#[test]
fn what_is_written_in_a_chat_that_does_not_start_comes_back_after_the_words_it_began_with() {
    let home = home();
    home.opened.calls.refuse("StartTask", refused());
    home.model.start("Which file is biggest?", lead());
    let id = home.opens.borrow()[0].clone();
    let meanwhile = draft_key::chat(&id);
    home.drafts
        .set_text(&meanwhile, |_| "And which is oldest?".into());
    home.settle();
    assert_eq!(
        home.drafts.text(draft_key::HOME),
        "Which file is biggest?\n\nAnd which is oldest?"
    );
    assert_eq!(home.drafts.text(&meanwhile), "");
}
