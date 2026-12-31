//! What the bar shows of plan usage (`features/usage/usePlan.ts`, `PlanBar.tsx`, `SignInEnding.tsx`): every agent read,
//! whether the gauge's peek is open, and the sign-in ending soonest. An agent turned off goes at once, ahead of the
//! runtime's next view, and stays gone over one from before the switch.

use std::collections::BTreeSet;
use std::rc::Rc;

use althar_client::reads::cache::{Again, Watch};
use althar_client::reads::keys;
use althar_client::{Pressed, Presses, Workspace, command_id};
use althar_contract::{
    DismissSignInEndingPayload, GetPlanUsagePayload, Lane, PlanUsage, SignInEnding, calls,
};
use jiff::Timestamp;

use super::plan::{PlanAgent, plan_of};
use super::sign_in_ending::{Aside, aside_key, shown_of};
use crate::data::models::{Models, Watching};
use crate::model::{Scope, State};
use crate::shared::ticks::{Pace, Ticks};

/// A workspace's plans, as its window's bar has them.
pub struct PlanModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    usage: Watch<PlanUsage>,
    models: Models,
    open: State<bool>,
    /// The warnings put aside here, until the runtime tells plan usage without them.
    aside: State<BTreeSet<Aside>>,
    presses: Presses,
    /// The reset times say today's time or a day's, and the ages minutes: said again each minute.
    ticks: Ticks,
    _models: Watching,
}

impl PlanModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> PlanModel {
        let told = scope.clone();
        let usage = workspace
            .reads()
            .watch(&keys::plan_usage(), true, move || told.changed());
        let models = Models::of(&workspace);
        let told = scope.clone();
        let ticks = Ticks::new(scope);
        ticks.at(Pace::Minutes);
        PlanModel {
            _models: models.watch(move || told.changed()),
            models,
            usage,
            // The bar's end's alone, which the peek hangs from.
            open: State::new(false, &scope.clone().apart()),
            aside: State::new(BTreeSet::new(), scope),
            presses: Presses::new(),
            ticks,
            scope: scope.clone(),
            workspace,
        }
    }

    /// The window shows, or is parked behind another: parked, nothing is read and no minute is told.
    pub fn set_shown(&self, shown: bool) {
        self.usage.set_shown(shown);
        self.ticks.shown(shown, false);
    }

    /// Plan usage with nothing of the agents turned off: no account of theirs, and no warning that one's sign-in ends.
    /// None before it is first read, or if that failed.
    pub fn usage(&self) -> Option<Rc<PlanUsage>> {
        let usage = self.usage.data()?;
        let off = self.models.agents_off();
        if off.is_empty() {
            return Some(usage);
        }
        let mut usage = (*usage).clone();
        usage
            .accounts
            .retain(|account| !off.contains(&account.agent_id));
        if let Some(endings) = &mut usage.endings {
            endings.retain(|ending| !off.contains(&ending.agent_id));
        }
        Some(Rc::new(usage))
    }

    /// Every agent read, least room first, as the bar's gauge shows them.
    pub fn agents(&self, now: Timestamp) -> Vec<PlanAgent> {
        plan_of(self.usage().as_deref(), now)
    }

    /// Whether the peek is open: never where nothing is read, as there is no gauge, and nothing to open.
    pub fn open(&self, now: Timestamp) -> bool {
        *self.open.get() && !self.agents(now).is_empty()
    }

    /// Opens the peek or closes it. Opening it reads every account again, each at most once a minute, as the runtime
    /// keeps to.
    pub fn set_open(&self, open: bool, now: Timestamp) {
        let open = open && !self.agents(now).is_empty();
        if !self
            .open
            .update_if(|was| std::mem::replace(was, open) != open)
            || !open
        {
            return;
        }
        let reading = self
            .workspace
            .calls()
            .call::<calls::GetPlanUsage>(GetPlanUsagePayload {
                refresh: Some(true),
                ..GetPlanUsagePayload::default()
            });
        let (reads, key) = (self.workspace.reads().clone(), self.usage.key().clone());
        self.scope.detach(async move {
            // As kept where it failed: the peek shows what was last read, and each account says how old it is.
            if let Ok(fresh) = reading.await {
                reads.set::<PlanUsage>(&key, move |_| Some(fresh));
            }
        });
    }

    /// The sign-in that ends soonest, of those not put aside.
    pub fn ending(&self) -> Option<SignInEnding> {
        let usage = self.usage();
        self.aside
            .read(|aside| shown_of(usage.as_deref(), aside).cloned())
    }

    /// Puts a warning aside: gone at once, and kept by the runtime, which tells plan usage again without it. One that
    /// wasn't kept comes back as it does.
    pub fn put_aside(&self, ending: &SignInEnding) {
        let key = aside_key(ending);
        let (shows, back, gone) = (self.aside.clone(), self.aside.clone(), key.clone());
        let calls = self.workspace.calls().clone();
        let (reads, usage) = (self.workspace.reads().clone(), self.usage.key().clone());
        let payload = DismissSignInEndingPayload {
            account_id: ending.account_id.clone(),
            ends_at: ending.ends_at.clone(),
            stage: ending.stage,
            command_id: command_id(),
            extra: Default::default(),
        };
        self.presses.press(
            &*self.scope.runtime().spawn,
            Pressed::new(
                move |_| {
                    shows.update(|aside| aside.insert(key));
                },
                calls.call::<calls::DismissSignInEnding>(payload),
                move |_, _| {
                    back.update(|aside| aside.remove(&gone));
                    reads.invalidate(&usage, Again::Shown, Lane::Immediate);
                },
            ),
        );
    }
}
