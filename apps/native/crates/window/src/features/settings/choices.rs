//! Althar's settings the workspace keeps, each a few lines on [`Setting`]: whether Althar co-authors commits, the seal on
//! its pull requests, how long work goes on alone, what a new project starts with, how many agents work at once, and the
//! rest of what Settings changes (the renderer's `useCoAuthor`, `useReviewSeal`, `usePlansAndReviews`,
//! `useNewProjectDefaults`, `useShipRoute`, `useSendMidTurn`, `usePostTeamReviews`, `useRunOutside`, `useAutomationsPaused` and
//! `useAgentsAtOnce`). A change shows at once; one the runtime can't keep reads again what it kept, and says so.

use std::rc::Rc;

use althar_client::{Workspace, command_id};
use althar_contract::{
    AppSettings, AppSettingsRunOutside, AppSettingsSendMidTurn, Call, SealStyle, ShipRoute, calls,
};
use futures_lite::future::FutureExt;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::data::setting::Setting;
use crate::model::Scope;
use crate::shared::computers::places::PlacesMoved;

/// One kind of the contract's as another of the same words: the kit's for the contract's, and back.
pub fn alike<A: Serialize, B: DeserializeOwned>(one: &A) -> Option<B> {
    serde_json::from_value(serde_json::to_value(one).ok()?).ok()
}

/// `was` with what `change` says of it.
fn with<T: Serialize + DeserializeOwned + Clone>(was: &T, change: &Value) -> T {
    let mut all = serde_json::to_value(was).unwrap_or_default();
    if let (Some(all), Some(change)) = (all.as_object_mut(), change.as_object()) {
        all.extend(change.clone());
    }
    serde_json::from_value(all).unwrap_or_else(|_| was.clone())
}

/// The settings a screen shows and changes, each change ordered among its own kind.
pub struct Choices {
    workspace: Rc<Workspace>,
    pub co_author: Setting,
    pub seal: Setting,
    pub plans: Setting,
    pub sending: Setting,
    pub ship_route: Setting,
    pub defaults: Setting,
    pub post_team: Setting,
    pub run_outside: Setting,
    pub paused: Setting,
    pub at_once: Setting,
    /// The places the bar and the quick settings show, which move with the number.
    places: PlacesMoved,
}

impl Choices {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Choices {
        let setting = || Setting::new(workspace.clone(), scope, true);
        Choices {
            co_author: setting(),
            seal: setting(),
            plans: setting(),
            sending: setting(),
            ship_route: setting(),
            defaults: setting(),
            post_team: setting(),
            run_outside: setting(),
            paused: setting(),
            at_once: setting(),
            places: PlacesMoved::default(),
            workspace,
        }
    }

    /// None until they are read.
    pub fn settings(&self) -> Option<Rc<AppSettings>> {
        self.co_author.settings()
    }

    /// Whether the window's workspace takes a call from it.
    pub fn takes<C: Call>(&self) -> bool {
        self.workspace.calls().can_call(C::RULES.tag)
    }

    /// Shows the settings as `next` has them, and keeps it by the command `C`, given `payload`.
    fn keep<C: Call>(
        &self,
        setting: &Setting,
        next: impl FnOnce(&mut AppSettings) + 'static,
        mut payload: Value,
    ) where
        C::Payload: DeserializeOwned,
    {
        payload["commandId"] = json!(command_id());
        let Ok(payload) = serde_json::from_value::<C::Payload>(payload) else {
            return;
        };
        let sent = self.workspace.calls().call::<C>(payload);
        setting.change(
            move |was| {
                let mut now = was.clone();
                next(&mut now);
                now
            },
            async move { sent.await.map(|_| ()) }.boxed_local(),
            None,
        );
    }

    pub fn set_co_author(&self, on: bool) {
        self.keep::<calls::SetCoAuthor>(
            &self.co_author,
            move |now| now.co_author.on = on,
            json!({ "on": on }),
        );
    }

