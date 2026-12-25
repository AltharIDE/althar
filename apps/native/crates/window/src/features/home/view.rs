//! The window you come back to, once there are projects (the renderer's `HomeView.tsx`): across every project, what
//! waits on you, answered where it is when a click will do and opened as its task when it needs reading, and what the
//! loop did since you last left; beside them, the projects, each with its mark. A task that waits on you is in what
//! needs you, not again in what is in progress; one that waits for a free agent stands still in its project's row,
//! which says what it waits for.
//!
//! Drawn on the kit's `Home`: its middle the place to ask, or the chat open there ([`chat_view`](super::chat_view)); its
//! side the projects and the person's chats on no project. What waits in their other workspaces is over the middle, as the
//! bar's menu knows them.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::command_id;
use althar_client::reads::Watch;
use althar_client::reads::{Again, ReadKey, keys};
use althar_contract::{Lane, Machine, RemoveProjectPayload, Status, calls};
use althar_kit::code::command_glance::command_glance;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, LinkButton, MergeButton, MergeStanding, Problem,
};
use althar_kit_chrome::remove_project::{RemoveProject, RemoveProjectProps};
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_composer::place_pick::{
    Pickers, PlacePick, PlacePickProject, PlacePickProps, ProjectRef as PickProject,
};
use althar_kit_home::{
    ChatList, ChatListItem, ChatListProps, Ideas, IdeasProps, NeedAnswer, NeedLine, NeedLineProps,
    OtherWorkspace, OtherWorkspaces, ProjectList, ProjectListItem, ProjectListProps,
    ProjectListTask, ProjectRef as KitProject, SinceRowProps,
};
use althar_kit_screens::{ChatBarProject, Home, HomeEvent, HomeNeed, HomeOpenChat};
use althar_kit_thread::permission::{
    PermissionAnswer as KitAnswer, PermissionRequest as KitRequest,
};
use althar_kit_thread::permission_answers::{PermissionAnswers, PermissionAnswersProps};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, ExternalPaths, InteractiveElement,
    IntoElement, ParentElement as _, Render, Role, SharedString, Styled as _, Subscription, Task,
    WeakEntity, Window, div, prelude::FluentBuilder as _,
};
use jiff::Timestamp;
use serde::de::DeserializeOwned;

use super::ask::{AskModel, Asking, ChatPlace, Sent};
use super::chat_view::StartingChat;
use super::chats::{ChatRow, ChatsModel, OpenChat, ProjectRef as ChatProject, Ways};
use super::glance::{Glancing, HomeGlance, home_glance_of, ref_of};
use super::model::HomeModel;
use super::needs::{AnsweredCall, Need, ProjectRef, Saying};
use super::screen::{Line, ProjectRow, Run, line_of, looked_of, queued_words_of, rows_of, runs_of};
use crate::data::boards::{HomeAsked, HomeWork};
use crate::data::merges::Merges;
use crate::data::models::{Models, Watching};
use crate::features::board::work_actions::{Action, ActionFailure};
use crate::features::task::calls_view::{answer_of, request_of};
use crate::features::task::screen::TaskScreen;
use crate::features::workspaces::menu::others_of;
use crate::model::State;
use crate::navigation::{At, Place, place::ProjectSearch};
use crate::shared::calls::{Glance, Reply, reply_of};
use crate::shared::composer::drafts::{Drafts, Listening, draft_key};
use crate::shared::composer::open_coordinator::Coordinators;
use crate::shared::computers::chat_place::{chat_place, place_refs, watch_machine};
use crate::shared::models::agents::can_pick;
use crate::shared::models::browser::Browsing;
use crate::shared::models::model_names::ModelNames;
use crate::shared::models::view::{OnChoice, model_choice};
use crate::shared::tasks::TITLE;
use crate::shared::tasks::kit_status::kit_status;
use crate::shared::tasks::standing::{NextThing, doing_words, done_here, label_words, next_words};
use crate::shared::tasks::waiting::kind_words;
use crate::shared::window::preferences::PreferenceStore;
use crate::shared::words::short_folder;
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Live, scope};
use crate::views::parts;
use crate::views::window::MenuOf;
use crate::views::{Bar, Goes, Going};
use althar_kit_board::{Fact, FactTone};
use althar_kit_home::Brief;

