//! Plan usage as the window shows it (`features/usage/plan.ts`, docs/plans/plan-usage.md): a gauge in the bar after CPU
//! and memory, its peek a row per agent, and each model's room in the pickers. An agent's figure is the tightest window
//! of the account with the most room, as work on it would start there, of those signed in: one signed out keeps its last
//! numbers in the peek but runs nothing, and an agent with no other says so in place of a figure. A model's is the
//! runtime's own (`GetModelRooms`). A window whose reset has passed is unknown until it is read again: the window leaves
//! it out by its own clock, as one passes while it shows, rather than show it with the use it had before.

use althar_contract::{
    AccountStatusPaidBy, AccountUsage, ModelRoom, PlanUsage, UsageFaultKind, UsageWindow,
    UsageWindowKind,
};
use althar_words::{types::AppSettingsPlan, words};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};

use crate::shared::models::agents::brand_of;
use crate::shared::models::catalog::Brand;
use crate::shared::models::choice::choice_of;
use crate::shared::words::{ago, clock, time_left};

/// Numbers older than this say how old they are, in milliseconds.
const OLD: i64 = 15 * 60_000;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// One of an account's windows, as the peek's row says it.
// kit: chrome/PlanWindow once the kit is a dependency without GPUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanWindow {
    pub id: String,
    pub label: String,
    /// How much of it is left, 0 to 100.
    pub left: f64,
    pub until: Option<String>,
    pub resets: String,
    pub resets_title: String,
    pub note: Option<String>,
    /// How far through it now is, 0 to 100, where its start is known.
    pub elapsed: Option<f64>,
    /// It has reset since it was read.
    pub unread: bool,
}

/// One of an agent's accounts in the peek.
// kit: chrome/PlanAccount once the kit is a dependency without GPUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanAccount {
    pub id: String,
    pub name: Option<String>,
    pub age: Option<String>,
    pub fault: Option<String>,
    pub stale: bool,
    pub signed_out: bool,
    pub windows: Vec<PlanWindow>,
}

/// An agent's row in the peek.
// kit: chrome/PlanAgent once the kit is a dependency without GPUI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanAgent {
    pub id: String,
    pub name: String,
    pub brand: Option<Brand>,
    pub left: f64,
    pub limit: String,
    pub until: Option<String>,
    pub elapsed: Option<f64>,
    pub account: Option<String>,
    pub accounts: Vec<PlanAccount>,
    pub fault: Option<String>,
    pub stopped: Option<String>,
    pub unread: Option<String>,
    pub connected: Option<String>,
    pub sign_in: bool,
}

/// A model's room, as the pickers say it.
// kit: composer/ModelRoom once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub left: f64,
    pub until: Option<String>,
    pub account: Option<String>,
}

fn text() -> &'static AppSettingsPlan {
    &words().app.settings.plan
}

/// The providers within an agent that are a plan of their own, as the registry has them: a model through one is on it.
fn plan_providers(agent_id: &str) -> Option<&'static [&'static str]> {
    (agent_id == "opencode").then_some(&["opencode-go"])
}

/// An agent's row, by its plan where the plan is named for it (OpenCode Go), else by the agent.
fn name_of(account: &AccountUsage) -> String {
    account
        .plan
        .as_ref()
        .filter(|plan| plan.starts_with(&format!("{} ", account.agent_name)))
        .unwrap_or(&account.agent_name)
        .clone()
}

fn signed_out(account: &AccountUsage) -> bool {
    account
        .fault
        .as_ref()
        .is_some_and(|fault| fault.kind == UsageFaultKind::SignInAgain)
}

/// A plan Althar names but reads nothing of (OpenCode Go with its key alone, or a first read that failed): shown
/// connected, or as needing its sign-in.
fn named_unread(account: &AccountUsage) -> bool {
    account.paid_by == AccountStatusPaidBy::Plan
        && account.plan.is_some()
        && account.windows.is_empty()
        && !account.reset_since
        && (account.no_reading.is_some() || signed_out(account))
}

/// A whole percentage, rounded as JavaScript does, within 0 to 100.
fn percent(share: f64) -> f64 {
    (share + 0.5).floor().clamp(0., 100.)
}

fn left_of(window: &UsageWindow) -> f64 {
    percent(100. - window.used_percent.get())
}

/// Whether a reset time has passed: its window has started again, and how much of it is used no one has said yet.
fn past(resets_at: Option<&str>, now: Timestamp) -> bool {
    resets_at
        .and_then(|at| at.parse::<Timestamp>().ok())
        .is_some_and(|at| at <= now)
}

/// The account with only the windows that haven't reset since they were read.
fn current(account: &AccountUsage, now: Timestamp) -> AccountUsage {
    let mut account = account.clone();
    account
        .windows
        .retain(|window| !past(window.resets_at.as_deref(), now));
    account
}