    pub fn set_seal(&self, on: bool) {
        self.keep::<calls::SetReviewSeal>(
            &self.seal,
            move |now| now.review_seal.on = on,
            json!({ "on": on }),
        );
    }

    pub fn set_seal_style(&self, style: SealStyle) {
        self.keep::<calls::SetReviewSealStyle>(
            &self.seal,
            move |now| now.review_seal.style = style,
            json!({ "style": style }),
        );
    }

    /// A change of some of what [`AppSettings::plans_and_reviews`] holds, as the command takes it.
    pub fn set_plans(&self, change: &impl Serialize) {
        let change = serde_json::to_value(change).unwrap_or_default();
        let asked = change.clone();
        self.keep::<calls::SetPlansAndReviews>(
            &self.plans,
            move |now| now.plans_and_reviews = with(&now.plans_and_reviews, &change),
            asked,
        );
    }

    /// A change of some of what a new project starts with: one made earlier keeps its own rules.
    pub fn set_defaults(&self, change: &impl Serialize) {
        let asked = serde_json::to_value(change).unwrap_or_default();
        let mut change = asked.clone();
        // Choosing which account comes first says whether they take turns (`rotatesAccounts`).
        if let Some(strategy) = asked.get("accountStrategy") {
            change["rotateAccounts"] = json!(strategy != "first");
        }
        self.keep::<calls::SetNewProjectDefaults>(
            &self.defaults,
            move |now| now.new_projects = with(&now.new_projects, &change),
            asked,
        );
    }

    /// The way the person's Ships go unless they choose another for one, as Ship's Make this my default sets it; none, each
    /// task's own.
    pub fn set_ship_route(&self, route: Option<ShipRoute>) {
        let next = route.clone();
        self.keep::<calls::SetShipRoute>(
            &self.ship_route,
            move |now| now.ship_route = next,
            json!({ "route": route }),
        );
    }

    pub fn set_sending(&self, to: AppSettingsSendMidTurn) {
        self.keep::<calls::SetSendMidTurn>(
            &self.sending,
            move |now| now.send_mid_turn = Some(to),
            json!({ "to": to }),
        );
    }

    pub fn set_post_team(&self, on: bool) {
        self.keep::<calls::SetPostTeamReviews>(
            &self.post_team,
            move |now| now.post_team_reviews = on,
            json!({ "on": on }),
        );
    }

    pub fn set_run_outside(&self, to: AppSettingsRunOutside) {
        self.keep::<calls::SetRunOutside>(
            &self.run_outside,
            move |now| now.run_outside = Some(to),
            json!({ "to": to }),
        );
    }

    pub fn set_paused(&self, on: bool) {
        self.keep::<calls::SetAutomationsPaused>(
            &self.paused,
            move |now| now.automations_paused = on,
            json!({ "paused": on }),
        );
    }

    /// A number of the person's own; none goes back to the default.
    pub fn set_at_once(&self, count: Option<u32>) {
        let Some(settings) = self.settings() else {
            return;
        };
        let machine = settings.agents_at_once.machine.count;
        let number = count.map_or(json!(machine), |count| json!(count));
        let moves = number.as_i64().unwrap_or_default();
        let Ok(payload) =
            serde_json::from_value(json!({ "commandId": command_id(), "count": count }))
        else {
            return;
        };
        let sent = self
            .workspace
            .calls()
            .call::<calls::SetAgentsAtOnce>(payload);
        let at = self.places.moved(&self.workspace, moves);
        let (places, workspace) = (self.places.clone(), self.workspace.clone());
        self.at_once.change(
            move |was| AppSettings {
                agents_at_once: with(
                    &was.agents_at_once,
                    &json!({ "own": count, "count": number }),
                ),
                ..was.clone()
            },
            async move {
                let answer = sent.await.map(|_| ());
                places.answered(&workspace, at, moves, answer.is_ok());
                answer
            }
            .boxed_local(),
            None,
        );
    }
}
