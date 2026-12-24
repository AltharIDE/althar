//! A project's board (`useBoard`): every task it hasn't settled, its settled ones newest first, as many as the person
//! has asked for, and every call that waits on the person, as the window's store holds them (`data::boards`), current
//! with the workspace. From it the person answers calls, accepts a pull request by merging it, or sends the work back
//! to its lead with a note.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::{Failed, Press, Workspace, command_id};
use althar_contract::{
    AnswerQuestionPayload, ApiError, BoardSnapshot, ClosePullRequestPayload, FieldAnswer,
    InterruptPayload, LineOldestFirstPayload, MoveInLinePayload, StartAnywayPayload, calls,
};
use althar_store::screens::Board;
use althar_store::store::{Edit, Press as StorePress, Shown};
use althar_store::wire::{CollectionKey, ObjectKind};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

use super::arrived::Arrived;
use super::artifacts::answered_of;
use super::work_actions::WorkActions;
use crate::data::Holds;
use crate::data::boards::{Of, board_snapshot_of, held_error};
use crate::data::merges::Merges;
use crate::model::{Scope, State};

/// What the person does to Up next's line of what waits for a free agent failed, and why the last page of older tasks
/// didn't load.
#[derive(Clone, Debug, Default, PartialEq)]
struct Said {
    older_error: Option<String>,
    line_failed: Option<String>,
}

/// Closing settled tasks' pull requests from their rows: the task whose one closes now, and the last whose close failed,
/// with why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClosingPullRequests {
    pub busy: Option<String>,
    pub failed: Option<(String, String)>,
}

/// A task started anyway, as shown from the press until the workspace says so: at work, out of Up next.
fn started_of(card: &Shown) -> Option<Shown> {
    if !card.has_task() {
        return Some(card.clone());
    }
    card.with(|json| {
        if let Some(Value::Object(task)) = json.get_mut("task") {
            task.insert("queued".into(), Value::Null);
            task.insert("inLine".into(), Value::Bool(false));
            task.insert("continues".into(), Value::Bool(false));
        }
    })
    .ok()
    .map(Arc::new)
}

/// Answers an artifact's question: its chat's task, the call, the field answered, and the choice's value.
pub type AnswersArtifact = Rc<dyn Fn(&str, &str, &str, &str)>;

/// What the board was last made of, the same while the store's board is.
type Made = (Arc<Board>, Option<Rc<BoardSnapshot>>);

pub struct BoardModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    project_id: String,
    holds: Holds,
    actions: WorkActions,
    arrived: Rc<Arrived>,
    said: State<Said>,
    closing: State<ClosingPullRequests>,
    /// Why the last answer to an artifact's question couldn't go, by its call.
    unanswered: State<HashMap<String, String>>,
    /// A page of older settled tasks is being read.
    loading: Rc<Cell<bool>>,
    shown: bool,
    made: RefCell<Option<Made>>,
    /// The board the actions were last told the tasks of.
    followed: Option<Option<Rc<BoardSnapshot>>>,
}

