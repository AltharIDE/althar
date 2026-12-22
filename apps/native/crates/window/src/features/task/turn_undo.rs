//! Taking a task's thread back to before a message the person sent (the renderer's
//! `features/task/thread/useTurnUndo.tsx`): asked first; the turn and what came after go from the thread at the press, the
//! folder goes back to how it was, and the words, images and files said in them wait in the composer again. A refusal is
//! said in the question, with the files it is about.

use std::rc::Rc;

use althar_client::{Failed, Press, Workspace, refusal_of};
use althar_contract::{ErrorCode, ThreadItem, UndoTurnPayload, UndoTurnResult, calls};
use althar_store::store::Edit;
use althar_store::wire::ObjectKind;
use althar_words::words;

use crate::model::{Scope, State};
use crate::shared::composer::attachments::{Attachments, Said};
use crate::shared::composer::drafts::Drafts;
use crate::shared::items::model::{id_of, sequence_of, with_queued};

/// What a refusal is about, which the question offers to look at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusedFor {
    /// Files changed since.
    Edited,
    Staged,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    pub message: String,
    pub files: Vec<String>,
    pub why: Option<RefusedFor>,
}

/// The question, as it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub item_id: String,
    pub prompt: String,
    pub busy: bool,
    pub refused: Option<Refused>,
}

#[derive(Default)]
struct Now {
    asked: Option<Asked>,
    /// The files its refusal was about, being looked at.
    review: Vec<String>,
    /// The thread went back: what was said waits in the composer.
    restored: bool,
}

/// Clones are the same.
#[derive(Clone)]
pub struct TurnUndo {
    workspace: Rc<Workspace>,
    thread_id: String,
    now: State<Now>,
    images: Attachments,
    drafts: Drafts,
    draft: String,
}

