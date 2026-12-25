//! What a thread's rows are drawn from, for each to be taken from the last frame while it is as it was
//! (`VirtualBlocks::drawn_from`): an agent's words, twenty times a second, then draw the row they are in and not every turn
//! in view.

use std::rc::{Rc, Weak};

use althar_contract::ArtifactItemContent;
use jiff::Timestamp;

use super::blocks::Block;
use super::parts::Part;
use crate::model::moved_but_the_clock;
use crate::shared::words::clock;

/// What every row is drawn from beside its own block: a thread's head and items as they are held, and all that can have
/// changed what else a row reads. What streams on the thread isn't among it, as it shows in the blocks alone.
///
/// It knows them, and doesn't hold them: a row far from the view keeps what it was measured from for as long as its thread
/// is open, and each page read before it, or change to it, makes them anew.
pub struct RowsOf<H, I> {
    head: Weak<H>,
    items: Weak<I>,
    /// How often the thread's view was told that something changed, and how often any model said so: not that the time did,
    /// which each row says for itself ([`Times`]).
    told: u64,
    moved: u64,
    pending: bool,
}

impl<H, I> RowsOf<H, I> {
    pub fn new(head: &Rc<H>, items: &Rc<I>, told: u64, pending: bool) -> Rc<RowsOf<H, I>> {
        Rc::new(RowsOf {
            head: Rc::downgrade(head),
            items: Rc::downgrade(items),
            told,
            moved: moved_but_the_clock(),
            pending,
        })
    }
}

impl<H, I> PartialEq for RowsOf<H, I> {
    fn eq(&self, other: &RowsOf<H, I>) -> bool {
        Weak::ptr_eq(&self.head, &other.head)
            && Weak::ptr_eq(&self.items, &other.items)
            && (self.told, self.moved) == (other.told, other.moved)
            && self.pending == other.pending
    }
}

/// What a row says of the time as it is drawn, beside the words its block was made with: another as those words are, and not
/// as the clock ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub words: Vec<String>,
    /// The tick it was drawn at, where what it draws reads the clock in ways only it knows.
    pub tick: Option<i64>,
}

impl Times {
    /// What `block` says, drawn at `tick`, which is `now`; `when` says how long ago an artifact's newest version was drawn.
    /// Whatever of a block's drawing reads the time (`Draws::now`), or is a card with a clock of its own, is said here.
    pub fn of(
        block: &Block,
        tick: i64,
        now: Timestamp,
        when: impl Fn(&ArtifactItemContent) -> Option<String>,
    ) -> Times {
        match block {
            Block::Lines(lines) => Times::said(
                (lines.lines.iter())
                    .filter_map(|line| line.at.as_ref())
                    .map(|at| clock(at, now)),
            ),
            Block::Draft { draft, .. } => {
                Times::said((draft.waiting_until.iter()).map(|until| clock(until, now)))
            }
            Block::Artifact { artifact, .. } => Times::said(when(artifact)),
            Block::Turn(turn) => Times::of_parts(&turn.parts, when),
            // A task's card says when it starts, when its limit resets and when it was last heard from.
            Block::Card { .. } => Times::each(tick),
            _ => Times::default(),
        }
    }

    /// The same of an agent's parts.
    pub fn of_parts<'a>(
        parts: impl IntoIterator<Item = &'a Part>,
        when: impl Fn(&ArtifactItemContent) -> Option<String>,
    ) -> Times {
        Times::said(parts.into_iter().filter_map(|part| match part {
            Part::Artifact { artifact, .. } => when(artifact),
            _ => None,
        }))
    }

    fn said(words: impl IntoIterator<Item = String>) -> Times {
        Times {
            words: words.into_iter().collect(),
            tick: None,
        }
    }

    /// Said anew at every tick.
    pub fn each(tick: i64) -> Times {
        Times {
            tick: Some(tick),
            ..Times::default()
        }
    }
}

/// What a thread was last made of, for it to be made again only as any of it moves. It knows its head and items as
/// [`RowsOf`] does: another list made where one let go of was is another.
pub struct MadeOf<H, I> {
    pub head: Weak<H>,
    pub items: Weak<I>,
    /// Counts each press shown and the like, and each word streamed or line printed.
    pub heard: (u64, u64),
    pub pending: bool,
    pub tick: i64,
}

impl<H, I> MadeOf<H, I> {
    /// Whether all but what streams is as it was.
    pub fn but_streams(&self, now: &MadeOf<H, I>) -> bool {
        Weak::ptr_eq(&self.head, &now.head)
            && Weak::ptr_eq(&self.items, &now.items)
            && self.heard.0 == now.heard.0
            && (self.pending, self.tick) == (now.pending, now.tick)
    }
}

impl<H, I> PartialEq for MadeOf<H, I> {
    fn eq(&self, other: &MadeOf<H, I>) -> bool {
        self.but_streams(other) && self.heard.1 == other.heard.1
    }
}

