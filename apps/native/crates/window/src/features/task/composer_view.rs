//! The composer a task's lead is talked to through (`TaskView.tsx`'s own): its draft, its queue, who it goes to, and the
//! lines over it. An entity of its own, so a word typed draws the composer again and never the thread over it.

use std::rc::Rc;

use althar_client::limits;
use althar_client::reads::{Watch, keys};
use althar_contract::{
    AgentModels, AgentStatus, AppSettings, AppSettingsSendMidTurn, TaskKind, TaskPhase, ThreadItem,
    ThreadSnapshot,
};
use althar_kit::aria::{Aria, AriaExt as _, Live};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::brands::Brand;
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{LinkButton, Problem, Tooltip};
use althar_kit_composer::behind::{Behind, BehindProps};
use althar_kit_composer::comments::CommentChip;
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_composer::goal::{Goal, GoalProps, GoalStatus, GoalView, SetBy};
use althar_kit_composer::merging_pill::{
    MergingBack, MergingPill, MergingPillProps, MergingRow as KitMergingRow,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, Role, SharedString, StatefulInteractiveElement, Styled, Task, WeakEntity, Window, div,
    px,
};

use super::away::{is_put_aside, put_aside};
use super::background_output::BackgroundOutput;
use super::behind::{Hearing, listening_of, wait_of};
use super::goal::GoalChange;
use super::model::{Composing, TaskModel, doing};
use super::standing::reviewing_of;
use crate::features::team::team_change_of;
use crate::model::Scope;
use crate::navigation::Place;
use crate::shared::calls::{is_settleable, takes_done, takes_keep};
use crate::shared::composer::attachments::{Receiver, takes_images};
use crate::shared::composer::comments::GatheredComment;
use crate::shared::composer::composer_commands::{
    ComposerCommand, GoalCommand, commands_of, compact_command_of, goal_command, goal_command_of,
    interrupt_command_of, model_command_of, press_of, rename_command_of, run_command_of,
};
use crate::shared::composer::help_me_fix::{Fix, HelpMeFix};
use crate::shared::composer::kit;
use crate::shared::conversation::Hears;
use crate::shared::conversation::composer::Sending;
use crate::shared::dictation::view::dictating;
use crate::shared::dictation::{Destination, Voice, voice_of};
use crate::shared::items::model::with_queued;
use crate::shared::merges::merging::MergingRow;
use crate::shared::merges::pinned_merges::PinnedMerges;
use crate::shared::models::browser::{Browse, ModelsBrowser};
use crate::shared::models::catalog::on_worker as offered_on;
use crate::shared::models::context_meter::{Compacting, Used, context_meter};
use crate::shared::models::view::{choice_picked, current_key, worker_choice};
use crate::shared::models::{Choice, upcoming_on};
use crate::shared::tasks::running::{pill_of, run_id_of};
use crate::shared::thread::kit as thread_kit;
use crate::shared::words::clock;
use crate::state::Saved;
use crate::styles;
use crate::views::live::scope;
use crate::views::{Goes, Going, host};

static STYLES: Module = styles::module("renderer/features/task/Task.module.css");
static LOCAL: Module = styles::module("renderer/shared/tasks/LocalPlace.module.css");
static STAND_IN: Module = styles::module("renderer/shared/tasks/StandInPlace.module.css");

/// Opens where a comment is: a canvas, a page, a line of the change.
type OpenComment = Rc<dyn Fn(&GatheredComment, &mut App)>;

/// Opens everyone on the task's team.
type OpenTeam = Rc<dyn Fn(&mut App)>;

/// Opens an address something of the task answers at.
type OpenAnswer = Rc<dyn Fn(&str, &mut App)>;

/// What opens on the composer's edge, by name; a merging pill opens by its own (`Pill::opens_by`).
const GOAL: &str = "goal";
pub const RUNS: &str = "runs";

/// The composer's pane.
/// What is over the composer of a task's as its head and its items stand, or nothing.
type Over = Rc<dyn Fn(&ThreadSnapshot, &[ThreadItem]) -> Option<AnyElement>>;

/// What another screen adds to the composer of a task shown in it: its aside's moves, and why one failed.
#[derive(Clone)]
pub struct AsideParts {
    pub moves: Over,
    pub failed: Rc<dyn Fn() -> Option<AnyElement>>,
}

pub struct ComposerPane {
    /// The help asked for with a run that failed, until it is taken.
    helping: HelpMeFix,
    pub(super) aside: Option<AsideParts>,
    /// It is of a task shown inside another screen.
    pub(super) within: bool,
    /// It is of the person's own chat on no project: nothing of a board, a change or a run is its.
    pub(super) own: bool,
    model: Rc<TaskModel>,
    saved: Saved,
    voice: Option<Voice>,
    goes: Goes,
    /// Why a goal command wasn't done.
    goal_note: Option<String>,
    /// What is open on the composer's edge, one at a time (the goal, the chip behind it, or a merging pill), and what is on
    /// its way into a branch, pinned there.
    pinned: PinnedMerges,
    hearing: Hearing,
    /// Its agent's context, being compacted from the ring.
    compacting: Rc<Compacting>,
    /// The command its lead left running whose output is shown.
    output: Option<BackgroundOutput>,
    /// Every model its lead can be on, over the window.
    browsing: bool,
    browser: ModelsBrowser,
    /// Opens everyone on the task's team.
    team: Option<OpenTeam>,
    scope: Scope,
    settings: Watch<AppSettings>,
    /// Opens where what its lead left running answers.
    answers: Option<OpenAnswer>,
    /// Opens where a comment gathered in the composer is.
    open_comment: Option<OpenComment>,
    /// The person's message is sent: the thread follows it to its end.
    sent: Rc<dyn Fn(&mut App)>,
    _telling: Task<()>,
    _hears: Hears,
}

