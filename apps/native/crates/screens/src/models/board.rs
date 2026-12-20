//! A project's board, as a placeholder lists it (the renderer's `features/board`): its open tasks, oldest first, then
//! its settled ones, newest first, each opening its conversation.

use althar_store::screens::Board;
use althar_store::store::Snapshot;
use althar_store::wire::CollectionKey;

use super::home::{TaskRow, name_of, task_of};

/// What a project's board shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BoardView {
    /// The project's name, once the projects are read.
    pub name: Option<String>,
    pub open: Vec<TaskRow>,
    pub settled: Vec<TaskRow>,
    /// How many tasks it has settled, as it is listed.
    pub settled_total: Option<i64>,
    /// Its open cards are read, or failed, or the workspace has no such project.
    pub ready: bool,
    pub missing: bool,
}

/// The collections a board holds while it shows: its open and settled cards, and the projects, for its name.
pub fn board_wants(project_id: &str) -> Vec<CollectionKey> {
    vec![
        CollectionKey::Projects,
        CollectionKey::open(project_id),
        CollectionKey::settled(project_id),
    ]
}

pub fn board_view(project_id: &str, board: &Board, snapshot: &Snapshot) -> BoardView {
    let rows = |cards: &[althar_store::store::Shown]| {
        cards
            .iter()
            .filter_map(|card| task_of(card, snapshot))
            .collect::<Vec<_>>()
    };
    BoardView {
        name: snapshot
            .projects
            .get(project_id)
            .map(|project| name_of(project)),
        open: rows(&board.open),
        settled: rows(&board.settled),
        settled_total: board.settled_total,
        ready: board.open_held.read || board.open_held.failed || board.open_held.missing,
        missing: board.open_held.missing,
    }
}