impl TurnUndo {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        images: Attachments,
        drafts: &Drafts,
        draft: &str,
        scope: &Scope,
    ) -> TurnUndo {
        TurnUndo {
            workspace,
            thread_id: thread_id.to_owned(),
            now: State::new(Now::default(), scope),
            images,
            drafts: drafts.clone(),
            draft: draft.to_owned(),
        }
    }

    pub fn asked(&self) -> Option<Asked> {
        self.now.read(|now| now.asked.clone())
    }

    /// The line that says the thread went back, until the person says something.
    pub fn restored(&self) -> bool {
        self.now.read(|now| now.restored)
    }

    /// The files a refusal is about, looked at in what the task changed while the question waits.
    pub fn review_files(&self) -> Vec<String> {
        self.now.read(|now| match now.asked {
            Some(_) => now.review.clone(),
            None => Vec::new(),
        })
    }

    /// Looks at the files a refusal is about, the first of them first: the message asked about is kept, and coming back asks
    /// afresh.
    pub fn review_edits(&self) -> Option<String> {
        self.now.update(|now| {
            let refused = now.asked.as_mut().and_then(|asked| asked.refused.take());
            now.review = refused.map(|refused| refused.files).unwrap_or_default();
        });
        self.now.read(|now| now.review.first().cloned())
    }

    pub fn dismiss(&self) {
        self.now.update_if(|now| std::mem::take(&mut now.restored));
    }

    pub fn close(&self) {
        self.now.update(|now| now.asked = None);
    }

    /// The images and files of a message and of each the person sent after it have room beside those waiting.
    fn fits(&self, items: &[ThreadItem], item_id: &str) -> bool {
        let Some(from) = items.iter().find(|item| id_of(item) == item_id) else {
            return false;
        };
        let from = sequence_of(from);
        let mut said = Said::default();
        for item in items.iter().filter(|item| sequence_of(item) >= from) {
            if let ThreadItem::UserMessageItem(message) = item {
                said.pictures.extend(message.content.pictures.clone());
                said.files.extend(message.content.files.clone());
            }
        }
        self.images.fits(&said)
    }

    /// Asks before taking the thread back to before a message.
    pub fn ask(&self, items: &[ThreadItem], item_id: &str) {
        let prompt = items.iter().find_map(|item| match item {
            ThreadItem::UserMessageItem(message) if message.id == item_id => {
                Some(message.content.text.clone())
            }
            _ => None,
        });
        let Some(prompt) = prompt.filter(|_| self.fits(items, item_id)) else {
            return;
        };
        self.now.update(|now| {
            now.review.clear();
            now.asked = Some(Asked {
                item_id: item_id.to_owned(),
                prompt,
                busy: false,
                refused: None,
            });
        });
    }

    /// Takes it back, as asked: `items` is the thread as it shows.
    pub fn undo(&self, items: &[ThreadItem]) {
        let Some(asked) = self.asked().filter(|asked| !asked.busy) else {
            return;
        };
        if !self.fits(items, &asked.item_id) {
            return self.refuse(Refused {
                message: words().app.task.turn_undo.no_room.to_owned(),
                ..Refused::default()
            });
        }
        self.now.update(|now| {
            if let Some(asked) = &mut now.asked {
                asked.busy = true;
                asked.refused = None;
            }
        });
        // The turn and what came after go from the press, held so until the thread rewritten arrives.
        let from = items
            .iter()
            .find(|item| id_of(item) == asked.item_id)
            .map_or(f64::MAX, sequence_of);
        let gone: Vec<String> = items
            .iter()
            .filter(|item| sequence_of(item) >= from)
            .map(|item| id_of(item).to_owned())
            .collect();
        let item_id = asked.item_id.clone();
        let sent = self.workspace.press_for(Press::<calls::UndoTurn>::new(
            move |command_id| UndoTurnPayload {
                command_id: command_id.to_owned(),
                item_id,
                ..UndoTurnPayload::default()
            },
            move |_| {
                gone.into_iter()
                    .map(|id| Edit::new(ObjectKind::Item, id, |_| None))
                    .collect()
            },
        ));
        let undo = self.clone();
        self.now.scope().detach(async move {
            match sent.await {
                Ok(result) => undo.back(result),
                Err(failed) => undo.refuse(refused_of(&failed)),
            }
        });
    }

    fn back(&self, result: UndoTurnResult) {
        self.drafts
            .set_text(&self.draft, |current| with_queued(current, &result.prompt));
        let mut said = Said::default();
        for message in result.messages {
            said.pictures.extend(message.pictures);
            said.files.extend(message.files);
        }
        self.images.restore(&said);
        self.now.update(|now| {
            now.asked = None;
            now.restored = true;
        });
        // Its head is rewritten too: read again, whatever the feed says.
        let reads = self.workspace.reads();
        reads.invalidate(
            &althar_client::reads::keys::thread(&self.thread_id).key,
            althar_client::reads::Again::Shown,
            althar_contract::Lane::Immediate,
        );
    }

    fn refuse(&self, refused: Refused) {
        self.now.update(|now| {
            if let Some(asked) = &mut now.asked {
                asked.busy = false;
                asked.refused = Some(refused);
            }
        });
    }
}

/// A refusal, by its code; from a workspace before codes, by the why it sent and the files in its detail.
fn refused_of(failed: &Failed) -> Refused {
    let error = failed.error();
    let refusal = refusal_of(error).filter(|refusal| refusal.name == "UndoRefused");
    let files = match &error.code {
        Some(ErrorCode::UndoRefused(code)) => code.files.clone(),
        _ => error
            .detail
            .as_deref()
            .filter(|_| refusal.is_some())
            .and_then(|detail| serde_json::from_str(detail).ok())
            .unwrap_or_default(),
    };
    let why = refusal.and_then(|refusal| refusal.why);
    Refused {
        message: failed.words(),
        files,
        why: match why.as_deref() {
            Some("edited" | "edited_between") => Some(RefusedFor::Edited),
            Some("staged") => Some(RefusedFor::Staged),
            _ => None,
        },
    }
}
