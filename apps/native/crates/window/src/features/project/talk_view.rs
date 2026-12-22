//! The coordinator's conversation as the project's screen shows it (the renderer's `ProjectView`'s talk column): its
//! thread, drawn in part, with the plans it proposed as cards, over the composer that tells it something.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{CoordinatorSnapshot, ThreadItem};
use althar_kit::css::{Module, el};
use althar_kit::primitives::{LinkButton, Problem};
use althar_kit_composer::composer::{Composer, ComposerHandlers, ComposerProps};
use althar_kit_composer::context_ring::{ContextRing, ContextRingProps};
use althar_kit_reads::shell::ThreadShellProvider;
use althar_kit_thread::clear_chat::{ClearChatDialog, ClearKind as KitClear, ClearedLine};
use althar_kit_thread::part::Held;
use althar_kit_thread::task_face::{TaskFace, clear};
use althar_kit_thread::thread::ThreadMeasure;
use althar_kit_thread::thread_skeleton::ThreadSkeleton;
use althar_kit_thread::virtual_blocks::{Block as KitBlock, Blocks, Ending, VirtualBlocks};
use althar_store::screens::Thread;
use althar_store::wire::CollectionKey;
use althar_words::words;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, IntoElement, ListScrollEvent,
    ParentElement, Render, SharedString, Styled, Subscription, Task, WeakEntity, Window, div,
};
use jiff::Timestamp;

use super::card_view::{CardAct, Cards, card, drafting};
use super::clear_chat::{ClearKind, cleared_line_shown, command};
use super::drafting_card::Placed;
use super::talk::TalkModel;
use crate::features::automations::thread_view::{AutomationCards, CardsWith, automation};
use crate::features::browser::host::{opens, reopens};
use crate::features::browser::opener::{ConversationRuns, PageRun, run_cards_of};
use crate::features::task::screen::open_artifacts;
use crate::features::team::ChangesTeam;
use crate::models::Earlier;
use crate::navigation::{At, Place, place::ProjectSearch};
use crate::shared::cards::run_of::RunOpen;
use crate::shared::code::view::{CodeBeside, PickedEditor};
use crate::shared::composer::attachments::{Receiver, takes_images};
use crate::shared::composer::chips_view::comment_chips;
use crate::shared::composer::composer_commands::{
    ComposerCommand, commands_of, compact_command_of, interrupt_command_of, press_of,
};
use crate::shared::composer::kit;
use crate::shared::composer::plan_it::{AskSession, PlansAsked, plan_it};
use crate::shared::conversation::composer::Sending;
use crate::shared::conversation::{Composing, Hears};
use crate::shared::dictation::view::dictating;
use crate::shared::dictation::{Destination, Voice, voice_of};
use crate::shared::models::agents::can_pick;
use crate::shared::models::view::model_choice;
use crate::shared::thread::artifact_view::newest_in_blocks;
use crate::shared::thread::blocks::Block;
use crate::shared::thread::kit as thread_kit;
use crate::shared::thread::view::{
    Answering, DrawAutomation, Draws, PartReads, ThreadAct, earlier_turns, ending_of,
};
use crate::shared::ticks::Ticks;
use crate::shared::words::{MINUTE, SECOND};
use crate::state::Saved;
use crate::styles;
use crate::views::live::{Holds, Live, scope};
use crate::views::{Goes, Going, host};

static STYLES: Module = styles::module("renderer/features/project/Project.module.css");

/// What its blocks were last made of.
#[derive(PartialEq)]
struct MadeOf {
    head: *const CoordinatorSnapshot,
    items: *const Vec<ThreadItem>,
    heard: u64,
    pending: bool,
    tick: i64,
}

/// The coordinator's blocks, and what each is drawn with.
struct Made {
    blocks: Vec<Block>,
    cards: Rc<Cards>,
    draws: Rc<Draws>,
}

/// The person said something to the coordinator.
pub struct Said;

impl gpui_kit::EventEmitter<Said> for TalkScreen {}

impl gpui_kit::EventEmitter<ChangesTeam> for TalkScreen {}

/// The coordinator's conversation: its thread over its composer.
pub struct TalkScreen {
    /// What is open beside the conversation: a page of the project's.
    beside: Option<AnyView>,
    project_id: String,
    live: Entity<Live>,
    goes: Goes,
    holds: Holds,
    model: Rc<TalkModel>,
    composer: Entity<TalkComposer>,
    thread: Option<Arc<Thread>>,
    shown: bool,
    blocks: Blocks,
    made: Option<Rc<Made>>,
    made_of: Option<MadeOf>,
    heard: u64,
    parts: PartReads,
    automations: Rc<AutomationCards>,
    code: CodeBeside,
    answers: BTreeMap<String, Answering>,
    /// The drafts whose plan the person asked for.
    asked: Rc<RefCell<PlansAsked>>,
    saved: Saved,
    earlier: Earlier,
    at_top: bool,
    ticks: Ticks,
    _observing: [Subscription; 2],
    _telling: Task<()>,
}

