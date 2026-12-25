//! What the person says in a conversation's composer, the same in every one (the renderer's
//! `shared/conversation/useComposer.ts`): the words in its draft and the comments gathered there, with the images and
//! files waiting beside them, as one message, to the agent picked to take over where one is ([`Lead`]), else as its
//! screen sends it; and a message waiting its turn, taken back to change, or sent now. What Althar doesn't take goes
//! back in the composer as it was: words, images, comments, and the agent picked. Words an agent said, quoted from its
//! thread, go in at the caret, unsent.

use std::cell::RefCell;
use std::rc::Rc;

use althar_contract::{LineComment, SessionSummary};
use futures_lite::future::BoxedLocal;

use super::lead::Lead;
use super::model::{Conversation, Head};
use super::picks::{PickSource, Picks};
use crate::model::Scope;
use crate::shared::composer::attachments::{Attachments, Outgoing, Receiver, Said, outgoing_of};
use crate::shared::composer::comments::{
    Batch, Comments, GatheredComment, canvas_comments_of, crops_of, line_comments_of, with_comments,
};
use crate::shared::composer::drafts::Drafts;
use crate::shared::composer::history::quote_into;
use crate::shared::items::images::Previews;
use crate::shared::items::model::with_queued;

/// What a composer holds, taken from it as one message.
pub struct Message {
    /// The person's words, then the comments, as the agent reads them.
    pub words: String,
    pub outgoing: Outgoing,
    /// Its comments on lines of the diff, where it carries any.
    pub lines: Vec<LineComment>,
    /// Althar has it: the comments it carried leave the draft.
    pub kept: Rc<dyn Fn()>,
    /// Althar didn't take it: its comments, images and files are back in the draft, and its being dictated. Its words are
    /// the caller's to put back, first: a draft with no words has nothing dictated.
    pub back: Rc<dyn Fn()>,
}

/// What the composer of the draft at `key` holds, taken from it as one message, to `receiver`: the comments' crops go as
/// pictures where the agent takes them, after its own. None where its images or files can't go yet, or a crop is still
/// being read, when the composer says why and keeps it all.
pub fn take_message(
    key: &str,
    images: &Attachments,
    comments: &Comments,
    previews: &Rc<RefCell<Previews>>,
    receiver: &Receiver,
    body: &str,
) -> Option<Message> {
    let pictures = receiver.takes != Some(false);
    let own = images.take(receiver, pictures && comments.reading_comment_crops(key))?;
    let batch: Rc<Batch> = Rc::new(comments.take_comments(key, false));
    images.clear();
    let gathered: Vec<GatheredComment> = batch.taken.clone();
    let (crop_sent, crop_pictures) = if pictures {
        crops_of(&gathered, &mut previews.borrow_mut())
    } else {
        (Vec::new(), Vec::new())
    };
    let lines = line_comments_of(&gathered);
    let words = with_comments(body, &gathered, own.sent.len(), pictures);
    let outgoing = Outgoing {
        sent: [own.sent.clone(), crop_sent].concat(),
        pictures: [own.pictures.clone(), crop_pictures].concat(),
        canvas_comments: canvas_comments_of(&gathered),
        comments: lines.clone(),
        on_accepted: Some({
            let batch = batch.clone();
            Rc::new(move || batch.finish(true))
        }),
        ..own.clone()
    };
    Some(Message {
        words,
        outgoing,
        lines,
        kept: {
            let batch = batch.clone();
            Rc::new(move || batch.finish(true))
        },
        back: {
            let images = images.clone();
            Rc::new(move || {
                batch.finish(false);
                images.give_back(&own);
            })
        },
    })
}

/// A message waiting its turn, as its composer's queue shows it.
#[derive(Clone)]
pub struct Queued {
    pub id: String,
    /// The identity it moves by, the same once it is in the thread.
    pub r#move: String,
    pub text: String,
    pub said: Said,
}

/// How a screen sends what its composer holds, where no other agent takes over with it.
pub struct Sending {
    /// Who it goes to: whether that agent takes images, and its name, for the note where one can't go.
    pub receiver: Receiver,
    /// The sequence of the last item the thread holds: it shows after it.
    pub after: f64,
    /// Sends it, to the lead or starting one, now or after what the lead is doing: whether Althar has it.
    pub deliver: Box<dyn FnOnce(String, bool, Outgoing) -> BoxedLocal<bool>>,
    /// Once it is taken from the composer, on its way.
    pub taken: Option<Box<dyn FnOnce()>>,
    /// Once Althar has the comments on lines of the diff it carried.
    pub lines_kept: Option<Box<dyn FnOnce()>>,
}