/// A window as a row names it: 5 hours, Week, Opus week, or its own name.
pub fn window_name(kind: &UsageWindowKind, label: Option<&str>) -> String {
    let text = text();
    let kind = match kind {
        UsageWindowKind::FiveHour => text.five_hours,
        UsageWindowKind::Weekly => text.week,
        UsageWindowKind::Monthly => text.month,
        _ => return label.unwrap_or_default().to_owned(),
    };
    label.map_or_else(|| kind.to_owned(), |label| text.named(label, kind))
}

/// A window as a sentence names it: five-hour limit, weekly Opus limit.
pub fn limit_words(kind: &UsageWindowKind, label: Option<&str>) -> String {
    let text = text();
    let kind = match kind {
        UsageWindowKind::FiveHour => text.limit_of.five_hour,
        UsageWindowKind::Weekly => text.limit_of.weekly,
        UsageWindowKind::Monthly => text.limit_of.monthly,
        _ => text.limit_of.other,
    };
    text.limit(kind, label.unwrap_or_default())
}

/// The window an account runs out of first: the plan's own, where it has any, before a model's or extra usage.
fn tightest(account: &AccountUsage) -> Option<&UsageWindow> {
    let any_own = account.windows.iter().any(|window| window.label.is_none());
    account
        .windows
        .iter()
        .filter(|window| !any_own || window.label.is_none())
        .fold(None, |low: Option<&UsageWindow>, window| match low {
            Some(low) if left_of(window) >= left_of(low) => Some(low),
            _ => Some(window),
        })
}

/// Why an account's numbers are missing or old, in the runtime's one short line.
fn fault_of(account: &AccountUsage) -> Option<String> {
    account.fault.as_ref().map(|fault| fault.message.clone())
}

/// Accounts of one agent that all failed for the same reason say it once, for the agent, rather than under each: the
/// line, and the accounts without it. One alone says it under itself, as it is the agent's anyway.
fn collapsed(mut accounts: Vec<PlanAccount>) -> (Option<String>, Vec<PlanAccount>) {
    let same = accounts.first().and_then(|first| first.fault.clone());
    if accounts.len() < 2 || same.is_none() || accounts.iter().any(|one| one.fault != same) {
        return (None, accounts);
    }
    for account in &mut accounts {
        account.fault = None;
    }
    (same, accounts)
}

/// How far through its window now is, 0 to 100, where the window's start is known: it ends at `resets_at` and runs the
/// length of its kind (five hours, a week, a calendar month). A window of another kind has no known length, so no tick.
pub fn elapsed_of(window: &UsageWindow, now: Timestamp) -> Option<f64> {
    let at = window.resets_at.as_ref()?.parse::<Timestamp>().ok()?;
    let end = at.as_millisecond();
    let start = match window.kind {
        UsageWindowKind::FiveHour => end - 5 * HOUR,
        UsageWindowKind::Weekly => end - 7 * DAY,
        // In UTC, on the same day of the month before, or its last day where that has none (31 May starts 30 April).
        UsageWindowKind::Monthly => at
            .to_zoned_datetime(TimeZone::UTC)
            .checked_sub(1.month())
            .ok()?
            .timestamp()
            .as_millisecond(),
        _ => return None,
    };
    let share = (now.as_millisecond() - start) as f64 / (end - start) as f64 * 100.;
    (0. ..=100.).contains(&share).then(|| percent(share))
}

/// A window as its row says it: `reset` where it has reset since it was read, `stale` where its numbers are not now's.
fn window_of(window: &UsageWindow, now: Timestamp, reset: bool, stale: bool) -> PlanWindow {
    let text = text();
    let at = window
        .resets_at
        .as_deref()
        .map(|at| (at, clock(at, now)))
        .filter(|(_, said)| !said.is_empty());
    let (resets, resets_title) = match &at {
        None => (text.no_reset.to_owned(), text.no_reset_full.to_owned()),
        Some((_, said)) if reset => (text.reset_at(said), text.reset_at_full(said)),
        Some((at, said)) => {
            let left = time_left(at, now);
            let title = text.resets_at(said, left.as_deref());
            (left.unwrap_or_else(|| said.clone()), title)
        }
    };
    PlanWindow {
        id: match &window.label {
            None => window.kind.as_str().to_owned(),
            Some(label) => format!("{}:{label}", window.kind.as_str()),
        },
        label: window_name(&window.kind, window.label.as_deref()),
        left: if reset { 0. } else { left_of(window) },
        until: window.resets_at.as_deref().map(|at| clock(at, now)),
        resets,
        resets_title,
        note: reset.then(|| text.not_read.to_owned()),
        elapsed: (!reset && !stale)
            .then(|| elapsed_of(window, now))
            .flatten(),
        unread: reset,
    }
}

