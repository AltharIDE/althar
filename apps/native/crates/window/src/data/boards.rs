//! A project's board and Home as the window's store holds them, in the shapes their screens draw (the renderer's
//! `data/boards.ts`): a board's tasks and calls ([`BoardSnapshot`]), Home's across the projects ([`HomeTask`],
//! [`HomeCall`]). What the store holds shows at once; nothing shows before the first read, never an empty board; a read
//! that failed, or a project the workspace hasn't, says so.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Weak},
};

use althar_client::{Failed, Workspace};
use althar_contract::{
    ApiError, BoardCall, BoardSnapshot, BoardTask, CheckoutWait, ErrorCode, ErrorCodeNotFound,
    ErrorCodeNotFoundWhat, HeardBoardCall, HomeCall, HomeTask, Queued,
};
use althar_store::screens::{Board, HeldPart, HomeScreen};
use althar_store::store::Shown;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::shared::tasks::waiting::Placed;

/// Why what a screen holds of the store doesn't show.
#[derive(Clone, Debug)]
pub enum HeldError {
    /// Its read failed, or the workspace has none of it: said as the workspace said why.
    Said(String),
    /// The workspace answered, but with what the store can't hold, as a newer workspace's, or still short of what was
    /// asked: the store asks again in a moment. A screen says it in words that ask the person to update this one.
    Unreadable,
}

impl HeldError {
    /// What a screen says of it. The renderer writes the sentence for what can't be read where it is said too
    /// (`UNREADABLE`, `data/boards.ts`): it is said before any words are read.
    pub fn words(&self) -> String {
        match self {
            HeldError::Said(said) => said.clone(),
            HeldError::Unreadable => {
                "This workspace sent what this Althar can’t read. Update this one, then open it again."
                    .to_owned()
            }
        }
    }
}

/// What a held part is of: a project or a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Project,
    Task,
}

/// Why what a screen holds of the store doesn't show: its read failed, as the workspace said why (`Synced.why`); it
/// answered, but with what the store can't hold, where there is no why; or the workspace has none of it. None where it
/// shows.
pub fn held_error(held: &HeldPart, what: Of, why: Option<&Failed>) -> Option<HeldError> {
    if held.missing {
        let what = match what {
            Of::Project => ErrorCodeNotFoundWhat::Project,
            Of::Task => ErrorCodeNotFoundWhat::Task,
        };
        let code = ErrorCode::NotFound(ErrorCodeNotFound {
            what: Some(what),
            ..Default::default()
        });
        return Some(HeldError::Said(
            Failed::of(ApiError::coded(code, "")).words(),
        ));
    }
    if !held.failed || held.read {
        return None;
    }
    Some(match why {
        None => HeldError::Unreadable,
        Some(why) => HeldError::Said(why.words()),
    })
}

/// A task as the board and Home hold it: what other tasks it names, by id alone.
pub trait Named: Clone {
    fn task_id(&self) -> &str;
    fn title(&self) -> &str;
    fn queued(&self) -> Option<&Queued>;
    fn queued_mut(&mut self) -> &mut Option<Queued>;
    fn waits_for_checkout(&self) -> Option<&CheckoutWait>;
    fn waits_for_checkout_mut(&mut self) -> &mut Option<CheckoutWait>;
}

macro_rules! named {
    ($task:ty) => {
        impl Named for $task {
            fn task_id(&self) -> &str {
                &self.task_id
            }
            fn title(&self) -> &str {
                &self.title
            }
            fn queued(&self) -> Option<&Queued> {
                self.queued.as_ref()
            }
            fn queued_mut(&mut self) -> &mut Option<Queued> {
                &mut self.queued
            }
            fn waits_for_checkout(&self) -> Option<&CheckoutWait> {
                self.waits_for_checkout.as_ref()
            }
            fn waits_for_checkout_mut(&mut self) -> &mut Option<CheckoutWait> {
                &mut self.waits_for_checkout
            }
        }
    };
}
named!(BoardTask);
named!(HomeTask);