#[cfg(test)]
mod tests {
    use althar_store::testing::TestRuntime;

    use super::*;
    use crate::model::Scope;
    use crate::shared::thread::lines::fold_lines::{Act, Line, LinesBlock};

    #[test]
    fn rows_are_as_they_were_until_what_they_are_drawn_from_is_another() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let rows = RowsOf::new(&head, &items, 1, false);
        assert!(rows == RowsOf::new(&head, &items, 1, false));
        // Read again, though it says the same.
        assert!(rows != RowsOf::new(&Rc::new("head"), &items, 1, false));
        assert!(rows != RowsOf::new(&head, &Rc::new(vec![1]), 1, false));
        assert!(rows != RowsOf::new(&head, &items, 2, false));
        assert!(rows != RowsOf::new(&head, &items, 1, true));
    }

    #[test]
    fn the_time_moving_alone_moves_no_row() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let (scope, _) = Scope::counted(TestRuntime::new().runtime());
        let rows = || RowsOf::new(&head, &items, 1, false);
        let was = rows();
        scope.ticked();
        assert!(was == rows());
        scope.changed();
        assert!(was != rows());
    }

    #[test]
    fn a_row_says_the_time_as_its_words_do() {
        let now = |at: &str| at.parse::<Timestamp>().unwrap();
        let artifact = Block::Artifact {
            id: "a".into(),
            artifact: serde_json::from_value(serde_json::json!({
                "taskId": "task_1", "projectId": "project_1", "title": "Drawing", "threadId": "thread_1",
            }))
            .unwrap(),
        };
        let at = |tick, words: &str| {
            Times::of(&artifact, tick, now("2026-12-24T10:00:00Z"), |_| {
                Some(words.to_owned())
            })
        };
        assert_eq!(at(1, "5m ago"), at(2, "5m ago"));
        assert_ne!(at(1, "5m ago"), at(1, "6m ago"));

        let line = |at: &str| {
            Block::Lines(LinesBlock {
                id: "lines".into(),
                lines: vec![Line {
                    id: "line".into(),
                    act: Act::Retried,
                    on: Vec::new(),
                    links: Vec::new(),
                    times: 1,
                    at: Some(at.to_owned()),
                    note: None,
                    going: None,
                    more: None,
                }],
                now: None,
            })
        };
        let said =
            |tick, when: &str| Times::of(&line("2026-12-24T10:00:00Z"), tick, now(when), |_| None);
        assert_eq!(
            said(1, "2026-12-24T10:01:00Z"),
            said(2, "2026-12-24T10:02:00Z")
        );
        // Another day, it says its date.
        assert_ne!(
            said(1, "2026-12-24T10:01:00Z"),
            said(1, "2026-12-27T10:01:00Z")
        );
        assert_eq!(
            Times::of(
                &Block::Interrupted { id: "i".into() },
                1,
                now("2026-12-24T10:00:00Z"),
                |_| None
            ),
            Times::default()
        );
        assert_ne!(Times::each(1), Times::each(2));
    }

    #[test]
    fn rows_let_go_of_what_they_were_drawn_from_and_know_no_other_for_it() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let rows = RowsOf::new(&head, &items, 1, false);
        let was = Rc::downgrade(&items);
        drop(items);
        assert!(was.upgrade().is_none());
        for _ in 0..8 {
            assert!(rows != RowsOf::new(&head, &Rc::new(vec![1]), 1, false));
        }
    }

    #[test]
    fn a_thread_is_made_again_as_anything_moves_and_only_a_word_is_told_apart() {
        let (head, items) = (Rc::new("head"), Rc::new(vec![1]));
        let made = |heard, pending, tick| MadeOf {
            head: Rc::downgrade(&head),
            items: Rc::downgrade(&items),
            heard,
            pending,
            tick,
        };
        let was = made((1, 1), false, 7);
        assert!(was == made((1, 1), false, 7));
        assert!(was != made((1, 2), false, 7) && was.but_streams(&made((1, 2), false, 7)));
        assert!(!was.but_streams(&made((2, 1), false, 7)));
        assert!(!was.but_streams(&made((1, 1), true, 7)));
        assert!(!was.but_streams(&made((1, 1), false, 8)));
    }

    #[test]
    fn a_thread_is_made_again_of_items_where_others_were_let_go_of() {
        let head = Rc::new("head");
        let made = |items: &Rc<Vec<i32>>| MadeOf {
            head: Rc::downgrade(&head),
            items: Rc::downgrade(items),
            heard: (1, 1),
            pending: false,
            tick: 7,
        };
        for at in 0..64 {
            let was = made(&Rc::new(vec![at]));
            assert!(was != made(&Rc::new(vec![at, at])));
        }
    }
}
