//! What the person does from a card (`features/board/useWorkActions.ts`; the renderer's `workActions.test.tsx`). The
//! workspace in small says a task under way or settled, never kept for later, so Keep's own way through is the
//! renderer's to hold; every way back, and Done's and Abandon's way through, are here.
#![cfg(feature = "wip-board")]

mod support;

use std::rc::Rc;

use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_store::wire::CollectionKey;
use althar_window::data::boards::board_snapshot_of;
use althar_window::data::merges::Merges;
use althar_window::features::board::work_actions::{Action, WorkActions};
use althar_window::shared::calls::unmoved_text;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use serde_json::json;
use support::{Opened, opened};

struct View {
    opened: Opened,
    actions: WorkActions,
    project: String,
    task: String,
}

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

/// Runs the store until it reads nothing and the fake has nothing more to send.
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

/// What a change that names a press caused has arrived: the store lets a card's press go once its objects are said
/// anew, or, as with the workspace in small, once it has waited that out.
fn arrived(opened: &Opened) {
    idle(opened);
    opened.runtime.adjust(5_000);
    idle(opened);
}

/// The actions over a project's board as the store holds it, one task on it, under way.
fn view() -> View {
    let opened = opened();
    let project = opened.fake.add_project("kestrel", none());
    let task = opened.fake.add_task(&project, "Add a retry", none());
    opened.fake.deliver();
    for key in [
        CollectionKey::Projects,
        CollectionKey::open(project.clone()),
        CollectionKey::settled(project.clone()),
    ] {
        opened.runtime.start(opened.workspace.synced().hold(key));
    }
    idle(&opened);
    let merges = Merges::new(&opened.scope);
    let actions = WorkActions::new(opened.workspace.clone(), merges, &opened.scope);
    View {
        opened,
        actions,
        project,
        task,
    }
}

impl View {
    /// Where the board shows a task now.
    fn phase(&self, task: &str) -> Option<String> {
        let synced = self.opened.workspace.synced();
        let snapshot = synced.snapshot();
        let board = synced.store().screens().board(&self.project);
        let board = board_snapshot_of(&board.read(&snapshot))?;
        board
            .tasks
            .iter()
            .find(|one| one.task_id == task)
            .map(|one| one.phase.as_str().to_owned())
    }

    /// The command the last call of `tag` was sent under.
    fn command_of(&self, tag: &str) -> String {
        let made = self.opened.calls.made_of(tag);
        let sent = made.last().unwrap_or_else(|| panic!("no {tag} was sent"));
        sent["commandId"].as_str().unwrap_or_default().to_owned()
    }

    /// Starts what a press gave to run, as its screen does.
    fn run(&self, went: BoxedLocal<bool>) -> Rc<std::cell::Cell<Option<bool>>> {
        let said = Rc::new(std::cell::Cell::new(None));
        let to = said.clone();
        self.opened
            .scope
            .detach(async move { to.set(Some(went.await)) });
        self.opened.runtime.run();
        said
    }

    fn failed(&self, task: &str) -> Option<(Action, String)> {
        self.actions
            .failed()
            .get(task)
            .map(|failure| (failure.action, failure.message.clone()))
    }
}

#[test]
fn moves_the_card_from_dones_press_through_a_read_from_before_it_until_what_it_caused_arrives() {
    let view = view();
    assert_eq!(view.phase(&view.task).as_deref(), Some("running"));
    view.opened.calls.accept("MarkTaskDone");
    view.opened.calls.hold("MarkTaskDone");
    let went = view.actions.mark_done(&view.task);
    // In the frame it is pressed, before anything is run: the card is where it goes, and busy.
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert!(view.actions.marks().settling.contains(&view.task));
    let said = view.run(went);
    // A read from before the runtime has it: the card stays where it went.
    view.opened.fake.rename(&view.task, "Add a retry", none());
    idle(&view.opened);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    view.opened.calls.let_go("MarkTaskDone");
    idle(&view.opened);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert_eq!(said.get(), None);
    // What it caused arrives: from then on, the workspace's card says where it is.
    let command = view.command_of("MarkTaskDone");
    view.opened
        .fake
        .settle(&view.task, ChangeOptions::command(command));
    arrived(&view.opened);
    assert_eq!(said.get(), Some(true));
    assert!(!view.actions.marks().settling.contains(&view.task));
    // From then on, the workspace's card says where it is: settled, as it says.
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert!(view.opened.workspace.synced().snapshot().presses.is_empty());
}

#[test]
fn brings_the_card_back_where_the_runtime_answered_but_the_task_didnt_move_saying_so_on_it() {
    let view = view();
    view.opened.calls.accept("MarkTaskDone");
    let said = view.run(view.actions.mark_done(&view.task));
    let command = view.command_of("MarkTaskDone");
    view.opened
        .fake
        .rename(&view.task, "Add a retry", ChangeOptions::command(command));
    arrived(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.phase(&view.task).as_deref(), Some("running"));
    assert_eq!(
        view.failed(&view.task),
        Some((Action::Other, unmoved_text().other.to_owned()))
    );
}

#[test]
fn brings_a_card_back_that_reads_under_way_saying_only_that_it_stays_under_way_says_nothing_of_why()
{
    let view = view();
    view.opened.calls.accept("KeepTaskForLater");
    let went = view.actions.keep(&view.task);
    assert_eq!(view.phase(&view.task).as_deref(), Some("kept"));
    let said = view.run(went);
    let command = view.command_of("KeepTaskForLater");
    view.opened
        .fake
        .rename(&view.task, "Add a retry", ChangeOptions::command(command));
    arrived(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.phase(&view.task).as_deref(), Some("running"));
    assert_eq!(
        view.failed(&view.task),
        Some((Action::Other, unmoved_text().other.to_owned()))
    );
}