/// An account as it was read, those of its windows that have reset since shown as not checked since.
fn account_of(read: &AccountUsage, several: bool, now: Timestamp) -> PlanAccount {
    // Numbers a failed read left are the last good ones, not now's: they say how old, drawn quieter, with no tick.
    let stale = read.fault.is_some();
    let sent = read.reset_windows.as_deref().unwrap_or_default();
    PlanAccount {
        id: read.account_id.clone(),
        name: several.then(|| read.account_name.clone()),
        age: read
            .observed_at
            .as_deref()
            .filter(|at| {
                stale
                    || at
                        .parse::<Timestamp>()
                        .is_ok_and(|at| now.as_millisecond() - at.as_millisecond() > OLD)
            })
            .map(|at| text().read(&ago(at, now))),
        fault: fault_of(read),
        stale: stale && !read.windows.is_empty(),
        // Its sign-in gone: no work starts on it, and its card in the peek says so, with its own Sign in.
        signed_out: signed_out(read),
        windows: read
            .windows
            .iter()
            // Reset by this clock, which has moved on since it was sent, or by the runtime's, which sent it apart.
            .map(|window| (window, past(window.resets_at.as_deref(), now)))
            .chain(sent.iter().map(|window| (window, true)))
            .map(|(window, reset)| window_of(window, now, reset, stale))
            .collect(),
    }
}

/// An account as read, and as it stands now: without the windows reset since.
struct Standing<'a> {
    read: &'a AccountUsage,
    now: AccountUsage,
}

impl Standing<'_> {
    /// It had windows when it was read, though every one may have reset since.
    fn was_read(&self) -> bool {
        self.read.reset_since
            || self
                .read
                .reset_windows
                .as_ref()
                .is_some_and(|windows| !windows.is_empty())
            || !self.read.windows.is_empty()
    }
}

/// The row of one agent, where there is anything to say of it.
fn agent_of(agent_id: &str, accounts: &[Standing], now: Timestamp) -> Option<PlanAgent> {
    let text = text();
    let several = accounts.len() > 1;
    let base = PlanAgent {
        id: agent_id.to_owned(),
        name: name_of(&accounts.first()?.now),
        brand: brand_of(agent_id),
        ..PlanAgent::default()
    };
    let read: Vec<(&Standing, &UsageWindow)> = accounts
        .iter()
        .filter_map(|account| Some((account, tightest(&account.now)?)))
        .collect();
    // Read before, every window of which has reset since; and a plan named but never read.
    let without = || {
        accounts
            .iter()
            .filter(|account| tightest(&account.now).is_none())
    };
    let reset: Vec<&Standing> = without().filter(|account| account.was_read()).collect();
    let named: Vec<&Standing> = without()
        .filter(|account| !account.was_read() && named_unread(&account.now))
        .collect();
    // With no figure of its own, an account says why: its fault, or why nothing reads it.
    let unnumbered = |account: &&Standing| {
        let mut said = account_of(account.read, several, now);
        said.fault = said.fault.or_else(|| account.now.no_reading.clone());
        said
    };
    if read.is_empty() {
        let shown: Vec<&Standing> = reset.iter().chain(&named).copied().collect();
        if shown.is_empty() {
            return None;
        }
        let out = shown.iter().all(|account| signed_out(&account.now));
        let (fault, accounts) = collapsed(shown.iter().map(unnumbered).collect());
        return Some(PlanAgent {
            fault,
            accounts,
            stopped: out.then(|| text.signed_out.to_owned()),
            sign_in: out,
            unread: (!out && !reset.is_empty()).then(|| text.unread.to_owned()),
            connected: (!out && reset.is_empty()).then(|| text.connected.to_owned()),
            ..base
        });
    }
    // The figure is of the account new work would start on: one signed out runs nothing, as the runtime skips it.
    let route = read
        .iter()
        .filter(|(account, _)| !signed_out(&account.now))
        .fold(
            None,
            |most: Option<&(&Standing, &UsageWindow)>, one| match most {
                Some(most) if left_of(one.1) <= left_of(most.1) => Some(most),
                _ => Some(one),
            },
        );
    // The peek lists that account first, then the rest tightest first, then those with no figure, and those signed out last.
    let mut rest: Vec<&(&Standing, &UsageWindow)> = read
        .iter()
        .filter(|one| route.is_none_or(|route| !std::ptr::eq(*one, route)))
        .collect();
    rest.sort_by(|a, b| left_of(a.1).total_cmp(&left_of(b.1)));
    let mut each: Vec<PlanAccount> = route
        .into_iter()
        .chain(rest)
        .map(|(account, _)| account_of(account.read, several, now))
        .chain(reset.iter().map(unnumbered))
        .chain(named.iter().map(unnumbered))
        .collect();
    each.sort_by_key(|account| account.signed_out);
    let (fault, accounts) = collapsed(each);
    let Some((account, window)) = route else {
        // None read can run. One reset since, or never read, that can is where the runtime starts work: no figure, and
        // the row says why. Only where none can is it signed out, with its saved numbers.
        let runs = |some: &[&Standing]| some.iter().any(|account| !signed_out(&account.now));
        let unread = runs(&reset);
        let connected = !unread && runs(&named);
        let out = !unread && !connected;
        return Some(PlanAgent {
            fault,
            accounts,
            unread: unread.then(|| text.unread.to_owned()),
            connected: connected.then(|| text.connected.to_owned()),
            stopped: out.then(|| text.signed_out.to_owned()),
            sign_in: out,
            ..base
        });
    };
    Some(PlanAgent {
        left: left_of(window),
        limit: limit_words(&window.kind, window.label.as_deref()),
        until: window.resets_at.as_deref().map(|at| clock(at, now)),
        elapsed: elapsed_of(window, now),
        account: several.then(|| account.now.account_name.clone()),
        fault,
        accounts,
        ..base
    })
}