static STYLES: Module = styles::module("renderer/features/home/Home.module.css");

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

/// What the home's screen draws, made again as its model, its lines answered here or the minute move.
struct Shown {
    glance: HomeGlance,
    runs: Vec<Run>,
    lines: Vec<Line>,
    rows: Vec<ProjectRow>,
    looked: String,
}

/// What a press on the chat open does with the chats.
type OnChats = Rc<dyn Fn(&ChatsModel)>;

/// What the chats ask of the home's address: a chat to open, or none, back to the home.
type Opens = async_channel::Sender<Option<String>>;

/// The person's removals of projects from here: gone from the home at once, until it is read without them, and why the
/// last that didn't go didn't.
#[derive(Clone, Debug, Default)]
struct Removing {
    /// The project whose removal is being asked.
    asking: Option<String>,
    removed: HashSet<String>,
    failed: Option<String>,
}

pub struct HomeScreen {
    workspace: String,
    live: Entity<Live>,
    saved: Saved,
    preferences: Rc<PreferenceStore>,
    model: HomeModel,
    /// This computer, which says where the person's chats on no project go.
    machine: Option<Watch<Machine>>,
    /// The chats of that place, once it is known.
    chats: Option<(ChatPlace, ChatsModel)>,
    coordinators: Coordinators,
    opens: Opens,
    /// The chat open in the middle, by its task: the address's `chat`; and its conversation, by its thread.
    chat: Option<String>,
    conversation: Option<(String, Entity<TaskScreen>)>,
    /// A chat was opened, and its conversation hasn't been told.
    opening: bool,
    starting: Option<(String, Entity<StartingChat>)>,
    removing: State<Removing>,
    models: Models,
    /// Every model there is, behind its picker.
    browsing: Browsing,
    /// The person's workspaces, as the bar's menu has them: what waits in the others is said over the middle.
    elsewhere: Option<MenuOf>,
    watching: Option<Watching>,
    /// The place to ask: where what is written goes, and the ideas over it.
    ask: AskModel,
    drafts: Drafts,
    /// Tells it to draw as its draft changes: an idea pressed, a message given back.
    _hears: Listening,
    status: Watch<Status>,
    goes: Goes,
    /// Calls answered here: each stays its line, quiet, where it was, until the person leaves.
    answered: Vec<AnsweredCall>,
    /// What the person wrote with an answer that didn't go through, by call: its line has it again, to send.
    unsent: HashMap<String, String>,
    /// Ready changes merged from their lines here: each stays its line while its merge is under way, its Merge
    /// answering the press.
    merged_here: HashSet<String>,
    scope: crate::model::Scope,
    _telling: Task<()>,
    _opening: Task<()>,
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
        preferences: &Rc<PreferenceStore>,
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
        let (opens, asked) = async_channel::unbounded::<Option<String>>();
        let opening = cx.spawn(async move |this, cx| {
            while let Ok(chat) = asked.recv().await {
                if this.update(cx, |this, cx| this.go_chat(chat, cx)).is_err() {
                    break;
                }
            }
        });
        let machine = {
            let scope = scope.clone();
            watch_machine(&workspace, false, move || scope.changed())
        };
        HomeScreen {
            live: live.clone(),
            saved: saved.clone(),
            machine,
            chats: None,
            coordinators,
            preferences: preferences.clone(),
            opens,
            chat: None,
            conversation: None,
            opening: false,
            starting: None,
            removing: State::new(Removing::default(), &scope),
            models: Models::of(&workspace),
            browsing: Browsing::new(&workspace, &saved, &scope),
            elsewhere: None,
            watching: None,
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
            unsent: HashMap::new(),
            merged_here: HashSet::new(),
            scope,
            _telling: telling,
            _opening: opening,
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
        if let Some(machine) = &mut self.machine {
            machine.set_shown(shown);
        }
        self.watching = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        if let Some((_, conversation)) = &self.conversation {
            conversation.update(cx, |one, cx| one.set_shown(shown, cx));
        }
        if !shown {
            self.answered.clear();
            self.merged_here.clear();
        }
        cx.notify();
    }

