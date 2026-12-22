//! The window you come back to, once there are projects (the renderer's `HomeView.tsx`): across every project, what
//! waits on you, answered where it is when a click will do and opened as its task when it needs reading, and what the
//! loop did since you last left; beside them, the projects, each with its mark. A task that waits on you is in what
//! needs you, not again in what is in progress; one that waits for a free agent stands still in its project's row,
//! which says what it waits for.
//!
//! Drawn on the kit's Home parts. The kit's `Home` screen itself (`screens/Home`) isn't ported: this lays its two
//! columns out in its place. The place to ask goes to a project's coordinator; the person's chats on no project
//! (`useChats`, the kit's `ChatList`) aren't ported yet.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::reads::keys;
use althar_contract::{AttentionRequest, Status};
use althar_kit::code::command_glance::command_glance;
use althar_kit::foundations::{IconName, ProjectMark, TaskStatus as KitStatus};
use althar_kit::observe::Observe as _;
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, Heading, HeadingLevel, LinkButton, MergeButton,
    MergeStanding, Problem,
};
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_composer::place_pick::{
    Pickers, PlacePick, PlacePickProject, PlacePickProps, ProjectRef as PickProject,
};
use althar_kit_home::{
    Ideas, IdeasProps, NeedAnswer, NeedLine, NeedLineProps, NeedList, ProjectList, ProjectListItem,
    ProjectListProps, ProjectListTask, ProjectRef as KitProject, SinceRow, SinceRowProps,
};
use althar_kit_thread::permission_answers::{PermissionAnswers, PermissionAnswersProps};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, Role,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, div,
    px,
};
use jiff::Timestamp;
use serde::de::DeserializeOwned;

use super::ask::{AskModel, Asking, Sent};
use super::glance::{Glancing, HomeGlance, home_glance_of, ref_of};
use super::model::HomeModel;
use super::needs::{AnsweredCall, Need, ProjectRef, Saying};
use super::screen::{Line, ProjectRow, Run, line_of, looked_of, queued_words_of, rows_of, runs_of};
use crate::data::boards::{HomeAsked, HomeWork};
use crate::data::merges::Merges;
use crate::features::board::work_actions::{Action, ActionFailure};
use crate::features::settings::choices::alike;
use crate::features::task::calls_view::{answer_of, request_of};
use crate::navigation::Place;
use crate::shared::calls::{Glance, Reply, reply_of};
use crate::shared::composer::drafts::{Drafts, Listening, draft_key};
use crate::shared::composer::open_coordinator::Coordinators;
use crate::shared::models::agents::can_pick;
use crate::shared::tasks::TaskStatus;
use crate::shared::tasks::standing::{NextThing, doing_words, done_here, label_words, next_words};
use crate::shared::tasks::waiting::kind_words;
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::style::{EDGE, GAP};
use crate::views::{Goes, Going};

/// A minute: the home says only minutes and times of day, so it is drawn again once a minute, not each second.
const MINUTE: u64 = 60_000;

/// A kit name for one of the model's, by the name data gives it.
fn kit<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

fn kit_project(project: &ProjectRef) -> Option<KitProject> {
    Some(KitProject {
        seed: project.seed.clone().into(),
        ink: kit(project.ink.as_str())?,
        name: project.name.clone().into(),
    })
}

fn kit_status(status: TaskStatus) -> KitStatus {
    match status {
        TaskStatus::Running => KitStatus::Running,
        TaskStatus::Yours => KitStatus::Yours,
        TaskStatus::Done => KitStatus::Done,
        TaskStatus::Paused => KitStatus::Paused,
        TaskStatus::Queued => KitStatus::Queued,
        TaskStatus::Stopped => KitStatus::Stopped,
    }
}

/// What the home's screen draws, made again as its model, its lines answered here or the minute move.
struct Shown {
    glance: HomeGlance,
    runs: Vec<Run>,
    lines: Vec<Line>,
    rows: Vec<ProjectRow>,
    looked: String,
}

