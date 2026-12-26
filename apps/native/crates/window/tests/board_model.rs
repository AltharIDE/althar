//! A project's board as its view model has it (`features/board/useBoard.ts`; the renderer's `board.test.tsx`, its cases
//! of what the model reads and what the line's presses say).

mod support;

use std::rc::Rc;

use althar_contract::{ErrorCode, ErrorCodeNotFound};
use althar_store::sync::GATHER;
use althar_store::testing::ChangeOptions;
use althar_window::data::merges::Merges;
use althar_window::features::board::arrived::Arrived;
use althar_window::features::board::model::BoardModel;
use althar_window::state::Saved;
use serde_json::json;
use support::{Opened, opened};

fn none() -> ChangeOptions {
    ChangeOptions::default()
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
    model: BoardModel,
    task: String,
}

fn view() -> View {
    let opened = opened();
    let project = opened.fake.add_project("kestrel", none());
    let task = opened.fake.add_task(&project, "Add a retry", none());
    opened.fake.deliver();
    let model = BoardModel::new(
        opened.workspace.clone(),
        &project,
        Merges::new(&opened.scope),
        Rc::new(Arrived::new(Saved::in_memory())),
        &opened.scope,
    );
    View {
        opened,
        model,
        task,
    }
}

impl View {
    fn run(
        &self,
        went: futures_lite::future::BoxedLocal<bool>,
    ) -> Rc<std::cell::Cell<Option<bool>>> {
        let said = Rc::new(std::cell::Cell::new(None));
        let to = said.clone();
        self.opened
            .scope
            .detach(async move { to.set(Some(went.await)) });
        idle(&self.opened);
        said
    }
}

#[test]
fn shows_nothing_before_its_cards_are_read_then_the_projects_work() {
    let mut view = view();
    // Unread is not empty: nothing shows until the board is read.
    assert!(view.model.board().is_none());
    view.model.set_shown(true);
    idle(&view.opened);
    view.model.refresh();
    let board = view
        .model
        .board()
        .unwrap_or_else(|| panic!("the board, read"));
    let tasks: Vec<&str> = board
        .tasks
        .iter()
        .map(|task| task.task_id.as_str())
        .collect();
    assert_eq!(tasks, [view.task.as_str()]);
    assert!(!view.model.more_settled());
    assert_eq!(view.model.error(), None);
    // The same board while the store's is: read once, not made again for each draw.
    assert!(Rc::ptr_eq(
        &board,
        &view.model.board().unwrap_or_else(|| panic!("the board"))
    ));
    // Nothing is said to have moved, and so nothing drawn, for a move of the store that isn't this board's.
    let moved = althar_window::model::moved();
    assert!(!view.model.refresh());
    assert_eq!(althar_window::model::moved(), moved);
}

#[test]
fn says_why_a_change_to_the_line_failed_on_the_line_until_the_next_is_pressed() {
    let mut view = view();
    view.model.set_shown(true);
    idle(&view.opened);
    view.opened.calls.refuse(
        "MoveInLine",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let went = view.run(view.model.move_in_line(vec![(view.task.clone(), 0)]));
    assert_eq!(went.get(), Some(false));
    assert!(view.model.line_failed().is_some_and(|why| !why.is_empty()));
    assert_eq!(view.opened.calls.made_of("MoveInLine")[0]["to"], json!(0));
    // The next press of the line clears it, from the press.
    view.opened.calls.accept("LineOldestFirst");
    let _next = view.model.oldest_first();
    assert_eq!(view.model.line_failed(), None);
}

#[test]
fn moves_tasks_in_the_line_one_after_the_other_and_none_past_one_refused() {
    let mut view = view();
    view.model.set_shown(true);
    idle(&view.opened);
    let moves = || vec![("first".to_owned(), 1), ("second".to_owned(), 2)];
    view.opened.calls.accept("MoveInLine");
    let went = view.run(view.model.move_in_line(moves()));
    assert_eq!(went.get(), Some(true));
    let made: Vec<(serde_json::Value, serde_json::Value)> =
        (view.opened.calls.made_of("MoveInLine").iter())
            .map(|call| (call["taskId"].clone(), call["to"].clone()))
            .collect();
    assert_eq!(
        made,
        [(json!("first"), json!(1)), (json!("second"), json!(2))]
    );
    // The first refused, the second is never sent.
    view.opened.calls.refuse(
        "MoveInLine",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let went = view.run(view.model.move_in_line(moves()));
    assert_eq!(went.get(), Some(false));
    assert_eq!(view.opened.calls.made_of("MoveInLine").len(), 3);
}

#[test]
fn starts_a_task_anyway_from_the_press_and_takes_it_back_quietly_where_nothing_of_it_waited() {
    let mut view = view();
    view.model.set_shown(true);
    idle(&view.opened);
    // Nothing of it waited any more: its press goes back, and nothing is said.
    view.opened
        .calls
        .answer("StartAnyway", |_| Ok(json!(false)));
    let went = view.run(view.model.start_anyway(&view.task));
    assert_eq!(went.get(), Some(true));
    assert_eq!(view.model.line_failed(), None);
    assert!(view.opened.workspace.synced().snapshot().presses.is_empty());
    // Refused, it says why on the line.
    view.opened.calls.refuse(
        "StartAnyway",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let went = view.run(view.model.start_anyway(&view.task));
    assert_eq!(went.get(), Some(false));
    assert!(view.model.line_failed().is_some());
}

#[test]
fn closes_a_settled_tasks_pull_request_busy_while_it_goes_and_says_on_its_row_what_the_host_refused()
 {
    let view = view();
    let url = "https://github.test/kestrel/api/pull/1";
    view.opened.calls.refuse(
        "ClosePullRequest",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let going = view.model.close_pull_request(&view.task, url);
    assert!(view.model.closing().busy.contains(&view.task));
    assert_eq!(view.run(going).get(), Some(false));
    let closing = view.model.closing();
    assert!(closing.busy.is_empty());
    let why = &closing.failed[&view.task];
    assert!(!why.is_empty());
    // Its branch on the host stays, and pressed again, what the last one said goes.
    let asked = &view.opened.calls.made_of("ClosePullRequest")[0];
    assert_eq!(asked["url"], json!(url));
    assert_eq!(asked["deleteBranch"], json!(false));
    view.opened
        .calls
        .answer("ClosePullRequest", |_| Ok(json!({ "branch": null })));
    let went = view.run(view.model.close_pull_request(&view.task, url));
    assert_eq!(went.get(), Some(true));
    assert_eq!(view.model.closing(), Default::default());
}

#[test]
fn closes_two_pull_requests_at_once_each_row_busy_until_its_own_is_done() {
    let view = view();
    view.opened.calls.refuse(
        "ClosePullRequest",
        ErrorCode::NotFound(ErrorCodeNotFound::default()),
    );
    let first = view
        .model
        .close_pull_request("one", "https://github.test/kestrel/api/pull/1");
    let second = view
        .model
        .close_pull_request("two", "https://github.test/kestrel/api/pull/2");
    view.run(first);
    let closing = view.model.closing();
    assert!(!closing.busy.contains("one") && closing.busy.contains("two"));
    view.run(second);
    let closing = view.model.closing();
    assert!(closing.busy.is_empty());
    assert!(closing.failed.contains_key("one") && closing.failed.contains_key("two"));
}
