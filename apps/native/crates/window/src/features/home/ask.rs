//! The home's place to ask (`useAsk`): where it goes, and, for a chat on no project, who answers. Where it goes is the
//! place last asked from, or else no project, a chat on this computer, where the home has one, and else the first
//! project. Asked of a project, the words go to its coordinator, as its own composer would send them, and the person
//! is taken to its conversation, where they show at once; asked of no project, a chat starts (`chats`). An idea pressed
//! goes in the composer, a sentence of its own, the caret after it; the ideas follow the place.

use althar_contract::{AgentStatus, PlanStep, PlanStepKey};

use super::asked::{Asked, asked_before, keep_asked};
use super::ideas::{as_asked, in_a_project, on_this_computer};
use crate::model::{Scope, State};
use crate::shared::composer::drafts::{Drafts, draft_key};
use crate::shared::composer::open_coordinator::{Coordinators, Said};
use crate::shared::models::Choice;
use crate::state::Saved;

/// Where a chat on no project goes on this computer, and the computer's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPlace {
    pub project_id: String,
    pub computer: String,
}

/// What the place to ask is given, as the home reads it now.
pub struct Asking<'a> {
    /// The projects it can go to, by id, in the home's order.
    pub projects: &'a [String],
    /// Where a chat on no project goes, where this home has one: not on a home that isn't the person's own computer.
    pub chats: Option<&'a ChatPlace>,
    /// The agents that can answer a chat on no project.
    pub agents: &'a [AgentStatus],
}

/// The person's own picks: the place, none picked yet apart from no project picked.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Picks {
    picked: Option<Option<String>>,
    chosen: Option<Choice>,
}

/// What became of words sent from the home.
#[derive(Clone, Debug, PartialEq)]
pub enum Sent {
    /// They can't go: nothing written, nowhere to ask, or no agent to answer. They stay.
    Stays,
    /// A chat on no project starts with them, on its lead (`chats`).
    Chat { words: String, lead: PlanStep },
    /// They went to a project's coordinator: the person is taken to its conversation.
    Talk { project_id: String },
}

pub struct AskModel {
    saved: Saved,
    drafts: Drafts,
    coordinators: Coordinators,
    scope: Scope,
    picks: State<Picks>,
}

impl AskModel {
    pub fn new(
        saved: &Saved,
        drafts: &Drafts,
        coordinators: &Coordinators,
        scope: &Scope,
    ) -> AskModel {
        let before = asked_before(saved);
        AskModel {
            saved: saved.clone(),
            drafts: drafts.clone(),
            coordinators: coordinators.clone(),
            scope: scope.clone(),
            picks: State::new(
                Picks {
                    picked: before.as_ref().map(|before| before.place.clone()),
                    chosen: before.and_then(|before| before.lead),
                },
                scope,
            ),
        }
    }

    /// Where it goes: a project, or none for a chat on no project.
    pub fn place(&self, asking: &Asking<'_>) -> Option<String> {
        // The home's own pick, where theirs is gone: a chat on this computer where it has one, else the first project.
        let fallback = match asking.chats {
            Some(_) => None,
            None => asking.projects.first().cloned(),
        };
        match self.picks.read(|picks| picks.picked.clone()) {
            None => fallback,
            Some(None) => asking.chats.map_or(fallback, |_| None),
            Some(Some(picked)) if asking.projects.contains(&picked) => Some(picked),
            Some(Some(_)) => fallback,
        }
    }

    /// Nowhere to ask: no chat on this computer, and no project.
    pub fn nowhere(&self, asking: &Asking<'_>) -> bool {
        self.place(asking).is_none() && asking.chats.is_none()
    }

    /// Who answers a chat on no project, as its picker shows it; none where no agent can.
    pub fn lead(&self, asking: &Asking<'_>) -> Option<Choice> {
        self.picks
            .read(|picks| picks.chosen.clone())
            .filter(|chosen| {
                asking
                    .agents
                    .iter()
                    .any(|agent| agent.id == chosen.agent_id)
            })
            .or_else(|| {
                asking
                    .agents
                    .first()
                    .map(|first| Choice::new(&first.id, None, None))
            })
    }

    /// The ideas over the composer, which follow the place.
    pub fn ideas(&self, asking: &Asking<'_>) -> Vec<String> {
        match self.place(asking) {
            None => on_this_computer(),
            Some(_) => in_a_project()
                .iter()
                .map(|idea| (*idea).to_owned())
                .collect(),
        }
    }

    /// The place picked: a project, or none for no project.
    pub fn pick(&self, place: Option<String>) {
        self.picks.update(|picks| picks.picked = Some(place));
    }

    pub fn choose(&self, choice: Option<Choice>) {
        self.picks.update(|picks| picks.chosen = choice);
    }

    /// The words, where the place picked takes them: they stay where they can't go.
    pub fn send(&self, body: &str, asking: &Asking<'_>) -> Sent {
        let words = body.trim();
        if words.is_empty() || self.nowhere(asking) {
            return Sent::Stays;
        }
        let chosen = self.picks.read(|picks| picks.chosen.clone());
        let Some(place) = self.place(asking) else {
            let Some(lead) = self.lead(asking) else {
                return Sent::Stays;
            };
            keep_asked(
                &self.saved,
                &Asked {
                    place: None,
                    lead: chosen,
                },
            );
            return Sent::Chat {
                words: words.to_owned(),
                lead: PlanStep {
                    key: PlanStepKey::Implement,
                    agent_id: lead.agent_id,
                    model: lead.model,
                    effort: Some(lead.effort),
                    skipped: false,
                    extra: Default::default(),
                },
            };
        };
        keep_asked(
            &self.saved,
            &Asked {
                place: Some(place.clone()),
                lead: chosen,
            },
        );
        self.drafts.sent(draft_key::HOME);
        // Given back unsaid, the project left before its view took them, they wait in the home's composer again;
        // refused, in the project's.
        let said = self.coordinators.say_to_coordinator(&place, words);
        let (drafts, words) = (self.drafts.clone(), words.to_owned());
        self.scope.detach(async move {
            if said.await == Said::Unclaimed {
                drafts.set_text(draft_key::HOME, |now| {
                    if now.trim().is_empty() {
                        words
                    } else {
                        now.to_owned()
                    }
                });
            }
        });
        Sent::Talk { project_id: place }
    }

    /// An idea pressed: in the composer, a sentence of its own, to go on with.
    pub fn take(&self, idea: &str) {
        let asked = as_asked(idea);
        self.drafts.set_text(draft_key::HOME, |_| asked);
        self.drafts.focus_draft(draft_key::HOME, None);
    }
}
