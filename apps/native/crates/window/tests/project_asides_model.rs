//! A project's asides as their view model has them (`features/project/Asides.tsx`): a move on one shown from its press and
//! back with why where it didn't go through, and a new one from + to its first words.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{
    ErrorCode, ErrorCodeNotFound, PlanStep, PlanStepKey, TaskSummary, ThreadItem,
};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_window::data::merges::Merges;
use althar_window::features::board::arrived::Arrived;
use althar_window::features::board::lanes::{Task, lanes_of};
use althar_window::features::board::model::BoardModel;
use althar_window::features::project::asides::AsideOpen;
use althar_window::features::project::asides_model::{AsideWays, AsidesModel, Seen, Unsaid};
use althar_window::shared::composer::attachments::Outgoing;
use althar_window::shared::items::images::sent_of;
use althar_window::state::Saved;
use serde_json::json;
use support::{Opened, opened};

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

fn refused() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

fn lead(model: &str) -> PlanStep {
    PlanStep {
        agent_id: "claude".into(),
        effort: None,
        key: PlanStepKey::Implement,
        model: Some(model.into()),
        skipped: false,
        extra: Default::default(),
    }
}

fn idle(opened: &Opened) {
    let mut quiet = 0;
    for _ in 0..2_000 {
        opened.runtime.run();
        let busy = opened.workspace.synced().busy();
        if busy.gathering {
            quiet = 0;
            opened.runtime.adjust(GATHER);
        } else if !busy.reading && opened.fake.drained() {
            quiet += 1;
            if quiet >= 8 {
                return;
            }
        } else {
            quiet = 0;
        }
        opened.runtime.adjust(1);
    }
    panic!("the store never settled");
}

struct View {
    opened: Opened,
    board: RefCell<BoardModel>,
    asides: AsidesModel,
    task: String,
    /// Where the person was taken: to a task's thread, or back from one.
    went: Rc<RefCell<Vec<String>>>,
}

/// A project with one aside on Scratch, its board read.
fn view() -> View {
    let opened = opened();
    let project = opened.fake.add_project("kestrel", none());
    let task = opened
        .fake
        .add_task(&project, "Which file holds the retry?", none());
    opened.fake.set_scratch(&task, true, none());
    opened.fake.deliver();
    let mut board = BoardModel::new(
        opened.workspace.clone(),
        &project,
        Merges::new(&opened.scope),
        Rc::new(Arrived::new(Saved::in_memory())),
        &opened.scope,
    );
    board.set_shown(true);
    let went: Rc<RefCell<Vec<String>>> = Rc::default();
    let (to, back) = (went.clone(), went.clone());
    let asides = AsidesModel::new(
        opened.workspace.clone(),
        &project,
        AsideWays {
            on_task: Rc::new(move |thread| to.borrow_mut().push(format!("to {thread}"))),
            on_task_refused: Rc::new(move |thread| {
                back.borrow_mut().push(format!("back from {thread}"))
            }),
        },
        &opened.scope,
    );
    let view = View {
        opened,
        board: RefCell::new(board),
        asides,
        task,
        went,
    };
    view.settle();
    view
}

impl View {
    /// What the board says now, given to the asides as their screen does.
    fn see(&self) {
        let mut board = self.board.borrow_mut();
        board.refresh();
        let snapshot = board.board().expect("the board, read");
        let scratch = lanes_of(&snapshot, &Default::default(), &Default::default()).scratch;
        self.asides.see(Seen {
            lead: Some(lead("small")),
            tasks: snapshot.tasks.iter().cloned().map(Task::from).collect(),
            board: Some(snapshot),
            scratch,
        });
    }

    fn settle(&self) {
        idle(&self.opened);
        self.see();
    }

    /// What a change that names a press caused has arrived, or the store has waited that out.
    fn arrived(&self) {
        idle(&self.opened);
        self.opened.runtime.adjust(5_000);
        self.settle();
    }

    /// The asides on Scratch, by title, as the board shows them.
    fn scratch(&self) -> Vec<String> {
        self.see();
        let board = self.board.borrow().board().expect("the board, read");
        let lanes = lanes_of(&board, &Default::default(), &Default::default());
        (lanes.scratch.iter())
            .map(|one| one.title.clone())
            .collect()
    }

    fn thread(&self) -> String {
        self.opened.fake.thread_of(&self.task)
    }

    fn aside(&self) -> AsideOpen {
        AsideOpen::Aside {
            task_id: self.task.clone(),
            thread_id: self.thread(),
        }
    }

    fn say(&self, words: &str) -> Rc<RefCell<Option<Result<(), Unsaid>>>> {
        self.say_with(words, &Outgoing::default())
    }

    fn say_with(
        &self,
        words: &str,
        outgoing: &Outgoing,
    ) -> Rc<RefCell<Option<Result<(), Unsaid>>>> {
        let said = Rc::new(RefCell::new(None));
        let (to, saying) = (said.clone(), self.asides.say(words, words, outgoing));
        self.opened
            .scope
            .detach(async move { *to.borrow_mut() = Some(saying.await) });
        said
    }
}