impl ComposerPane {
    /// Its dictation, where the window can dictate.
    pub fn voice(&self) -> Option<&Voice> {
        self.voice.as_ref()
    }

    /// Puts a prompt about a failed run in it, unsent, with the end of what it printed.
    pub fn help(&self, run: &Fix, output: Option<String>) {
        let busy = (self.model.head())
            .and_then(|head| Some(head.session.as_ref()?.turn_running))
            .unwrap_or_default();
        self.helping.help(run, output.ok_or(()).map(Some), busy);
    }

    /// The composer of `thread_id`'s task, with the view model its screen draws the rest from: made together, so what is
    /// written is the composer's to show.
    pub fn new(
        make: impl FnOnce(&Composing) -> Rc<TaskModel> + 'static,
        workspace: &Rc<althar_client::Workspace>,
        saved: Saved,
        goes: Goes,
        sent: impl Fn(&mut App) + 'static,
        cx: &mut App,
    ) -> Entity<ComposerPane> {
        let workspace = workspace.clone();
        cx.new(|cx| {
            let (scope, telling) = scope(&workspace, cx);
            let composing = Composing::of(&saved, &scope);
            let model = make(&composing);
            // What is written is drawn here alone.
            let written = scope.clone().apart();
            model.composer().picks_heard_by(&written);
            ComposerPane {
                aside: None,
                within: false,
                own: false,
                _hears: composing.hear(model.draft(), &written),
                helping: HelpMeFix::new(model.draft(), &composing.drafts, &written),
                voice: voice_of(&saved, model.draft(), &scope, cx),
                goes,
                model,
                saved: saved.clone(),
                goal_note: None,
                settings: {
                    let told = scope.clone();
                    workspace
                        .reads()
                        .watch(&keys::settings(), true, move || told.changed())
                },
                answers: None,
                open_comment: None,
                compacting: Rc::new(Compacting::new(&scope)),
                pinned: PinnedMerges::new(&scope),
                hearing: Hearing::default(),
                output: None,
                browsing: false,
                browser: ModelsBrowser::new(&workspace, &saved, &scope),
                team: None,
                scope,
                sent: Rc::new(sent),
                _telling: telling,
            }
        })
    }

    /// Opens the task's team, as its screen does.
    pub fn on_team(&mut self, open: impl Fn(&mut App) + 'static) {
        self.team = Some(Rc::new(open));
    }

    /// Every model its lead can be on: the one picked leads next.
    fn models_browser(
        &self,
        known: &[AgentModels],
        agents: &[AgentStatus],
        choice: &Choice,
        me: &WeakEntity<ComposerPane>,
    ) -> AnyElement {
        let current = current_key(known, agents, choice);
        let browse = Browse {
            agents,
            without: None,
            value: &current,
        };
        let close = |this: &mut ComposerPane, cx: &mut Context<ComposerPane>| {
            this.browsing = false;
            cx.notify();
        };
        let (picks, closes) = (me.clone(), me.clone());
        let (known, agents, choice) = (known.to_vec(), agents.to_vec(), choice.clone());
        self.browser
            .view(
                "task-models",
                &browse,
                move |key, _, cx| {
                    let next = choice_picked(&known, &agents, &choice, key);
                    let _ = picks.update(cx, |this, cx| {
                        let session = this.model.conversation().session();
                        this.model.lead().choose(session.as_ref(), next);
                        close(this, cx);
                    });
                },
                move |_, cx| {
                    let _ = closes.update(cx, close);
                },
            )
            .into_any_element()
    }

    /// Opens where what its lead left running answers, as its screen opens a run's.
    pub fn on_answer(&mut self, open: impl Fn(&str, &mut App) + 'static) {
        self.answers = Some(Rc::new(open));
    }

    /// Opens where a comment gathered in the composer is, as its screen can.
    pub fn on_open_comment(&mut self, open: impl Fn(&GatheredComment, &mut App) + 'static) {
        self.open_comment = Some(Rc::new(open));
    }

    /// The comments gathered for the message, each as its chip.
    fn comments(&self) -> Vec<CommentChip> {
        let comments = self.model.composing().comments.clone();
        let draft = self.model.draft().to_owned();
        // A draft kept from before has its crops read as it shows, or it could never be sent.
        comments.load_crops(&draft);
        let gathered = comments.comments_of(&draft);
        gathered
            .iter()
            .enumerate()
            .map(|(at, comment)| {
                let (comments, draft, id) = (comments.clone(), draft.clone(), comment.id.clone());
                let mut chip = kit::comment(comment, at + 1)
                    .on_remove(move |_, _| comments.take_off(&draft, &id));
                if let Some(open) = self.open_comment.clone() {
                    let on = comment.clone();
                    chip = chip.on_open(move |_, cx| open(&on, cx));
                }
                chip
            })
            .collect()
    }

    /// Whose place its lead holds, where a usage limit handed the task to it: pressed, that one is picked again.
    fn stand_in(&self, head: &ThreadSnapshot) -> Option<AnyElement> {
        let session = head.session.as_ref().filter(|session| session.held)?;
        let lead = self.model.lead();
        if lead.waiting(Some(session)).is_some()
            || lead.moving().is_some()
            || upcoming_on(session).is_some()
        {
            return None;
        }
        let given = session.stands_in.as_ref()?;
        let names = self.model.names();
        let name = names
            .model(Some(&given.agent_id), given.model.as_deref(), None)
            .name;
        let text = &words().app.shared.stand_in;
        let now = althar_words::clock::now();
        let until = given.until.as_deref().map(|until| clock(until, now));
        let why = text.why(
            &name,
            until.as_deref().unwrap_or_default(),
            given.why.as_ref().map(|why| why.as_str()),
        );
        let (picks, choice) = (
            self.model.clone(),
            Choice {
                agent_id: given.agent_id.clone(),
                model: given.model.clone(),
                effort: given.effort.clone(),
            },
        );
        let label = SharedString::from(text.place(&name));
        let place = el(&STAND_IN, "place")
            .tag("button")
            .on(div()
                .id("stand-in-place")
                .role(Role::Button)
                .aria_label(label.clone())
                .on_click(move |_, _, _| {
                    let session = picks.conversation().session();
                    picks.lead().choose(session.as_ref(), choice.clone());
                }))
            .text(label);
        Some(Tooltip::new("stand-in", place.into_any_element(), why).into_any_element())
    }