/// Every agent read, least room first, an agent that can't run, or has no figure, after every one that can.
pub fn plan_of(usage: Option<&PlanUsage>, now: Timestamp) -> Vec<PlanAgent> {
    let mut by_agent: Vec<(&str, Vec<Standing>)> = Vec::new();
    for read in usage.map(|usage| &usage.accounts).into_iter().flatten() {
        let standing = Standing {
            read,
            now: current(read, now),
        };
        match by_agent.iter_mut().find(|(id, _)| *id == read.agent_id) {
            Some((_, accounts)) => accounts.push(standing),
            None => by_agent.push((&read.agent_id, vec![standing])),
        }
    }
    let mut agents: Vec<PlanAgent> = by_agent
        .iter()
        .filter_map(|(agent_id, accounts)| agent_of(agent_id, accounts, now))
        .collect();
    let stopped = |agent: &PlanAgent| {
        agent.stopped.is_some() || agent.unread.is_some() || agent.connected.is_some()
    };
    agents.sort_by(|a, b| stopped(a).cmp(&stopped(b)).then(a.left.total_cmp(&b.left)));
    agents
}

/// A model's room in a picker: the runtime's for that model; an agent's own default model, which the runtime has none
/// for, the agent's figure; `Some(None)` ("no reading") for a model on a plan Althar reads nothing of; none where there
/// is nothing to say, as for a model paid per use.
pub fn room_of(
    model_id: &str,
    rooms: &[ModelRoom],
    usage: Option<&PlanUsage>,
    now: Timestamp,
) -> Option<Option<Room>> {
    let (agent_id, model) = choice_of(model_id);
    // A model through a provider that isn't the agent's plan (OpenCode Zen beside Go) is paid per use: nothing to say.
    // Its own default may be any provider's, Zen's as well as Go's: nothing to say of it either.
    if let Some(plans) = plan_providers(&agent_id)
        && !model.as_ref().is_some_and(|model| {
            plans
                .iter()
                .any(|provider| model.starts_with(&format!("{provider}/")))
        })
    {
        return None;
    }
    // The runtime's, unless its window has reset since: what's known of the agent's accounts then, until read again.
    if let Some(found) = rooms.iter().find(|room| {
        room.agent_id == agent_id
            && Some(&room.model) == model.as_ref()
            && !past(room.resets_at.as_deref(), now)
    }) {
        return Some(Some(Room {
            left: percent(found.left_percent.get()),
            until: found.resets_at.as_deref().map(|at| clock(at, now)),
            account: found.several.then(|| found.account_name.clone()),
        }));
    }
    let accounts: Vec<AccountUsage> = usage
        .map(|usage| &usage.accounts)
        .into_iter()
        .flatten()
        .filter(|account| {
            account.agent_id == agent_id && account.paid_by != AccountStatusPaidBy::Key
        })
        .map(|account| current(account, now))
        .collect();
    if accounts.is_empty() {
        return None;
    }
    let unread = accounts.iter().all(|account| account.windows.is_empty());
    if model.is_none() {
        let of_agent = PlanUsage {
            accounts,
            ..PlanUsage::default()
        };
        if let Some(agent) = plan_of(Some(&of_agent), now).into_iter().next() {
            // Signed out, it has no room to give: the picker says nothing of it, as the runtime starts nothing there.
            if agent.stopped.is_some() {
                return None;
            }
            if agent.unread.is_none() {
                return Some(Some(Room {
                    left: agent.left,
                    until: agent.until,
                    account: agent.account,
                }));
            }
        }
    }
    unread.then_some(None)
}