/// The composer of a conversation: its draft's key, its images and files, who leads it, and its conversation, with its
/// thread and the session holding it, once there are.
pub struct Composer<S: Head> {
    draft: String,
    drafts: Drafts,
    images: Attachments,
    comments: Comments,
    previews: Rc<RefCell<Previews>>,
    lead: Lead,
    conversation: Conversation<S>,
    picks: Picks,
    scope: Scope,
    /// The agent what is said next goes to, as the screen's picker says it: whether its session is on the thread or not.
    agent_id: RefCell<Option<String>>,
}

#[allow(clippy::too_many_arguments)]
impl<S: Head> Composer<S> {
    pub fn new(
        draft: &str,
        drafts: &Drafts,
        images: Attachments,
        comments: &Comments,
        previews: Rc<RefCell<Previews>>,
        lead: Lead,
        conversation: Conversation<S>,
        picks: Picks,
        scope: &Scope,
    ) -> Composer<S> {
        Composer {
            draft: draft.to_owned(),
            drafts: drafts.clone(),
            images,
            comments: comments.clone(),
            previews,
            lead,
            conversation,
            picks,
            scope: scope.clone(),
            agent_id: RefCell::new(None),
        }
    }

    /// The agent what is said next goes to, as the screen's picker says it.
    pub fn set_agent(&self, agent_id: Option<&str>) {
        *self.agent_id.borrow_mut() = agent_id.map(str::to_owned);
    }

    fn session(&self) -> Option<SessionSummary> {
        self.conversation.session()
    }

    /// What a `/` picks is told to `scope`, the composer's own, which alone draws it.
    pub fn picks_heard_by(&self, scope: &Scope) {
        self.picks.heard_by(scope);
    }

    /// The picks as the thread, the agent and its session stand now.
    fn picks_now(&self) -> &Picks {
        self.picks.set_about(
            self.conversation.thread_id().as_deref(),
            self.agent_id.borrow().as_deref(),
            self.session().as_ref(),
        );
        &self.picks
    }

    /// What a `/` at the start of a word picks, for the composer: the skills and commands of the agent it sends to. Each
    /// pick sent goes as that agent names it (`/name`, Codex's `$name`); given back, it is as it was written.
    pub fn picks(&self) -> Vec<PickSource> {
        self.picks_now().sources()
    }

    /// The words with each pick in them as the agent names it.
    pub fn said_as(&self, words: &str) -> String {
        self.picks_now().said(words)
    }

    /// What the composer holds with `body`, taken from it as one message for what the screen sends itself (a new aside's
    /// first words), its picks as the agent names them; none where some of it can't go yet, when the composer says why and
    /// keeps it all.
    pub fn take(&self, receiver: &Receiver, body: &str) -> Option<Message> {
        take_message(
            &self.draft,
            &self.images,
            &self.comments,
            &self.previews,
            receiver,
            &self.said_as(body),
        )
    }

    /// Sends what the composer holds, to the agent picked to take over where one is, else as `sending` says. One Althar
    /// doesn't take goes back in the composer: words, images and comments, and the agent picked to take over.
    pub fn submit(&self, body: &str, now: bool, sending: Sending) {
        let Sending {
            receiver,
            after,
            deliver,
            taken,
            lines_kept,
        } = sending;
        // Its picks as the agent names them; what goes back to the composer is as the person wrote it.
        let said_as = self.picks_now().said(body);
        let Some(message) = take_message(
            &self.draft,
            &self.images,
            &self.comments,
            &self.previews,
            &receiver,
            &said_as,
        ) else {
            return;
        };
        self.drafts.set_text(&self.draft, |_| String::new());
        if let Some(taken) = taken {
            taken();
        }
        let saying = self.lead.say(self.session().as_ref());
        let restore = {
            let (drafts, key, body, back) = (
                self.drafts.clone(),
                self.draft.clone(),
                body.to_owned(),
                message.back.clone(),
            );
            let saying_to = saying.to.clone();
            let lead = self.lead.clone();
            move |saying: &super::lead::Saying| {
                drafts.set_text(&key, |current| with_queued(current, &body));
                back();
                saying.back();
                let _ = (&saying_to, &lead);
            }
        };
        let said = match &saying.to {
            None => deliver(message.words.clone(), now, message.outgoing.clone()),
            Some(to) => self
                .conversation
                .hand_over(to, &message.words, after, &message.outgoing),
        };
        let (kept, has_lines) = (message.kept.clone(), !message.lines.is_empty());
        self.scope.detach(async move {
            if said.await {
                saying.kept();
                kept();
                if has_lines && let Some(lines_kept) = lines_kept {
                    lines_kept();
                }
            } else {
                restore(&saying);
            }
        });
    }