pub struct HomeScreen {
    workspace: String,
    model: HomeModel,
    /// The place to ask: where what is written goes, and the ideas over it.
    ask: AskModel,
    drafts: Drafts,
    /// Tells it to draw as its draft changes: an idea pressed, a message given back.
    _hears: Listening,
    status: Watch<Status>,
    goes: Goes,
    /// Calls answered here: each stays its line, quiet, where it was, until the person leaves.
    answered: Vec<AnsweredCall>,
    /// Ready changes merged from their lines here: each stays its line while its merge is under way, its Merge
    /// answering the press.
    merged_here: HashSet<String>,
    /// What the loop did since the person looked, opened to a line each.
    since_open: bool,
    scope: crate::model::Scope,
    _telling: Task<()>,
    _minutes: crate::model::Task,
    _observing: Subscription,
    /// Its own reads landing.
    _reading: Subscription,
}

impl HomeScreen {
    pub fn new(
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        coordinators: Coordinators,
        cx: &mut Context<HomeScreen>,
    ) -> HomeScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        // What is written in the home's composer, kept as the renderer kept it (`althar.drafts`).
        let drafts = Drafts::of(&saved, &scope);
        let ask = AskModel::new(&saved, &drafts, &coordinators, &scope);
        // The window's merges, wherever Merge was pressed.
        let merges = Merges::of(&workspace, &scope);
        let model = HomeModel::new(workspace.clone(), merges, &scope);
        let told = {
            let scope = scope.clone();
            move || scope.changed()
        };
        let minutes = {
            let ticking = scope.clone();
            scope.spawn(async move {
                loop {
                    ticking.sleep(MINUTE).await;
                    ticking.changed();
                }
            })
        };
        HomeScreen {
            status: workspace.reads().watch(&keys::status(), false, told),
            workspace: workspace.id.clone(),
            model,
            ask,
            _hears: {
                let scope = scope.clone();
                drafts.subscribe(draft_key::HOME, move || scope.changed())
            },
            drafts,
            goes,
            answered: Vec::new(),
            merged_here: HashSet::new(),
            since_open: false,
            scope,
            _telling: telling,
            _minutes: minutes,
            _reading: cx.observe_self(|this: &mut HomeScreen, _| this.model.read_moved()),
            _observing: cx.observe(&live, |this: &mut HomeScreen, _, cx| {
                // Kept hidden, it reads nothing as the store moves.
                if this.model.shown() {
                    this.model.refresh();
                    cx.notify();
                }
            }),
        }
    }

    /// The workspace's Home lets go of the chat it had open: its tab opens it bare from now on.
    pub fn leave_chat(&self, cx: &mut Context<HomeScreen>) {
        self.goes
            .tell(Going::LeaveHomeChat(self.workspace.clone()), cx);
    }

    /// It shows, or no longer does: hiding is leaving, and the lines answered here go as the person leaves.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<HomeScreen>) {
        self.status.set_shown(shown);
        self.model.set_shown(shown);
        if !shown {
            self.answered.clear();
            self.merged_here.clear();
        }
        cx.notify();
    }

    /// Read, or said why it can't be: it draws as itself, never as empty before then.
    pub fn ready(&self) -> bool {
        self.model.home().is_some() || self.model.error().is_some()
    }

    pub fn model(&self) -> &HomeModel {
        &self.model
    }

    /// The time of day, as the person's clock has it: the scope's clock counts from when the app started.
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    /// An agent by its name, as the workspace's status lists it; its id before that is read.
    fn agent_name(&self) -> impl Fn(Option<&str>) -> String + use<> {
        let status = self.status.data();
        move |id: Option<&str>| {
            status
                .iter()
                .flat_map(|status| status.agents.iter())
                .find(|agent| Some(agent.id.as_str()) == id)
                .map(|agent| agent.name.clone())
                .unwrap_or_else(|| id.unwrap_or_default().to_owned())
        }
    }

    fn shown(&self) -> Option<Shown> {
        let home = self.model.home()?;
        let now = self.now();
        let name = self.agent_name();
        let merging = self.model.actions().merging();
        let none = HashMap::new();
        let glance = home_glance_of(
            Some(&home.cards),
            &Glancing {
                answered: &self.answered,
                merging: &merging,
                merged_here: &self.merged_here,
                // Where the person's chats on no project go, once the home keeps them.
                places: &none,
            },
            &Saying {
                refs: &none,
                agent_name: &name,
                model_name: &|agent_id, _| name(Some(agent_id)),
                glance: &|command| {
                    let glance = command_glance(command);
                    Glance {
                        lines: glance.lines.len(),
                        has_summary: glance.summary.is_some(),
                    }
                },
                now,
            },
        );
        let refs: HashMap<String, ProjectRef> = home
            .cards
            .projects
            .iter()
            .map(|project| (project.id.clone(), ref_of(project)))
            .collect();
        Some(Shown {
            runs: runs_of(&glance.working, &refs),
            lines: home
                .read
                .events
                .iter()
                .filter_map(|event| line_of(event, &refs, now))
                .collect(),
            rows: rows_of(&home.cards.projects, &home.cards, &merging, now),
            looked: looked_of(home.read.looked.as_deref(), now),
            glance,
        })
    }

    fn open(&self, thread_id: &str, cx: &mut App) {
        self.goes.go(
            Place::thread(thread_id.to_owned()).in_workspace(self.workspace.clone()),
            cx,
        );
    }

    /// A permission answered where it is: its line goes quiet at once, where it was; one whose answer didn't go
    /// through comes back, with what went wrong.
    fn answer(&mut self, call: HomeAsked, reply: Reply, cx: &mut Context<HomeScreen>) {
        let id = call.call.id.clone();
        self.answered.push(AnsweredCall {
            call,
            reply: reply.clone(),
        });
        cx.notify();
        let went =
            self.model
                .actions()
                .answer(&id, reply.allow, reply.reason.as_deref(), reply.always);
        cx.spawn(async move |this, cx| {
            if !went.await {
                let _ = this.update(cx, |this, cx| {
                    this.answered.retain(|one| one.call.call.id != id);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A ready change's next thing, done from its line when it is the person's own (merge, push), at once, at the heads
    /// they saw; the lead's it leaves to the task.
    fn do_next(
        &mut self,
        work: &HomeWork,
        next: &NextThing,
        bypass_queue: bool,
        cx: &mut Context<HomeScreen>,
    ) {
        let (actions, task) = (self.model.actions(), &work.task);
        let went = match next {
            NextThing::Ship { .. } => actions.ship(&task.task_id),
            NextThing::FixAfterMerge { .. } => actions.fix_after_merge(&task.task_id),
            NextThing::Merge | NextThing::Push { .. } => {
                let Some(change) = &task.change else { return };
                if *next == NextThing::Merge {
                    self.merged_here.insert(task.task_id.clone());
                    actions.merge(
                        &task.task_id,
                        change.head.as_deref().unwrap_or_default(),
                        Some(&change.url),
                        bypass_queue,
                    )
                } else {
                    actions.push(
                        &task.task_id,
                        change.local_head.as_deref().unwrap_or_default(),
                        Some(&change.url),
                    )
                }
            }
            _ => return,
        };
        cx.notify();
        self.scope.detach(async move {
            went.await;
        });
    }

    /// Whether a task's next thing is under way, so its button says so and waits.
    fn doing(&self, task_id: &str) -> bool {
        let marks = self.model.actions().marks();
        self.model.actions().merging().contains(task_id)
            || marks.pushing.contains(task_id)
            || marks.shipping.contains(task_id)
            || marks.answering_after_merge.contains(task_id)
    }

    /// A need's line: its title opens its task; a permission's answers give it there; a ready change's button is the
    /// one next thing its pull request needs; the others' button opens it too (`needLineOf`).
    fn need_line(
        &self,
        need: &Need,
        failed: &HashMap<String, ActionFailure>,
        me: &WeakEntity<HomeScreen>,
    ) -> Option<AnyElement> {
        let text = &words().app.projects.needs;
        let standing = &words().app.shared.standing;
        let project = kit_project(&need.project)?;
        let id = SharedString::from(format!("need-{}", need.id));
        let open = {
            let (me, thread) = (me.clone(), need.thread_id.clone());
            move |cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.open(&thread, cx));
            }
        };
        let props = |kind: &str, answer: Option<NeedAnswer>| NeedLineProps {
            kind: kind.to_owned().into(),
            project: project.clone(),
            task: None,
            title: need.title.clone().into(),
            command: need.command.clone().map(Into::into),
            focus_on_mount: answer.is_some(),
            answer,
        };
        let opens = open.clone();
        // Answered here: where it was, as high as it was, quiet.
        if let Some(answer) = &need.answer {
            return Some(
                NeedLine::new(
                    id,
                    props(
                        &answer.kind,
                        Some(NeedAnswer {
                            said: answer.said.clone().into(),
                            note: Some(answer.note.clone().into()),
                            denied: answer.denied,
                        }),
                    ),
                )
                .on_open(move |_, cx| opens(cx))
                .into_any_element(),
            );
        }
        // The next thing done from here, if it is the person's own; and why it failed last time, if it did.
        let here = need
            .ready
            .as_ref()
            .filter(|(_, next)| done_here(next))
            .map(|(_, next)| next);
        let why = need.ready.as_ref().and_then(|(work, _)| {
            let failure = failed.get(&work.task.task_id)?;
            let matches = matches!(
                (here?, failure.action),
                (NextThing::Merge, Action::Merge)
                    | (NextThing::Push { .. }, Action::Push)
                    | (NextThing::Ship { .. }, Action::Ship)
            );
            matches.then(|| failure.message.clone())
        });
        let brief = match (&why, here) {
            (Some(why), Some(here)) => {
                let failed = match here {
                    NextThing::Merge => standing.next_failed.merge(why),
                    NextThing::Push { .. } => standing.next_failed.push(why),
                    NextThing::Ship { .. } => standing.next_failed.ship(why),
                    _ => standing.next_failed.fix_after_merge(why),
                };
                // kit: board/Fact once it is drawn in a line's brief: the failure in words, then the brief.
                Some(match &need.brief {
                    Some(brief) => format!("{failed} · {brief}"),
                    None => failed,
                })
            }
            _ => need.brief.clone(),
        };
        let button = |name: &str, words: String| {
            Button::new(SharedString::from(format!("{name}-{}", need.id)), words)
                .size(ButtonSize::Small)
        };
        let actions: Vec<AnyElement> = if let Some((work, next)) = &need.ready {
            let busy = self.doing(&work.task.task_id);
            let label = work.task.change.as_ref().map(|change| {
                label_words(
                    next,
                    &format!("{}{}", change.prefix, change.number.get()),
                    why.is_some(),
                )
            });
            let press = |bypass: bool| {
                let (me, work, next) = (me.clone(), work.clone(), next.clone());
                move |_: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, cx| this.do_next(&work, &next, bypass, cx));
                }
            };
            let said = match &why {
                None => next_words(next),
                Some(_) => standing.next_failed.again.to_owned(),
            };
            match here {
                // Asking the lead to resolve or fix takes the lead: a link into the task, where it is told.
                None => vec![
                    LinkButton::new(
                        SharedString::from(format!("next-{}", need.id)),
                        next_words(next),
                    )
                    .on_click(move |_, _, cx| opens(cx))
                    .into_any_element(),
                ],
                Some(NextThing::Merge) => {
                    // Pressed, it stays its line while it merges: Merge answers the press in its place.
                    let mut merge =
                        MergeButton::new(SharedString::from(format!("merge-{}", need.id)))
                            .size(ButtonSize::Small)
                            .words(said)
                            .standing(busy.then_some(MergeStanding::Merging))
                            .on_merge(press(false));
                    if let Some(label) = label {
                        merge = merge.label(label);
                    }
                    if work
                        .task
                        .change
                        .as_ref()
                        .is_some_and(|change| change.can_bypass_queue == Some(true))
                    {
                        merge = merge.on_bypass_queue(press(true));
                    }
                    vec![merge.into_any_element()]
                }
                Some(_) => {
                    // Merging and pushing are the person's own to do, so they're violet.
                    let go = press(false);
                    let mut next = button("next", if busy { doing_words(next) } else { said })
                        .variant(ButtonVariant::Signal)
                        .busy(busy)
                        .on_click(move |_, window, cx| go(window, cx));
                    if let Some(label) = label {
                        next = next.aria_label(label);
                    }
                    vec![next.into_any_element()]
                }
            }
        } else if let Some(asked) = &need.permission {
            // Every answer the call offers: Deny and Allow once, the rest in a menu beside them.
            let request = alike::<_, AttentionRequest>(&asked.call)
                .map(|call| request_of(&call))
                .unwrap_or_default();
            let (me, asked) = (me.clone(), asked.clone());
            vec![
                PermissionAnswers::new(
                    SharedString::from(format!("answers-{}", need.id)),
                    PermissionAnswersProps {
                        request,
                        project: need.project.name.clone().into(),
                    },
                )
                .on_answer(move |given, _, cx| {
                    let reply = reply_of(&answer_of(&given));
                    let _ = me.update(cx, |this, cx| this.answer(asked.clone(), reply, cx));
                })
                .into_any_element(),
            ]
        } else {
            let question = need.kind == kind_words::question();
            let said = need
                .opens
                .clone()
                .unwrap_or_else(|| if question { text.answer } else { text.look }.to_owned());
            let mut look = button("open", said).on_click(move |_, _, cx| opens(cx));
            if question {
                look = look.variant(ButtonVariant::Signal);
            }
            vec![look.into_any_element()]
        };
        let mut line = NeedLine::new(id, props(&need.kind, None))
            .actions(actions)
            .on_open(move |_, cx| open(cx));
        if let Some(brief) = brief {
            line = line.brief(althar_kit_home::Brief::Words(brief.into()));
        }
        Some(line.into_any_element())
    }

    /// The place to ask (`HomeAsk`): the ideas over the composer, which follow the place picked; what is written goes
    /// to the project picked, whose conversation the person is taken to.
    fn ask(&self, shown: &Shown, me: &WeakEntity<HomeScreen>) -> Option<AnyElement> {
        let text = &words().app.projects.home_ask;
        let ids: Vec<String> = shown.rows.iter().map(|row| row.id.clone()).collect();
        let status = self.status.data();
        let agents: Vec<_> = status
            .iter()
            .flat_map(|status| status.agents.iter())
            .filter(|agent| can_pick(agent))
            .cloned()
            .collect();
        // Where the person's chats on no project go, once the home keeps them: none yet, so the first project.
        let asking = Asking {
            projects: &ids,
            chats: None,
            agents: &agents,
        };
        if self.ask.nowhere(&asking) {
            return None;
        }
        let place = self.ask.place(&asking);
        let named = shown
            .rows
            .iter()
            .find(|row| Some(&row.id) == place.as_ref());
        let written = self.drafts.text(draft_key::HOME);
        let take = me.clone();
        let ideas = Ideas::new(
            "home-ideas",
            IdeasProps {
                ideas: self
                    .ask
                    .ideas(&asking)
                    .into_iter()
                    .map(Into::into)
                    .collect(),
                resting: written.trim().is_empty(),
                ..Default::default()
            },
        )
        .on_take(move |idea, _, cx| {
            let _ = take.update(cx, |this, cx| {
                this.ask.take(idea);
                cx.notify();
            });
        });
        let (changed, sent, picked) = (me.clone(), me.clone(), me.clone());
        let projects = shown
            .rows
            .iter()
            .filter_map(|row| {
                Some(PlacePickProject {
                    id: row.id.clone().into(),
                    project: PickProject {
                        seed: row.project.seed.clone().into(),
                        ink: kit(row.project.ink.as_str())?,
                        name: row.project.name.clone().into(),
                    },
                })
            })
            .collect();
        let asks = self.drafts.clone();
        let composer = Composer::new(
            "home-ask",
            ComposerProps {
                value: written.into(),
                placeholder: match named {
                    None => text.placeholder.into(),
                    Some(row) => text.placeholder_in(&row.project.name).into(),
                },
                ..Default::default()
            },
        )
        .handlers(ComposerHandlers {
            on_change: Some(Rc::new(
                move |words: SharedString, _: &mut Window, cx: &mut App| {
                    let _ = changed.update(cx, |this, cx| {
                        this.drafts.set_text(draft_key::HOME, |_| words.to_string());
                        cx.notify();
                    });
                },
            )),
            on_submit: Some(Rc::new(
                move |words: SharedString, _: &mut Window, cx: &mut App| {
                    let _ = sent.update(cx, |this, cx| this.send(&words, cx));
                },
            )),
            ..Default::default()
        })
        .takes_focus(move || asks.take_focus(draft_key::HOME))
        .picker(
            Pickers::new().child(
                PlacePick::new(
                    "home-place",
                    PlacePickProps {
                        value: place.map(Into::into),
                        projects,
                        computer: None,
                    },
                )
                .on_change(move |place, _, cx| {
                    let _ = picked.update(cx, |this, cx| {
                        this.ask.pick(place.map(|place| place.to_string()));
                        cx.notify();
                    });
                }),
            ),
        );
        // styles: screens/Home's middle, once compiled.
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(GAP))
                .child(ideas)
                .child(composer)
                .into_any_element(),
        )
    }

    /// What is written, sent where the place picked takes it: to a project's coordinator, the person is taken to its
    /// conversation, where the words show at once.
    fn send(&mut self, body: &str, cx: &mut Context<HomeScreen>) {
        let Some(shown) = self.shown() else { return };
        let ids: Vec<String> = shown.rows.iter().map(|row| row.id.clone()).collect();
        let asking = Asking {
            projects: &ids,
            chats: None,
            agents: &[],
        };
        match self.ask.send(body, &asking) {
            Sent::Talk { project_id } => self.goes.go(
                Place::project(project_id).in_workspace(self.workspace.clone()),
                cx,
            ),
            // A chat on no project starts once the home keeps them (`chats`); words that can't go stay.
            Sent::Chat { .. } | Sent::Stays => {}
        }
        cx.notify();
    }

    /// One project's calls, under its mark and name; the lines needn't say whose again.
    fn group(&self, project: &ProjectRef, lines: Vec<AnyElement>) -> Option<AnyElement> {
        let ink = kit(project.ink.as_str())?;
        // styles: Home.module.css's group and its head, once compiled.
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(GAP / 2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(GAP / 2.))
                        .child(ProjectMark::new(project.seed.clone(), ink).size(18.))
                        .child(Heading::new(
                            SharedString::from(format!("group-{}", project.seed)),
                            HeadingLevel::H3,
                            project.name.clone(),
                        )),
                )
                .child(
                    NeedList::new(SharedString::from(format!("needs-{}", project.seed)), lines)
                        .whose(false)
                        .heading_level(HeadingLevel::H4),
                )
                .into_any_element(),
        )
    }
}

