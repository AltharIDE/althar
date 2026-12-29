//! Work routed away from an agent that can't take it, because the person turned it off or it has no account left
//! (packages/runtime/src/agents/accounts/offRoute.ts): what its thread says of where it went, or, where nothing could take
//! it, of why it doesn't start, which is never to sign in to it.

use althar_rt_store::ActError;

use super::words::{Onto, route_words};
use super::{CalledAs, Limits, Routed, Routing};

/// The way on, said after why a start on an agent turned off didn't happen.
pub const OFF_WAITS: &str = "Try again once another agent has room, or hand it to one.";

/// What a thread says of a route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoutedWords {
    /// Nothing.
    Nothing,
    /// Where it went.
    Went(String),
    /// Why it can't start.
    Refused(String),
}

/// Where a session started afresh goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FreshRoute {
    /// To this agent, account and model, and what the thread says.
    To {
        /// The agent.
        agent_id: String,
        /// Its account.
        account_id: String,
        /// Its model; none for its own default.
        model: Option<String>,
        /// What the thread says.
        said: Option<String>,
    },
    /// Nowhere, and why.
    Refused(String),
}

impl Limits {
    /// What a thread says of a route away from the agent `from` names.
    pub async fn routed_words(
        &self,
        from: &CalledAs,
        way: &Routed,
    ) -> Result<RoutedWords, ActError> {
        Ok(match way {
            Routed::Off(why) => {
                let words = route_words(from.who(), None, Some(*why));
                RoutedWords::Refused(format!("{words} {OFF_WAITS}"))
            }
            Routed::Elsewhere(to, off) => {
                let named = self.named(&to.agent_id, to.model.as_deref(), None).await?;
                let onto = Onto {
                    who: named.who(),
                    other_model: to.other_model,
                };
                RoutedWords::Went(route_words(from.who(), Some(onto), *off))
            }
            Routed::Here | Routed::Nowhere => RoutedWords::Nothing,
        })
    }

    /// Where a session started afresh (a lost one handed over) goes: nowhere new where its agent is on; where the person
    /// turned it off, where its work goes now, with what the thread says; refused, saying why, where nothing can take it.
    pub async fn fresh_route(&self, routing: Routing<'_>) -> Result<Option<FreshRoute>, ActError> {
        if !self.agent_off(routing.agent_id).await? {
            return Ok(None);
        }
        let way = self.route(routing).await?;
        let from = self.named(routing.agent_id, routing.model, None).await?;
        let words = self.routed_words(&from, &way).await?;
        Ok(Some(match (way, words) {
            (Routed::Elsewhere(to, _), words) => FreshRoute::To {
                agent_id: to.agent_id,
                account_id: to.account_id,
                model: to.model,
                said: match words {
                    RoutedWords::Went(said) => Some(said),
                    RoutedWords::Nothing | RoutedWords::Refused(_) => None,
                },
            },
            (_, RoutedWords::Refused(why)) => FreshRoute::Refused(why),
            _ => FreshRoute::Refused(OFF_WAITS.to_owned()),
        }))
    }
}
