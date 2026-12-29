//! Every account's plan usage as the window shows it, and the sign-ins about to end.

use std::collections::HashMap;

use althar_agents::dates::date_parse;
use althar_agents::registry::{PaidBy, UsageRead as Way};
use althar_agents::sign_in::SignInStatus;
use althar_agents::usage::{UsageSource, WindowKind, said};
use althar_rt_store::ActError;
use althar_rt_store::reads::rows;
use althar_wire::generated::{
    AccountStatusPaidBy, AccountUsage, AccountUsageFault, AccountUsageSource, PlanUsage as View,
    SignInEnding, SignInEndingStage, UsageFaultKind, UsageWindow, UsageWindowKind,
};

use super::PlanUsage;
use super::held::{Dated, Held, past};
use crate::agents::accounts::ending::{Stage, Warned, warned_of, warning};
use crate::agents::accounts::{sign_ins, warned_key};

/// When the numbers shown were read: the oldest of their windows, as one only the endpoint says (a model's own week) may not
/// have been read again since a session said the others.
fn read_at(held: &Held, now: i64) -> Option<String> {
    let shown = held
        .windows
        .iter()
        .filter(|one| !past(one.window.resets_at.as_deref(), now));
    let oldest = shown.reduce(|oldest, one| {
        let (at, before) = (
            date_parse(&one.observed_at),
            date_parse(&oldest.observed_at),
        );
        if at.zip(before).is_some_and(|(at, before)| at < before) {
            one
        } else {
            oldest
        }
    });
    oldest
        .map(|one| one.observed_at.clone())
        .or_else(|| held.observed_at.clone())
}

/// A window's kind, as the contract has it.
pub(crate) fn window_kind(kind: WindowKind) -> UsageWindowKind {
    match kind {
        WindowKind::FiveHour => UsageWindowKind::FiveHour,
        WindowKind::Weekly => UsageWindowKind::Weekly,
        WindowKind::Monthly => UsageWindowKind::Monthly,
        WindowKind::Other => UsageWindowKind::Other,
    }
}

fn window_view(one: &Dated) -> UsageWindow {
    let window = &one.window;
    UsageWindow {
        kind: window_kind(window.kind),
        label: window.label.clone(),
        used_percent: window.used_percent.into(),
        resets_at: window.resets_at.clone(),
        extra: Default::default(),
    }
}

pub(crate) fn paid_view(paid_by: Option<PaidBy>) -> AccountStatusPaidBy {
    match paid_by {
        Some(PaidBy::Plan) => AccountStatusPaidBy::Plan,
        Some(PaidBy::Key) => AccountStatusPaidBy::Key,
        None => AccountStatusPaidBy::Unknown,
    }
}

fn source_view(source: UsageSource) -> AccountUsageSource {
    match source {
        UsageSource::Acp => AccountUsageSource::Acp,
        UsageSource::AcpExtension => AccountUsageSource::AcpExtension,
        UsageSource::Agent => AccountUsageSource::Agent,
        UsageSource::Endpoint => AccountUsageSource::Endpoint,
    }
}

fn stage_view(stage: Stage) -> SignInEndingStage {
    match stage {
        Stage::Soon => SignInEndingStage::Soon,
        Stage::Last => SignInEndingStage::Last,
        Stage::Ended => SignInEndingStage::Ended,
    }
}

