//! An automation's card in the coordinator's thread, drawn (`AutomationInThread.tsx`): the whole card while it is
//! proposed or changed, a small ask to resume it or run it now, and a line once it is on, paused or deleted.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::{
    AgentModels, AgentStatus, AutomationDefinition, AutomationState, HeardAutomationCard,
    HeardAutomationCardAskWhat,
};
use althar_kit::css::el;
use althar_kit::primitives::Problem;
use althar_kit_coordinator::{
    AutomationAsk, AutomationAskKind, AutomationAskProps, AutomationNote, AutomationNoteProps,
    AutomationNoteState, AutomationStage,
};
use althar_kit_thread::part::Held;
use gpui_kit::{App, SharedString, Window};
use jiff::ZonedDateTime;

use super::card_of::{CardOf, Offers};
use super::schedule::{When, heard};
use super::thread::{AutomationInThread, Stage};
use super::view::STYLES;
use super::words::next_said;
use crate::model::Scope;
use crate::shared::models::browser::Browsing;
use crate::state::Saved;

/// Opens an automation's own page.
pub type OnOpen = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the cards are drawn with, beside each one's own.
pub struct CardsWith {
    pub project: String,
    pub known: Vec<AgentModels>,
    /// The agents their pickers offer.
    pub agents: Vec<AgentStatus>,
    pub saved: Saved,
    pub browsing: Browsing,
    pub on_open: OnOpen,
}

/// The automations' cards of one thread, each keeping what was pressed on it.
pub struct AutomationCards {
    workspace: Rc<Workspace>,
    project_id: String,
    cards: RefCell<HashMap<String, Rc<AutomationInThread>>>,
    scope: Scope,
}

impl AutomationCards {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> AutomationCards {
        AutomationCards {
            workspace,
            project_id: project_id.to_owned(),
            cards: RefCell::default(),
            scope: scope.clone(),
        }
    }

    /// The card of an item, as its thread has it now.
    pub fn card(&self, item_id: &str, card: &HeardAutomationCard) -> Rc<AutomationInThread> {
        if let Some(kept) = self.cards.borrow().get(item_id) {
            kept.set_card(card);
            return kept.clone();
        }
        let made = AutomationInThread::new(
            self.workspace.clone(),
            &self.project_id,
            item_id,
            card.clone(),
            &self.scope,
        );
        (self.cards.borrow_mut()).insert(item_id.to_owned(), made.clone());
        made
    }
}

/// A press on the card.
fn press(
    one: &Rc<AutomationInThread>,
    does: fn(&AutomationInThread),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let one = one.clone();
    move |_, _| does(&one)
}

/// The card as it stands, with what couldn't be done under it.
pub fn automation(item_id: &str, one: &Rc<AutomationInThread>, with: &CardsWith) -> Vec<Held> {
    let card = one.card();
    let id = SharedString::from(format!("automation-{item_id}"));
    let opens = {
        let (on, automation) = (with.on_open.clone(), card.automation_id.clone());
        move |window: &mut Window, cx: &mut App| on(&automation, window, cx)
    };
    let now = ZonedDateTime::now();
    let drawn = match one.stage() {
        Stage::Asks => Held::any(
            AutomationAsk::new(
                id,
                AutomationAskProps {
                    name: card.definition.name.clone().into(),
                    project: with.project.clone().into(),
                    ask: match card.ask.as_ref().map(|ask| &ask.what) {
                        Some(HeardAutomationCardAskWhat::Resume) => AutomationAskKind::Resume,
                        _ => AutomationAskKind::Run,
                    },
                    schedule: When::from(&card.definition.schedule).words().into(),
                    done: card.ask.as_ref().is_some_and(|ask| ask.done),
                    changed: card.changed == Some(true),
                    busy: one.busy(),
                },
            )
            .on_open(opens)
            .on_answer(press(one, AutomationInThread::answer)),
        ),
        Stage::Line => {
            let deleted = card.state == AutomationState::Deleted;
            let note = AutomationNote::new(
                id,
                AutomationNoteProps {
                    name: card.definition.name.clone().into(),
                    state: match card.state {
                        AutomationState::Deleted => AutomationNoteState::Deleted,
                        AutomationState::Paused => AutomationNoteState::Paused,
                        _ => AutomationNoteState::On,
                    },
                    next: (card.next_at.as_deref())
                        .filter(|_| !deleted)
                        .map(|at| next_said(at, &now).into()),
                },
            );
            Held::any(if deleted {
                note
            } else {
                note.on_open(opens)
                    .on_turn_off(press(one, AutomationInThread::turn_off))
                    .on_turn_on(press(one, AutomationInThread::turn_on))
            })
        }
        stage @ (Stage::Changed | Stage::Proposed) => {
            let changed = stage == Stage::Changed;
            let proposed = card.state == AutomationState::Proposed;
            let changes = one.clone();
            let drawn = CardOf {
                id,
                definition: &card.definition,
                // What the person approved, where the coordinator changed it more than once since.
                was: card.approved.as_ref().or(card.was.as_ref()),
                project: &with.project,
                next_at: card.next_at.as_deref(),
                from_schedule: !changed,
                offers: Offers {
                    known: &with.known,
                    agents: &with.agents,
                    saved: &with.saved,
                    browsing: &with.browsing,
                },
                stage: if changed {
                    AutomationStage::Changed
                } else {
                    AutomationStage::Proposed
                },
                holds: changed && !proposed,
                writing: false,
                prompt_missing: false,
                prompt_unsent: None,
                busy: one.busy(),
                on_change: (!changed).then(|| {
                    Rc::new(move |definition: AutomationDefinition| {
                        if let Some(definition) = heard(&definition) {
                            changes.change(definition);
                        }
                    }) as _
                }),
                edits_prompt: false,
                when_asked: false,
                on_unfinished: None,
                left: one.left.clone(),
            }
            .draw();
            let drawn = if proposed {
                drawn.on_turn_on(press(one, AutomationInThread::turn_on))
            } else {
                drawn
            };
            Held::any(if changed {
                drawn
                    .on_undo(press(one, AutomationInThread::undo))
                    .on_open(opens)
            } else {
                drawn.on_try_once(press(one, AutomationInThread::try_once))
            })
        }
    };
    let failed = one.error().map(|error| {
        Held::El(el(&STYLES, "cardFailure").element(Problem::new(
            SharedString::from(format!("automation-{item_id}-failed")),
            error,
        )))
    });
    [Some(drawn), failed].into_iter().flatten().collect()
}
