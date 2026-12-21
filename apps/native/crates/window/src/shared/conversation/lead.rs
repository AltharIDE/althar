//! Who leads a conversation, as its composer's picker says it, and its header too (the renderer's
//! `shared/conversation/useLead.ts`). Picking changes nothing that runs: with no lead on the thread, the agent picked
//! starts with what the person says next; the lead's own agent's model or effort is set for its next turn, shown from the
//! press until the runtime has it; another agent's waits to take over with what the person says next. From the moment
//! that is sent until the runtime has the switch, the picker keeps saying the agent taking over, rather than going back to
//! the one going out; what is said meanwhile is no second switch, and what is picked on that agent meanwhile is moved to as
//! the switch lands, the last of it. A pick holds only while the thread stands as it was made for: one made with no lead
//! on it is spent once a lead is, and one of another agent to take over once the lead stops.
//!
//! The renderer's hook is given the session each render; here each read is given the session as the thread stands
//! ([`Lead::see`] is what a render did before it read).

use std::rc::Rc;

use althar_contract::SessionSummary;
use futures_lite::future::BoxedLocal;

use crate::model::{Scope, State};
use crate::shared::models::{Choice, running_on, upcoming_on};

/// Puts the lead on another model, effort or agent (the conversation's `choose`): whether it was taken.
pub type Choose = Rc<dyn Fn(Choice) -> BoxedLocal<bool>>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Picks {
    picked: Option<Choice>,
    moving: Option<Choice>,
    handover: Option<Choice>,
    /// The agent picked to take over, from the moment what the person said to it is sent until the runtime has the switch.
    switching: Option<Choice>,
    /// What was picked on that agent meanwhile, the last of it: moved to as the switch lands.
    meanwhile: Option<Choice>,
}

/// Who leads a conversation. Clones are the same.
#[derive(Clone)]
pub struct Lead {
    picks: State<Picks>,
    choose: Choose,
}

/// What was said, on its way: to the agent picked to take over, or to the lead, and what then becomes of the pick.
pub struct Saying {
    /// The agent it hands the thread to; none where it goes to the lead, or starts one.
    pub to: Option<Choice>,
    lead: Lead,
}

impl Saying {
    /// Althar has it: what was picked on the agent taking over since is moved to as the switch lands, not lost with it.
    pub fn kept(&self) {
        if self.to.is_none() {
            return;
        }
        let later = self.lead.picks.update(|picks| {
            picks.switching = None;
            picks.meanwhile.take()
        });
        if let Some(later) = later {
            self.lead.move_to(later);
        }
    }

    /// Althar didn't take it: the switch didn't go, and what was picked on the agent since is the pick given back.
    pub fn back(&self) {
        let Some(to) = &self.to else { return };
        self.lead.picks.update(|picks| {
            picks.handover = Some(picks.meanwhile.take().unwrap_or_else(|| to.clone()));
            picks.switching = None;
        });
    }
}

fn held(session: Option<&SessionSummary>) -> bool {
    session.is_some_and(|session| session.held)
}

impl Lead {
    pub fn new(scope: &Scope, choose: Choose) -> Lead {
        Lead {
            picks: State::new(Picks::default(), scope),
            choose,
        }
    }

    /// The thread as it stands now: a pick made with no lead is spent once a lead is on, and an agent picked to take over
    /// once the lead stops.
    pub fn see(&self, session: Option<&SessionSummary>) {
        let on = held(session);
        self.picks.update_if(|picks| {
            (on && picks.picked.take().is_some()) | (!on && picks.handover.take().is_some())
        });
    }

    /// The session taking the thread over after the one going out let it go, as it will lead.
    pub fn taking(&self, session: Option<&SessionSummary>) -> Option<Choice> {
        let session = session?;
        if session.held || session.handover != Some(true) {
            return None;
        }
        upcoming_on(session)
    }

    /// Another agent picked to take over with what the person says next, while a lead is on the thread.
    pub fn waiting(&self, session: Option<&SessionSummary>) -> Option<Choice> {
        self.see(session);
        let session = session.filter(|session| session.held)?;
        self.picks
            .read(|picks| picks.handover.clone())
            .filter(|handover| handover.agent_id != session.agent_id)
    }

