//! An automation's card in the coordinator's thread, as the runtime keeps it current (`AutomationInThread.tsx`).
//! Proposed, the whole card: change it there, try it once, or turn it on; nothing runs until then. Turned on, or paused,
//! it folds to a line, with the way to it in Automations. Changed by the coordinator, what it was shows struck through,
//! with Undo: a change that widens what it does waits to be turned on again (the runtime puts it back to proposed); any
//! other holds from its next run. Asked to resume it or run it now, one button, and once done, a line. Deleted, a line
//! saying so.
//!
//! What the person pressed shows from the press, as its page shows it (turned on or off, its change undone, its ask
//! done), held until the card comes back changed after the answer; what can't be foreseen, a run tried once, stays
//! pressed until then. What couldn't be done is said under it, and the card goes back to what it was.

use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    AutomationState, ChangeAutomationPayload, HeardAutomationCard, HeardAutomationCardAskWhat,
    HeardAutomationDefinition, Lane, PauseAutomationPayload, RunAutomationNowPayload,
    TurnOnAutomationPayload, UndoAutomationChangePayload, calls,
};
use althar_words::words;
use futures_lite::future::BoxedLocal;

use super::changing::{Changing, define};
use super::schedule::{Left, known_definition};
use crate::model::{Scope, State};

/// What a press made of the card, from the press: held through any card that comes back before its answer, and gone with
/// the first after it, which says it from then.
struct Shown {
    card: HeardAutomationCard,
    press: u64,
    /// It is answered, and the card hasn't come back since.
    answered: bool,
}

struct Inner {
    card: HeardAutomationCard,
    shown: Option<Shown>,
    /// Pressed, until the card comes back changed.
    busy: bool,
    error: Option<String>,
    presses: u64,
}

/// What a card in the thread is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Asked to resume it, or to run it now.
    Asks,
    /// Changed by the coordinator: what it was struck through, with Undo.
    Changed,
    /// The whole card, off until it is turned on.
    Proposed,
    /// A line: on, paused or deleted.
    Line,
}

/// An automation's card in the coordinator's thread.
pub struct AutomationInThread {
    workspace: Rc<Workspace>,
    project_id: String,
    /// The card's item: what turning it on, running it and undoing it name, where it asks.
    item_id: String,
    inner: State<Inner>,
    changing: Changing,
    /// What each start of its card was left on.
    pub left: Left,
}

type Show = Box<dyn FnOnce(&mut HeardAutomationCard)>;

impl AutomationInThread {
    pub fn new(
        workspace: Rc<Workspace>,
        project_id: &str,
        item_id: &str,
        card: HeardAutomationCard,
        scope: &Scope,
    ) -> Rc<AutomationInThread> {
        Rc::new(AutomationInThread {
            workspace,
            project_id: project_id.to_owned(),
            item_id: item_id.to_owned(),
            changing: Changing::default(),
            left: Left::default(),
            inner: State::new(
                Inner {
                    card,
                    shown: None,
                    busy: false,
                    error: None,
                    presses: 0,
                },
                scope,
            ),
        })
    }

    /// The card as its thread has it now. Changed, it is no longer waited on, and says what an answered press made of
    /// it.
    pub fn set_card(&self, card: &HeardAutomationCard) {
        self.inner.update_if(|inner| {
            if inner.card == *card {
                return false;
            }
            inner.card = card.clone();
            inner.busy = false;
            if inner.shown.as_ref().is_some_and(|shown| shown.answered) {
                inner.shown = None;
            }
            true
        });
    }

    /// The card as it shows.
    pub fn card(&self) -> HeardAutomationCard {
        let inner = self.inner.get();
        inner
            .shown
            .as_ref()
            .map_or(&inner.card, |shown| &shown.card)
            .clone()
    }

    pub fn stage(&self) -> Stage {
        let card = self.card();
        if card.ask.is_some() {
            Stage::Asks
        } else if card.state == AutomationState::Deleted {
            Stage::Line
        } else if card.was.is_some() {
            Stage::Changed
        } else if card.state == AutomationState::Proposed {
            Stage::Proposed
        } else {
            Stage::Line
        }
    }

    pub fn busy(&self) -> bool {
        self.inner.get().busy
    }

    /// What couldn't be done, in words.
    pub fn error(&self) -> Option<String> {
        self.inner.get().error.clone()
    }

    fn automation_id(&self) -> String {
        self.inner.get().card.automation_id.clone()
    }

    /// Each press sends the definition the card shows: one the coordinator changed since is refused, and the card read
    /// again.
    fn revision(&self) -> Option<i64> {
        self.card().revision
    }