impl TalkScreen {
    pub fn new(
        project_id: &str,
        thread_id: &str,
        conversation: crate::shared::conversation::Conversation<CoordinatorSnapshot>,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        cx: &mut Context<TalkScreen>,
    ) -> TalkScreen {
        let workspace = live.read(cx).workspace().clone();
        let kept = saved.clone();
        let (scope, telling) = scope(&workspace, cx);
        let ticks = Ticks::new(&scope);
        let composer = {
            let (at, project, thread) = (
                workspace.clone(),
                project_id.to_owned(),
                thread_id.to_owned(),
            );
            let me = cx.entity().downgrade();
            let (scope, going) = (scope.clone(), goes.clone());
            cx.new(|cx| {
                let (own, telling) = self::scope(&workspace, cx);
                let composing = Composing::of(&saved, &own);
                let model = Rc::new(TalkModel::new(
                    at,
                    &project,
                    &thread,
                    conversation,
                    &composing,
                    &scope,
                ));
                TalkComposer {
                    _hears: composing.hear(model.draft(), &own),
                    voice: voice_of(&saved, model.draft(), &own, cx),
                    goes: going,
                    model,
                    saved: saved.clone(),
                    asking: None,
                    sent: Rc::new(move |cx: &mut App| {
                        let _ = me.update(cx, |this: &mut TalkScreen, cx| {
                            this.blocks.to_bottom();
                            this.refresh(cx);
                            cx.emit(Said);
                            cx.notify();
                        });
                    }),
                    _telling: telling,
                }
            })
        };
        let model = composer.read(cx).model.clone();
        let blocks = Blocks::new();
        let me = cx.entity().downgrade();
        blocks
            .list()
            .set_scroll_handler(move |event: &ListScrollEvent, _, cx| {
                let at_top = event.visible_range.start == 0;
                let _ = me.update(cx, |this: &mut TalkScreen, cx| this.scrolled(at_top, cx));
            });
        let observing = [
            cx.observe(&live, |this: &mut TalkScreen, _, cx| this.refresh(cx)),
            cx.observe_self(|this: &mut TalkScreen, cx| {
                this.heard += 1;
                if this.shown {
                    this.composer.update(cx, |_, cx| cx.notify());
                }
            }),
        ];
        let mut screen = TalkScreen {
            beside: None,
            project_id: project_id.to_owned(),
            holds: Holds::new(workspace.clone()),
            parts: PartReads::new(workspace.clone(), &scope),
            automations: Rc::new(AutomationCards::new(workspace.clone(), project_id, &scope)),
            code: CodeBeside::new(
                workspace,
                thread_id,
                Rc::new(PickedEditor::default()),
                &scope,
            ),
            live,
            goes,
            model,
            composer,
            thread: None,
            shown: false,
            blocks,
            made: None,
            made_of: None,
            heard: 0,
            answers: BTreeMap::new(),
            asked: Rc::default(),
            saved: kept,
            earlier: Earlier::default(),
            at_top: false,
            ticks,
            _observing: observing,
            _telling: telling,
        };
        screen.refresh(cx);
        screen
    }

    pub fn model(&self) -> &Rc<TalkModel> {
        &self.model
    }

    /// Its composer, which shows under the board where the conversation is hidden.
    pub fn composer(&self) -> &Entity<TalkComposer> {
        &self.composer
    }

    fn key(&self) -> CollectionKey {
        CollectionKey::items(self.model.thread_id().to_owned())
    }