/// The tasks with the other tasks each names filled in from those tasks' own cards: a card names another it waits behind,
/// for a place among the agents or for a checkout, by id alone, and keeps its own title and its own holder's line whole.
/// One whose card isn't held stays as it came.
pub fn named_in<T: Named>(tasks: Vec<T>) -> Vec<T> {
    let by_id: std::collections::HashMap<String, usize> = tasks
        .iter()
        .enumerate()
        .map(|(index, task)| (task.task_id().to_owned(), index))
        .collect();
    let holder_of = |task_id: &str| {
        let task = &tasks[*by_id.get(task_id)?];
        task.queued()?
            .holders
            .as_ref()?
            .iter()
            .find(|holder| holder.task_id == task_id)
            .cloned()
    };
    tasks
        .iter()
        .map(|task| {
            let by_title = match task.waits_for_checkout() {
                Some(CheckoutWait::Taken(taken)) if taken.by.title.is_empty() => by_id
                    .get(&taken.by.task_id)
                    .map(|index| tasks[*index].title().to_owned()),
                _ => None,
            };
            let holders = task.queued().and_then(|queued| queued.holders.as_ref());
            let named: Option<Vec<_>> = holders.map(|holders| {
                holders
                    .iter()
                    .map(|holder| {
                        if holder.task_id == task.task_id() {
                            holder.clone()
                        } else {
                            holder_of(&holder.task_id).unwrap_or_else(|| holder.clone())
                        }
                    })
                    .collect()
            });
            let renamed = named.as_ref() != holders && named.is_some();
            if by_title.is_none() && !renamed {
                return task.clone();
            }
            let mut task = task.clone();
            if let (Some(title), Some(CheckoutWait::Taken(taken))) =
                (by_title, task.waits_for_checkout_mut().as_mut())
            {
                taken.by.title = title;
            }
            if renamed && let Some(queued) = task.queued_mut() {
                queued.holders = named;
            }
            task
        })
        .collect()
}

fn decoded<T: DeserializeOwned>(json: Value) -> Option<T> {
    serde_json::from_value(json).ok()
}

/// A card as the board has its task; none for one that is a call alone.
pub fn task_of(card: &Shown) -> Option<BoardTask> {
    decoded(Value::Object(card.task()?.clone()))
}

/// A board's cards as its screens draw them: the open first, oldest first, then the settled, newest first; none before
/// the open are read.
pub fn board_snapshot_of(board: &Board) -> Option<BoardSnapshot> {
    if !board.open_held.read {
        return None;
    }
    let cards: Vec<&Shown> = board.open.iter().chain(&board.settled).collect();
    // The project's own calls, its coordinator's questions, first; then each card's, in its order.
    let calls = board
        .own
        .iter()
        .chain(cards.iter().copied())
        .flat_map(|card| card.calls().iter().cloned())
        .filter_map(decoded::<HeardBoardCall>)
        .collect();
    Some(BoardSnapshot {
        cursor: Default::default(),
        tasks: named_in(cards.iter().filter_map(|card| task_of(card)).collect()),
        calls,
        // Before the projects are read, as many as it holds.
        settled_total: (board.settled_total.unwrap_or(board.settled.len() as i64) as f64).into(),
        extra: Map::new(),
    })
}

/// How many boards are kept read at once: those the screens on show ask for.
const READ: usize = 6;

type Read = (Weak<Board>, Option<Rc<BoardSnapshot>>);

thread_local! {
    static BOARDS: RefCell<Vec<Read>> = const { RefCell::new(Vec::new()) };
}

/// [`board_snapshot_of`] of a board as the store shares it, read once for as long as it is the same: a screen asks for it
/// each time it is drawn, and it is every card of a project decoded.
pub fn board_read(board: &Arc<Board>) -> Option<Rc<BoardSnapshot>> {
    BOARDS.with_borrow_mut(|boards| {
        // One the store has let go of has another's place in memory, and nothing to be asked for again.
        boards.retain(|(was, _)| was.strong_count() > 0);
        if let Some((_, read)) = (boards.iter()).find(|(was, _)| was.as_ptr() == Arc::as_ptr(board))
        {
            return read.clone();
        }
        let read = board_snapshot_of(board).map(Rc::new);
        if boards.len() == READ {
            boards.remove(0);
        }
        boards.push((Arc::downgrade(board), read.clone()));
        read
    })
}

/// The order the home lists its calls in: the first made first.
fn by_created(a: &HomeCall, b: &HomeCall) -> std::cmp::Ordering {
    a.created_at
        .cmp(&b.created_at)
        .then_with(|| a.id.cmp(&b.id))
}

/// Home's cards and calls as the store holds them: none before the projects and their open cards are read.
pub fn home_of(home: &HomeScreen) -> Option<(Vec<HomeTask>, Vec<HomeCall>)> {
    if !home.held.read {
        return None;
    }
    let tasks = home
        .cards
        .iter()
        .filter_map(|card| {
            let mut task = card.task()?.clone();
            task.insert(
                "projectId".into(),
                Value::String(card.project_id()?.to_owned()),
            );
            decoded::<HomeTask>(Value::Object(task))
        })
        .collect();
    let mut calls: Vec<HomeCall> = home
        .calls
        .iter()
        .filter_map(|one| {
            let mut call = one.call().as_object()?.clone();
            call.insert(
                "projectId".into(),
                Value::String(one.card.project_id()?.to_owned()),
            );
            decoded::<HomeCall>(Value::Object(call))
        })
        .collect();
    calls.sort_by(by_created);
    Some((named_in(tasks), calls))
}

