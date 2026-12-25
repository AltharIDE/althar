//! What waits on the person in each project, as the bar's dots and Home's count say it. The runtime's own count stands
//! but while a merge pressed in the window is under way: until it settles, that task is in progress, so its project is
//! counted as its board counts it, the press over its cards (the renderer's `yoursByProject`, in `useTabs.ts`). The
//! cards are held for that long, whichever screen the person goes to meanwhile.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use althar_client::Workspace;
use althar_store::wire::CollectionKey;

use crate::data::boards::board_snapshot_of;
use crate::data::held::Holds;
use crate::data::merges::{Merges, ShownTask};
use crate::features::board::lanes::{lanes_of, yours_of};

pub struct Yours {
    workspace: Rc<Workspace>,
    merges: Merges,
    holds: Holds,
}

impl Yours {
    /// Of `workspace`, `merges` the window's own.
    pub fn new(workspace: Rc<Workspace>, merges: Merges) -> Yours {
        Yours {
            holds: Holds::new(workspace.clone()),
            workspace,
            merges,
        }
    }

    /// Whether it is `workspace`'s: one connected again is another.
    pub fn of(&self, workspace: &Rc<Workspace>) -> bool {
        Rc::ptr_eq(&self.workspace, workspace)
    }

    /// Whether some project's count is its board's now, which moves with its tasks.
    pub fn counts_by_board(&self) -> bool {
        !self.merges.under_way().is_empty()
    }

    /// The projects with a merge under way, by id, each with how many wait in it: every other's count is the runtime's.
    pub fn counts(&mut self) -> HashMap<String, usize> {
        let pressed = self.merges.under_way();
        if pressed.is_empty() {
            self.holds.set(Vec::new());
            return HashMap::new();
        }
        let synced = self.workspace.synced();
        let snapshot = synced.snapshot();
        let within: BTreeSet<&str> = pressed
            .iter()
            .filter_map(|task| snapshot.cards.get(task)?.project_id())
            .collect();
        let mut held = Vec::new();
        let mut counts = HashMap::new();
        for id in within {
            let stored = synced.store().screens().board(id).read(&snapshot);
            let Some(board) = board_snapshot_of(&stored) else {
                held.push(CollectionKey::open(id));
                continue;
            };
            let tasks: Vec<ShownTask> = (board.tasks.iter()).map(ShownTask::from).collect();
            let merges = self.merges.merging(&tasks);
            // Settled, or taken back: the runtime's count has it.
            if merges.merging.is_empty() {
                continue;
            }
            held.push(CollectionKey::open(id));
            let lanes = lanes_of(&board, &merges.merging, &merges.queuing);
            counts.insert(id.to_owned(), yours_of(&lanes));
        }
        self.holds.set(held);
        counts
    }
}