#[test]
fn brings_the_card_back_where_the_runtime_refused_saying_why_on_it() {
    let view = view();
    view.opened.calls.refuse(
        "MarkTaskDone",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let went = view.actions.mark_done(&view.task);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    let said = view.run(went);
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.phase(&view.task).as_deref(), Some("running"));
    let (action, why) = view
        .failed(&view.task)
        .unwrap_or_else(|| panic!("it says why"));
    assert_eq!(action, Action::Other);
    assert!(!why.is_empty());
    assert_eq!(view.actions.error(), Some(why));
}

#[test]
fn holds_the_card_where_it_went_when_the_answer_was_lost_until_the_workspace_says_it_ran_never_back_meanwhile()
 {
    let view = view();
    view.opened.calls.accept("MarkTaskDone");
    view.opened.calls.hold("MarkTaskDone");
    let said = view.run(view.actions.mark_done(&view.task));
    assert!(view.opened.calls.lose("MarkTaskDone"));
    idle(&view.opened);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert_eq!(said.get(), None);
    assert!(view.actions.marks().settling.contains(&view.task));
    // The workspace says it ran: it went through after all.
    let command = view.command_of("MarkTaskDone");
    view.opened
        .fake
        .settle(&view.task, ChangeOptions::command(command));
    arrived(&view.opened);
    assert_eq!(said.get(), Some(true));
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert_eq!(view.failed(&view.task), None);
}

#[test]
fn settles_a_row_abandoned_from_up_next_at_once_as_abandoned_and_brings_it_back_where_the_runtime_refused()
 {
    let view = view();
    view.opened.calls.refuse(
        "AbandonTask",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let went = view.actions.abandon(&view.task);
    // At once, as abandoned: Settled says so, not Done.
    let synced = view.opened.workspace.synced();
    let cards = synced
        .store()
        .screens()
        .cards_by_id(std::slice::from_ref(&view.task));
    let card = cards.read(&synced.snapshot()).first().cloned().flatten();
    let task = card.as_ref().and_then(|card| card.task().cloned());
    assert_eq!(
        task.as_ref().map(|task| &task["phase"]),
        Some(&json!("settled"))
    );
    assert_eq!(
        task.as_ref().map(|task| &task["state"]),
        Some(&json!("abandoned"))
    );
    let said = view.run(went);
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(view.phase(&view.task).as_deref(), Some("running"));
}

#[test]
fn keeps_each_of_two_cards_moved_at_once_by_its_own_press_whichever_answers_first() {
    let view = view();
    let other = view
        .opened
        .fake
        .add_task(&view.project, "Fix the limit", none());
    view.opened.fake.deliver();
    arrived(&view.opened);
    assert_eq!(view.phase(&other).as_deref(), Some("running"));
    view.opened.calls.accept("MarkTaskDone");
    view.opened.calls.hold("MarkTaskDone");
    let first = view.run(view.actions.mark_done(&view.task));
    let first_command = view.command_of("MarkTaskDone");
    let second = view.run(view.actions.mark_done(&other));
    let second_command = view.command_of("MarkTaskDone");
    assert_ne!(first_command, second_command);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert_eq!(view.phase(&other).as_deref(), Some("settled"));
    // The second answers first: the first stays where it went.
    assert!(view.opened.calls.let_go_last("MarkTaskDone"));
    view.opened
        .fake
        .settle(&other, ChangeOptions::command(second_command));
    arrived(&view.opened);
    assert_eq!(second.get(), Some(true));
    assert_eq!(first.get(), None);
    assert_eq!(view.phase(&view.task).as_deref(), Some("settled"));
    assert!(view.opened.calls.let_go("MarkTaskDone"));
    view.opened
        .fake
        .settle(&view.task, ChangeOptions::command(first_command));
    arrived(&view.opened);
    assert_eq!(first.get(), Some(true));
}

#[test]
fn keep_it_busy_from_the_press_past_the_answer_until_what_it_caused_arrives() {
    let view = view();
    view.opened.calls.accept("Push");
    let went = view.actions.push(&view.task, "abc123", None);
    assert!(view.actions.marks().pushing.contains(&view.task));
    let said = view.run(went);
    idle(&view.opened);
    // Answered, and still busy: nothing has said what the push did.
    assert!(view.actions.marks().pushing.contains(&view.task));
    assert_eq!(said.get(), None);
    let command = view.command_of("Push");
    view.opened
        .fake
        .rename(&view.task, "Add a retry", ChangeOptions::command(command));
    arrived(&view.opened);
    assert_eq!(said.get(), Some(true));
    assert!(!view.actions.marks().pushing.contains(&view.task));
    assert_eq!(
        view.opened.calls.made_of("Push")[0]["head"],
        json!("abc123")
    );
}

#[test]
fn says_why_a_refused_push_failed_as_a_push_for_its_card_to_offer_again() {
    let view = view();
    view.opened
        .calls
        .refuse("Push", ErrorCode::NotFound(ErrorCodeNotFound::default()));
    let said = view.run(view.actions.push(&view.task, "abc123", None));
    idle(&view.opened);
    assert_eq!(said.get(), Some(false));
    assert_eq!(
        view.failed(&view.task).map(|(action, _)| action),
        Some(Action::Push)
    );
    // Tried again, its failure is cleared from the press.
    view.opened.calls.accept("Push");
    let _again = view.actions.push(&view.task, "abc123", None);
    assert_eq!(view.failed(&view.task), None);
    let _ = words();
}