    pub fn model(&self) -> &Rc<TaskModel> {
        &self.model
    }

    /// Puts the person in its field.
    pub fn focus(&self, cx: &mut Context<ComposerPane>) {
        let composing = self.model.composing();
        composing.drafts.focus_draft(self.model.draft(), None);
        cx.notify();
    }

    fn receiver(&self, head: &ThreadSnapshot, items: &[ThreadItem]) -> Receiver {
        let receiving = self.model.receiving(head, items);
        let models = self.model.models();
        Receiver {
            name: self.agent_name(head, receiving.as_deref()),
            takes: takes_images(
                models.as_ref().map(|models| models.as_slice()),
                receiving.as_deref(),
            ),
        }
    }

    fn agent_name(&self, head: &ThreadSnapshot, id: Option<&str>) -> String {
        let Some(id) = id else { return String::new() };
        self.model
            .agents()
            .and_then(|agents| {
                agents
                    .iter()
                    .find(|agent| agent.id == id)
                    .map(|agent| agent.name.clone())
            })
            .or_else(|| {
                head.session
                    .as_ref()
                    .filter(|session| session.agent_id == id)
                    .map(|session| session.agent_name.clone())
            })
            .unwrap_or_else(|| id.to_owned())
    }

    /// Whose what is dictated here is, for the pill that carries it, and the project whose names it spells.
    fn says_whose(&self, head: &ThreadSnapshot) {
        let Some(voice) = &self.voice else { return };
        let text = &words().app.task.view;
        let workspace = self.model.workspace();
        // Sent from elsewhere only while its lead is on it; otherwise its own composer starts one.
        let held = head.session.as_ref().is_some_and(|session| session.held);
        let to = Destination {
            to: text.carried_to(&head.task.title),
            back: Some(Place::thread(&head.thread_id).in_workspace(&workspace.id)),
            thread: held.then(|| (workspace.clone(), head.thread_id.clone())),
            send: text.carried_send.to_owned(),
            take: text.carried_take.to_owned(),
        };
        voice.about(Some(to), Some((workspace, &head.project.id)));
    }

    /// A goal command, typed whole or done from the composer's /goal: set, changed, paused, resumed or cleared at once,
    /// never sent to the lead. With attachments it isn't done, and the words stay. False where the words aren't one.
    fn run_goal(&mut self, body: &str, cx: &mut Context<ComposerPane>) -> bool {
        let Some(goal) = goal_command(body) else {
            return false;
        };
        let Some(head) = self.model.head() else {
            return false;
        };
        let items = self.model.items();
        let composing = self.model.composing().clone();
        let draft = self.model.draft().to_owned();
        let shows = matches!(goal, GoalCommand::Show) && head.task.goal.is_some();
        let keep = |composing: &Composing| {
            composing.drafts.set_text(&draft, |current| {
                if current.is_empty() { body } else { current }.to_owned()
            });
        };
        // Where this window can't set one, it says where they're set, the words kept; a goal there is only shown.
        if !shows && !self.model.workspace().calls().sets_goals() {
            self.goal_note = Some(words().errors.general.codes.forbidden.goals.to_owned());
            keep(&composing);
            cx.notify();
            return true;
        }
        let attached = self.model.images().props(&self.receiver(&head, &items));
        if !attached.images.is_empty()
            || !attached.files.is_empty()
            || !composing.comments.comments_of(&draft).is_empty()
        {
            self.goal_note = Some(words().app.task.view.attachments_with_goal.to_owned());
            keep(&composing);
            cx.notify();
            return true;
        }
        self.goal_note = None;
        let change = match goal {
            GoalCommand::Show => {
                if head.task.goal.is_some() {
                    self.pinned.opens(GOAL, true);
                    composing.drafts.sent(&draft);
                } else {
                    composing.drafts.set_text(&draft, |_| "/goal ".to_owned());
                }
                cx.notify();
                return true;
            }
            GoalCommand::Pause => GoalChange::Pause,
            GoalCommand::Resume => GoalChange::Resume,
            GoalCommand::Clear => GoalChange::Clear,
            GoalCommand::Set(objective) => GoalChange::Set(objective),
            GoalCommand::Edit(objective) => GoalChange::Edit(objective),
        };
        composing.drafts.sent(&draft);
        let starts = matches!(change, GoalChange::Set(_) | GoalChange::Resume);
        let session = head.session.as_ref();
        let waiting = self.model.lead().waiting(session);
        let lead = if !starts {
            None
        } else if let Some(waiting) = &waiting {
            self.model.lead().keep();
            Some(waiting.clone())
        } else if session.is_some_and(|session| session.held) {
            None
        } else {
            self.model.chosen(&head, &items)
        };
        let (body, giving) = (body.to_owned(), self.model.lead().clone());
        let waiting = waiting.filter(|_| starts);
        self.model.set_goal(change, lead.as_ref(), move || {
            composing
                .drafts
                .set_text(&draft, |current| with_queued(current, &body));
            if let Some(waiting) = waiting {
                giving.give_back(waiting);
            }
        });
        cx.notify();
        true
    }