    /// The chat open in the middle, by its task: what the address says, as the window goes there.
    pub fn set_chat(&mut self, chat: Option<String>, cx: &mut Context<HomeScreen>) {
        if self.chat == chat {
            return;
        }
        self.opening = chat.is_some();
        self.chat = chat;
        if let Some((_, chats)) = &self.chats {
            chats.set_open(self.chat.as_deref());
        }
        cx.notify();
    }

    fn go_chat(&self, chat: Option<String>, cx: &mut App) {
        let at = At::Home { chat };
        self.goes.go(Place::on(self.workspace.clone(), at), cx);
    }

    /// Where the person's chats on no project go, and the chats, made the first time the place is known.
    fn follow_chats(&mut self, cx: &App) {
        let machine = self.machine.as_ref().and_then(Watch::data);
        let place = chat_place(self.live.read(cx).workspace(), machine.as_deref());
        if self.chats.as_ref().map(|(was, _)| was) == place.as_ref() {
            return;
        }
        self.chats = place.map(|place| {
            let (opens, back) = (self.opens.clone(), self.opens.clone());
            let chats = ChatsModel::new(
                self.live.read(cx).workspace().clone(),
                &self.drafts,
                &self.coordinators,
                Some(place.project_id.clone()),
                Ways {
                    on_open: Rc::new(move |id| {
                        let _ = opens.try_send(Some(id.to_owned()));
                    }),
                    on_back: Rc::new(move || {
                        let _ = back.try_send(None);
                    }),
                },
                &self.scope,
            );
            chats.set_open(self.chat.as_deref());
            (place, chats)
        });
    }

