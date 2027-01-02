//! The coordinator's conversation as its screen has it (the renderer's `useProject` and `ProjectView`'s own of it): its
//! thread and what the person does in it on the window's one conversation model, who it runs on, what its composer sends,
//! and the presses on the plans its cards propose.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace};
use althar_contract::{
    AgentModels, AgentStatus, Call, CoordinatorSnapshot, Status, ThreadItem, calls,
};
use althar_store::screens::Thread;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::drafting_card::Drafting;
use super::plan_card::Plans;
use super::room::ProjectRoom;
use crate::data::models::{Models, Watching};
use crate::model::{Scope, State};
use crate::shared::cards::run_of::RanAt;
use crate::shared::composer::attachments::{Attachments, Outgoing, Said};
use crate::shared::composer::drafts::draft_key;
use crate::shared::composer::steers::Steers;
use crate::shared::conversation::composer::{Composer, Queued as QueuedMessage};
use crate::shared::conversation::lead::{Choose, Lead};
use crate::shared::conversation::picks::Picks;
use crate::shared::conversation::{
    Composing, Conversation, LiveThread, SameItems, session_of, start_of,
};
use crate::shared::items::model::{
    Accepting, id_of, in_view, reading_locally_of, reading_now, sequence_of, with_queued,
};
use crate::shared::models::Choice;
use crate::shared::models::agents::can_pick;
use crate::shared::models::model_names::ModelNames;
use crate::shared::thread::blocks::{Block, ThreadSource, TurnAtWork, TurnBlock, blocks_at_work};
use crate::shared::thread::cards::Cards;
use crate::shared::thread::lines::fold_lines::fold_lines;
use crate::shared::thread::turn_time::turns_by_id;
use crate::shared::thread::writing::{Heard, Streams};
use crate::shared::words::ago;

/// The press a plan's or a run's is under way by: what it changes is read again.
const ACT: &str = "act";

/// The coordinator's conversation.
pub struct TalkModel {
    workspace: Rc<Workspace>,
    thread_id: String,
    conversation: Conversation<CoordinatorSnapshot>,
    lead: Lead,
    composer: Composer<CoordinatorSnapshot>,
    images: Attachments,
    composing: Composing,
    draft: String,
    status: Watch<Status>,
    steers: Steers,
    models: Models,
    /// While it shows, it hears the models, read again as it comes up.
    watching: RefCell<Option<Watching>>,
    live: LiveThread,
    cards: Cards,
    plans: Plans,
    drafting: Drafting,
    shown: Cell<bool>,
    /// What a clear takes from the thread, gone from the press until its view is read rewritten: the view's version as
    /// it was pressed on, and what goes, by id.
    rewriting: State<Option<Rewriting>>,
    /// The view as it was cut, by its version.
    cut: RefCell<Option<(i64, Watch<CoordinatorSnapshot>)>>,
    /// The items of the cut view, and those a clear leaves, as last worked out.
    in_cut: SameItems,
    left: SameItems,
    scope: Scope,
}

#[derive(Clone)]
struct Rewriting {
    version: i64,
    gone: Rc<HashSet<String>>,
}

/// What may still be open in the thread, which a clear leaves: a task's card, a draft, a question.
fn may_stay(item: &ThreadItem) -> bool {
    matches!(
        item,
        ThreadItem::TaskItem(_)
            | ThreadItem::IssueDraftItem(_)
            | ThreadItem::IssueChangesItem(_)
            | ThreadItem::QuestionItem(_)
            | ThreadItem::TaskAskItem(_)
            | ThreadItem::SettingItem(_)
            | ThreadItem::AutomationItem(_)
    )
}

fn accepting(head: &CoordinatorSnapshot) -> Option<Accepting> {
    match head.accepting.as_ref()?.as_str() {
        "now" => Some(Accepting::Now),
        "queued" => Some(Accepting::Queued),
        _ => None,
    }
}