    /// Takes a message from the queue back into the composer to change, at once. One the agent had already read comes back
    /// where it was, the line saying why, and the composer goes back to what it held, unless written in since. One whose
    /// images or files wouldn't fit beside those waiting stays in the queue, and the composer says why.
    pub fn edit(&self, id: &str, queued: &[Queued]) {
        let Some(said) = queued.iter().find(|message| message.id == id) else {
            return;
        };
        if !self.images.fits(&said.said) {
            return;
        }
        let was: Rc<RefCell<Option<String>>> = Rc::default();
        let put: Rc<RefCell<Option<String>>> = Rc::default();
        // Taken back where the agent had it already: the words, images, files and comments, and whether it was dictated,
        // as the composer held them.
        let unrestore: Rc<RefCell<Rc<dyn Fn()>>> = Rc::new(RefCell::new(Rc::new(|| {})));
        let dictated_before = self.drafts.draft_of(&self.draft).dictated;
        let refused = {
            let (drafts, key) = (self.drafts.clone(), self.draft.clone());
            let (was, put, unrestore) = (was.clone(), put.clone(), unrestore.clone());
            move || {
                drafts.set_text(&key, |current| match (&*put.borrow(), &*was.borrow()) {
                    (Some(put), Some(was)) if put == current => was.clone(),
                    _ => current.to_owned(),
                });
                let undo = unrestore.borrow().clone();
                undo();
                drafts.set_dictated(&key, dictated_before);
            }
        };
        if !self.conversation.take_back(id, refused) {
            return;
        }
        self.drafts.set_text(&self.draft, |current| {
            *was.borrow_mut() = Some(current.to_owned());
            let next = with_queued(current, &said.text);
            *put.borrow_mut() = Some(next.clone());
            next
        });
        // To be changed where it is: the field takes the focus, its caret after the words.
        self.drafts.focus_draft(&self.draft, None);
        if said.said.dictated {
            self.drafts.set_dictated(&self.draft, true);
        }
        let unimage = self.images.restore(&said.said);
        // Its comments on the diff wait there again, to be sent with the next; taken off with the rest where it was
        // refused.
        let uncomment: Rc<dyn Fn()> = match &said.said.comments {
            None => Rc::new(|| {}),
            Some(comments) => self.comments.give_back_lines(&self.draft, comments),
        };
        *unrestore.borrow_mut() = Rc::new(move || {
            unimage();
            uncomment();
        });
    }

    /// Sends a message waiting its turn now, interrupting the agent, rather than when it is done: out of the queue, and
    /// said again, at once. One the agent has already read stays as it was; one Althar didn't take goes back in the
    /// composer, as one taken back to change does. `after` is the sequence of the last item the thread holds.
    pub fn send_queued_now(&self, id: &str, queued: &[Queued], after: f64) {
        let Some(said) = queued.iter().find(|message| message.id == id) else {
            return;
        };
        let (drafts, key, images, comments) = (
            self.drafts.clone(),
            self.draft.clone(),
            self.images.clone(),
            self.comments.clone(),
        );
        let message = said.clone();
        self.conversation.send_queued_now(
            id,
            &said.text,
            after,
            &outgoing_of(&said.said),
            move || {
                drafts.set_text(&key, |current| with_queued(current, &message.text));
                if message.said.dictated {
                    drafts.set_dictated(&key, true);
                }
                images.restore(&message.said);
                // Its comments on the diff wait there again, to be sent with the next.
                if let Some(lines) = &message.said.comments {
                    comments.give_back_lines(&key, lines);
                }
            },
        );
    }

    /// What goes again with a queued message (the renderer's `outgoingOf`).
    pub fn outgoing_of(said: &Said) -> Outgoing {
        outgoing_of(said)
    }

    /// Puts words an agent said in the composer at once, quoted, ahead of where its caret was, and asks it for the focus
    /// with the caret under them: a step Undo takes back whole. Nothing is sent.
    pub fn quote(&self, words: &str) {
        let put = quote_into(
            &self.drafts.history(&self.draft),
            &self.drafts.text(&self.draft),
            words,
        );
        self.drafts.set_text(&self.draft, |_| put.text.clone());
        self.drafts.focus_draft(&self.draft, Some(put.start));
    }
}
