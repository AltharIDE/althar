//! Reach this computer from anywhere, where the window offers it (the renderer's `shared/relay/RelayPlaces.tsx`): its
//! setting on Settings › Your account, the band at the head of Computers, and the line at the foot of Pair a phone and Add
//! a worker. Each signs in in place, its code under it as Your account draws one, and turns the relay on there and then.
//! Only in this computer's own window: another workspace's relay isn't this computer's sign-in to turn on, and a workspace
//! that runs none offers none. And only while the person's Althar account is on: off, nothing of the relay or its sign-in
//! is drawn, or read from the runtime.

use std::cell::OnceCell;
use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{RelayReach, RelayReachState, RelayStoppedWhy};
use althar_kit::css::El;
use althar_kit::primitives::{Problem, ProblemSize};
use althar_kit_setup::relay::{
    RelayBand, RelayBandProps, RelayCard, RelayCardProps, RelayFar, RelayHere, RelayMissed,
    RelayOffer, RelayOfferProps, RelayStage,
};
use althar_words::words;
use gpui_kit::{AnyElement, IntoElement as _, SharedString};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::model::{RelayModel, missed_when};
use crate::host::Hosted;
use crate::model::Scope;
use crate::shared::account::cloud_sign_in::CloudSignIn;
use crate::shared::account::view::sign_in_code;
use crate::shared::words::device;

/// How the workspace's relay stands, as the kit's relay parts show it.
pub fn stage_of(reach: &RelayReach) -> RelayStage {
    let problem = || reach.problem.clone().map(SharedString::from);
    match reach.state {
        RelayReachState::On => RelayStage::On,
        RelayReachState::Connecting => RelayStage::Connecting { problem: problem() },
        RelayReachState::SignedOut => match reach.why {
            Some(RelayStoppedWhy::Removed) => RelayStage::Removed,
            Some(RelayStoppedWhy::Lapsed) => RelayStage::Lapsed,
            _ => RelayStage::Out,
        },
        RelayReachState::Copied => RelayStage::Copied,
        RelayReachState::Stopped => RelayStage::Stopped {
            problem: problem()
                .unwrap_or_else(|| words().app.connections.relay.refused.to_owned().into()),
        },
        // A state a newer workspace sends that this window doesn't know: off, with its switch.
        RelayReachState::Off | RelayReachState::Unknown(_) => RelayStage::Off,
    }
}

/// One of the places the window offers it.
pub struct RelayPlace {
    relay: Rc<RelayModel>,
    /// Made once accounts are on: it reads the account.
    sign_in: OnceCell<Rc<CloudSignIn>>,
    workspace: Rc<Workspace>,
    scope: Scope,
    host: Hosted,
}

impl RelayPlace {
    /// None in a window on another computer's workspace.
    pub fn new(workspace: &Rc<Workspace>, host: Hosted, scope: &Scope) -> Option<RelayPlace> {
        (workspace.id == HERE).then(|| RelayPlace {
            relay: RelayModel::new(workspace.clone(), scope),
            sign_in: OnceCell::new(),
            workspace: workspace.clone(),
            scope: scope.clone(),
            host,
        })
    }

    /// How it stands, read from here on while accounts are on.
    fn reach(&self) -> Option<RelayReach> {
        let on = self.host.accounts();
        self.relay.set_shown(on);
        self.relay.reach().filter(|_| on)
    }

    fn sign_in(&self) -> &Rc<CloudSignIn> {
        self.sign_in
            .get_or_init(|| CloudSignIn::new(self.workspace.clone(), &self.scope, true))
    }

    fn missed(reach: &RelayReach) -> Option<RelayMissed> {
        reach.missed.as_ref().map(|missed| RelayMissed {
            name: missed.name.clone().into(),
            when: missed_when(missed.at, Timestamp::now(), &TimeZone::system()).into(),
        })
    }

    fn refused(&self, id: &'static str) -> Option<AnyElement> {
        let said = self.relay.problem()?;
        let problem = Problem::new(id, said).size(ProblemSize::Small);
        Some(problem.into_any_element())
    }

    /// The sign-in's code while it waits.
    fn code(&self, id: &'static str) -> Option<El> {
        let again = self.sign_in().clone();
        sign_in_code(id, self.sign_in(), &self.host, move || again.sign_in())
    }

    /// Whether the workspace is reached from anywhere now.
    pub fn is_on(&self) -> bool {
        (self.reach()).is_some_and(|reach| stage_of(&reach) == RelayStage::On)
    }