fn started(id: &str, thread: &str) -> serde_json::Value {
    let mut summary = serde_json::to_value(TaskSummary::default()).expect("a summary");
    summary["id"] = json!(id);
    summary["threadId"] = json!(thread);
    summary
}

#[test]
fn clears_an_aside_from_the_press_and_gives_the_pane_back_to_the_coordinator() {
    let view = view();
    view.asides.pick(Some(&view.task));
    assert_eq!(view.asides.open(), view.aside());
    view.opened.calls.accept("MarkTaskDone");
    view.asides.clear(std::slice::from_ref(&view.task));
    assert_eq!(view.asides.open(), AsideOpen::Coordinator);
    assert!(view.scratch().is_empty());
    assert!(view.asides.moves().moving().contains(&view.task));
    // What it caused arrives: settled, and nothing of it came back.
    idle(&view.opened);
    let command = view.opened.calls.made_of("MarkTaskDone")[0]["commandId"].clone();
    let command = command.as_str().expect("its command");
    (view.opened.fake).settle(&view.task, ChangeOptions::command(command));
    view.opened.fake.deliver();
    view.arrived();
    assert!(view.scratch().is_empty());
    assert_eq!(view.asides.moves().failed(), None);
    assert!(view.asides.moves().moving().is_empty());
}

#[test]
fn brings_back_an_aside_that_could_not_be_cleared_with_why_until_it_is_dismissed() {
    let view = view();
    view.opened.calls.refuse("MarkTaskDone", refused());
    view.asides.clear(std::slice::from_ref(&view.task));
    assert!(view.scratch().is_empty());
    view.settle();
    assert_eq!(view.scratch(), ["Which file holds the retry?"]);
    let failed = view.asides.moves().failed().expect("why");
    assert!(failed.contains("Which file holds the retry?"), "{failed}");
    assert!(view.asides.moves().moving().is_empty());
    view.asides.moves().dismiss();
    assert_eq!(view.asides.moves().failed(), None);
}

#[test]
fn makes_an_aside_a_task_from_the_press_and_takes_the_person_to_it() {
    let view = view();
    view.asides.pick(Some(&view.task));
    assert!(view.asides.movable());
    view.opened.calls.accept("ShelveTask");
    view.asides.make_task(&view.task);
    assert_eq!(view.asides.open(), AsideOpen::Coordinator);
    assert!(view.scratch().is_empty());
    assert_eq!(*view.went.borrow(), [format!("to {}", view.thread())]);
    idle(&view.opened);
    let made = view.opened.calls.made_of("ShelveTask");
    assert_eq!(made[0]["taskId"], json!(view.task));
    assert_eq!(made[0]["shelf"], json!(null));
    let command = made[0]["commandId"].as_str().expect("its command");
    (view.opened.fake).set_scratch(&view.task, false, ChangeOptions::command(command));
    view.opened.fake.deliver();
    view.arrived();
    assert_eq!(view.asides.moves().failed(), None);
    assert_eq!(view.went.borrow().len(), 1);
}

#[test]
fn brings_the_person_back_to_an_aside_that_could_not_be_made_a_task() {
    let view = view();
    view.asides.pick(Some(&view.task));
    view.opened.calls.refuse("ShelveTask", refused());
    view.asides.make_task(&view.task);
    view.settle();
    assert_eq!(view.scratch(), ["Which file holds the retry?"]);
    assert_eq!(view.asides.open(), view.aside());
    let thread = view.thread();
    assert_eq!(
        *view.went.borrow(),
        [format!("to {thread}"), format!("back from {thread}")]
    );
    assert!(view.asides.moves().failed().is_some());
}

#[test]
fn starts_a_new_aside_from_plus_and_sends_its_first_words_under_what_it_quotes() {
    let view = view();
    view.opened.calls.answer("StartTask", |payload| {
        Ok(started(payload["taskId"].as_str().unwrap_or(""), "th_new"))
    });
    for call in ["Send", "RenameTask", "SetModel"] {
        view.opened.calls.accept(call);
    }
    view.opened.calls.refuse("GetThread", refused());
    view.asides.begin(Some("It retries once.".into()));
    // Open from the press, on the coordinator's composer's pick, its thread on its way.
    let AsideOpen::New {
        task_id, thread_id, ..
    } = view.asides.open()
    else {
        panic!("a new aside, open")
    };
    assert_eq!(thread_id, None);
    assert_eq!(view.asides.first().as_deref(), Some(task_id.as_str()));
    assert_eq!(view.asides.lead(), Some(lead("small")));
    // A pick in its composer is its own.
    view.asides.choose(lead("large"));
    assert_eq!(view.asides.lead(), Some(lead("large")));
    // The words, and what it is called, show from the press; said again meanwhile, they go nowhere.
    let said = view.say("  Which file?  ");
    assert_eq!(view.asides.title().as_deref(), Some("Which file?"));
    let shown = view.asides.items();
    assert!(
        matches!(&shown[..], [ThreadItem::UserMessageItem(said)] if said.content.text == "> It retries once.\n\nWhich file?")
    );
    let again = view.say("Which file?");
    idle(&view.opened);
    assert!(matches!(&*again.borrow(), Some(Err(Unsaid::Nowhere))));
    assert!(matches!(&*said.borrow(), Some(Ok(()))));
    let made = view.opened.calls.made_of("StartTask");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["chat"], json!(true));
    assert_eq!(made[0]["title"], json!(""));
    assert_eq!(made[0]["steps"][0]["model"], json!("small"));
    // On the lead picked since: its model goes first, then the words.
    assert_eq!(
        view.opened.calls.made_of("SetModel")[0]["model"],
        json!("large")
    );
    let sent = view.opened.calls.made_of("Send");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["threadId"], json!("th_new"));
    assert_eq!(sent[0]["body"], json!("> It retries once.\n\nWhich file?"));
    assert_eq!(
        view.opened.calls.made_of("RenameTask")[0]["title"],
        json!("Which file?")
    );
    assert_eq!(
        view.asides.open(),
        AsideOpen::Aside {
            task_id: task_id.clone(),
            thread_id: "th_new".into()
        }
    );
    // Its one pill stays first until the board has its first exchange.
    view.see();
    assert_eq!(view.asides.first(), Some(task_id));
}