/// A task as Home holds it: its board's card, the same one, with the project it is in (the contract's `HomeTask`).
#[derive(Clone, Debug, PartialEq)]
pub struct HomeWork {
    pub project_id: String,
    pub task: Arc<BoardTask>,
}

impl Placed for HomeWork {
    fn card(&self) -> &BoardTask {
        &self.task
    }

    fn shared(&self) -> Arc<BoardTask> {
        self.task.clone()
    }
}

impl crate::features::board::lanes::InProject for HomeWork {
    fn project_id(&self) -> &str {
        &self.project_id
    }
}

/// A call as Home holds it: its board's, with the project it is in (the contract's `HomeCall`).
#[derive(Clone, Debug, PartialEq)]
pub struct HomeAsked {
    pub project_id: String,
    pub call: BoardCall,
}

/// Home's cards and calls as its boards hold them, each with its project, so Home places them by the board's own lanes
/// (`home_of`, in the board's shapes): none before the projects and their open cards are read. A call of a kind this
/// client doesn't know is left out, as nothing here can say it.
pub fn home_board_of(home: &HomeScreen) -> Option<(Vec<HomeWork>, Vec<HomeAsked>)> {
    if !home.held.read {
        return None;
    }
    let (projects, tasks): (Vec<String>, Vec<BoardTask>) = home
        .cards
        .iter()
        .filter_map(|card| Some((card.project_id()?.to_owned(), task_of(card)?)))
        .unzip();
    let tasks = projects
        .into_iter()
        .zip(named_in(tasks))
        .map(|(project_id, task)| HomeWork {
            project_id,
            task: Arc::new(task),
        })
        .collect();
    let mut calls: Vec<HomeAsked> = home
        .calls
        .iter()
        .filter_map(|one| {
            let call = match decoded::<HeardBoardCall>(one.call().clone())? {
                HeardBoardCall::BoardCall(call) => call,
                _ => return None,
            };
            Some(HomeAsked {
                project_id: one.card.project_id()?.to_owned(),
                call,
            })
        })
        .collect();
    calls.sort_by(|a, b| {
        a.call
            .created_at
            .cmp(&b.call.created_at)
            .then_with(|| a.call.id.cmp(&b.call.id))
    });
    Some((tasks, calls))
}

/// What a screen that isn't a board shows of one: the cards it asked for and, where it asked for all of it, the board, each as it
/// was last read. It is drawn again as one of those is another, and not for every card an agent elsewhere moves: what it reads
/// is what it hears of.
pub struct Stood {
    workspace: Rc<Workspace>,
    cards: RefCell<BTreeMap<String, Option<Shown>>>,
    boards: RefCell<BTreeMap<String, Arc<Board>>>,
}

impl Stood {
    pub fn new(workspace: Rc<Workspace>) -> Stood {
        Stood {
            workspace,
            cards: RefCell::default(),
            boards: RefCell::default(),
        }
    }

    /// A task as its project's board has it, where the store holds that.
    pub fn task(&self, task_id: &str) -> Option<BoardTask> {
        let card = self.card(task_id);
        let task = card.as_ref().and_then(task_of);
        self.cards.borrow_mut().insert(task_id.to_owned(), card);
        task
    }

    /// A project's board as the window has read it: none until it is.
    pub fn board(&self, project_id: &str) -> Option<Rc<BoardSnapshot>> {
        let board = self.whole(project_id);
        let read = board_read(&board);
        self.boards
            .borrow_mut()
            .insert(project_id.to_owned(), board);
        read
    }

    /// Whether any of it is another than it was read, which it is read as from here on.
    pub fn moved(&self) -> bool {
        let mut moved = false;
        for (id, was) in &mut *self.cards.borrow_mut() {
            let now = self.card(id);
            let same = match (&*was, &now) {
                (Some(was), Some(now)) => Arc::ptr_eq(was, now),
                (was, now) => was.is_none() && now.is_none(),
            };
            moved |= !same;
            *was = now;
        }
        for (id, was) in &mut *self.boards.borrow_mut() {
            let now = self.whole(id);
            moved |= !Arc::ptr_eq(was, &now);
            *was = now;
        }
        moved
    }

    fn card(&self, task_id: &str) -> Option<Shown> {
        let synced = self.workspace.synced();
        let cards = synced
            .store()
            .screens()
            .cards_by_id(&[task_id.to_owned()])
            .read(&synced.snapshot());
        cards.first()?.clone()
    }

    fn whole(&self, project_id: &str) -> Arc<Board> {
        let synced = self.workspace.synced();
        synced
            .store()
            .screens()
            .board(project_id)
            .read(&synced.snapshot())
    }
}