impl TalkModel {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        thread_id: &str,
        conversation: Conversation<CoordinatorSnapshot>,
        composing: &Composing,
        scope: &Scope,
    ) -> TalkModel {
        let choose: Choose = {
            let conversation = conversation.clone();
            Rc::new(move |choice| conversation.choose(choice))
        };
        let lead = Lead::new(scope, choose);
        let draft = draft_key::coordinator(project_id);
        let images = Attachments::new(&draft, &composing.drafts, composing.previews.clone(), scope)
            .on(&workspace);
        let composer = Composer::new(
            &draft,
            &composing.drafts,
            images.clone(),
            &composing.comments,
            composing.previews.clone(),
            lead.clone(),
            conversation.clone(),
            Picks::new(workspace.clone(), scope),
            scope,
        );
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let room = ProjectRoom::new(workspace.clone(), project_id, conversation.clone(), scope);
        TalkModel {
            cards: Cards::new(workspace.clone(), &conversation, scope),
            plans: Plans::new(workspace.clone(), project_id, room, scope),
            drafting: Drafting::new(workspace.clone(), thread_id, conversation.clone(), scope),
            steers: Steers::new(&workspace, scope),
            status: workspace.reads().watch(&keys::status(), false, told()),
            models: Models::of(&workspace),
            watching: RefCell::default(),
            live: LiveThread::new(workspace.clone(), thread_id, scope),
            thread_id: thread_id.to_owned(),
            composing: composing.clone(),
            conversation,
            lead,
            composer,
            images,
            draft,
            shown: Cell::new(false),
            rewriting: State::new(None, scope),
            cut: RefCell::default(),
            in_cut: SameItems::default(),
            left: SameItems::default(),
            scope: scope.clone(),
            workspace,
        }
    }

    /// It shows, or no longer does: hidden, what it held of what streamed goes, as it may miss the rest.
    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.status.set_shown(shown);
        self.steers.set_shown(shown);
        self.live.set_shown(shown);
        self.drafting.set_shown(shown);
        self.plans.set_shown(shown);
        *self.watching.borrow_mut() = shown.then(|| {
            let scope = self.scope.clone();
            self.models.watch(move || scope.changed())
        });
        if let Some((_, watch)) = self.cut.borrow_mut().as_mut() {
            watch.set_shown(shown);
        }
    }

    /// Reads the thread's items as the store has them now.
    pub fn read(&self, thread: &Arc<Thread>) {
        let head = self.conversation.head();
        let running = head
            .as_ref()
            .and_then(|head| head.session.as_ref())
            .is_some_and(|session| session.turn_running);
        let version = head.map(|head| head.view.version);
        (self.live).read_with(&self.conversation, thread, running, version);
    }

    /// Whether what is sent while the coordinator works steers it.
    pub fn steers(&self) -> bool {
        self.steers.now()
    }

    /// The cards its agent leaves for the person to press.
    pub fn cards(&self) -> &Cards {
        &self.cards
    }

    pub fn thread_id(&self) -> &str {
        &self.thread_id
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    pub fn conversation(&self) -> &Conversation<CoordinatorSnapshot> {
        &self.conversation
    }

    pub fn lead(&self) -> &Lead {
        &self.lead
    }

    pub fn composer(&self) -> &Composer<CoordinatorSnapshot> {
        &self.composer
    }

    pub fn composing(&self) -> &Composing {
        &self.composing
    }

    pub fn images(&self) -> &Attachments {
        &self.images
    }

    /// The composer's draft, by its key.
    pub fn draft(&self) -> &str {
        &self.draft
    }

    pub fn head(&self) -> Option<Rc<CoordinatorSnapshot>> {
        self.conversation.head()
    }

    /// The thread has earlier items to read. A view cut at a clear is read a page of its own, and offers no more.
    pub fn earlier(&self) -> bool {
        let cut = self
            .conversation
            .head()
            .is_some_and(|head| head.view.from.is_some());
        !cut && self.live.earlier()
    }

    pub fn last_sequence(&self) -> f64 {
        self.live.last_sequence()
    }

    /// Its items, oldest first, with those the person took back marked so.
    pub fn items(&self) -> Rc<Vec<ThreadItem>> {
        let head = self.conversation.head();
        let items = self.live.shown(
            &self.conversation,
            head.as_ref().map(|head| head.items.as_slice()),
            &mut self.composing.sendings.borrow_mut(),
        );
        let items = match head.as_ref().filter(|head| head.view.from.is_some()) {
            None => items,
            Some(head) => self.in_cut_view(head, &items),
        };
        let rewriting = self.rewriting.get().clone();
        let Some(rewriting) = rewriting
            .filter(|rewriting| head.is_some_and(|head| head.view.version == rewriting.version))
        else {
            return items;
        };
        self.left.items(
            items
                .iter()
                .filter(|item| !rewriting.gone.contains(id_of(item)))
                .cloned()
                .collect(),
        )
    }

    /// The items of the view cut at its mark: the store's that are in it, and what it carries in from before the mark, as
    /// the cut view's own read has them.
    fn in_cut_view(
        &self,
        head: &CoordinatorSnapshot,
        items: &Rc<Vec<ThreadItem>>,
    ) -> Rc<Vec<ThreadItem>> {
        let view = &head.view;
        let mut cut = self.cut.borrow_mut();
        if cut
            .as_ref()
            .is_none_or(|(version, _)| *version != view.version)
        {
            let scope = self.scope.clone();
            let read = keys::coordinator_view(&head.project.id, view.version);
            let watch = self
                .workspace
                .reads()
                .watch(&read, self.shown.get(), move || scope.changed());
            *cut = Some((view.version, watch));
        }
        let page = cut.as_ref().and_then(|(_, watch)| watch.data());
        let carried = page.as_ref().map_or(&[][..], |page| page.items.as_slice());
        let mut shown: Vec<ThreadItem> = items
            .iter()
            .filter(|item| in_view(view, carried, item))
            .cloned()
            .collect();
        let there: HashSet<String> = items.iter().map(|item| id_of(item).to_owned()).collect();
        shown.extend(
            carried
                .iter()
                .filter(|item| !there.contains(id_of(item)))
                .cloned(),
        );
        shown.sort_by(|a, b| sequence_of(a).total_cmp(&sequence_of(b)));
        self.in_cut.items(shown)
    }

    /// Clears the thread's view, or has the coordinator forget the conversation too: gone at once, but what may still be
    /// open, and back where it didn't go through.
    pub fn clear(&self, forget: bool) {
        let Some(head) = self.conversation.head() else {
            return;
        };
        // One pressed before has taken its own already, and may not have answered: both stay gone.
        let version = head.view.version;
        let before = self.rewriting.get().clone();
        let before = before.filter(|before| before.version == version);
        let gone = self
            .items()
            .iter()
            .filter(|item| !may_stay(item))
            .map(|item| id_of(item).to_owned())
            .chain(before.iter().flat_map(|one| one.gone.iter().cloned()))
            .collect();
        self.rewriting.set(Some(Rewriting {
            version,
            gone: Rc::new(gone),
        }));
        let payload = json!({ "threadId": self.thread_id });
        let clearing = if forget {
            self.press::<calls::ForgetConversation>(payload)
        } else {
            self.press::<calls::ClearView>(payload)
        };
        let rewriting = self.rewriting.clone();
        self.conversation.go(async move {
            let went = clearing.await;
            if !went {
                rewriting.set(None);
            }
            went
        }
        .boxed_local());
    }

    /// Shows the conversation from before the clear, or goes back to now.
    pub fn show_earlier(&self, open: bool) {
        self.does::<calls::ShowEarlier>(json!({ "threadId": self.thread_id, "open": open }));
    }

    pub fn undo_clear(&self) {
        self.does::<calls::UndoClearView>(json!({ "threadId": self.thread_id }));
    }

    /// Agents it could run on: signed in, or that don't say; none until they are read.
    pub fn agents(&self) -> Option<Vec<AgentStatus>> {
        let status = self.status.data()?;
        Some(
            status
                .agents
                .iter()
                .filter(|agent| can_pick(agent))
                .cloned()
                .collect(),
        )
    }

    pub fn models(&self) -> Option<Rc<Vec<AgentModels>>> {
        self.models.known()
    }

    /// The agents the person turned off as a whole: none of them is ever asked to be signed in to.
    pub fn agents_off(&self) -> std::collections::BTreeSet<String> {
        self.models.agents_off()
    }

    pub fn names(&self) -> Rc<ModelNames> {
        ModelNames::read(self.models.known(), self.status.data())
    }

    /// Who it runs on, or would: who leads or was picked, else what it ran on last while that agent can, else the first
    /// that can.
    pub fn chosen(&self, head: &CoordinatorSnapshot) -> Option<Choice> {
        let session = head.session.as_ref();
        self.lead
            .leading(session)
            .or_else(|| self.lead.picked(session))
            .or_else(|| {
                let last = head.suggested.as_ref().filter(|last| last.available)?;
                Some(Choice::new(
                    &last.agent_id,
                    last.model.as_deref(),
                    last.effort.as_deref(),
                ))
            })
            .or_else(|| {
                let first = self.agents()?.into_iter().next()?;
                Some(Choice::new(&first.id, None, None))
            })
    }

    /// The agent what the person says goes to: one picked to take over, else the one it runs on.
    pub fn receiving(&self, head: &CoordinatorSnapshot) -> Option<String> {
        self.lead
            .waiting(head.session.as_ref())
            .or_else(|| self.chosen(head))
            .map(|choice| choice.agent_id)
    }

    /// What waits its turn, as its composer's queue shows it.
    pub fn queued(&self, head: &CoordinatorSnapshot, items: &[ThreadItem]) -> Vec<QueuedMessage> {
        let sendings = self.composing.sendings.borrow();
        let session = session_of(head.session.as_ref());
        let accepting = accepting(head);
        let shown = sendings.queue_shown(session, self.conversation.pending(), accepting, items);
        sendings
            .queued_of(items, shown, reading_locally_of(session, accepting, false))
            .into_iter()
            .map(|queued| QueuedMessage {
                id: queued.id,
                r#move: queued.r#move,
                text: queued.text,
                said: Said {
                    pictures: queued.pictures,
                    files: queued.files,
                    dictated: queued.dictated,
                    comments: (!queued.comments.is_empty()).then_some(queued.comments),
                },
            })
            .collect()
    }

    /// Its thread's blocks as of `now`, with what it is saying and what its commands print, each run of small lines as one.
    pub fn blocks(
        &self,
        head: &CoordinatorSnapshot,
        items: &[ThreadItem],
        now: jiff::Timestamp,
    ) -> (Vec<Block>, Streams<TurnAtWork>) {
        let session = session_of(head.session.as_ref());
        let accepting = accepting(head);
        let pending = self.conversation.pending();
        let so_far = self.live.printed(items);
        let turns = turns_by_id(head.turns.as_deref());
        let sendings = self.composing.sendings.borrow();
        let at = |at: fn(&althar_contract::SessionSummary) -> Option<&str>| {
            head.session.as_ref().and_then(at)
        };
        let source = ThreadSource {
            items,
            turn_running: session.is_some_and(|session| session.turn_running),
            worktree: None,
            queue: Some(sendings.queue_shown(session, pending, accepting, items)),
            outputs: Some(&so_far),
            turn_started: at(|session| session.turn_started_at.as_deref()),
            opened_at: None,
            reading: reading_now(session, pending, false, accepting),
            resending: pending,
            reading_locally: reading_locally_of(session, accepting, false),
            turn_ended: at(|session| session.turn_ended_at.as_deref()),
            earlier_at: None,
            turns: Some(&turns),
            sendings: Some(&sendings),
        };
        let words = self.live.streaming(items);
        let (blocks, at_work) =
            blocks_at_work(&source, &words, &|iso| ago(iso, now), &now.to_string());
        let blocks = fold_lines(blocks, items, None);
        let streams = Streams {
            words,
            printed: so_far,
            at_work,
        };
        (blocks, streams)
    }

    /// What streamed since its blocks were made, all else they are made of as it was (`writing`).
    pub fn hears(
        &self,
        streams: &mut Streams<TurnAtWork>,
        items: &[ThreadItem],
        now: jiff::Timestamp,
    ) -> Heard<TurnBlock> {
        let (words, printed) = (self.live.streaming(items), self.live.printed(items));
        streams.hears(words, &printed, &now.to_string())
    }

    /// Something of its thread moves by itself: a turn, a run, or what the person sent on its way.
    pub fn moves(&self, head: &CoordinatorSnapshot) -> bool {
        self.conversation.pending()
            || head
                .session
                .as_ref()
                .is_some_and(|session| session.turn_running || session.state.as_str() == "starting")
            || head.launches.iter().any(|launch| launch.ended.is_none())
    }

    /// Says something to the coordinator, started first where none runs, as it reads it: whether Althar has it. A start
    /// that fails leaves the words in the composer, not queued for a second send.
    pub fn say(&self, body: &str, now: bool, outgoing: &Outgoing) -> BoxedLocal<bool> {
        let Some(head) = self.conversation.head() else {
            return async { false }.boxed_local();
        };
        let held = head.session.as_ref().is_some_and(|session| session.held);
        let first: Option<BoxedLocal<Result<(), Failed>>> =
            (!held).then(|| self.chosen(&head)).flatten().map(|choice| {
                let start = self.conversation.call::<calls::StartSession>(start_of(
                    &self.thread_id,
                    &choice,
                    None,
                ));
                async move {
                    match start.await {
                        // Another window started it meanwhile: it reads the words all the same.
                        Err(failed)
                            if althar_client::refusal_of(failed.error())
                                .is_some_and(|refusal| refusal.name == "SessionRunning") =>
                        {
                            Ok(())
                        }
                        went => went,
                    }
                }
                .boxed_local()
            });
        self.conversation.say_with(
            body,
            now && held,
            self.last_sequence(),
            outgoing,
            first,
            None,
        )
    }

    /// Says words to it from elsewhere (the home's ask, a chat made a task) as its composer would, on the agent picked:
    /// whether it took them. Refused, they wait in its composer, under the line saying why.
    pub fn say_for(&self, words: &str) -> BoxedLocal<bool> {
        let said = self.say(words, false, &Outgoing::default());
        let (drafts, draft, words) = (
            self.composing.drafts.clone(),
            self.draft.clone(),
            words.to_owned(),
        );
        async move {
            let taken = said.await;
            if !taken {
                drafts.set_text(&draft, |current| with_queued(current, &words));
            }
            taken
        }
        .boxed_local()
    }

    /// Stops the coordinator's turn.
    pub fn interrupt(&self) {
        self.does::<calls::Interrupt>(json!({ "threadId": self.thread_id }));
    }

    /// A press on its thread: under way from the press, its thread's head read again after it.
    fn press<C: Call>(&self, payload: Value) -> BoxedLocal<bool>
    where
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        self.conversation
            .act(ACT, self.conversation.call::<C>(payload))
    }

    fn does<C: Call>(&self, payload: Value)
    where
        C::Payload: DeserializeOwned,
        C::Success: 'static,
    {
        self.conversation.go(self.press::<C>(payload));
    }

    /// Runs one of the project's runnables, its card in this thread.
    pub fn run_again(&self, ran: &RanAt) {
        self.conversation.go(self.plans.room().run_again(ran));
    }

    /// The tasks the coordinator is drafting in it now.
    pub fn drafting(&self) -> &Drafting {
        &self.drafting
    }

    /// The plans its cards propose, with what the person pressed on them.
    pub fn plans(&self) -> &Plans {
        &self.plans
    }
}