    /// What the composer sends: a goal command is done at once; anything else goes with its images and comments, unless
    /// they can't go yet, when the composer says why and keeps it all.
    pub(super) fn submit(&mut self, body: &str, now: bool, cx: &mut Context<ComposerPane>) {
        if self.run_goal(body, cx) {
            return;
        }
        self.goal_note = None;
        let Some(head) = self.model.head() else {
            return;
        };
        let items = self.model.items();
        let receiver = self.receiver(&head, &items);
        // With no lead working, what the person says starts the one picked, as its first turn.
        let held = head.session.as_ref().is_some_and(|session| session.held);
        let start = (!held).then(|| self.model.chosen(&head, &items)).flatten();
        let model = self.model.clone();
        self.model.composer().submit(
            body,
            now,
            Sending {
                receiver,
                after: self.model.last_sequence(),
                deliver: Box::new(move |words, now, outgoing| {
                    model.send(&words, now && held, start, outgoing)
                }),
                taken: Some(Box::new({
                    let undo = self.model.turn_undo().clone();
                    move || undo.dismiss()
                })),
                lines_kept: Some(Box::new({
                    let changes = self.model.changes().clone();
                    move || changes.reread()
                })),
            },
        );
        (self.sent)(cx);
        cx.notify();
    }

    /// What a slash in the composer offers: what this task can do now, each as its own press does it.
    fn commands(
        &self,
        head: &ThreadSnapshot,
        me: &WeakEntity<ComposerPane>,
        cx: &mut App,
    ) -> Vec<ComposerCommand> {
        let task = &head.task;
        let text = &words().app.conversation.composer_commands;
        let model = &self.model;
        let does = |act: fn(&TaskModel)| -> Rc<dyn Fn()> {
            let model = model.clone();
            Rc::new(move || act(&model))
        };
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let way = Ways::of(head);
        let shelves = !self.own
            && task.phase != Some(TaskPhase::Settled)
            && (task.scratch == Some(true)
                || (task.kind == Some(TaskKind::Plain) && task.changes.is_empty()));
        // A goal typed whole goes the way the composer's words do: heard on this pane once the command has run.
        let goal = {
            let (me, async_cx) = (me.clone(), cx.to_async());
            Rc::new(move |body: &str| {
                let (me, body) = (me.clone(), body.to_owned());
                async_cx
                    .spawn(async move |cx| {
                        let _ = me.update(cx, |this, cx| this.run_goal(&body, cx));
                    })
                    .detach();
            })
        };
        let renames = model.clone();
        let runs = model.clone();
        commands_of(vec![
            (model.workspace().calls().sets_goals())
                .then(|| goal_command_of(task.goal.as_ref(), goal)),
            model_command_of(
                &model.models().unwrap_or_default(),
                words().app.task.view.lead_noun,
                &model.agents().unwrap_or_default(),
                model.choice(head, &model.items()).as_ref(),
                {
                    let picks = model.clone();
                    Rc::new(move |choice| {
                        let session = picks.conversation().session();
                        picks.lead().choose(session.as_ref(), choice);
                    })
                },
            ),
            compact_command_of(
                head.session.as_ref(),
                does(|model| model.conversation().compact()),
            ),
            interrupt_command_of(
                busy,
                words().app.task.view.lead_noun,
                does(TaskModel::interrupt),
            ),
            way.ship.map(|commits| {
                press_of(
                    "ship",
                    &text.ship.does(way.reviewed),
                    "up",
                    does(TaskModel::ship),
                    Some(&text.ship.commits(commits)),
                )
            }),
            way.done.then(|| {
                press_of(
                    "done",
                    text.done.does,
                    "check",
                    does(TaskModel::mark_done),
                    None,
                )
            }),
            way.keep
                .then(|| press_of("keep", text.keep.does, "pin", does(TaskModel::keep), None)),
            (task.to_change == Some(true) && !self.own).then(|| {
                press_of(
                    "change",
                    text.change.does,
                    "pr",
                    does(TaskModel::make_change),
                    None,
                )
            }),
            shelves.then(|| {
                if task.scratch == Some(true) {
                    press_of(
                        "board",
                        text.board.does,
                        "board",
                        does(|model| model.shelve(false)),
                        None,
                    )
                } else {
                    press_of(
                        "scratch",
                        text.scratch.does,
                        "boards",
                        does(|model| model.shelve(true)),
                        None,
                    )
                }
            }),
            (task.worktree.is_some() && task.review.is_none() && !self.own).then(|| {
                run_command_of(
                    &task.runnables,
                    Rc::new(move |id: Option<&str>| runs.run_project(id)),
                )
            }),
            Some(rename_command_of(Rc::new(move |title: &str| {
                renames.rename(title)
            }))),
        ])
    }