    /// It shows, or no longer does: it holds its thread while it shows, and lets it go as it hides.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<TalkScreen>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.model.set_shown(shown);
        self.ticks.shown(shown, false);
        self.holds
            .set(if shown { vec![self.key()] } else { Vec::new() });
        self.refresh(cx);
        cx.notify();
    }

    /// Whether its conversation is read, so what is said goes after what it holds.
    pub fn read_whole(&self) -> bool {
        self.model.head().is_some() && self.thread.as_ref().is_some_and(|thread| thread.held.read)
    }

    /// Puts the person in its composer.
    pub fn focus_composer(&self, cx: &mut App) {
        self.composer.update(cx, |composer, cx| {
            let model = composer.model.clone();
            model.composing().drafts.focus_draft(model.draft(), None);
            cx.notify();
        });
    }

    fn refresh(&mut self, cx: &mut Context<TalkScreen>) {
        if !self.shown && self.thread.is_some() {
            return;
        }
        let workspace = self.live.read(cx).workspace().clone();
        let synced = workspace.synced();
        let thread = synced
            .store()
            .screens()
            .thread(self.model.thread_id())
            .read(&synced.snapshot());
        if self
            .thread
            .as_ref()
            .is_some_and(|was| Arc::ptr_eq(was, &thread))
        {
            return;
        }
        self.thread = Some(thread);
        cx.notify();
    }

    /// The person scrolled: at the top, the next earlier page is read, where there is one.
    fn scrolled(&mut self, at_top: bool, cx: &mut Context<TalkScreen>) {
        let arrived = at_top && !self.at_top;
        self.at_top = at_top;
        let again = self.earlier.failed().is_none() || arrived;
        let ready = self.thread.is_some() && self.model.head().is_some();
        if ready && again && self.earlier.wants(at_top, !self.model.earlier()) {
            self.read_earlier(cx);
        }
    }

    fn read_earlier(&mut self, cx: &mut Context<TalkScreen>) {
        let workspace = self.live.read(cx).workspace().clone();
        self.earlier.begin();
        cx.notify();
        let older = workspace.synced().older(&self.key());
        cx.spawn(async move |this: WeakEntity<TalkScreen>, cx| {
            let failed = older
                .await
                .err()
                .map(|refusal| refusal.map(|refusal| refusal.name).unwrap_or_default());
            let _ = this.update(cx, |this, cx| {
                this.earlier.end(failed);
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn go(&self, at: At, cx: &mut App) {
        let workspace = self.model.workspace().id.clone();
        self.goes.go(Place::on(workspace, at), cx);
    }

    pub fn beside(&self) -> Option<&AnyView> {
        self.beside.as_ref()
    }

    /// Shows `view` beside the conversation, or nothing.
    pub fn set_beside(&mut self, view: Option<AnyView>, cx: &mut Context<TalkScreen>) {
        self.beside = view;
        cx.notify();
    }

    /// Opens an address of the conversation's: a run's beside it, a link where the person has links open. The run to
    /// start again, where the link is to one of the project's that has stopped.
    fn opens_address(&self, url: &str, run: Option<RunOpen>, cx: &mut App) -> Option<PageRun> {
        self.with_runs(|runs| opens(Some(&self.project_id), url, run, runs, cx))
    }

    /// What the conversation has of runs, for the page beside it; none before it is read.
    pub fn with_runs<R>(&self, of: impl FnOnce(Option<&ConversationRuns<'_>>) -> R) -> R {
        let Some(head) = self.model.head() else {
            return of(None);
        };
        of(Some(&ConversationRuns {
            launches: &head.launches,
            project_id: Some(&self.project_id),
            cards: &run_cards_of(&self.model.items()),
            again: true,
        }))
    }

    /// Does what is pressed in the thread.
    fn act(&mut self, act: ThreadAct, cx: &mut Context<TalkScreen>) {
        let model = self.model.clone();
        match act {
            ThreadAct::TryAgain => model.conversation().try_again(),
            ThreadAct::Compact => model.conversation().compact(),
            ThreadAct::SignIn(agent) => self.goes.tell(
                Going::SignIn {
                    agent,
                    account: None,
                },
                cx,
            ),
            ThreadAct::Rules => self.go(
                At::Project {
                    project_id: self.project_id.clone(),
                    search: ProjectSearch {
                        room: Some("settings".into()),
                        section: Some("rules".into()),
                        automation: None,
                    },
                },
                cx,
            ),
            ThreadAct::OpenTask(thread) => self.goes.go(
                Place::thread(thread).in_workspace(model.workspace().id.clone()),
                cx,
            ),
            ThreadAct::PassOn(words) => {
                let sending = model.say(&words, false, &Default::default());
                cx.spawn(async move |_, _| {
                    sending.await;
                })
                .detach();
            }
            ThreadAct::Answer {
                attention_id,
                answers,
                picked,
            } => {
                // Said at once, and so it stays once the runtime says so.
                let mine = self.answers.entry(attention_id.clone()).or_default();
                mine.error = None;
                mine.answering = true;
                mine.sent = Some(picked);
                let answering = model.conversation().answer_question(&attention_id, answers);
                cx.spawn(async move |this, cx| {
                    let failed = answering.await;
                    let _ = this.update(cx, |this, cx| {
                        let mine = this.answers.entry(attention_id).or_default();
                        mine.answering = false;
                        if failed.is_some() {
                            mine.sent = None;
                        }
                        mine.error = failed;
                        cx.notify();
                    });
                })
                .detach();
            }
            ThreadAct::StopRun(id) => model.conversation().stop_launch(&id),
            ThreadAct::RunAgain(runnable) => model.run_project(runnable.as_deref()),
            ThreadAct::OpenUrl(url) => {
                if let Some(again) = self.opens_address(&url, None, cx) {
                    model.run_project(again.opened.runnable_id.as_deref());
                }
            }
            ThreadAct::OpenRun(url, run) => {
                self.opens_address(&url, Some(run), cx);
            }
            // A review's findings and comments on lines are a task's.
            ThreadAct::OpenFindings { .. } | ThreadAct::OpenComment { .. } => {}
            ThreadAct::OpenArtifact { project_id, .. } => {
                let workspace = model.workspace().id.clone();
                open_artifacts(&self.goes, &workspace, project_id, cx);
            }
            // A task's own: none of these is in the coordinator's thread.
            ThreadAct::TrustBot(_)
            | ThreadAct::UndoFrom(_)
            | ThreadAct::Push { .. }
            | ThreadAct::JoinChange(_)
            | ThreadAct::DropChange(_)
            | ThreadAct::OpenFile(_) => {}
        }
        cx.notify();
    }

    /// How the automations' cards of the thread are drawn.
    fn automation(
        &self,
        head: &CoordinatorSnapshot,
        cx: &mut Context<TalkScreen>,
    ) -> DrawAutomation {
        let me = cx.entity().downgrade();
        let with = CardsWith {
            project: head.project.name.clone(),
            known: self
                .model
                .models()
                .map(|known| known.to_vec())
                .unwrap_or_default(),
            agents: (self.model.agents().unwrap_or_default().into_iter())
                .filter(can_pick)
                .collect(),
            saved: self.saved.clone(),
            on_open: Rc::new(move |automation, _, cx| {
                let _ = me.update(cx, |this, cx| this.open_automation(automation, cx));
            }),
        };
        let cards = self.automations.clone();
        Rc::new(move |id, card| automation(id, &cards.card(id, card), &with))
    }

    /// Opens an automation's own page, in the project's Automations.
    fn open_automation(&mut self, automation: &str, cx: &mut Context<TalkScreen>) {
        let place = Place {
            workspace: self.model.workspace().id.clone(),
            at: At::Project {
                project_id: self.project_id.clone(),
                search: ProjectSearch {
                    room: Some("automations".into()),
                    section: None,
                    automation: Some(automation.to_owned()),
                },
            },
        };
        self.goes.go(place, cx);
    }

    /// What the cards of the coordinator's tasks are drawn from.
    fn cards(&self, placed: &Rc<Placed>, cx: &mut Context<TalkScreen>) -> Rc<Cards> {
        let me = cx.entity().downgrade();
        Rc::new(Cards {
            drafting: self.model.drafting().clone(),
            placed: placed.clone(),
            project: self
                .model
                .head()
                .map(|head| head.project.name.clone())
                .unwrap_or_default(),
            names: Rc::new(self.model.names()),
            agents: Rc::new(self.model.agents().unwrap_or_default()),
            models: self.model.models(),
            saved: self.saved.clone(),
            plans: self.model.plans().clone(),
            asked: {
                let session = self.model.head().and_then(|head| {
                    head.session.as_ref().map(|session| AskSession {
                        turn_running: session.turn_running,
                        turn_ended_at: session.turn_ended_at.clone(),
                    })
                });
                let (asked, items) = (self.asked.clone(), self.model.items());
                asked.borrow_mut().see(&items, session.as_ref());
                Rc::new(move |task| asked.borrow().asked(&items, session.as_ref(), task))
            },
            now: Timestamp::now(),
            on: Rc::new(move |act, _, cx| {
                let _ = me.update(cx, |this, cx| this.on_card(act, cx));
            }),
        })
    }

    fn on_card(&mut self, act: CardAct, cx: &mut Context<TalkScreen>) {
        match act {
            CardAct::ChangeTeam(task_id) => cx.emit(ChangesTeam { task_id }),
            CardAct::Open(thread) => self.goes.go(
                Place::thread(thread).in_workspace(self.model.workspace().id.clone()),
                cx,
            ),
            // The coordinator is asked for it in the person's words, which show in the thread at once.
            CardAct::PlanDraft { task, title, slug } => {
                let now = Timestamp::now().as_millisecond() as f64;
                self.asked
                    .borrow_mut()
                    .ask(&self.model.items(), &task, &title, &slug, now);
                let sending = self
                    .model
                    .say(&plan_it(&title, &slug), false, &Default::default());
                let asked = self.asked.clone();
                cx.spawn(async move |this, cx| {
                    if !sending.await {
                        asked.borrow_mut().unask(&task);
                        let _ = this.update(cx, |_, cx| cx.notify());
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Its blocks as of now: the ones it has, where nothing they are made of moved.
    fn made(
        &mut self,
        head: &Rc<CoordinatorSnapshot>,
        placed: &Rc<Placed>,
        now: Timestamp,
        cx: &mut Context<TalkScreen>,
    ) -> Rc<Made> {
        let items = &placed.items;
        let pace = if self.model.moves(head) {
            SECOND
        } else {
            MINUTE
        };
        let made_of = MadeOf {
            head: Rc::as_ptr(head),
            items: Rc::as_ptr(items),
            heard: self.heard,
            pending: self.model.conversation().pending(),
            tick: now.as_millisecond() / pace,
        };
        if let Some(made) = &self.made
            && self.made_of.as_ref() == Some(&made_of)
        {
            return made.clone();
        }
        let me = cx.entity().downgrade();
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let blocks = self.model.blocks(head, items, now);
        let cards = self.cards(placed, cx);
        let made = Rc::new(Made {
            draws: Rc::new(Draws {
                newest_artifacts: newest_in_blocks(&blocks),
                thread_id: self.model.thread_id().to_owned(),
                task_id: None,
                project: head.project.name.clone(),
                worktree: None,
                session: head.session.clone(),
                names: Rc::new(self.model.names()),
                signed: Some(words().app.conversation.signed.coordinator.into()),
                card: Some({
                    let cards = cards.clone();
                    Rc::new(move |id, task, _, _| Some(card(id, task, &cards)))
                }),
                small: None,
                automation: Some(self.automation(head, cx)),
                cards: self.model.cards().clone(),
                retryable: head.retryable == Some(true),
                ways_out: !busy,
                undoable: HashSet::new(),
                answers: self.answers.clone(),
                asking: None,
                editor: false,
                reads: self.parts.clone(),
                previews: self.model.composing().previews.clone(),
                pushing: false,
                opens_comments: false,
                here: None,
                now,
                versions: Rc::new(|_| String::new()),
                on: Rc::new(move |act, _, cx| {
                    let _ = me.update(cx, |this, cx| this.act(act, cx));
                }),
            }),
            cards,
            blocks,
        });
        let mut keys = vec![KitBlock {
            key: "opening".into(),
            ..KitBlock::default()
        }];
        keys.extend(made.blocks.iter().map(|block| KitBlock {
            key: block.id().to_owned().into(),
            stop: match block {
                Block::You(you) => Some((you.text.clone().into(), SharedString::default())),
                _ => None,
            },
            items: vec![block.id().to_owned().into()],
        }));
        keys.push(KitBlock {
            key: "closing".into(),
            ..KitBlock::default()
        });
        self.blocks.set(keys);
        // What is in view is laid out as it is now: its words streamed, its clock ticked.
        self.blocks.list().remeasure();
        self.made = Some(made.clone());
        self.made_of = Some(made_of);
        made
    }
}

impl Render for TalkScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<TalkScreen>) -> impl IntoElement {
        if let Some(thread) = self.thread.clone() {
            self.model.read(&thread);
        }
        let Some(head) = self.model.head() else {
            return match self.model.conversation().error() {
                None => el(&STYLES, "reading").element(ThreadMeasure::new().child(
                    ThreadSkeleton::new("talk-reading", words().app.shared.pending.thread),
                )),
                Some(error) => el(&STYLES, "loading").element(Problem::new("talk-failed", error)),
            }
            .into_any_element();
        };
        self.ticks.shown(self.shown, self.model.moves(&head));
        // With a stand-in for each draft that is a task, its card not read yet, where it will be.
        let placed = self.model.drafting().placed(&self.model.items());
        let made = self.made(&head, &placed, Timestamp::now(), cx);
        let count = made.blocks.len();
        let earlier = (
            self.earlier.reading(),
            self.earlier.failed().map(str::to_owned),
        );
        // Where a cleared view begins: none while there is more of it to read before.
        let view = &head.view;
        let cleared = cleared_line_shown(view.cleared, self.model.earlier(), view.earlier_open)
            .then(|| (self.model.clone(), view.earlier_open));
        // The thread's last turn or wait: a failed one has its ways out.
        let last = made
            .blocks
            .iter()
            .rposition(|block| matches!(block, Block::Turn(_) | Block::Waiting(_)));
        let (me, drawn) = (cx.entity().downgrade(), made.clone());
        let list = VirtualBlocks::new(&self.blocks, move |at, window, cx| {
            if at == 0 {
                let me = me.clone();
                let mut opening = earlier_turns(&earlier, move |cx| {
                    let _ = me.update(cx, |this, cx| this.read_earlier(cx));
                });
                opening.extend(cleared.as_ref().map(cleared_line));
                return opening;
            }
            match drawn.blocks.get(at - 1) {
                Some(block) => drawn
                    .draws
                    .block(block, Some(at - 1) == last, false, window, cx),
                None => {
                    let mut closing: Vec<Held> = placed
                        .shown
                        .iter()
                        .map(|draft| drafting(draft, &drawn.cards))
                        .collect();
                    closing.push(Held::El(clear()));
                    closing
                }
            }
        })
        .ending(move |at| {
            if at == 0 || at > count {
                Ending::default()
            } else {
                made.blocks.get(at - 1).map(ending_of).unwrap_or_default()
            }
        })
        .label(words().app.projects.project_view.conversation);
        let mut face = TaskFace::new("coordinator-face")
            .under(true)
            .blocks(&self.blocks, list)
            .composer(self.composer.clone());
        if let Some(beside) = &self.beside {
            face = face.panel(div().size_full().child(beside.clone()).into_any_element());
        }
        el(&STYLES, "coordinatorFace")
            .element(ThreadShellProvider::new(self.code.shell(), face))
            .into_any_element()
    }
}

/// Where the cleared view begins, at the top of the thread: the conversation from before it, and its Undo.
fn cleared_line((model, open): &(Rc<TalkModel>, bool)) -> Held {
    let (shows, backs, undoes) = (model.clone(), model.clone(), model.clone());
    Held::any(ClearedLine::new(
        "cleared-line",
        *open,
        move |_, _| shows.show_earlier(true),
        move |_, _| backs.show_earlier(false),
        move |_, _| undoes.undo_clear(),
    ))
}

/// What is done with a message or an attachment of the composer's, by its id.
type OnMessage = Rc<dyn Fn(&TalkModel, &str)>;

/// The coordinator's composer, an entity of its own: what is typed draws it alone.
pub struct TalkComposer {
    model: Rc<TalkModel>,
    saved: Saved,
    voice: Option<Voice>,
    goes: Goes,
    /// What the question about clearing the chat is open on.
    asking: Option<ClearKind>,
    sent: Rc<dyn Fn(&mut App)>,
    _telling: Task<()>,
    _hears: Hears,
}

impl TalkComposer {
    /// Whose what is dictated here is, for the pill that carries it, and the project whose names it spells.
    fn says_whose(&self, head: &CoordinatorSnapshot) {
        let Some(voice) = &self.voice else { return };
        let text = &words().app.projects.project_view;
        let workspace = self.model.workspace();
        let to = Destination {
            to: text.carried_to(&head.project.name),
            back: Some(Place::project(&head.project.id).in_workspace(&workspace.id)),
            // What the person says to the coordinator starts it if it isn't running, so it goes from anywhere.
            thread: Some((workspace.clone(), head.thread_id.clone())),
            send: text.carried_send.to_owned(),
            take: text.carried_take.to_owned(),
        };
        voice.about(Some(to), Some((workspace, &head.project.id)));
    }

    fn receiver(&self, head: &CoordinatorSnapshot) -> Receiver {
        let receiving = self.model.receiving(head);
        let models = self.model.models();
        Receiver {
            name: receiving
                .as_deref()
                .map(|id| {
                    self.model
                        .agents()
                        .and_then(|agents| {
                            agents
                                .iter()
                                .find(|agent| agent.id == id)
                                .map(|agent| agent.name.clone())
                        })
                        .unwrap_or_else(|| id.to_owned())
                })
                .unwrap_or_default(),
            takes: takes_images(
                models.as_ref().map(|models| models.as_slice()),
                receiving.as_deref(),
            ),
        }
    }

    /// What the composer sends: asking to clear the chat is not said to the coordinator; anything else goes with its
    /// images and comments, unless they can't go yet, when the composer says why and keeps it all.
    fn submit(&mut self, body: &str, now: bool, cx: &mut Context<TalkComposer>) {
        let Some(head) = self.model.head() else {
            return;
        };
        let asks = command(body, head.view.forgettable);
        if asks.is_command() {
            if let super::clear_chat::Command::Asks(asking) = asks {
                self.asking = asking;
            }
            self.model.composing().drafts.sent(self.model.draft());
            cx.notify();
            return;
        }
        let model = self.model.clone();
        self.model.composer().submit(
            body,
            now,
            Sending {
                receiver: self.receiver(&head),
                after: self.model.last_sequence(),
                deliver: Box::new(move |words, now, outgoing| model.say(&words, now, &outgoing)),
                taken: None,
                lines_kept: None,
            },
        );
        (self.sent)(cx);
        cx.notify();
    }

    fn commands(
        &self,
        head: &CoordinatorSnapshot,
        me: &WeakEntity<TalkComposer>,
        cx: &mut App,
    ) -> Vec<ComposerCommand> {
        let clears = &words().app.conversation.composer_commands.clear;
        let busy = head
            .session
            .as_ref()
            .is_some_and(|session| session.turn_running);
        let (compacts, stops) = (self.model.clone(), self.model.clone());
        commands_of(vec![
            compact_command_of(
                head.session.as_ref(),
                Rc::new(move || compacts.conversation().compact()),
            ),
            interrupt_command_of(
                busy,
                words().app.projects.project_view.coordinator_in_sentence,
                Rc::new(move || stops.interrupt()),
            ),
            head.view.forgettable.then(|| {
                let (me, later) = (me.clone(), cx.to_async());
                let asks = Rc::new(move || {
                    let me = me.clone();
                    // Heard on this pane once the command has run.
                    later
                        .spawn(async move |cx| {
                            let _ = me.update(cx, |this, cx| this.ask(ClearKind::View, cx));
                        })
                        .detach();
                });
                press_of("clear", clears.does, "remove", asks, None)
            }),
        ])
    }

    /// Asks whether to clear the chat, opened on `kind`.
    fn ask(&mut self, kind: ClearKind, cx: &mut Context<TalkComposer>) {
        self.asking = Some(kind);
        cx.notify();
    }

    /// The question about clearing the chat, while it is asked.
    fn clear_dialog(
        &self,
        head: &CoordinatorSnapshot,
        me: &WeakEntity<TalkComposer>,
    ) -> Option<ClearChatDialog> {
        let asking = self.asking?;
        let (model, closes) = (self.model.clone(), me.clone());
        Some(
            ClearChatDialog::new(
                "clear-chat",
                head.view.clearable,
                move |kind, _, _| model.clear(kind == KitClear::Forget),
                move |_, cx| {
                    let _ = closes.update(cx, |this, cx| {
                        this.asking = None;
                        cx.notify();
                    });
                },
            )
            .start_on(match asking {
                ClearKind::View => KitClear::View,
                ClearKind::Forget => KitClear::Forget,
            }),
        )
    }

    /// The lines about who answers, and what went wrong, on the composer's edge.
    fn notice(&self, head: &CoordinatorSnapshot) -> Option<AnyElement> {
        let text = &words().app.projects.project_view;
        let names = self.model.names();
        let session = head.session.as_ref();
        let held = session.is_some_and(|session| session.held);
        let mut lines: Vec<AnyElement> = Vec::new();
        if let Some(error) = self.model.conversation().error() {
            let dismisses = self.model.clone();
            lines.push(
                el(&STYLES, "failure")
                    .element(
                        Problem::new("talk-error", error).action(
                            LinkButton::new("talk-dismiss", text.dismiss)
                                .on_click(move |_, _, _| dismisses.conversation().dismiss_error()),
                        ),
                    )
                    .into_any_element(),
            );
        }
        if let (Some(waiting), Some(session)) = (self.model.lead().waiting(session), session) {
            let from = names
                .model(Some(&session.agent_id), session.model.as_deref(), None)
                .name;
            let to = names
                .model(Some(&waiting.agent_id), waiting.model.as_deref(), None)
                .name;
            let keeps = self.model.clone();
            lines.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(SharedString::from(text.handing_over(&to, &from)))
                    .child(
                        LinkButton::new("talk-keep", text.keep(&from))
                            .on_click(move |_, _, _| keeps.lead().keep()),
                    )
                    .into_any_element(),
            );
        } else if !held && self.model.agents().is_some_and(|agents| agents.is_empty()) {
            lines.push(div().child(text.needs_agent).into_any_element());
        }
        (!lines.is_empty()).then(|| div().flex().flex_col().children(lines).into_any_element())
    }
}

/// Tokens as the context's ring says them, in thousands.
fn thousands(tokens: f64) -> f64 {
    (tokens / 1000.0).round()
}

impl Render for TalkComposer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TalkComposer>) -> impl IntoElement {
        let text = &words().app.projects.project_view;
        let me = cx.entity().downgrade();
        let Some(head) = self.model.head() else {
            return div().into_any_element();
        };
        self.says_whose(&head);
        let items = self.model.items();
        let model = self.model.clone();
        let session = head.session.as_ref();
        let busy = session.is_some_and(|session| session.turn_running);
        let receiver = self.receiver(&head);
        model
            .composer()
            .set_agent(model.receiving(&head).as_deref());
        let drafts = model.composing().drafts.clone();
        let draft = model.draft().to_owned();
        let queued = Rc::new(model.queued(&head, &items));
        let (images, files, note) = kit::attachments(&model.images().props(&receiver));
        let props = ComposerProps {
            value: drafts.text(&draft).into(),
            placeholder: if busy {
                text.placeholder_busy.into()
            } else {
                text.placeholder.into()
            },
            busy,
            queued: queued.iter().map(kit::queued).collect(),
            images,
            files,
            file_note: note,
            ..ComposerProps::default()
        };
        let heard = |then: fn(&mut TalkComposer, SharedString, &mut Context<TalkComposer>)| {
            let me = me.clone();
            Rc::new(move |words: SharedString, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| then(this, words, cx));
            }) as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        };
        let with = |act: OnMessage| {
            let model = model.clone();
            Rc::new(move |id: SharedString, _: &mut Window, _: &mut App| act(&model, &id))
                as Rc<dyn Fn(SharedString, &mut Window, &mut App)>
        };
        let (editing, sending, stops) = (queued.clone(), queued.clone(), model.clone());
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
            on_edit_queued: Some(with(Rc::new(move |model, id| {
                model.composer().edit(id, &editing)
            }))),
            on_send_queued_now: Some(with(Rc::new(move |model, id| {
                model
                    .composer()
                    .send_queued_now(id, &sending, model.last_sequence())
            }))),
            on_unqueue: Some(with(Rc::new(|model, id| {
                model.conversation().take_back(id, || {});
            }))),
            on_add_files: Some({
                let (adds, receiver) = (model.clone(), receiver.clone());
                Rc::new(move |files, _, _: &mut Window, cx: &mut App| {
                    adds.images().add(kit::added(files), &receiver, &host(cx));
                })
            }),
            on_remove_image: Some(with(Rc::new(|model, id| model.images().remove_image(id)))),
            on_remove_file: Some(with(Rc::new(|model, id| model.images().remove_file(id)))),
            ..ComposerHandlers::default()
        };
        let asks = model.clone();
        let mut composer = Composer::new("coordinator-composer", props)
            .takes_focus(move || asks.composing().drafts.take_focus(asks.draft()))
            .handlers(handlers)
            .history(kit::history(&drafts.history(&draft)))
            .comments(comment_chips(
                &model.composing().comments,
                &draft,
                &reopens(
                    model
                        .head()
                        .map(|head| head.project.id.clone())
                        .unwrap_or_default(),
                ),
            ))
            .commands(
                self.commands(&head, &me, cx)
                    .iter()
                    .map(kit::command)
                    .collect(),
            )
            .picks(model.composer().picks().iter().map(kit::picks).collect());
        if let Some(notice) = self.notice(&head) {
            composer = composer.notice(notice);
        }
        if let Some(session) = session
            && let Some(context) = session
                .context
                .as_ref()
                .filter(|context| context.size.get() > 0.0)
        {
            let (used, total) = (thousands(context.used.get()), thousands(context.size.get()));
            let compacts = model.clone();
            composer = composer.meter(
                ContextRing::new("coordinator-context", used, total)
                    .props(ContextRingProps {
                        used,
                        total,
                        model: Some(thread_kit::model(&model.names().model(
                            Some(&session.agent_id),
                            session.model.as_deref(),
                            session.account.as_deref(),
                        ))),
                        ..ContextRingProps::default()
                    })
                    .on_compact(move |_, _| compacts.conversation().compact())
                    .on_clear({
                        let me = me.clone();
                        move |_, cx| {
                            let _ = me.update(cx, |this, cx| this.ask(ClearKind::Forget, cx));
                        }
                    }),
            );
        }
        if let Some(agents) = model.agents().filter(|agents| !agents.is_empty())
            && let Some(choice) = model.chosen(&head)
        {
            let known = model.models();
            let picks = model.clone();
            composer = composer.picker(model_choice(
                "coordinator-model",
                text.coordinator,
                known.as_ref().map_or(&[][..], |known| known.as_slice()),
                &agents,
                &choice,
                &self.saved,
                Rc::new(move |choice, _, _| {
                    let session = picks.conversation().session();
                    picks.lead().choose(session.as_ref(), choice);
                }),
            ));
        }
        let composer = dictating(composer, self.voice.as_ref(), &self.goes, window, cx);
        let mut drawn = el(&STYLES, "composer").element(composer);
        if let Some(dialog) = self.clear_dialog(&head, &me) {
            drawn = drawn.element(dialog);
        }
        drawn.into_any_element()
    }
}