impl PlanUsage {
    /// Each account's warning put aside, by the end it was about: read from the store each time the view is.
    async fn warned(&self) -> HashMap<String, Warned> {
        let read = self.look(|connection| {
            rows(
                connection,
                "SELECT key, value FROM settings WHERE key LIKE ?1",
                [format!("{}%", warned_key(""))],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        let kept = read.await.unwrap_or_default().into_iter();
        kept.filter_map(|(key, value)| Some((key, warned_of(Some(&value))?)))
            .collect()
    }

    /// What is held of every account, as the window shows it.
    pub(super) async fn view(&self) -> Result<View, ActError> {
        self.hydrate().await?;
        let now = self.0.base.clock().now_millis();
        let (mut accounts, mut endings) = (Vec::new(), Vec::new());
        let warned = self.warned().await;
        let off = self.turned_off().await;
        for agent in self.0.base.agents.all() {
            // An agent the person turned off has no plan to show, and is never one to sign in to again.
            if off.contains(&agent.id) {
                continue;
            }
            let all = self.0.accounts.of(&agent.id).await?;
            for account in &all {
                // Showing a timer's result must not itself start OpenCode's costly listing of sign-ins. A read or an
                // explicit check of the sign-in fills this; until then the account's sign-in is simply unknown.
                let check = if agent.strategy.usage == Way::Listing {
                    let known = self.0.sign_ins.cached(account);
                    known.unwrap_or_else(sign_ins::unknown)
                } else {
                    self.0.sign_ins.account(account, false).await
                };
                // A sign-in that ends within its last days, read with its account, warns once at each stage (`ending`); one
                // whose check already says signed out has ended, so the bar never says "ends by" beside a signed-out row.
                let aside = warned.get(&warned_key(&account.id));
                let signed_out = check.status == SignInStatus::SignedOut;
                let stage = warning(check.ends_at.as_deref(), aside, now, signed_out);
                if let (Some(ends_at), Some(stage)) = (&check.ends_at, stage) {
                    endings.push(SignInEnding {
                        agent_id: agent.id.clone(),
                        agent_name: agent.name.clone(),
                        account_id: account.id.clone(),
                        account_name: account.name.clone(),
                        several: all.len() > 1,
                        ends_at: ends_at.clone(),
                        stage: stage_view(stage),
                        extra: Default::default(),
                    });
                }
                let mine = self.state().held.get(&account.id).cloned();
                let paid_by = mine
                    .as_ref()
                    .and_then(|mine| mine.paid_by)
                    .or(check.paid_by);
                let observed_at = mine.as_ref().and_then(|mine| read_at(mine, now));
                let mine = mine.unwrap_or_default();
                let key = paid_by == Some(PaidBy::Key);
                let held: &[Dated] = if key { &[] } else { &mine.windows };
                // One whose reset has passed is unknown until it is read again, so it isn't shown; those that have reset since
                // they were read are said apart, as last read, with no figure to rely on until they are read again.
                let (reset, shown): (Vec<&Dated>, Vec<&Dated>) = held
                    .iter()
                    .partition(|one| past(one.window.resets_at.as_deref(), now));
                let views = |all: Vec<&Dated>| all.into_iter().map(window_view).collect::<Vec<_>>();
                // No window and no fault yet, where there is a reading to have, is a fault too: the agent has not been read
                // yet.
                let unread = !key && mine.no_reading.is_none() && mine.windows.is_empty();
                let not_yet = || (UsageFaultKind::NoDataYet, said::NOT_YET.to_owned());
                let fault = mine.fault.map(|fault| (fault.kind, fault.message));
                let fault = fault.or_else(|| unread.then(not_yet));
                accounts.push(AccountUsage {
                    agent_id: agent.id.clone(),
                    agent_name: agent.name.clone(),
                    account_id: account.id.clone(),
                    account_name: account.name.clone(),
                    paid_by: paid_view(paid_by),
                    source: mine.source.map(source_view),
                    observed_at,
                    plan: mine.plan.clone(),
                    // Read with windows, every one of which has reset since: said so, as no window shown isn't the same as
                    // none read.
                    reset_since: !held.is_empty() && shown.is_empty(),
                    windows: views(shown),
                    reset_windows: Some(views(reset)),
                    fault: fault.map(|(kind, message)| AccountUsageFault {
                        kind,
                        message,
                        extra: Default::default(),
                    }),
                    no_reading: mine.no_reading,
                    extra: Default::default(),
                });
            }
        }
        // The soonest first: the one card says it, and the rest wait behind it.
        endings.sort_by_key(|one| date_parse(&one.ends_at));
        Ok(View {
            accounts,
            endings: (!endings.is_empty()).then_some(endings),
            extra: Default::default(),
        })
    }
}