    /// The lines over the composer: what went wrong, what waits on the person, and who takes over.
    fn notice(&self, head: &ThreadSnapshot) -> Vec<AnyElement> {
        let text = &words().app.task.view;
        let task = &head.task;
        let mut lines: Vec<AnyElement> = Vec::new();
        lines.extend(self.aside.as_ref().and_then(|aside| (aside.failed)()));
        if self.model.turn_undo().restored() {
            let said = words().app.task.turn_undo.restored;
            lines.push(
                div()
                    .id("turn-restored")
                    .role(Role::Status)
                    .aria_label(said)
                    .child(said)
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .into_any_element(),
            );
        }
        if let Some(note) = &self.goal_note {
            lines.push(
                div()
                    .id("goal-note")
                    .role(Role::Alert)
                    .aria_label(SharedString::from(note.clone()))
                    .child(SharedString::from(note.clone()))
                    .aria(Aria {
                        live: Some(Live::Assertive),
                        ..Aria::default()
                    })
                    .into_any_element(),
            );
        }
        let model = &self.model;
        let link = |id: &'static str, label: String, act: Rc<dyn Fn()>| {
            LinkButton::new(id, label).on_click(move |_, _, _| act())
        };
        let does = |act: fn(&TaskModel)| -> Rc<dyn Fn()> {
            let model = model.clone();
            Rc::new(move || act(&model))
        };
        if let Some(error) = model.error() {
            let dismiss = link(
                "dismiss",
                text.dismiss.to_owned(),
                does(|model| model.conversation().dismiss_error()),
            );
            let goes = self.goes.clone();
            let sign_in = model.host_signed_out().then(|| {
                LinkButton::new("host-sign-in", words().app.conversation.way_out.sign_in).on_click(
                    move |_, _, cx| {
                        goes.tell(Going::OpenSettings(Some("code-hosts".to_owned())), cx);
                    },
                )
            });
            let mut ways = El::new();
            if let Some(sign_in) = sign_in {
                ways = ways.element(sign_in);
            }
            let ways = ways.element(dismiss);
            lines.push(
                el(&STYLES, "failure")
                    .element(Problem::new("task-error", error).action(ways))
                    .into_any_element(),
            );
        }
        // The words, and what they offer after them, in their line.
        let row = |words: String, way: LinkButton| {
            (El::new().text(format!("{words} ")).inline(way)).into_any_element()
        };
        // A conflict that is the person's, or one Althar couldn't look for: why, and what asks again.
        let conflict = if let Some(back) = &task.handed_back {
            Some((back.clone(), text.resolve_now))
        } else if let Some(unsent) = &task.conflict_unsent {
            Some((text.conflict_unsent(unsent), text.resolve_now))
        } else {
            task.conflict_unchecked
                .as_ref()
                .filter(|_| task.not_in_workspace.is_none())
                .map(|why| (text.conflict_unchecked(why), text.look_again))
        };
        if let Some((words, act)) = conflict {
            lines.push(row(
                words,
                link(
                    "resolve",
                    act.to_owned(),
                    does(TaskModel::resolve_conflicts_now),
                ),
            ));
        }
        // Its lead's work on its worker hasn't come back: why, until it has; Try again where trying can help.
        if let Some(why) = &task.not_in_workspace {
            if let Some(since) = &task.not_in_workspace_away_since {
                if !is_put_aside(&task.id, since) {
                    let (task, since, scope) = (task.id.clone(), since.clone(), self.scope.clone());
                    let dismiss = Rc::new(move || {
                        put_aside(&task, &since);
                        scope.changed();
                    });
                    lines.push(row(
                        why.clone(),
                        link("dismiss-away", text.dismiss.to_owned(), dismiss),
                    ));
                }
            } else {
                let busy = model
                    .conversation()
                    .busy()
                    .contains(doing::PUSH_FROM_WORKER);
                lines.push(row(
                    why.clone(),
                    link(
                        "push-from-worker",
                        text.try_again.to_owned(),
                        does(TaskModel::push_from_worker),
                    )
                    .disabled(busy),
                ));
            }
        }
        let session = head.session.as_ref();
        if let Some(waiting) = model.lead().waiting(session) {
            let names = model.names();
            let to = names
                .model(Some(&waiting.agent_id), waiting.model.as_deref(), None)
                .name;
            let from = lead_name(model, head);
            lines.push(row(
                text.handing_over(&to, &from),
                link(
                    "keep-lead",
                    text.keep(&from),
                    does(|model| model.lead().keep()),
                ),
            ));
        } else if session.is_none_or(|session| !session.held)
            && model.agents().is_some_and(|agents| agents.is_empty())
        {
            lines.push(div().child(text.needs_agent).into_any_element());
        }
        if let Some(back) = self.pinned.back() {
            lines.push(merging_back(&back));
        }
        lines
    }

    /// What goes on outside the conversation, as one chip over its end: why it waits, what its lead left running, the pull
    /// requests it listens to.
    fn behind(
        &mut self,
        head: &ThreadSnapshot,
        items: &[ThreadItem],
        me: &WeakEntity<ComposerPane>,
    ) -> Behind {
        let now = althar_words::clock::now();
        let task = &head.task;
        let left = head
            .session
            .as_ref()
            .map_or(&[][..], |session| &session.background);
        let processes = pill_of(left, &task.launches, now, false);
        // Where each answers, by its row.
        let urls: Vec<(String, String)> = processes
            .iter()
            .filter_map(|row| {
                let url = match run_id_of(&row.id) {
                    Some(run) => task.launches.iter().find(|one| one.id == run)?.url.clone(),
                    None => left.iter().find(|one| one.id == *row.id)?.url.clone(),
                };
                Some((row.id.to_string(), url?))
            })
            .collect();
        let held: Vec<_> = task
            .queued
            .as_ref()
            .and_then(|queued| queued.holders.clone())
            .unwrap_or_default();
        let model = |act: fn(&TaskModel, &str)| {
            let model = self.model.clone();
            move |id: &str, _: &mut Window, _: &mut App| act(&model, id)
        };
        let (frees, shown, outputs) = (self.model.clone(), processes.clone(), me.clone());
        let answers = self.answers.clone();
        let opens = me.clone();
        let mut behind = Behind::new(
            "task-behind",
            BehindProps {
                wait: wait_of(task),
                processes,
                sources: listening_of(head, items, now),
                heard: self.hearing.heard(items),
                open: Some(self.pinned.edge().as_deref() == Some(RUNS)),
                ..BehindProps::default()
            },
        )
        // What it listens to is only ever its pull requests, so the chip counts them as such.
        .sources(|count| words().app.task.behind.sources(count))
        .on_stop_held(move |task_id, _, _| {
            // Stopping what a task left running frees its place.
            let holder = held.iter().find(|one| one.task_id == task_id);
            if let Some((holder, thread)) =
                holder.and_then(|holder| Some((holder, holder.thread_id.as_deref()?)))
            {
                for command in &holder.running {
                    frees.stop_background(Some(thread), &command.id);
                }
            }
        })
        .on_stop(model(|model, id| match run_id_of(id) {
            Some(run) => model.conversation().stop_launch(run),
            None => model.stop_background(None, id),
        }))
        .on_dismiss(model(TaskModel::clear_background))
        .on_output(move |id, _, cx| {
            let Some(process) = shown.iter().find(|one| one.id == id) else {
                return;
            };
            let _ = outputs.update(cx, |this, cx| {
                this.output = Some(BackgroundOutput::new(
                    this.model.workspace(),
                    &this.scope,
                    this.model.thread_id(),
                    process,
                ));
                cx.notify();
            });
        })
        .on_open_url(move |id, _, cx| {
            // It answers beside the conversation, as a run's address does.
            if let Some((_, url)) = urls.iter().find(|(row, _)| row == id)
                && let Some(answers) = &answers
            {
                answers(url, cx);
            }
        })
        .on_stop_listening(model(TaskModel::stop_listening))
        .on_open_change(move |open, _, cx| {
            let _ = opens.update(cx, |this, cx| {
                this.pinned.opens(RUNS, open);
                cx.notify();
            });
        });
        // Behind another in its project's line, it can go first in it from here; what continues keeps its order.
        if task.front == Some(true) {
            let model = self.model.clone();
            behind = behind.on_front(move |_, _| model.move_to_front());
        }
        // Held back while the computer lets fewer work than the number: it starts now, as the person's own start.
        if task
            .queued
            .as_ref()
            .is_some_and(|queued| queued.held.is_some())
        {
            let model = self.model.clone();
            behind = behind.on_start_anyway(move |_, _| model.start_anyway());
        }
        behind
    }

    /// Its goal, over the composer.
    fn goal(&self, head: &ThreadSnapshot, me: &WeakEntity<ComposerPane>) -> Option<Goal> {
        let goal = head.task.goal.as_ref()?;
        let expand = me.clone();
        let press = |change: GoalChange| {
            let model = self.model.clone();
            move |_: &mut Window, _: &mut App| {
                // A goal resumed with no lead working starts the one picked.
                let start = (change == GoalChange::Resume)
                    .then(|| {
                        let head = model.head()?;
                        let held = head.session.as_ref().is_some_and(|session| session.held);
                        (!held)
                            .then(|| model.chosen(&head, &model.items()))
                            .flatten()
                    })
                    .flatten();
                model.set_goal(change.clone(), start.as_ref(), || {});
            }
        };
        let (edits, putting_back) = (self.model.clone(), self.model.clone());
        let shown = Goal::new(
            "task-goal",
            GoalProps {
                goal: GoalView {
                    objective: goal.objective.clone().into(),
                    status: match goal.status {
                        althar_contract::ThreadGoalStatus::Active => GoalStatus::Active,
                        althar_contract::ThreadGoalStatus::Paused => GoalStatus::Paused,
                        althar_contract::ThreadGoalStatus::Blocked => GoalStatus::Blocked,
                        althar_contract::ThreadGoalStatus::Complete => GoalStatus::Complete,
                        althar_contract::ThreadGoalStatus::Limited => GoalStatus::Limited,
                    },
                    rounds: goal.rounds as f64,
                    round_limit: goal.round_limit as f64,
                    progress: goal.progress.clone().map(Into::into),
                    detail: goal.detail.clone().map(Into::into),
                    waiting: goal.waiting,
                    set_by: goal.set_by.as_ref().map(|by| match by.as_str() {
                        "person" => SetBy::Person,
                        "anotherConnection" => SetBy::AnotherConnection,
                        _ => SetBy::Unknown,
                    }),
                },
                objective_limit: limits::GOAL as f64,
                expanded: self.pinned.edge().as_deref() == Some(GOAL),
            },
        )
        .on_expand(move |open, _, cx| {
            let _ = expand.update(cx, |this, cx| {
                this.pinned.opens(GOAL, open);
                cx.notify();
            });
        });
        // One this window can't change is only shown.
        if !self.model.workspace().calls().sets_goals() {
            return Some(shown);
        }
        Some(
            shown
                .on_pause(press(GoalChange::Pause))
                .on_resume(press(GoalChange::Resume))
                .on_clear(press(GoalChange::Clear))
                .on_edit(move |objective, _, _| edits.edit_goal(objective))
                .unsent(self.model.goal_unsent().map(Into::into))
                .on_put_back(move |_, _| putting_back.put_goal_back()),
        )
    }
}

