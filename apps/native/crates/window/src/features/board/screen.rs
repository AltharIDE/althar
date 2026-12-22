//! A project's board as a screen the window keeps (the renderer's `BoardView` under its `useBoard`): its model, what
//! the window keeps of the person's habits on it (the lanes they collapsed, Running's order), and each press on it
//! shown at once and sent behind. Drawn by `view::board` on the kit's board.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{BoardTask, BoardTaskPlan, Status};
use althar_kit::primitives::Problem;
use althar_kit_chrome::abandon_task::{AbandonTask, AbandonTaskProps};
use futures_lite::future::BoxedLocal;
use gpui_kit::{
    App, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, SharedString, Styled,
    Subscription, Task, Window, div,
};
use jiff::Timestamp;

use super::arrived::Arrived;
use super::cards::{Acting, Press};
use super::folds::{BoardPlace, folds, keep_folds};
use super::lanes::lanes_of;
use super::model::BoardModel;
use super::running_order::{keep_running_order, running_order};
use super::view::{BoardIntent, BoardShown, Closing, On, Shelf, Teams, board};
use crate::data::merges::Merges;
use crate::features::team::ChangesTeam;
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::state::Saved;
use crate::views::Goes;
use crate::views::live::{Live, scope};

/// A second: a card says how long its work has run, and a plan how long until it starts.
const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;

/// Sends a plan's start or hold, by its id: whether it went.
pub type MovesPlan = Rc<dyn Fn(&str) -> BoxedLocal<bool>>;

/// A plan's team in a line.
pub type TeamLine = Rc<dyn Fn(&BoardTaskPlan, &App) -> Option<String>>;

/// What a plan's row does with its team, as the project's front gives it.
pub struct TeamWays {
    pub start: MovesPlan,
    pub hold: MovesPlan,
    pub line: TeamLine,
}

impl gpui_kit::EventEmitter<ChangesTeam> for BoardScreen {}

pub struct BoardScreen {
    team: Option<TeamWays>,
    /// Plans starting or being held from their rows.
    starting: State<HashSet<String>>,
    /// The row whose Abandon is being asked about, and the last one the runtime wouldn't abandon.
    asking: Option<String>,
    unabandoned: State<Option<String>>,
    workspace: String,
    model: BoardModel,
    status: Watch<Status>,
    goes: Goes,
    /// What the window keeps: the lanes the person collapsed and Running's order, for every project alike.
    saved: Saved,
    /// Which of Settled's shelves shows: what settled, or what was kept for later.
    shelf: Shelf,
    scope: Scope,
    _telling: Task<()>,
    /// Whether a row it last drew says how many seconds are left: it is then drawn again each second, and else each minute,
    /// for how long ago the others were.
    counting: Rc<Cell<bool>>,
    _seconds: crate::model::Task,
    _observing: Subscription,
}

