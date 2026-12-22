//! A project's board as a screen the window keeps (the renderer's `BoardView` under its `useBoard`): its model, what
//! the window keeps of the person's habits on it (the lanes they collapsed, Running's order), and each press on it
//! shown at once and sent behind. Drawn by `view::board` on the kit's board.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{
    AgentModels, AgentStatus, BoardTask, CanvasSummary, Lane, Status, TaskPhase, WorkspaceWorkers,
};
use althar_kit::primitives::Problem;
use althar_kit_board::MoveAnswer;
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
use super::runs_on::runs_on_of;
use super::view::{BoardIntent, BoardShown, Closing, On, OnMove, Shelf, board};
use crate::data::merges::Merges;
use crate::data::models::{Models, Watching};
use crate::features::project::room::ProjectRoom;
use crate::features::team::team_line;
use crate::model::{Scope, State};
use crate::navigation::Place;
use crate::shared::models::agents::can_pick;
use crate::shared::models::model_names::ModelNames;
use crate::shared::ticks::Ticks;
use crate::shared::words::workspace_name;
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Goes, Going};

/// How often the workspace's workers are read again while the board shows them, in milliseconds.
const WORKERS_EVERY: u64 = 3_000;

pub struct BoardScreen {
    workspace: String,
    model: BoardModel,
    status: Watch<Status>,
    goes: Goes,
    /// What the window keeps: the lanes the person collapsed and Running's order, for every project alike.
    saved: Saved,
    /// Whether it stands alone or beside the conversation: each keeps its own folds, and beside it the lanes are narrower.
    place: BoardPlace,
    /// Which of Settled's shelves shows: what settled, or what was kept for later.
    shelf: Shelf,
    /// The project's own presses, which start and hold its plans.
    room: ProjectRoom,
    /// The plans starting or held from their rows, by id, until the runtime has answered.
    starting: State<HashSet<String>>,
    /// The task whose Abandon is asked about, and the last one that wasn't abandoned, which says why over the line.
    asking: Option<String>,
    unabandoned: State<Option<String>>,
    models: Models,
    watching: Option<Watching>,
    /// The workspace's workers, read while the board shows: what a card says its task runs on.
    workers: Option<(Watch<WorkspaceWorkers>, crate::model::Task)>,
    canvases: Watch<Vec<CanvasSummary>>,
    live: Entity<Live>,
    ticks: Ticks,
    scope: Scope,
    _telling: Task<()>,
    _observing: Subscription,
}