/// Where a task works, said under its composer: one quiet word beside the lead's model, Local, named in full on pointing.
fn local_place(path: Option<&str>) -> AnyElement {
    let text = &words().app.shared.local;
    let label = path.map_or_else(
        || text.in_checkout.to_owned(),
        |path| text.in_checkout_at(path),
    );
    let place = el(&LOCAL, "place")
        .tag("span")
        .child(
            El::new()
                .tag("svg")
                .styling(Icon::new(IconName::Folder).size(12.)),
        )
        .text(text.place);
    Tooltip::new("local-place", place.into_any_element(), label).into_any_element()
}

/// One on its way, as the kit draws it.
/// A pill for each branch's merges on its way in, or just in, over a composer.
pub fn merging_pills(
    pinned: &PinnedMerges,
    opens: impl Fn(&str, bool, &mut App) + 'static,
) -> Vec<MergingPill> {
    let opens = Rc::new(opens);
    (pinned.pills().into_iter())
        .map(|pill| {
            let (opens, which) = (opens.clone(), pill.opens_by());
            MergingPill::new(
                SharedString::from(which.clone()),
                MergingPillProps {
                    rows: pill.rows.iter().map(merging_row).collect(),
                    branch: pill.branch.map(Into::into),
                    open: Some(pill.open),
                    leaving: pill.leaving,
                    ..MergingPillProps::default()
                },
            )
            .on_open_change(move |open, _, cx| opens(&which, open, cx))
        })
        .collect()
}

/// Why merges came back, on a composer's notice line.
pub fn merging_back(back: &[MergingRow]) -> AnyElement {
    MergingBack::new(back.iter().map(merging_row).collect()).into_any_element()
}