impl BoardScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        cx: &mut Context<BoardScreen>,
    ) -> BoardScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        // What arrived in Settled: until the window keeps one for every screen, the board's own, over what the window keeps
        // on disk.
        let merges = Merges::of(&workspace, &scope);
        let arrived = Rc::new(Arrived::new(saved.clone()));
        let model = BoardModel::new(workspace.clone(), &project_id, merges, arrived, &scope);
        let told = {
            let scope = scope.clone();
            move || scope.changed()
        };
        let counting = Rc::new(Cell::new(false));
        let seconds = {
            let (ticking, counting) = (scope.clone(), counting.clone());
            scope.spawn(async move {
                let mut waited = 0;
                loop {
                    ticking.sleep(SECOND).await;
                    waited += SECOND;
                    if counting.get() || waited >= MINUTE {
                        waited = 0;
                        ticking.changed();
                    }
                }
            })
        };
        BoardScreen {
            team: None,
            starting: State::new(HashSet::new(), &scope),
            asking: None,
            unabandoned: State::new(None, &scope),
            status: workspace.reads().watch(&keys::status(), false, told),
            workspace: workspace.id.clone(),
            model,
            goes,
            saved,
            shelf: Shelf::default(),
            scope,
            _telling: telling,
            counting,
            _seconds: seconds,
            _observing: cx.observe(&live, |this: &mut BoardScreen, _, cx| {
                // Kept hidden, it reads nothing as the store moves.
                if this.model.shown() {
                    this.model.refresh();
                    cx.notify();
                }
            }),
        }
    }

    pub fn project_id(&self) -> &str {
        self.model.project_id()
    }

    pub fn model(&self) -> &BoardModel {
        &self.model
    }

    /// Its rows start a plan, hold it, and change its team.
    pub fn set_team(&mut self, team: TeamWays) {
        self.team = Some(team);
    }

    /// Starts or holds a plan from its row, which offers neither until it has.
    fn moves_plan(&self, plan_id: String, going: Option<BoxedLocal<bool>>) {
        let Some(going) = going else { return };
        self.starting
            .update(|starting| starting.insert(plan_id.clone()));
        let starting = self.starting.clone();
        self.scope.detach(async move {
            going.await;
            starting.update(|starting| starting.remove(&plan_id));
        });
    }

    /// It shows, or no longer does: what it holds of the store goes as it hides.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<BoardScreen>) {
        self.status.set_shown(shown);
        self.model.set_shown(shown);
        cx.notify();
    }

    /// Read, or said why it can't be: it draws as itself, never as empty before then.
    pub fn ready(&self) -> bool {
        self.model.board().is_some() || self.model.error().is_some()
    }

    /// The time of day, as the person's clock has it: the scope's clock counts from when the app started.
    fn now(&self) -> String {
        Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.3fZ")
            .to_string()
    }

    fn task(&self, task_id: &str) -> Option<BoardTask> {
        self.model
            .board()?
            .tasks
            .iter()
            .find(|task| task.task_id == task_id)
            .cloned()
    }

    fn run(&self, went: futures_lite::future::BoxedLocal<bool>) {
        self.scope.detach(async move {
            went.await;
        });
    }

    /// What a press on the board asks: shown at once by what it marks or moves, and sent behind.
    fn asked(&mut self, intent: BoardIntent, cx: &mut Context<BoardScreen>) {
        let actions = self.model.actions().clone();
        match intent {
            BoardIntent::Open { thread_id } => self.goes.go(
                Place::thread(thread_id).in_workspace(self.workspace.clone()),
                cx,
            ),
            BoardIntent::Card { press, .. } => match press {
                Press::Merge {
                    task_id,
                    head,
                    url,
                    bypass,
                } => self.run(actions.merge(&task_id, &head, Some(&url), bypass)),
                Press::Push { task_id, head, url } => {
                    self.run(actions.push(&task_id, &head, Some(&url)))
                }
                Press::Ship { task_id } => self.run(actions.ship(&task_id)),
                Press::FixAfterMerge { task_id } => self.run(actions.fix_after_merge(&task_id)),
                Press::LeaveAfterMerge { task_id } => self.run(actions.leave_after_merge(&task_id)),
                Press::ResolveNow { task_id } => self.run(actions.resolve_now(&task_id)),
                Press::SendBack { task_id, note } => {
                    if let Some(task) = self.task(&task_id) {
                        self.run(actions.send_back(&task, &note, true));
                    }
                }
                Press::MarkDone { task_id } => self.run(actions.mark_done(&task_id)),
                Press::Keep { task_id } => self.run(actions.keep(&task_id)),
                // Opens Settings at the agent's sign-in, once Settings' agents are the window's.
                Press::SignIn { .. } => {}
            },
            BoardIntent::Answer {
                attention_id,
                allow,
            } => self.run(actions.answer(&attention_id, allow, None, None)),
            BoardIntent::Fold(next) => keep_folds(&self.saved, BoardPlace::Alone, next),
            BoardIntent::Order(order) => keep_running_order(&self.saved, order),
            BoardIntent::Shelf(shelf) => self.shelf = shelf,
            BoardIntent::ShowOlder => self.model.show_older(),
            BoardIntent::MoveInLine { task_id, to } => {
                self.run(self.model.move_in_line(&task_id, to))
            }
            BoardIntent::OldestFirst => self.run(self.model.oldest_first()),
            BoardIntent::CancelTurn { thread_id } => self.run(self.model.cancel_turn(&thread_id)),
            BoardIntent::StartAnyway { task_id } => self.run(self.model.start_anyway(&task_id)),
            BoardIntent::AskAbandon { task_id } => self.asking = Some(task_id),
            BoardIntent::StartPlan { plan_id } => {
                let going = self.team.as_ref().map(|team| (team.start)(&plan_id));
                self.moves_plan(plan_id, going);
            }
            BoardIntent::HoldPlan { plan_id } => {
                let going = self.team.as_ref().map(|team| (team.hold)(&plan_id));
                self.moves_plan(plan_id, going);
            }
            BoardIntent::ChangeTeam { task_id } => cx.emit(ChangesTeam { task_id }),
            BoardIntent::Abandon { task_id } => {
                self.asking = None;
                self.unabandoned.set(None);
                let (going, failed) = (actions.abandon(&task_id), self.unabandoned.clone());
                self.scope.detach(async move {
                    if !going.await {
                        failed.set(Some(task_id));
                    }
                });
            }
            BoardIntent::Resume { task_id, note } => {
                if let Some(task) = self.task(&task_id) {
                    self.run(actions.send_back(&task, &note, true));
                }
            }
            BoardIntent::ClosePullRequest { task_id, url } => {
                self.run(self.model.close_pull_request(&task_id, &url))
            }
            BoardIntent::Talk => cx.emit(Talk),
            // This computer's load comes with its meter, in the window's bar.
            BoardIntent::Places => {}
        }
        cx.notify();
    }
}