/// What waits, gathered under its project, each project where its first line came.
fn groups_of(needs: &[Need]) -> Vec<(&ProjectRef, Vec<&Need>)> {
    let mut groups: Vec<(&ProjectRef, Vec<&Need>)> = Vec::new();
    for need in needs {
        match groups
            .iter_mut()
            .find(|(project, _)| project.seed == need.project.seed)
        {
            Some((_, lines)) => lines.push(need),
            None => groups.push((&need.project, vec![need])),
        }
    }
    groups
}

impl Render for HomeScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<HomeScreen>) -> impl IntoElement {
        let text = &words().kit.screens.home;
        let me = cx.entity().downgrade();
        let error = self.model.error();
        // styles: Home.module.css's window and body, and the kit's screens/Home's two columns, once compiled.
        let mut page = div().id("home").size_full().flex().flex_col();
        if let Some(error) = error {
            page = page.child(Problem::new("home-failure", SharedString::from(error)).banner(true));
        }
        // Unread is not empty: nothing shows until the home is read.
        let Some(shown) = self.shown() else {
            return page;
        };
        let failed = self.model.actions().failed();
        let mut stream = div()
            .id("home-stream")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(EDGE * 2.));
        stream = stream.children(self.ask(&shown, &me));
        if !shown.glance.needs.is_empty() {
            let mut section = div()
                .id("home-needs-section")
                .role(Role::Region)
                .aria_label(text.needs)
                .flex()
                .flex_col()
                .gap(px(GAP))
                .child(Heading::new("home-needs", HeadingLevel::H2, text.needs));
            for (project, needs) in groups_of(&shown.glance.needs) {
                let lines = needs
                    .into_iter()
                    .filter_map(|need| self.need_line(need, &failed, &me))
                    .collect();
                section = section.children(self.group(project, lines));
            }
            if !shown.lines.is_empty() {
                // kit: primitives/Disclosure and Fold once a line of its own opens them: the line, then a row each.
                let toggle = me.clone();
                section = section.child(
                    LinkButton::new(
                        "home-since",
                        text.since(shown.lines.len() as f64, &shown.looked),
                    )
                    .expanded(self.since_open)
                    .on_click(move |_, _, cx| {
                        let _ = toggle.update(cx, |this, cx| {
                            this.since_open = !this.since_open;
                            cx.notify();
                        });
                    }),
                );
                if self.since_open {
                    for line in &shown.lines {
                        let Some(icon) = kit::<IconName>(line.icon.name()) else {
                            continue;
                        };
                        let mut row = SinceRow::new(
                            SharedString::from(format!("since-{}", line.id)),
                            SinceRowProps {
                                icon,
                                project: line.project.as_ref().and_then(kit_project),
                                task: None,
                                what: line.what.clone().into(),
                                detail: line.detail.clone().map(Into::into),
                                at: line.at.clone().into(),
                            },
                        );
                        if let Some(thread) = line.thread_id.clone() {
                            let me = me.clone();
                            row = row.on_open(move |_, cx| {
                                let _ = me.update(cx, |this, cx| this.open(&thread, cx));
                            });
                        }
                        section = section.child(row);
                    }
                }
            }
            stream = stream.child(section.observe());
        }
        // Each project with its mark, what waits in it, and a tick for each task in progress in it.
        let working = &shown.glance.working;
        let projects: Vec<ProjectListItem> = shown
            .rows
            .iter()
            .filter_map(|row| {
                let tasks: Vec<&Run> = shown
                    .runs
                    .iter()
                    .filter(|run| run.project.seed == row.project.seed)
                    .collect();
                let waiting: Vec<String> = tasks
                    .iter()
                    .filter(|run| run.status == TaskStatus::Queued)
                    .map(|run| run.id.clone())
                    .collect();
                // What its waiting tasks wait for, with how many, where some do; else when work last ran in it.
                let note = if waiting.is_empty() {
                    row.note.clone()
                } else {
                    queued_words_of(waiting.len() as f64, &waiting, working)
                };
                Some(ProjectListItem {
                    id: row.id.clone().into(),
                    project: kit_project(&row.project)?,
                    yours: row.yours as u32,
                    tasks: tasks
                        .iter()
                        .map(|run| ProjectListTask {
                            id: run.id.clone().into(),
                            status: Some(kit_status(run.status)),
                        })
                        .collect(),
                    note: Some(note.into()),
                })
            })
            .collect();
        let (goes, ws) = (self.goes.clone(), self.workspace.clone());
        let (talks, talks_ws) = (self.goes.clone(), self.workspace.clone());
        let side = div().w(px(280.)).flex_none().p(px(EDGE)).child(
            ProjectList::new("home-projects", ProjectListProps { projects })
                .on_open_project(move |id, _, cx| {
                    goes.go(Place::project(id.to_string()).in_workspace(ws.clone()), cx)
                })
                .on_talk(move |id, _, cx| {
                    talks.go(
                        Place::project(id.to_string()).in_workspace(talks_ws.clone()),
                        cx,
                    )
                }),
        );
        page.child(div().flex_1().min_h_0().flex().child(stream).child(side))
    }
}