    /// The setting, on the account's page, under who they are; `phone`, the first the workspace has paired.
    pub fn card(&self, phone: Option<String>) -> Vec<AnyElement> {
        let Some(reach) = self.reach() else {
            return Vec::new();
        };
        let (sets, renews) = (self.relay.clone(), self.relay.clone());
        let card = RelayCard::new(
            "relay-card",
            RelayCardProps {
                stage: stage_of(&reach),
                here: here(),
                phone: phone.map(Into::into),
                missed: RelayPlace::missed(&reach),
                lit: false,
            },
        )
        .on_change(move |on, _, _| sets.set(on))
        .on_new_key(move |_, _| renews.new_key());
        let mut drawn = vec![card.into_any_element()];
        drawn.extend(self.refused("relay-card-refused"));
        drawn
    }

    /// The band at the head of Computers: while it isn't on, the way to it, in place; on, slim.
    pub fn band(&self, phone: Option<String>) -> Vec<AnyElement> {
        let Some(reach) = self.reach() else {
            return Vec::new();
        };
        let (turns, signs_in, renews) = (
            self.relay.clone(),
            self.sign_in().clone(),
            self.relay.clone(),
        );
        let mut band = RelayBand::new(
            "relay-band",
            RelayBandProps {
                stage: stage_of(&reach),
                here: here(),
                phone: phone.map(Into::into),
                missed: RelayPlace::missed(&reach),
            },
        )
        .on_turn_on(move |_, _| turns.set(true))
        .on_sign_in(move |_, _| signs_in.sign_in())
        .on_new_key(move |_, _| renews.new_key());
        if let Some(code) = self.code("relay-band-code") {
            band = band.under(code);
        }
        let mut drawn = vec![band.into_any_element()];
        drawn.extend(self.refused("relay-band-refused"));
        drawn
    }

    /// The line at the foot of Pair a phone, or of Add a worker: where the relay isn't on, the way to it, in place.
    pub fn offer(&self, at: RelayFar) -> Option<RelayOffer> {
        let stage = stage_of(&self.reach()?);
        let (turns, signs_in, renews) = (
            self.relay.clone(),
            self.sign_in().clone(),
            self.relay.clone(),
        );
        let offer = RelayOffer::new("relay-offer", RelayOfferProps { stage, at })
            .on_turn_on(move |_, _| turns.set(true))
            .on_sign_in(move |_, _| signs_in.sign_in())
            .on_new_key(move |_, _| renews.new_key());
        Some(match self.code("relay-offer-code") {
            Some(code) => offer.under(code),
            None => offer,
        })
    }
}

fn here() -> RelayHere {
    RelayHere {
        name: device().This.into(),
        place: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn stage(given: Value) -> RelayStage {
        let mut reach = json!({ "switchable": true, "on": true, "state": "off" });
        for (key, value) in given.as_object().unwrap() {
            reach[key] = value.clone();
        }
        stage_of(&serde_json::from_value(reach).unwrap())
    }

    #[test]
    fn reads_each_state_as_a_stage_signed_out_by_why_it_stopped() {
        let says = |said: &str| Some(SharedString::from(said.to_owned()));
        assert_eq!(stage(json!({ "state": "on" })), RelayStage::On);
        assert_eq!(
            stage(json!({ "state": "connecting" })),
            RelayStage::Connecting { problem: None }
        );
        assert_eq!(
            stage(json!({ "state": "connecting", "problem": "Unreached." })),
            RelayStage::Connecting {
                problem: says("Unreached.")
            }
        );
        assert_eq!(stage(json!({ "state": "signed_out" })), RelayStage::Out);
        assert_eq!(
            stage(json!({ "state": "signed_out", "why": "lapsed" })),
            RelayStage::Lapsed
        );
        assert_eq!(
            stage(json!({ "state": "signed_out", "why": "removed" })),
            RelayStage::Removed
        );
        assert_eq!(stage(json!({ "state": "copied" })), RelayStage::Copied);
        assert_eq!(
            stage(json!({ "state": "stopped", "problem": "Refused." })),
            RelayStage::Stopped {
                problem: "Refused.".into()
            }
        );
        assert_eq!(
            stage(json!({ "on": false, "state": "off" })),
            RelayStage::Off
        );
        assert_eq!(stage(json!({ "state": "asleep" })), RelayStage::Off);
    }
}