    fn place(&self) -> Option<&ChatPlace> {
        self.chats.as_ref().map(|(place, _)| place)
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
        althar_words::clock::now()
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
        let removed = self.removing.read(|removing| removing.removed.clone());
        let mut cards = home.cards.clone();
        cards.projects.retain(|one| !removed.contains(&one.id));
        let now = self.now();
        let name = self.agent_name();
        let merging = self.model.actions().merging();
        let places = place_refs(self.place());
        let refs: HashMap<String, ProjectRef> = cards
            .projects
            .iter()
            .map(|project| (project.id.clone(), ref_of(project)))
            .collect();
        let named = self.names();
        let glance = home_glance_of(
            Some(&cards),
            &Glancing {
                answered: &self.answered,
                merging: &merging,
                merged_here: &self.merged_here,
                places: &places,
            },
            &Saying {
                refs: &refs,
                agent_name: &name,
                model_name: &|agent_id, model| named.model(Some(agent_id), model, None).name,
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
        Some(Shown {
            runs: runs_of(&glance.working, &refs),
            lines: home
                .read
                .events
                .iter()
                .filter_map(|event| line_of(event, &refs, now))
                .collect(),
            rows: rows_of(&cards.projects, &cards, &merging, now),
            looked: looked_of(home.read.looked.as_deref(), now),
            glance,
        })
    }

    fn names(&self) -> Rc<ModelNames> {
        ModelNames::read(self.models.known(), self.status.data())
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
        let reason = reply.reason.clone();
        let went =
            (self.model.actions()).answer(&id, reply.allow, reply.reason.as_deref(), reply.always);
        cx.spawn(async move |this, cx| {
            if !went.await {
                let _ = this.update(cx, |this, cx| {
                    this.answered.retain(|one| one.call.call.id != id);
                    match reason {
                        Some(reason) => this.unsent.insert(id, reason),
                        None => this.unsent.remove(&id),
                    };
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
        let off = self.models.agents_off();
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
                let failed = Fact::new(SharedString::from(format!("failed-{}", need.id)), failed)
                    .icon(IconName::Close)
                    .tone(FactTone::Danger)
                    .role(Role::Alert);
                Some(Brief::Element(
                    El::new()
                        .tag("span")
                        .element(failed)
                        .when_some(need.brief.as_ref(), |said, brief| {
                            said.child(El::new().tag("span").text(format!(" · {brief}")))
                        })
                        .into_any_element(),
                ))
            }
            _ => need.brief.clone().map(|brief| Brief::Words(brief.into())),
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
        } else if let Some(agent) = (need.sign_in.clone()).filter(|agent| !off.contains(agent)) {
            // What puts it right, as the task's card offers first; once signed in, its task's Try again picks up where it
            // stopped.
            let goes = self.goes.clone();
            vec![
                button("sign-in", text.sign_in.to_owned())
                    .on_click(move |_, _, cx| {
                        goes.tell(
                            Going::SignIn {
                                agent: agent.clone(),
                                account: None,
                            },
                            cx,
                        )
                    })
                    .into_any_element(),
            ]
        } else if let Some(asked) = &need.permission {
            // Every answer the call offers (ADR-018): Deny and Allow once, the rest in a menu beside them.
            let (me, asked) = (me.clone(), asked.clone());
            vec![
                PermissionAnswers::new(
                    SharedString::from(format!("answers-{}", need.id)),
                    PermissionAnswersProps {
                        request: KitRequest {
                            unsent: self.unsent.get(&asked.call.id).cloned().map(Into::into),
                            ..request_of(&asked.call)
                        },
                        project: need.project.name.clone().into(),
                    },
                )
                .on_answer(move |answer: KitAnswer, _, cx| {
                    let reply = reply_of(&answer_of(&answer));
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
            line = line.brief(brief);
        }
        Some(line.into_any_element())
    }

    /// The agents that can answer a chat on no project.
    fn pickable(&self) -> Vec<althar_contract::AgentStatus> {
        let status = self.status.data();
        let agents = status.iter().flat_map(|status| status.agents.iter());
        agents.filter(|agent| can_pick(agent)).cloned().collect()
    }

    /// The person's workspaces, as the window's bar is given them.
    pub fn set_elsewhere(&mut self, menu: MenuOf) {
        self.elsewhere = Some(menu);
    }

    /// What waits on the person in their other workspaces, each a press away, in this window's place.
    fn elsewhere(&self, cx: &App) -> Option<OtherWorkspaces> {
        let given = self.elsewhere.as_ref()?(&self.workspace, cx)?;
        let own = (given.remote.as_ref()).map_or("local", |remote| remote.workspace_id.as_str());
        let others = others_of(own, given.overview.as_ref()).into_iter();
        let others = others
            .map(|other| OtherWorkspace {
                id: other.id.into(),
                name: other.name.into(),
                icon: match other.local {
                    true => IconName::Computer,
                    false => IconName::Home,
                },
                yours: other.yours,
            })
            .collect();
        let (go, goes) = (given.go, self.goes.clone());
        Some(
            OtherWorkspaces::new("home-elsewhere", others).on_open(move |id, window, cx| {
                if let Err(why) = go(id, false, window, cx) {
                    goes.tell(Going::WorkspacesProblem(why), cx);
                }
            }),
        )
    }

    /// The place to ask (`HomeAsk`): the ideas over the composer, which follow the place picked; what is written goes
    /// to the project picked, whose conversation the person is taken to, or starts a chat on no project, on who leads it.
    fn ask(&self, shown: &Shown, me: &WeakEntity<HomeScreen>) -> Vec<AnyElement> {
        let text = &words().app.projects.home_ask;
        let ids: Vec<String> = shown.rows.iter().map(|row| row.id.clone()).collect();
        let agents = self.pickable();
        let asking = Asking {
            projects: &ids,
            chats: self.place(),
            agents: &agents,
        };
        if self.ask.nowhere(&asking) {
            return Vec::new();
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
        let mut pickers = Pickers::new().child(
            PlacePick::new(
                "home-place",
                PlacePickProps {
                    value: place.clone().map(Into::into),
                    projects,
                    computer: self.place().map(|place| place.computer.clone().into()),
                },
            )
            .on_change(move |place, _, cx| {
                let _ = picked.update(cx, |this, cx| {
                    this.ask.pick(place.map(|place| place.to_string()));
                    cx.notify();
                });
            }),
        );
        if place.is_none()
            && let Some(lead) = self.ask.lead(&asking)
        {
            let (known, chooses) = (self.models.known(), me.clone());
            let known = known.as_ref().map_or(&[][..], |known| known.as_slice());
            let on_change: OnChoice = Rc::new(move |choice, _, cx| {
                let _ = chooses.update(cx, |this, cx| {
                    this.ask.choose(Some(choice));
                    cx.notify();
                });
            });
            let picker = model_choice(
                "home-lead",
                text.lead,
                known,
                &agents,
                &lead,
                &self.saved,
                on_change.clone(),
            );
            pickers =
                pickers.child((self.browsing).offer(picker, known, &agents, &lead, on_change));
        }
        let asks = self.drafts.clone();
        let mut composer = Composer::new(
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
        .picker(pickers);
        let chats = self.chats.as_ref().map(|(_, chats)| chats);
        if let Some(failed) = chats.and_then(ChatsModel::start_failed) {
            composer = composer.notice(self.said("home-start-failed", failed, me, |chats| {
                chats.dismiss_start()
            }));
        } else if place.is_none() && self.status.data().is_some() && agents.is_empty() {
            composer = composer.notice(text.needs_agent);
        }
        vec![ideas.into_any_element(), composer.into_any_element()]
    }

    /// Why a move on a chat didn't go through, until the person dismisses it.
    fn said(
        &self,
        id: &'static str,
        why: String,
        me: &WeakEntity<HomeScreen>,
        dismiss: fn(&ChatsModel),
    ) -> Problem {
        let me = me.clone();
        Problem::new(id, why).action(
            LinkButton::new((id, 0usize), words().app.projects.home_view.dismiss).on_click(
                move |_, _, cx| {
                    let _ = me.update(cx, |this, cx| {
                        if let Some((_, chats)) = &this.chats {
                            dismiss(chats);
                        }
                        cx.notify();
                    });
                },
            ),
        )
    }

    /// What is written, sent where the place picked takes it: to a project's coordinator, the person is taken to its
    /// conversation, where the words show at once; or as a chat on no project, open at once in the middle.
    fn send(&mut self, body: &str, cx: &mut Context<HomeScreen>) {
        let Some(shown) = self.shown() else { return };
        let ids: Vec<String> = shown.rows.iter().map(|row| row.id.clone()).collect();
        let agents = self.pickable();
        let asking = Asking {
            projects: &ids,
            chats: self.place(),
            agents: &agents,
        };
        match self.ask.send(body, &asking) {
            Sent::Talk { project_id } => self.go_room(&project_id, "talk", cx),
            Sent::Chat { words, lead } => {
                if let Some((_, chats)) = &self.chats {
                    chats.start(&words, lead);
                }
            }
            Sent::Stays => {}
        }
        cx.notify();
    }

    /// A project, on one of its rooms.
    fn go_room(&self, project_id: &str, room: &str, cx: &mut App) {
        let at = At::Project {
            project_id: project_id.to_owned(),
            search: ProjectSearch {
                room: Some(room.to_owned()),
                ..ProjectSearch::default()
            },
        };
        self.goes.go(Place::on(self.workspace.clone(), at), cx);
    }

    /// The person's chats at the side, and why the last move on one didn't go through while none is open.
    fn chat_list(&self, me: &WeakEntity<HomeScreen>) -> Vec<AnyElement> {
        let Some((_, chats)) = &self.chats else {
            return Vec::new();
        };
        let row = |chat: ChatRow| ChatListItem {
            id: chat.id.into(),
            title: chat.title.into(),
            when: chat.when.into(),
            pinned: chat.pinned,
            live: chat.live,
            waiting: chat.waiting,
        };
        let listed = chats.listing(self.now());
        let does = |act: fn(&HomeScreen, &ChatsModel, &str, bool, &mut App)| {
            let me = me.clone();
            move |id: &SharedString, on: bool, cx: &mut App| {
                let _ = me.update(cx, |this, cx| {
                    if let Some((_, chats)) = &this.chats {
                        act(this, chats, id, on, cx);
                    }
                    cx.notify();
                });
            }
        };
        let opens = does(|this, _, id, _, cx| this.go_chat(Some(id.to_owned()), cx));
        let pins = does(|_, chats, id, on, _| chats.pin(id, on));
        let archives = does(|_, chats, id, _, _| chats.archive(id, None));
        let news = me.clone();
        let mut side = vec![
            ChatList::new(
                "home-chats",
                ChatListProps {
                    chats: listed.chats.into_iter().map(row).collect(),
                    archived: listed.archived.into_iter().map(row).collect(),
                    open: self.chat.clone().map(Into::into),
                },
            )
            .on_open(move |id, _, cx| opens(id, true, cx))
            .on_pin(move |id, on, _, cx| pins(id, on, cx))
            .on_archive(move |id, _, cx| archives(id, true, cx))
            .on_new(move |_, cx| {
                let _ = news.update(cx, |this, cx| {
                    this.ask.pick(None);
                    this.go_chat(None, cx);
                    this.drafts.focus_draft(draft_key::HOME, None);
                });
            })
            .into_any_element(),
        ];
        if chats.opened().is_none()
            && let Some(failed) = chats.failed()
        {
            side.push(
                el(&STYLES, "chatsFailure")
                    .element(self.said("home-chats-failed", failed, me, |chats| chats.dismiss()))
                    .into_any_element(),
            );
        }
        side
    }

    /// The chat open in the middle: its conversation, made the first time it is drawn, and its bar.
    fn open_chat(
        &mut self,
        shown: &Shown,
        me: &WeakEntity<HomeScreen>,
        cx: &mut Context<HomeScreen>,
    ) -> Option<(AnyElement, HomeOpenChat)> {
        let (_, chats) = self.chats.as_ref()?;
        let opened = chats.opened()?;
        let failed = chats.failed();
        let mut bar = HomeOpenChat::default();
        match opened {
            OpenChat::Starting {
                task_id,
                title,
                items,
            } => {
                bar.title = title.clone().into();
                bar.waiting = true;
                bar.on_pin = Some(Rc::new(|_, _, _| {}));
                bar.on_archive = Some(Rc::new(|_, _| {}));
                if self.starting.as_ref().map(|(id, _)| id) != Some(&task_id) {
                    let drafts = self.drafts.clone();
                    let scope = self.scope.clone();
                    let id = task_id.clone();
                    let chat = cx.new(|_| StartingChat::new(&id, title, &items, drafts, &scope));
                    self.starting = Some((task_id, chat));
                }
                let (_, chat) = self.starting.as_ref()?;
                Some((chat.clone().into_any_element(), bar))
            }
            OpenChat::Chat {
                task_id,
                thread_id,
                title,
                pinned,
                archived,
            } => {
                self.starting = None;
                bar.title = title.into();
                bar.unsent = (self.chats.as_ref())
                    .and_then(|(_, chats)| chats.title_unsent(&task_id))
                    .map(Into::into);
                bar.max_length = Some(TITLE);
                bar.pinned = pinned;
                let does = |act: OnChats| {
                    let me = me.clone();
                    move |cx: &mut App| {
                        let _ = me.update(cx, |this, cx| {
                            if let Some((_, chats)) = &this.chats {
                                act(chats);
                            }
                            cx.notify();
                        });
                    }
                };
                let id = task_id.clone();
                let renames = me.clone();
                bar.on_rename = Some(Rc::new(move |title: &str, _, cx| {
                    let _ = renames.update(cx, |this, cx| {
                        if let Some((_, chats)) = &this.chats {
                            chats.rename(&id, title);
                        }
                        cx.notify();
                    });
                }));
                if !archived {
                    let id = task_id.clone();
                    let pins = does(Rc::new(move |chats| chats.pin(&id, !pinned)));
                    bar.on_pin = Some(Rc::new(move |_, _, cx| pins(cx)));
                    let id = task_id.clone();
                    let archives = does(Rc::new(move |chats| chats.archive(&id, None)));
                    bar.on_archive = Some(Rc::new(move |_, cx| archives(cx)));
                    bar.projects = shown
                        .rows
                        .iter()
                        .filter_map(|row| {
                            Some(ChatBarProject {
                                id: row.id.clone().into(),
                                project: kit_project(&row.project)?,
                            })
                        })
                        .collect();
                    let names: HashMap<String, String> = shown
                        .rows
                        .iter()
                        .map(|row| (row.id.clone(), row.project.name.clone()))
                        .collect();
                    let me = me.clone();
                    bar.on_make_task = Some(Rc::new(move |project: &SharedString, _, cx| {
                        let Some(name) = names.get(project.as_ref()) else {
                            return;
                        };
                        let (id, project) = (project.to_string(), name.clone());
                        let _ = me.update(cx, |this, cx| this.make_task(&task_id, id, project, cx));
                    }));
                }
                if self.conversation.as_ref().map(|(id, _)| id) != Some(&thread_id) {
                    let (live, goes, saved) =
                        (self.live.clone(), self.goes.clone(), self.saved.clone());
                    let (id, shows) = (thread_id.clone(), self.model.shown());
                    let preferences = self.preferences.clone();
                    let chat = cx.new(|cx| {
                        let mut chat =
                            TaskScreen::aside(id, live, goes, saved, &preferences, cx).own(cx);
                        chat.set_shown(shows, cx);
                        chat.opened(cx);
                        chat
                    });
                    self.conversation = Some((thread_id, chat));
                }
                let (_, chat) = self.conversation.as_ref()?;
                if std::mem::take(&mut self.opening) {
                    chat.update(cx, |chat, cx| chat.opened(cx));
                }
                let mut drawn = div().size_full().flex().flex_col();
                if let Some(failed) = failed {
                    drawn = drawn
                        .child(self.said("home-chat-failed", failed, me, |chats| chats.dismiss()));
                }
                Some((
                    drawn
                        .child(div().flex_1().min_h_0().child(parts::view(chat)))
                        .into_any_element(),
                    bar,
                ))
            }
        }
    }

    /// Make it a task: the person goes to the project's conversation, and the home is bare when they come back; the chat
    /// goes to its coordinator, and is put away once it is taken.
    fn make_task(&mut self, task_id: &str, id: String, name: String, cx: &mut Context<HomeScreen>) {
        self.leave_chat(cx);
        self.go_room(&id, "talk", cx);
        if let Some((_, chats)) = &self.chats {
            chats.make_task(task_id, ChatProject { id, name }, Box::new(|| {}));
        }
        cx.notify();
    }

    /// Takes a project out of Althar: gone from the home at once, and read again without it. One that didn't go comes
    /// back, and says why.
    fn remove(&self, cx: &App) {
        let Some(id) = self.removing.update(|removing| {
            let id = removing.asking.take()?;
            removing.failed = None;
            removing.removed.insert(id.clone());
            Some(id)
        }) else {
            return;
        };
        let workspace = self.live.read(cx).workspace().clone();
        let sent = (workspace.calls()).call::<calls::RemoveProject>(RemoveProjectPayload {
            command_id: command_id(),
            project_id: id.clone(),
            ..Default::default()
        });
        let removing = self.removing.clone();
        self.scope.detach(async move {
            match sent.await {
                Ok(_) => {
                    let reads = workspace.reads();
                    reads.refetch(&keys::projects().key, Lane::Immediate);
                    reads.invalidate(&ReadKey::new("home"), Again::Shown, Lane::Immediate);
                }
                Err(failed) => removing.update(|removing| {
                    removing.failed = Some(failed.words());
                    removing.removed.remove(&id);
                }),
            }
        });
    }

    /// The question about taking a project out of Althar, while it is asked.
    fn remove_dialog(&self, me: &WeakEntity<HomeScreen>) -> Option<RemoveProject> {
        let asking = self.removing.read(|removing| removing.asking.clone())?;
        let home = self.model.home()?;
        let project = home.cards.projects.iter().find(|one| one.id == asking)?;
        let (removes, closes) = (me.clone(), me.clone());
        Some(
            RemoveProject::new(
                "home-remove-project",
                RemoveProjectProps {
                    project: project.name.clone().into(),
                    working: project.working.0 as u32,
                    worktrees: (project.worktrees.as_deref()).map(|at| short_folder(at).into()),
                    busy: false,
                    error: None,
                },
            )
            .on_remove(move |_, cx| {
                let _ = removes.update(cx, |this, cx| this.remove(cx));
            })
            .on_close(move |_, cx| {
                let _ = closes.update(cx, |this, _| {
                    this.removing.update(|removing| removing.asking = None)
                });
            }),
        )
    }

    /// Every project, with what waits in it and a tick for each task in progress in it.
    fn project_list(&self, shown: &Shown, me: &WeakEntity<HomeScreen>, cx: &App) -> ProjectList {
        let working = shown.glance.working.clone();
        let projects: Vec<ProjectListItem> = shown
            .rows
            .iter()
            .filter_map(|row| {
                let tasks: Vec<&Run> = shown
                    .runs
                    .iter()
                    .filter(|run| run.project.seed == row.project.seed)
                    .collect();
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
                    note: Some(row.note.clone().into()),
                })
            })
            .collect();
        let goes = self.goes.clone();
        let room = |room: &'static str| {
            let me = me.clone();
            move |id: &SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.go_room(id, room, cx));
            }
        };
        let (opens, ws) = (self.goes.clone(), self.workspace.clone());
        let mut list = ProjectList::new("home-projects", ProjectListProps { projects })
            // What a project's waiting tasks wait for, with how many.
            .queued(move |n, ids| queued_words_of(n as f64, ids, &working))
            .on_open_project(move |id, _, cx| {
                opens.go(Place::project(id.to_string()).in_workspace(ws.clone()), cx)
            })
            .on_talk(room("talk"))
            .on_project_settings(room("settings"))
            .on_new_project(move |_, cx| goes.tell(Going::Bar(Bar::NewProject(Vec::new())), cx));
        // Removed only where the home lets this window, as in the project's settings: another computer's home keeps it.
        let workspace = self.live.read(cx).workspace();
        if workspace.calls().can_call("RemoveProject") {
            let me = me.clone();
            list = list.on_remove_project(move |id, _, cx| {
                let _ = me.update(cx, |this, _| {
                    this.removing
                        .update(|removing| removing.asking = Some(id.to_string()))
                });
            });
        }
        list
    }
}

impl Render for HomeScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<HomeScreen>) -> impl IntoElement {
        self.follow_chats(cx);
        let me = cx.entity().downgrade();
        // Folders dropped anywhere on the home start a project of them, in a tab of its own.
        let goes = self.goes.clone();
        let page = el(&STYLES, "window").on(div().id("home").on_drop(
            move |paths: &ExternalPaths, _, cx| {
                if !paths.paths().is_empty() {
                    goes.tell(Going::Bar(Bar::NewProject(paths.paths().to_vec())), cx);
                }
            },
        ));
        let error = self
            .removing
            .read(|removing| removing.failed.clone())
            .or_else(|| self.status.failed().map(|failed| failed.words()))
            .or_else(|| self.model.error());
        let page = page.when_some(error, |page, error| {
            page.child(
                el(&STYLES, "failure")
                    .element(Problem::new("home-failure", SharedString::from(error))),
            )
        });
        // Unread is not empty: nothing shows until the home is read.
        let Some(shown) = self.shown() else {
            return page.child(el(&STYLES, "body"));
        };
        let failed = self.model.actions().failed();
        let mut home =
            Home::new("home-screen", self.project_list(&shown, &me, cx)).chats(self.chat_list(&me));
        match self.open_chat(&shown, &me, cx) {
            Some((open, chat)) => {
                let back = me.clone();
                home = home.open(open, chat).on_back(move |_, cx| {
                    let _ = back.update(cx, |this, cx| this.go_chat(None, cx));
                });
            }
            None => {
                if let Some(elsewhere) = self.elsewhere(cx) {
                    home = home.elsewhere(elsewhere);
                }
                let needs = shown.glance.needs.iter().filter_map(|need| {
                    Some(HomeNeed {
                        key: need.id.clone().into(),
                        project: kit_project(&need.project)?,
                        line: crate::views::opens(
                            &need.thread_id,
                            self.need_line(need, &failed, &me)?,
                        ),
                    })
                });
                let threads: HashMap<String, String> = shown
                    .lines
                    .iter()
                    .filter_map(|line| Some((line.id.clone(), line.thread_id.clone()?)))
                    .collect();
                let since = shown.lines.iter().filter_map(|line| {
                    Some(HomeEvent {
                        id: line.id.clone().into(),
                        line: SinceRowProps {
                            icon: kit::<IconName>(line.icon.name())?,
                            project: line.project.as_ref().and_then(kit_project),
                            task: None,
                            what: line.what.clone().into(),
                            detail: line.detail.clone().map(Into::into),
                            at: line.at.clone().into(),
                        },
                        opens: line.thread_id.is_some(),
                    })
                });
                let opens = me.clone();
                home = home
                    .ask(self.ask(&shown, &me))
                    .needs(needs.collect())
                    .since(since.collect(), shown.looked.clone())
                    .on_open_event(move |id, _, cx| {
                        let Some(thread) = threads.get(id.as_ref()) else {
                            return;
                        };
                        let _ = opens.update(cx, |this, cx| this.open(thread, cx));
                    });
            }
        }
        page.child(el(&STYLES, "body").element(home))
            .when_some(self.remove_dialog(&me), |page, dialog| page.element(dialog))
            .when_some(self.browsing.over("home-models"), |page, all| {
                page.element(all)
            })
    }
}