impl BoardModel {
    /// The board of a project of `workspace`, hidden until it is shown; `merges` are the window's, and `arrived` what
    /// it kept of the tasks that moved into Settled.
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        merges: Merges,
        arrived: Rc<Arrived>,
        scope: &Scope,
    ) -> BoardModel {
        BoardModel {
            holds: Holds::new(workspace.clone()),
            actions: WorkActions::new(workspace.clone(), merges, scope),
            workspace,
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            arrived,
            said: State::new(Said::default(), scope),
            closing: State::new(ClosingPullRequests::default(), scope),
            unanswered: State::new(HashMap::new(), scope),
            loading: Rc::default(),
            shown: false,
            made: RefCell::new(None),
            followed: None,
        }
    }

    pub fn project_id(&self) -> &str {
        &self.project_id
    }

    /// What the person does from the board's cards.
    pub fn actions(&self) -> &WorkActions {
        &self.actions
    }

    pub fn arrived(&self) -> &Arrived {
        &self.arrived
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// It shows, or no longer does: what it holds of the store goes as it hides.
    pub fn set_shown(&mut self, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if shown {
            self.holds.set(vec![
                CollectionKey::Projects,
                CollectionKey::open(self.project_id.clone()),
                CollectionKey::settled(self.project_id.clone()),
            ]);
            self.refresh();
        } else {
            self.holds.set(Vec::new());
        }
    }

    /// Follows the store as it moves: the tasks the actions act on. Whether what it holds of this board is another than it
    /// last followed: a task of another project's moves nothing here.
    pub fn refresh(&mut self) -> bool {
        let board = self.board();
        let same = match (&self.followed, &board) {
            (Some(Some(was)), Some(now)) => Rc::ptr_eq(was, now),
            (Some(None), None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        self.followed = Some(board.clone());
        self.actions.set_tasks(
            board
                .iter()
                .flat_map(|board| board.tasks.iter().cloned().map(Arc::new))
                .collect(),
        );
        true
    }

    fn stored(&self) -> Arc<Board> {
        let synced = self.workspace.synced();
        let snapshot = synced.snapshot();
        let board = synced.store().screens().board(&self.project_id);
        board.read(&snapshot)
    }

    /// The board as the store holds it, the person's presses over it; none before its open cards are read.
    pub fn board(&self) -> Option<Rc<BoardSnapshot>> {
        let stored = self.stored();
        let mut made = self.made.borrow_mut();
        if let Some((was, board)) = made.as_ref()
            && Arc::ptr_eq(was, &stored)
        {
            return board.clone();
        }
        let board = board_snapshot_of(&stored).map(Rc::new);
        *made = Some((stored, board.clone()));
        board
    }

    /// Whether settled tasks remain that the board hasn't loaded.
    pub fn more_settled(&self) -> bool {
        let stored = self.stored();
        self.board().is_some_and(|board| {
            !stored.settled_held.whole && (stored.settled.len() as f64) < board.settled_total.get()
        })
    }

    /// Loads the next page of settled tasks, older than the oldest it shows. A read, not a press: older work shows as
    /// it comes.
    pub fn show_older(&self) {
        if self.loading.get() || self.stored().settled_held.whole {
            return;
        }
        self.loading.set(true);
        self.said.update(|said| said.older_error = None);
        let before: Vec<String> = self
            .stored()
            .settled
            .iter()
            .map(|card| card.id().to_owned())
            .collect();
        let older = self
            .workspace
            .synced()
            .older(&CollectionKey::settled(self.project_id.clone()));
        let (loading, said, arrived) = (
            self.loading.clone(),
            self.said.clone(),
            self.arrived.clone(),
        );
        let (workspace, project_id) = (self.workspace.clone(), self.project_id.clone());
        self.scope.detach(async move {
            let read = older.await;
            loading.set(false);
            match read {
                Ok(()) => {
                    // Older work shown, not work settling now: nothing moves into Settled for it.
                    let synced = workspace.synced();
                    let board = synced.store().screens().board(&project_id);
                    let now = board.read(&synced.snapshot());
                    let fresh: Vec<String> = now
                        .settled
                        .iter()
                        .filter(|card| card.has_task() && !before.iter().any(|id| id == card.id()))
                        .map(|card| card.id().to_owned())
                        .collect();
                    arrived.mark_arrived(&fresh);
                }
                Err(refusal) => {
                    // Said as the workspace's refusal says it; one with no answer, as no answer.
                    let failed = match refusal {
                        Some(refusal) => Failed::of(ApiError::new(refusal.name, "")),
                        None => Failed::not_sent(),
                    };
                    said.update(|said| said.older_error = Some(failed.words()));
                }
            }
        });
    }

    /// Why the last page of older tasks didn't load.
    pub fn older_error(&self) -> Option<String> {
        self.said.read(|said| said.older_error.clone())
    }

    /// Why the last change to the line failed.
    pub fn line_failed(&self) -> Option<String> {
        self.said.read(|said| said.line_failed.clone())
    }

    /// One of the line's presses: why it failed, where it did, is said on the line.
    fn lined(&self, went: BoxedLocal<Result<(), Failed>>) -> BoxedLocal<bool> {
        self.said
            .update_if(|said| said.line_failed.take().is_some());
        let said = self.said.clone();
        async move {
            match went.await {
                Ok(()) => true,
                Err(failure) => {
                    said.update(|said| said.line_failed = Some(failure.words()));
                    false
                }
            }
        }
        .boxed_local()
    }

    /// Puts tasks at their places in the line, from 0, each once the one before it is there: what the runtime refuses is
    /// said on the line, and none after it is sent.
    pub fn move_in_line(&self, moves: Vec<(String, usize)>) -> BoxedLocal<bool> {
        let workspace = self.workspace.clone();
        self.lined(
            async move {
                for (task_id, to) in moves {
                    workspace
                        .press(Press::<calls::MoveInLine>::new(
                            |command_id| MoveInLinePayload {
                                command_id: command_id.to_owned(),
                                task_id,
                                to: to as i64,
                                extra: Default::default(),
                            },
                            |_| Vec::new(),
                        ))
                        .await?;
                }
                Ok(())
            }
            .boxed_local(),
        )
    }

    pub fn oldest_first(&self) -> BoxedLocal<bool> {
        let project_id = self.project_id.clone();
        self.lined(self.workspace.press(Press::<calls::LineOldestFirst>::new(
            |command_id| LineOldestFirstPayload {
                command_id: command_id.to_owned(),
                project_id,
                extra: Default::default(),
            },
            |_| Vec::new(),
        )))
    }

    /// Lets go of the turn Althar asked of a task's agent that waits for a place, by its thread: it leaves Up next.
    /// Stopping its lead's turn between turns lets go of the one that waits (`Interrupt`).
    pub fn cancel_turn(&self, thread_id: &str) -> BoxedLocal<bool> {
        let thread_id = thread_id.to_owned();
        self.lined(self.workspace.press(Press::<calls::Interrupt>::new(
            |command_id| InterruptPayload {
                command_id: command_id.to_owned(),
                thread_id,
                extra: Default::default(),
            },
            |_| Vec::new(),
        )))
    }

    /// Starts a task held back now, whatever is free, as the person's own start: it goes from Up next to Running at
    /// once, held over its card in the store until the workspace says so, and back, saying why, where the runtime
    /// refuses it.
    pub fn start_anyway(&self, task_id: &str) -> BoxedLocal<bool> {
        let command = command_id();
        let started = self
            .workspace
            .calls()
            .call::<calls::StartAnyway>(StartAnywayPayload {
                command_id: command.clone(),
                task_id: task_id.to_owned(),
                extra: Default::default(),
            });
        // Nothing of it waited any more: its press goes back at once, as one the workspace refused, and it shows as
        // the board has it.
        let nothing_waited = Rc::new(Cell::new(false));
        let waited = nothing_waited.clone();
        let send = async move {
            if started.await? {
                Ok(())
            } else {
                waited.set(true);
                Err(Failed::of(ApiError::new(
                    "NothingWaited",
                    words().app.projects.board_view.nothing_waited,
                )))
            }
        }
        .boxed_local();
        let sent = self.workspace.synced().press(
            StorePress {
                command_id: command,
                edits: vec![Edit::new(ObjectKind::Card, task_id, |card| {
                    card.and_then(started_of)
                })],
            },
            send,
        );
        self.lined(
            async move {
                match sent.await {
                    Err(_) if nothing_waited.get() => Ok(()),
                    went => went,
                }
            }
            .boxed_local(),
        )
    }

    /// Answers an artifact's question from its tile: its call goes and its chat is at work on it at once, held over its
    /// card in the store until the workspace says so; back, saying why, where it didn't go through.
    pub fn answers_artifact(&self) -> AnswersArtifact {
        let (workspace, unanswered, scope) = (
            self.workspace.clone(),
            self.unanswered.clone(),
            self.scope.clone(),
        );
        Rc::new(move |task_id, call_id, field, value| {
            unanswered.update(|said| said.remove(call_id));
            let (attention_id, answered) = (call_id.to_owned(), call_id.to_owned());
            let answer = FieldAnswer {
                values: vec![value.to_owned()],
                words: None,
                extra: Default::default(),
            };
            let answers = BTreeMap::from([(field.to_owned(), answer)]);
            let sent = workspace.press(Press::<calls::AnswerQuestion>::new(
                |command_id| AnswerQuestionPayload {
                    command_id: command_id.to_owned(),
                    attention_id,
                    answers,
                    extra: Default::default(),
                },
                |_| {
                    vec![Edit::new(ObjectKind::Card, task_id, move |card| {
                        card.and_then(|card| answered_of(card, &answered))
                    })]
                },
            ));
            let (unanswered, call_id) = (unanswered.clone(), call_id.to_owned());
            scope.detach(async move {
                if let Err(failed) = sent.await {
                    let text = &words().app.projects.artifact_on_board;
                    let why = text.failed(&failed.words());
                    unanswered.update(|said| said.insert(call_id, why));
                }
            });
        })
    }

    /// Why the last answer to a call couldn't go.
    pub fn unanswered(&self, call_id: &str) -> Option<String> {
        self.unanswered.read(|said| said.get(call_id).cloned())
    }

    pub fn closing(&self) -> ClosingPullRequests {
        self.closing.read(Clone::clone)
    }

    /// Closes a settled task's pull request still open on its host, as an abandoned task's left open is: only the pull
    /// request goes, its branch on the host stays. What the host refused is said on the row, which still says it is
    /// open, as it is.
    pub fn close_pull_request(&self, task_id: &str, url: &str) -> BoxedLocal<bool> {
        self.closing.update(|closing| {
            *closing = ClosingPullRequests {
                busy: Some(task_id.to_owned()),
                failed: None,
            }
        });
        let closed =
            self.workspace
                .calls()
                .call::<calls::ClosePullRequest>(ClosePullRequestPayload {
                    command_id: command_id(),
                    task_id: task_id.to_owned(),
                    url: url.to_owned(),
                    delete_branch: false,
                    extra: Default::default(),
                });
        let (closing, task_id) = (self.closing.clone(), task_id.to_owned());
        async move {
            let went = closed.await;
            let done = went.is_ok();
            closing.update(|closing| {
                closing.busy = None;
                if let Err(failure) = went {
                    closing.failed = Some((task_id, failure.words()));
                }
            });
            done
        }
        .boxed_local()
    }

    /// What went wrong: an action's, else why the board's cards couldn't be read.
    pub fn error(&self) -> Option<String> {
        self.actions.error().or_else(|| {
            held_error(&self.stored().open_held, Of::Project, None).map(|error| error.words())
        })
    }
}