    /// Sends a press, showing what it makes of the card; one that shows nothing keeps the card pressed.
    fn act(&self, sent: BoxedLocal<Result<(), Failed>>, show: Option<Show>) {
        let now = self.card();
        let press = self.inner.update(|inner| {
            inner.error = None;
            inner.presses += 1;
            let press = inner.presses;
            match show {
                Some(show) => {
                    let mut card = now;
                    show(&mut card);
                    inner.shown = Some(Shown {
                        card,
                        press,
                        answered: false,
                    });
                }
                None => inner.busy = true,
            }
            press
        });
        let (inner, reads) = (self.inner.clone(), self.workspace.reads().clone());
        let list = keys::automations(&self.project_id).key;
        let one = keys::automation(&self.automation_id()).key;
        self.inner.scope().detach(async move {
            let answer = sent.await;
            // The room and its page say it too; the thread's card reads itself again as the feed says.
            reads.read_over(&list, Lane::Immediate);
            reads.read_over(&one, Lane::Immediate);
            inner.update(|inner| {
                let mine = inner.shown.as_mut().filter(|shown| shown.press == press);
                match answer {
                    Ok(()) => {
                        if let Some(shown) = mine {
                            shown.answered = true;
                        }
                    }
                    Err(failure) => {
                        if mine.is_some() {
                            inner.shown = None;
                        }
                        inner.busy = false;
                        let said = &words().app.projects.automation_in_thread;
                        inner.error = Some(said.failed(&failure.words()));
                    }
                }
            });
        });
    }

    fn turning_on(&self) -> BoxedLocal<Result<(), Failed>> {
        let payload = TurnOnAutomationPayload {
            automation_id: self.automation_id(),
            command_id: command_id(),
            item_id: Some(self.item_id.clone()),
            revision: self.revision(),
            ..Default::default()
        };
        let (changed, workspace) = (self.changing.over(), self.workspace.clone());
        Box::pin(async move {
            changed.await?;
            let sent = workspace.calls().call::<calls::TurnOnAutomation>(payload);
            sent.await
        })
    }

    fn running_now(&self) -> BoxedLocal<Result<(), Failed>> {
        let payload = RunAutomationNowPayload {
            automation_id: self.automation_id(),
            command_id: command_id(),
            item_id: Some(self.item_id.clone()),
            revision: self.revision(),
            ..Default::default()
        };
        let (changed, workspace) = (self.changing.over(), self.workspace.clone());
        Box::pin(async move {
            changed.await?;
            let sent = workspace.calls().call::<calls::RunAutomationNow>(payload);
            sent.await
        })
    }

    pub fn turn_on(&self) {
        self.act(
            self.turning_on(),
            Some(Box::new(|card| card.state = AutomationState::On)),
        );
    }

    pub fn turn_off(&self) {
        let sent = self
            .workspace
            .calls()
            .call::<calls::PauseAutomation>(PauseAutomationPayload {
                automation_id: self.automation_id(),
                command_id: command_id(),
                ..Default::default()
            });
        self.act(
            sent,
            Some(Box::new(|card| {
                card.state = AutomationState::Paused;
                card.next_at = None;
            })),
        );
    }

    /// Runs it once, off as it is: pressed until the card comes back.
    pub fn try_once(&self) {
        self.act(self.running_now(), None);
    }

    /// Does what the card asks: resumes it, or runs it now.
    pub fn answer(&self) {
        let Some(ask) = self.card().ask else {
            return;
        };
        let sent = match ask.what {
            HeardAutomationCardAskWhat::Resume => self.turning_on(),
            _ => self.running_now(),
        };
        self.act(
            sent,
            Some(Box::new(|card| {
                if let Some(ask) = &mut card.ask {
                    ask.done = true;
                }
            })),
        );
    }

    /// Puts it back to what it was before the coordinator changed it.
    pub fn undo(&self) {
        let sent = self.workspace.calls().call::<calls::UndoAutomationChange>(
            UndoAutomationChangePayload {
                command_id: command_id(),
                item_id: self.item_id.clone(),
                ..Default::default()
            },
        );
        self.act(
            sent,
            Some(Box::new(|card| {
                if let Some(was) = card.was.take() {
                    define(&mut card.definition, &mut card.revision, was);
                }
            })),
        );
    }

    /// Changes the whole of what it is; nothing, on a schedule this window doesn't know.
    pub fn change(&self, definition: HeardAutomationDefinition) {
        let Some(known) = known_definition(&definition) else {
            return;
        };
        let sent =
            self.workspace
                .calls()
                .call::<calls::ChangeAutomation>(ChangeAutomationPayload {
                    automation_id: self.automation_id(),
                    command_id: command_id(),
                    definition: known,
                    extra: Default::default(),
                });
        // What runs it waits for it.
        let change = self.changing.sends();
        self.act(
            Box::pin(async move {
                let answer = sent.await;
                change.over(&answer);
                answer
            }),
            Some(Box::new(move |card| {
                define(&mut card.definition, &mut card.revision, definition);
            })),
        );
    }
}