fn merging_row(row: &MergingRow) -> KitMergingRow {
    let shared = |text: &Option<String>| text.clone().map(SharedString::from);
    KitMergingRow {
        key: row.key.clone().into(),
        label: row.label.clone().into(),
        title: row.title.clone().into(),
        url: shared(&row.url),
        state: thread_kit::named(row.state.as_str())
            .unwrap_or(althar_kit::foundations::merge_line::MergeLineState::Waiting),
        reason: shared(&row.reason),
        once: shared(&row.once),
    }
}

/// Who leads it, by the name its header says: the one on it now, else the last, else the one its plan names.
pub fn lead_name(model: &TaskModel, head: &ThreadSnapshot) -> String {
    let names = model.names();
    let session = head.session.as_ref();
    match session.filter(|session| session.held) {
        Some(session) => {
            names
                .model(
                    Some(&session.agent_id),
                    model.lead_model(session).as_deref(),
                    session.account.as_deref(),
                )
                .name
        }
        None => match (model.lead().taking(session), &head.task.lead) {
            (Some(taking), _) => {
                names
                    .model(Some(&taking.agent_id), taking.model.as_deref(), None)
                    .name
            }
            (None, Some(lead)) => {
                names
                    .model(
                        Some(&lead.agent_id),
                        lead.model.as_deref(),
                        lead.account.as_deref(),
                    )
                    .name
            }
            (None, None) => words().app.task.view.no_lead.to_owned(),
        },
    }
}

/// How a finished task may be settled, or what waits on its branch shipped: what its header's chip and its composer offer.
pub struct Ways {
    /// Commits held for Ship.
    pub ship: Option<f64>,
    pub reviewed: bool,
    pub done: bool,
    pub keep: bool,
    /// What its review after a merge found, in its words: Fix it, or Leave it.
    pub found: Option<String>,
}

impl Ways {
    pub fn of(head: &ThreadSnapshot) -> Ways {
        let task = &head.task;
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let kind = task.kind.as_ref().map_or("change", |kind| kind.as_str());
        let phase = task.phase.as_ref().map_or("", |phase| phase.as_str());
        let reviewing = reviewing_of(task);
        let open = task.changes.iter().any(|one| one.state.as_str() == "open");
        Ways {
            ship: task
                .held
                .as_ref()
                .filter(|_| !busy && matches!(task.phase, Some(TaskPhase::Ready | TaskPhase::Kept)))
                .map(|held| held.commits.get()),
            reviewed: task
                .steps
                .iter()
                .any(|step| step.key.as_str() == "review" && !step.skipped),
            done: !busy
                && is_settleable(kind, phase, task.nothing_built)
                && takes_done(kind, reviewing, task.nothing_built),
            keep: !busy && takes_keep(phase, Some(&task.state), open),
            found: task
                .after_merge
                .as_ref()
                .filter(|after| !busy && after.state.as_str() == "found")
                .map(|after| after.words.clone()),
        }
    }
}

