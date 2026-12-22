//! An agent's sign-in that ends within its last days (`features/usage/SignInEnding.tsx`, DEV-196), in the window's bar:
//! raised by the runtime with plan usage, once at each stage of a sign-in's end. Whose it is and which shows; putting it
//! aside is the plan's model's ([`super::model::PlanModel::put_aside`]).

use std::collections::BTreeSet;

use althar_contract::{PlanUsage, SignInEnding, SignInEndingStage};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::words::clock;

/// Whose sign-in, as the glossary names an account: the agent, then the account where it has several, Claude Code (work).
pub fn whose_of(ending: &SignInEnding) -> String {
    if ending.several {
        words()
            .app
            .settings
            .sign_in_ending
            .whose(&ending.agent_name, &ending.account_name)
    } else {
        ending.agent_name.clone()
    }
}

/// When it ends, as a clock says it; none once it has.
pub fn when_of(ending: &SignInEnding, now: Timestamp) -> Option<String> {
    (ending.stage != SignInEndingStage::Ended).then(|| clock(&ending.ends_at, now))
}

/// A warning as put aside here: by its sign-in and its stage, so the next stage the runtime raises shows again.
pub type Aside = (String, String, String);

pub fn aside_key(ending: &SignInEnding) -> Aside {
    (
        ending.account_id.clone(),
        ending.ends_at.clone(),
        ending.stage.as_str().to_owned(),
    )
}

/// The warning the window shows: the soonest the runtime raised that wasn't put aside here meanwhile; none while every
/// sign-in is far from its end.
pub fn shown_of<'a>(
    usage: Option<&'a PlanUsage>,
    aside: &BTreeSet<Aside>,
) -> Option<&'a SignInEnding> {
    usage?
        .endings
        .as_ref()?
        .iter()
        .find(|ending| !aside.contains(&aside_key(ending)))
}