impl BoardScreen {
    pub fn new(
        project_id: String,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        room: ProjectRoom,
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
        BoardScreen {
            canvases: {
                let scope = scope.clone();
                (workspace.reads())
                    .watch(&keys::canvases(&project_id), false, move || scope.changed())
            },
            status: workspace.reads().watch(&keys::status(), false, told),
            workspace: workspace.id.clone(),
            model,
            goes,
            saved,
            shelf: Shelf::default(),
            place: BoardPlace::Alone,
            room,
            starting: State::new(HashSet::new(), &scope),
            asking: None,
            unabandoned: State::new(None, &scope),
            models: Models::of(&workspace),
            watching: None,
            workers: None,
            live: live.clone(),
            ticks: Ticks::new(&scope),
            scope,
            _telling: telling,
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

    /// Where it stands on its project's screen.
    pub fn set_place(&mut self, place: BoardPlace, cx: &mut Context<BoardScreen>) {
        if self.place != place {
            self.place = place;
            cx.notify();
        }
    }

    /// It shows, or no longer does: what it holds of the store goes as it hides.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<BoardScreen>) {
        self.status.set_shown(shown);
        self.canvases.set_shown(shown);
        self.model.set_shown(shown);
        self.watching = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        match (shown, &self.workers) {
            (true, None) => self.workers = Some(self.read_workers(cx)),
            (false, Some(_)) => self.workers = None,
            _ => {}
        }
        self.pace();
        cx.notify();
    }

    /// The workspace's workers, read again every few seconds while something shows them (`useWorkers`).
    fn read_workers(&self, cx: &App) -> (Watch<WorkspaceWorkers>, crate::model::Task) {
        let reads = self.live.read(cx).workspace().reads().clone();
        let read = keys::workers();
        let told = self.scope.clone();
        let watch = reads.watch(&read, true, move || told.changed());
        reads.refetch(&read.key, Lane::Background);
        let scope = self.scope.clone();
        let polling = self.scope.spawn(async move {
            loop {
                scope.sleep(WORKERS_EVERY).await;
                reads.refetch(&read.key, Lane::Background);
            }
        });
        (watch, polling)
    }

    /// How often what it says of time is said again: each second while a plan counts down or something of the project
    /// moves by itself, else each minute, and never while it is hidden.
    fn pace(&self) {
        let shown = self.model.shown();
        let counts = |task: &BoardTask| task.phase == TaskPhase::Planned;
        let moves = shown
            && (self.room.moves()
                || (self.model.board()).is_some_and(|board| board.tasks.iter().any(counts)));
        self.ticks.shown(shown, moves);
    }

    /// The agents the person can put on a step, and every agent's models: what a task's team is picked from.
    pub fn agents(&self) -> Vec<AgentStatus> {
        let status = self.status.data();
        let agents = status.iter().flat_map(|status| &status.agents);
        agents.filter(|agent| can_pick(agent)).cloned().collect()
    }

    pub fn models(&self) -> Option<Rc<Vec<AgentModels>>> {
        self.models.known()
    }

    /// Starts or holds a plan from its row, which offers neither again until the runtime has answered (`starting`).
    fn moves_plan(&self, plan_id: &str, went: BoxedLocal<bool>) {
        self.starting.update(|now| now.insert(plan_id.to_owned()));
        let (starting, plan_id) = (self.starting.clone(), plan_id.to_owned());
        self.scope.detach(async move {
            went.await;
            starting.update(|now| now.remove(&plan_id));
        });
    }

    /// Abandons the task asked about: where it isn't, why is said over the line.
    fn abandon(&mut self, cx: &mut Context<BoardScreen>) {
        let Some(task_id) = self.asking.take() else {
            return;
        };
        self.unabandoned.set(None);
        let went = self.model.actions().abandon(&task_id);
        let unabandoned = self.unabandoned.clone();
        self.scope.detach(async move {
            if !went.await {
                unabandoned.set(Some(task_id));
            }
        });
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

    fn run(&self, went: BoxedLocal<bool>) {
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
                Press::SignIn { agent_id } => self.goes.tell(
                    Going::SignIn {
                        agent: agent_id,
                        account: None,
                    },
                    cx,
                ),
            },
            BoardIntent::Answer {
                attention_id,
                allow,
            } => self.run(actions.answer(&attention_id, allow, None, None)),
            BoardIntent::Fold(next) => keep_folds(&self.saved, self.place, next),
            BoardIntent::Order(order) => keep_running_order(&self.saved, order),
            BoardIntent::Shelf(shelf) => self.shelf = shelf,
            BoardIntent::ShowOlder => self.model.show_older(),
            BoardIntent::OldestFirst => self.run(self.model.oldest_first()),
            BoardIntent::CancelTurn { thread_id } => self.run(self.model.cancel_turn(&thread_id)),
            BoardIntent::StartAnyway { task_id } => self.run(self.model.start_anyway(&task_id)),
            BoardIntent::OpenArtifact { id } => cx.emit(OpensArtifact(id)),
            BoardIntent::StartPlan { plan_id } => {
                self.moves_plan(&plan_id, self.room.start_plan(&plan_id, None))
            }
            BoardIntent::HoldPlan { plan_id } => {
                self.moves_plan(&plan_id, self.room.hold_plan(&plan_id))
            }
            BoardIntent::ChangeTeam { task_id } => cx.emit(ChangesTeam(task_id)),
            BoardIntent::Abandon { task_id } => self.asking = Some(task_id),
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

/// The person asked to change a task's team, from its row up next (`team.change`): its id.
pub struct ChangesTeam(pub String);

impl EventEmitter<ChangesTeam> for BoardScreen {}

/// The person opened an artifact from its tile, by its canvas, or, before its first version, its chat's task.
pub struct OpensArtifact(pub String);

impl EventEmitter<OpensArtifact> for BoardScreen {}

impl Render for BoardScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<BoardScreen>) -> impl IntoElement {
        self.pace();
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
        let me = cx.entity().downgrade();
        let on_move: OnMove = Rc::new(move |moves, cx: &mut App| {
            let answer = MoveAnswer::new();
            let Ok(went) = me.update(cx, |this, _| this.model.move_in_line(moves)) else {
                return answer;
            };
            let said = answer.clone();
            cx.spawn(async move |cx| {
                let taken = went.await;
                cx.update(|cx| match taken {
                    true => said.acknowledge(cx),
                    false => said.refuse(cx),
                });
            })
            .detach();
            answer
        });
        let known = self.models.known();
        let named = ModelNames::new(
            known.as_ref().map(|known| known.as_slice()),
            (self.status.data().as_ref()).map(|status| status.agents.as_slice()),
        );
        let workers = (self.workers.as_ref()).and_then(|(workers, _)| workers.data());
        let worker = |id: &str| runs_on_of(workers.as_deref(), id);
        let abandon_failed = self.unabandoned.read(|one| {
            let failure = failed.get(one.as_ref()?)?;
            Some(failure.message.clone())
        });
        if self.asking.is_some() {
            let (abandons, closes) = (cx.entity().downgrade(), cx.entity().downgrade());
            page = page.child(
                AbandonTask::new("abandon-from-row", AbandonTaskProps::default())
                    .on_abandon(move |_, _, cx| {
                        let _ = abandons.update(cx, |this, cx| this.abandon(cx));
                    })
                    .on_close(move |_, cx| {
                        let _ = closes.update(cx, |this, cx| {
                            this.asking = None;
                            cx.notify();
                        });
                    }),
            );
        }
        let closing = self.model.closing();
        let (older_error, line_failed) = (self.model.older_error(), self.model.line_failed());
        page.child(
            div().flex_1().min_h_0().child(board(
                &BoardShown {
                    lanes: &lanes,
                    acting: &acting,
                    agent_name: &agent_name,
                    now: &self.now(),
                    beside: self.place == BoardPlace::Beside,
                    folds: &folds(&self.saved, self.place),
                    order: running_order(&self.saved),
                    arrived: self.model.arrived(),
                    more_settled: self.model.more_settled(),
                    older_error: older_error.as_deref(),
                    line_failed: line_failed.as_deref(),
                    current: None,
                    can_sign_in: true,
                    shelf: self.shelf,
                    closing: Some(Closing {
                        busy: closing.busy.as_deref(),
                        failed: (closing.failed.as_ref())
                            .map(|(task, why)| (task.as_str(), why.as_str())),
                    }),
                    can_talk: true,
                    can_see_places: false,
                    agents_off: &self.models.agents_off(),
                    starting: &self.starting.get(),
                    team_line: &|plan| team_line(plan, &named),
                    worker: &worker,
                    place: &workspace_name(self.workspace != althar_client::HERE, None).title,
                    canvases: self
                        .canvases
                        .data()
                        .as_ref()
                        .map_or(&[][..], |all| all.as_slice()),
                    unanswered: &|call| self.model.unanswered(call),
                    answer: self.model.answers_artifact(),
                    tasks: &snapshot.tasks,
                    abandon_failed: abandon_failed.as_deref(),
                },
                on,
                on_move,
            )),
        )
    }
}