#[test]
fn starts_one_again_with_its_words_where_plus_could_not_and_says_so_where_that_fails_too() {
    let view = view();
    view.opened.calls.refuse("StartTask", refused());
    view.asides.begin(None);
    idle(&view.opened);
    let said = view.say("Which file?");
    idle(&view.opened);
    assert!(matches!(&*said.borrow(), Some(Err(Unsaid::Failed(_)))));
    assert!(view.asides.items().is_empty());
    let made = view.opened.calls.made_of("StartTask");
    assert_eq!(made.len(), 2);
    assert_eq!(made[1]["title"], json!("Which file?"));
    assert_eq!(made[1]["description"], json!("Which file?"));
    assert!(matches!(view.asides.open(), AsideOpen::New { .. }));
}

#[test]
fn starts_one_again_with_its_words_and_leaves_the_person_where_they_went_meanwhile() {
    let view = view();
    view.opened.calls.refuse("StartTask", refused());
    view.asides.begin(None);
    idle(&view.opened);
    // Its start again is on its way as they go to another.
    view.opened
        .calls
        .answer("StartTask", |_| Ok(started("task_again", "thread_again")));
    let said = view.say("Which file?");
    view.asides.pick(Some(&view.task));
    idle(&view.opened);
    assert!(matches!(&*said.borrow(), Some(Ok(()))));
    assert_eq!(view.asides.open(), view.aside());
}

/// A picture pasted in the composer, as it goes.
fn picture() -> Outgoing {
    let picture = json!({
        "digest": "d1", "mediaType": "image/png", "name": "Pasted image", "width": 2, "height": 2,
        "bytes": 24,
    });
    Outgoing {
        sent: vec![sent_of(Some("iVBORw=="), "d1", "Pasted image")],
        pictures: vec![serde_json::from_value(picture).expect("a picture")],
        ..Outgoing::default()
    }
}

#[test]
fn a_picture_goes_with_the_first_words_of_a_new_aside_or_without_any() {
    let view = view();
    view.opened
        .calls
        .answer("StartTask", |_| Ok(started("task_n", "thread_n")));
    view.opened.calls.answer("Send", |_| Ok(json!(null)));
    view.opened.calls.answer("RenameTask", |_| Ok(json!(null)));
    view.asides.begin(None);
    idle(&view.opened);
    let said = view.say_with("", &picture());
    assert_eq!(view.asides.title().as_deref(), Some("Pasted image"));
    idle(&view.opened);
    assert!(matches!(&*said.borrow(), Some(Ok(()))));
    let sent = &view.opened.calls.made_of("Send")[0];
    assert_eq!(sent["threadId"], json!("thread_n"));
    assert_eq!(sent["images"][0]["name"], json!("Pasted image"));
}

#[test]
fn a_picture_goes_after_the_start_where_plus_could_not_start_it() {
    let view = view();
    view.opened.calls.refuse("StartTask", refused());
    view.opened.calls.answer("Send", |_| Ok(json!(null)));
    view.opened.calls.answer("RenameTask", |_| Ok(json!(null)));
    view.asides.begin(None);
    idle(&view.opened);
    view.opened
        .calls
        .answer("StartTask", |_| Ok(started("task_again", "thread_again")));
    let said = view.say_with("Why so wide?", &picture());
    idle(&view.opened);
    assert!(matches!(&*said.borrow(), Some(Ok(()))));
    // A start carries words alone: these go with the picture.
    let made = view.opened.calls.made_of("StartTask");
    assert_eq!(made[1].get("description"), None);
    let sent = &view.opened.calls.made_of("Send")[0];
    assert_eq!(sent["threadId"], json!("thread_again"));
    assert_eq!(sent["images"][0]["name"], json!("Pasted image"));
    assert!(
        matches!(view.asides.open(), AsideOpen::Aside { task_id, .. } if task_id == "task_again")
    );
}