/// The person asked to talk to the coordinator, from Up next with nothing on it (`onTalk`).
pub struct Talk;

impl EventEmitter<Talk> for BoardScreen {}

impl Render for BoardScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<BoardScreen>) -> impl IntoElement {
        let mut page = div().size_full().flex().flex_col();
        if let Some(error) = self.model.error() {
            page =
                page.child(Problem::new("board-failure", SharedString::from(error)).banner(true));
        }
        // Unread is not empty: nothing shows until the board is read.
        let Some(snapshot) = self.model.board() else {
            return page;
        };
        let actions = self.model.actions();
        let (marks, merging, queuing, failed) = (
            actions.marks(),
            actions.merging(),
            actions.queuing(),
            actions.failed(),
        );
        let lanes = lanes_of(&snapshot, &merging, &queuing);
        let acting = Acting {
            settling: &marks.settling,
            resolving: &marks.resolving,
            sending: &marks.sending,
            shipping: &marks.shipping,
            answering_after_merge: &marks.answering_after_merge,
            can_mark_done: true,
            can_keep: true,
            can_resolve_now: true,
            can_send_back: true,
            can_ship: true,
            can_fix_after_merge: true,
            can_leave_after_merge: true,
            ..Acting::new(&marks.pushing, &merging, &failed)
        };
        let names: HashMap<String, String> = self
            .status
            .data()
            .iter()
            .flat_map(|status| status.agents.iter())
            .map(|agent| (agent.id.clone(), agent.name.clone()))
            .collect();
        let agent_name = move |id: Option<&str>| {
            id.map(|id| names.get(id).cloned().unwrap_or_else(|| id.to_owned()))
                .unwrap_or_default()
        };
        let me = cx.entity().downgrade();
        let on: On = Rc::new(move |intent: BoardIntent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| this.asked(intent, cx));
        });
        let closing = self.model.closing();
        let (older_error, line_failed) = (self.model.older_error(), self.model.line_failed());
        // One the runtime wouldn't abandon says why over the line.
        let unabandoned = self
            .unabandoned
            .cloned()
            .and_then(|id| Some(failed.get(&id)?.message.clone()));
        self.counting.set(lanes.next.iter().any(|work| {
            let plan = work.plan.as_ref();
            plan.is_some_and(|plan| plan.starts_at.is_some())
        }));
        let team = self.team.as_ref().map(|ways| Teams {
            lines: lanes
                .next
                .iter()
                .filter_map(|work| {
                    let line = (ways.line)(work.plan.as_ref()?, cx)?;
                    Some((work.task_id.clone(), line))
                })
                .collect(),
            starting: self.starting.cloned(),
        });
        // Abandoning a row up next, asked first: nothing of it has begun, so there is no branch, worktree or pull request
        // to say.
        let asking = self.asking.clone().map(|task_id| {
            let (abandons, closes) = (on.clone(), cx.entity().downgrade());
            AbandonTask::new("board-abandon", AbandonTaskProps::default())
                .on_abandon(move |_, window, cx| {
                    let task_id = task_id.clone();
                    abandons(BoardIntent::Abandon { task_id }, window, cx)
                })
                .on_close(move |_, cx| {
                    let _ = closes.update(cx, |this, cx| {
                        this.asking = None;
                        cx.notify();
                    });
                })
        });
        page.children(asking)
            .child(
                div().flex_1().min_h_0().child(board(
                    &BoardShown {
                        lanes: &lanes,
                        acting: &acting,
                        agent_name: &agent_name,
                        now: &self.now(),
                        folds: &folds(&self.saved, BoardPlace::Alone),
                        order: running_order(&self.saved),
                        arrived: self.model.arrived(),
                        more_settled: self.model.more_settled(),
                        older_error: older_error.as_deref(),
                        line_failed: line_failed.as_deref().or(unabandoned.as_deref()),
                        current: None,
                        can_sign_in: false,
                        shelf: self.shelf,
                        closing: Some(Closing {
                            busy: closing.busy.as_deref(),
                            failed: (closing.failed.as_ref())
                                .map(|(task, why)| (task.as_str(), why.as_str())),
                        }),
                        can_talk: true,
                        can_see_places: false,
                        team,
                    },
                    on,
                )),
            )
    }
}