    /// Picked with no lead on the thread: the one what the person says next starts.
    pub fn picked(&self, session: Option<&SessionSummary>) -> Option<Choice> {
        self.see(session);
        self.picks.read(|picks| picks.picked.clone())
    }

    /// A model or effort of the lead's own agent, picked and not yet taken by the runtime.
    pub fn moving(&self) -> Option<Choice> {
        self.picks.read(|picks| picks.moving.clone())
    }

    /// What the picker shows while a lead is on the thread, or another session takes it over after the one going out let
    /// it go: who leads, or will. None with neither, where it shows the screen's own pick of who starts.
    pub fn leading(&self, session: Option<&SessionSummary>) -> Option<Choice> {
        let waiting = self.waiting(session);
        let (moving, switching) = self
            .picks
            .read(|picks| (picks.moving.clone(), picks.switching.clone()));
        match session.filter(|session| session.held) {
            None => {
                let taking = self.taking(session)?;
                Some(
                    moving
                        .map(|moving| moving.on_agent(&taking.agent_id))
                        .unwrap_or(taking),
                )
            }
            // Its lead changed from its next turn, by the picker, the team dialog or a tool: the picker shows who leads it
            // then.
            Some(session) => Some(
                waiting
                    .or(switching)
                    .or_else(|| moving.map(|moving| moving.on_agent(&session.agent_id)))
                    .or_else(|| upcoming_on(session))
                    .unwrap_or_else(|| running_on(session)),
            ),
        }
    }

    fn move_to(&self, next: Choice) {
        // The last pick stands: one made on the agent before the switch landed is not moved to after this.
        self.picks.update(|picks| {
            picks.meanwhile = None;
            picks.handover = None;
            picks.moving = Some(next.clone());
        });
        // Taken or not, the thread says what the lead is on from here: the choice shown until then goes. Only the last
        // pick's end takes it away: one made after is still on its way.
        let going = (self.choose)(next.clone());
        let picks = self.picks.downgrade();
        self.picks.scope().detach(async move {
            going.await;
            if let Some(picks) = picks.upgrade() {
                picks.update_if(|picks| {
                    let ended = picks.moving.as_ref() == Some(&next);
                    if ended {
                        picks.moving = None;
                    }
                    ended
                });
            }
        });
    }

    /// The picker's pick.
    pub fn choose(&self, session: Option<&SessionSummary>, next: Choice) {
        self.see(session);
        // Another session taking over after the one going out let go is the lead as far as the runtime goes: a pick is
        // moved to there too.
        if self.taking(session).is_some() {
            self.picks.update(|picks| picks.switching = None);
            return self.move_to(next);
        }
        // The switch to the agent is still on its way: a pick of its own waits for it, and is moved to as it lands.
        let switching = self.picks.read(|picks| picks.switching.clone());
        if switching.is_some_and(|switching| switching.agent_id == next.agent_id) {
            return self.picks.update(|picks| {
                picks.meanwhile = Some(next.clone());
                picks.switching = Some(next);
            });
        }
        match session.filter(|session| session.held) {
            None => self.picks.update(|picks| picks.picked = Some(next)),
            Some(session) if next.agent_id != session.agent_id => {
                self.picks.update(|picks| picks.handover = Some(next))
            }
            Some(_) => self.move_to(next),
        }
    }

    /// No other agent takes over: the lead stays as it is.
    pub fn keep(&self) {
        self.picks.update(|picks| picks.handover = None);
    }

    /// Another agent to take over again, as what it was to go with comes back, where none was picked since.
    pub fn give_back(&self, choice: Choice) {
        self.picks.update(|picks| {
            picks.handover.get_or_insert(choice);
        });
    }

    /// What the person says goes now: to the agent picked to take over, where one is, whose switch is on its way from
    /// here.
    pub fn say(&self, session: Option<&SessionSummary>) -> Saying {
        let to = self.waiting(session);
        if let Some(to) = &to {
            self.picks.update(|picks| {
                picks.handover = None;
                picks.switching = Some(to.clone());
                picks.meanwhile = None;
            });
        }
        Saying {
            to,
            lead: self.clone(),
        }
    }
}