impl Render for ComposerPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ComposerPane>) -> impl IntoElement {
        let text = &words().app.task.view;
        let me = cx.entity().downgrade();
        let Some(head) = self.model.head() else {
            return div().into_any_element();
        };
        self.says_whose(&head);
        let items = self.model.items();
        self.pinned.show(&items);
        let model = self.model.clone();
        let session = head.session.as_ref();
        let busy = session.is_some_and(|session| session.turn_running);
        let receiver = self.receiver(&head, &items);
        model
            .composer()
            .set_agent(model.receiving(&head, &items).as_deref());
        let drafts = model.composing().drafts.clone();
        let draft = model.draft().to_owned();
        let queued = model.queued(&head, &items);
        let (images, files, note) = kit::attachments(&model.images().props(&receiver));
        // What a task that finished and isn't a change is likely told next, for Tab to take.
        let way = Ways::of(&head);
        let steers = self
            .settings
            .data()
            .is_some_and(|settings| settings.send_mid_turn == Some(AppSettingsSendMidTurn::Steer));
        let props = ComposerProps {
            value: drafts.text(&draft).into(),
            steer: steers,
            placeholder: if busy {
                if steers {
                    text.placeholder_busy_steer
                } else {
                    text.placeholder_busy
                }
                .into()
            } else if self.within {
                text.reply.into()
            } else {
                text.placeholder(&receiver.name).into()
            },
            busy,
            queued: queued.iter().map(kit::queued).collect(),
            suggestion: (self.helping.suggestion().map(Into::into))
                .or_else(|| (way.done && !self.within).then(|| text.suggest.into())),
            images,
            files,
            file_note: note,
            ..ComposerProps::default()
        };
        let heard = |then: fn(&mut ComposerPane, SharedString, &mut Context<ComposerPane>)| {
            let me = me.clone();
            Rc::new(move |words: SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| then(this, words, cx));
            })
        };
        let queue = Rc::new(queued);
        let (edits, sends, takes) = (model.clone(), model.clone(), model.clone());
        let (editing, sending) = (queue.clone(), queue);
        let stops = model.clone();
        let (drops_image, drops_file) = (model.clone(), model.clone());
        let handlers = ComposerHandlers {
            on_change: Some(heard(|this, words, cx| {
                let draft = this.model.draft().to_owned();
                this.model
                    .composing()
                    .drafts
                    .set_text(&draft, |_| words.to_string());
                cx.notify();
            })),
            on_submit: Some(heard(|this, words, cx| this.submit(&words, false, cx))),
            on_send_now: Some(heard(|this, words, cx| this.submit(&words, true, cx))),
            on_stop_agent: busy.then(|| {
                Rc::new(move |_: &mut Window, _: &mut App| stops.interrupt())
                    as Rc<dyn Fn(&mut Window, &mut App)>
            }),
            on_edit_queued: Some(Rc::new(
                move |id: SharedString, _: &mut Window, _: &mut App| {
                    edits.composer().edit(&id, &editing)
                },
            )),
            on_send_queued_now: Some(Rc::new(
                move |id: SharedString, _: &mut Window, _: &mut App| {
                    sends
                        .composer()
                        .send_queued_now(&id, &sending, sends.last_sequence())
                },
            )),
            on_unqueue: Some(Rc::new(
                move |id: SharedString, _: &mut Window, _: &mut App| {
                    takes.conversation().take_back(&id, || {});
                },
            )),
            on_add_files: Some({
                let (adds, receiver) = (model.clone(), receiver.clone());
                Rc::new(move |files, _, _: &mut Window, cx: &mut App| {
                    adds.images().add(kit::added(files), &receiver, &host(cx));
                })
            }),
            on_remove_image: Some(Rc::new(
                move |id: SharedString, _: &mut Window, _: &mut App| {
                    drops_image.images().remove_image(&id)
                },
            )),
            on_remove_file: Some(Rc::new(
                move |id: SharedString, _: &mut Window, _: &mut App| {
                    drops_file.images().remove_file(&id)
                },
            )),
            ..ComposerHandlers::default()
        };
        let asks = model.clone();
        let mut composer = Composer::new("task-composer", props)
            .takes_focus(move || asks.composing().drafts.take_focus(asks.draft()))
            .handlers(handlers)
            .history(kit::history(&drafts.history(&draft)))
            .commands(
                self.commands(&head, &me, cx)
                    .iter()
                    .map(kit::command)
                    .collect(),
            )
            .picks(model.composer().picks().iter().map(kit::picks).collect())
            .comments(self.comments());
        for notice in self.notice(&head) {
            composer = composer.notice(notice);
        }
        let items = self.model.items();
        if let Some(moves) = (self.aside.as_ref()).and_then(|aside| (aside.moves)(&head, &items)) {
            composer = composer.above(moves);
        }
        // /goal picked shows the goal itself where it is typed: its line over the composer steps aside.
        let commanding = drafts.text(&draft).starts_with("/goal ");
        if let Some(goal) = self.goal(&head, &me).filter(|_| !commanding) {
            composer = composer.above(goal);
        }
        composer = composer.above(self.behind(&head, &items, &me));
        let opens = me.clone();
        let pills = merging_pills(&self.pinned, move |which, open, cx| {
            let _ = opens.update(cx, |this, cx| {
                this.pinned.opens(which, open);
                cx.notify();
            });
        });
        for pill in pills {
            composer = composer.above(pill);
        }
        let compacts = model.clone();
        let ring = context_meter(
            "task-context",
            session,
            &model.names(),
            Used {
                usage: head.usage.as_deref(),
                heading: text.usage_heading,
            },
            &self.compacting,
            move || compacts.conversation().compacts(),
        );
        if let Some(ring) = ring {
            composer = composer.meter(ring);
        }
        let mut over: Vec<AnyElement> = Vec::new();
        let mut pickers: Vec<AnyElement> = Vec::new();
        if let Some(agents) = model.agents().filter(|agents| !agents.is_empty())
            && let Some(choice) = model.choice(&head, &items)
        {
            let known = model.models();
            let picks = model.clone();
            let known = known.as_ref().map_or(&[][..], |known| known.as_slice());
            let current = current_key(known, &agents, &choice);
            let on_worker = model.on_worker(&head);
            if self.browsing {
                // On a worker, only what it offers there.
                let there = (on_worker.as_ref()).map(|worker| offered_on(known, &agents, worker));
                let (known, agents) = there
                    .as_ref()
                    .map_or((known, &agents[..]), |(known, agents)| (known, agents));
                over.push(self.models_browser(known, agents, &choice, &me));
            }
            let mut picker = worker_choice(
                "task-model",
                text.lead,
                known,
                &agents,
                on_worker.as_ref(),
                &choice,
                &self.saved,
                Rc::new(move |choice, _, _| {
                    let session = picks.conversation().session();
                    picks.lead().choose(session.as_ref(), choice);
                }),
            );
            picker = picker.on_browse({
                let me = me.clone();
                move |_, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.browsing = true;
                        cx.notify();
                    });
                }
            });
            if choice.model.is_some() {
                let browser = self.browser.clone();
                picker = picker
                    .on_make_default(move |effort, _, _| browser.make_default(&current, &effort));
            }
            if let Some(team) = self.team.clone().filter(|_| {
                let on_board = model.on_board(&head.task.id);
                on_board.is_some_and(|task| team_change_of(&task).is_some())
            }) {
                picker = picker.on_team(move |_, cx| team(cx));
            }
            pickers.push(picker.into_any_element());
        }
        if let Some(place) = self.stand_in(&head) {
            pickers.push(place);
        }
        // Where it works, under its composer: Local, in the person's own checkout.
        if head.task.local == Some(true) {
            pickers.push(local_place(head.task.worktree.as_deref()));
        }
        if !pickers.is_empty() {
            composer = composer.picker(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(px(4.))
                    .children(pickers),
            );
        }
        let composer = dictating(composer, self.voice.as_ref(), &self.goes, window, cx);
        let mut pane = el(&STYLES, "composer").element(composer);
        for one in over {
            pane = pane.element(one);
        }
        if let Some(output) = &self.output {
            let me = me.clone();
            pane = pane.element(output.dialog(move |_, cx| {
                let _ = me.update(cx, |this, cx| {
                    this.output = None;
                    cx.notify();
                });
            }));
        }
        pane.into_any_element()
    }
}

/// The mark of an agent the kit knows, by its id.
pub fn agent_mark(agent_id: &str) -> Option<Brand> {
    crate::shared::models::agents::brand_of(agent_id)
        .and_then(|brand| thread_kit::brand(&format!("{brand:?}")))
}
