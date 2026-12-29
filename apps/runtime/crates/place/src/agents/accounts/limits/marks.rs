//! Whether an account is out of usage now, until when, and how much room its plan has left, by what the store kept of it.

use althar_agents::dates::{date_parse, iso};
use althar_agents::usage::{UsageWindow, WindowKind, left_of, stops_work, tightest_window};
use althar_kit::clock::iso_of_millis;
use althar_record::json::Json;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::Connection;

use super::super::usage::kept_windows;

/// How long an agent whose limit gave no reset time counts as out.
const UNKNOWN_RESET: i64 = 60 * 60 * 1000;

/// Under this share of its tightest window left, an account is nearly out: new steps go elsewhere, as the project's rule
/// says.
pub const NEARLY_OUT: f64 = 5.0;

/// How much room an account's plan has: its tightest window as last read.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    /// Its agent.
    pub agent_id: String,
    /// The account.
    pub account_id: String,
    /// 0 to 100.
    pub left_percent: f64,
    /// When the window starts again, where it says.
    pub resets_at: Option<String>,
    /// Which window it is.
    pub kind: WindowKind,
    /// The agent's name for the window, where it gave one: a model's.
    pub label: Option<String>,
}

impl Room {
    /// Whether there is so little left that a new step steers clear of it.
    pub fn low(&self) -> bool {
        self.left_percent < NEARLY_OUT
    }
}

/// An account that is out: until its reset, if it said, and when it is tried again either way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out {
    /// Its agent.
    pub agent_id: String,
    /// The account.
    pub account_id: String,
    /// The reset it gave, or its plan's exhausted windows do.
    pub resets_at: Option<String>,
    /// When it is tried again.
    pub until: String,
}

/// The reading the store has of an account's plan, and when it was taken.
fn reading(
    connection: &Connection,
    account_id: &str,
) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT windows, observed_at FROM plan_usage_readings WHERE account_id = ?1",
        [account_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Whether an account is out now, and until when: from the turn that reached its limit until the reset its error gave, or,
/// without one, until its exhausted plan windows reset (or for an hour if unknown). It is back before that once it shows
/// that it works (`recovered`).
pub fn out_of(
    connection: &Connection,
    agent_id: &str,
    account_id: &str,
    now: i64,
) -> Result<Option<Out>, ReadError> {
    let latest = first(
        connection,
        "SELECT s.state, s.windows, s.observed_at FROM account_statuses s JOIN principals p ON p.id = s.principal_id
         WHERE p.account_id = ?1 ORDER BY s.observed_at DESC LIMIT 1",
        [account_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    let Some((state, windows, observed_at)) = latest else {
        return Ok(None);
    };
    if state != "limited" {
        return Ok(None);
    }
    let windows = Json::parse(&windows)
        .map_err(|error| ReadError::unreadable("an account's status", error))?;
    let said = match &windows {
        Json::List(windows) => windows.iter().find_map(|window| window.text_of("resetsAt")),
        _ => None,
    };
    let since = date_parse(&observed_at);
    // Some agents report only that usage ran out. PlanUsage already knows the windows; wait until every exhausted plan-wide
    // window has reset, rather than asking the person or retrying during an exhausted week. Expired resets stay in this, so
    // the same reading clears the limit after a restart, instead of inventing another hour.
    let resets_at = match said {
        Some(said) => Some(said.to_owned()),
        None => {
            let kept = match reading(connection, account_id)? {
                Some((windows, _)) => kept_windows(&windows)?,
                None => Vec::new(),
            };
            let mut latest: Option<(i64, String)> = None;
            for one in kept {
                let window = one.window;
                let whole =
                    window.model.is_none() && stops_work(&window) && left_of(&window) <= 0.0;
                let at = window.resets_at.as_deref().and_then(date_parse);
                if let (true, Some(at), Some(said)) = (whole, at, window.resets_at)
                    && since.is_some_and(|since| at > since)
                    && latest.as_ref().is_none_or(|(before, _)| at > *before)
                {
                    latest = Some((at, said));
                }
            }
            latest.map(|(_, said)| said)
        }
    };
    let tried = || {
        since
            .and_then(|since| iso(since + UNKNOWN_RESET))
            .unwrap_or_default()
    };
    let until = resets_at.clone().unwrap_or_else(tried);
    // Marked out, and not yet back by its reset: unless the account has shown since that it works again.
    if until <= iso_of_millis(now) || recovered(connection, account_id, &observed_at, now)? {
        return Ok(None);
    }
    Ok(Some(Out {
        agent_id: agent_id.to_owned(),
        account_id: account_id.to_owned(),
        resets_at,
        until,
    }))
}

/// Whether an account has shown that it works again since it was marked out at `since`, before its reset: the person reset
/// their usage, topped up or changed plan. Either a reading of its plan taken after, whose every window that counts
/// (plan-wide or a model's own, not past its reset) was read after and has room, or a turn that completed on it after. The
/// one rule an out state ends by, so the model list, picking an account, the pickers and the cards agree.
fn recovered(
    connection: &Connection,
    account_id: &str,
    since: &str,
    now: i64,
) -> Result<bool, ReadError> {
    let turn = first(
        connection,
        "SELECT 1 FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
         WHERE s.account_id = ?1 AND d.state = 'completed' AND d.ended_at > ?2 LIMIT 1",
        [account_id, since],
        |_| Ok(()),
    )?;
    if turn.is_some() {
        return Ok(true);
    }
    let Some((windows, observed_at)) = reading(connection, account_id)? else {
        return Ok(false);
    };
    // Every window that limits anything counts, a model's own (Opus's week) too: one still full keeps the account out, as the
    // model it limits can't be offered. One work doesn't stop at (money spent past the plan, Copilot's premium requests) and a
    // window past its reset count for nothing.
    let windows = kept_windows(&windows)?;
    let ahead = |at: &str| date_parse(at).is_some_and(|at| at > now);
    let mut counted = windows
        .iter()
        .filter(|one| stops_work(&one.window))
        .filter(|one| one.window.resets_at.as_deref().is_none_or(ahead))
        .peekable();
    // A window read before the limit says nothing of whether it still holds; none read since says nothing at all.
    let after = date_parse(since);
    Ok(counted.peek().is_some()
        && counted.all(|one| {
            let read_at = date_parse(one.observed_at.as_ref().unwrap_or(&observed_at));
            read_at
                .zip(after)
                .is_some_and(|(read_at, after)| read_at > after)
                && left_of(&one.window) > 0.0
        }))
}

/// What the store kept of an account's usage: whether it is out, and its plan's windows as last read, by which its room is
/// told for any model.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    agent_id: String,
    account_id: String,
    /// Out now.
    pub out: Option<Out>,
    /// None where nothing is read.
    windows: Option<Vec<UsageWindow>>,
}

impl Marks {
    /// Those of an account.
    pub fn of(
        connection: &Connection,
        agent_id: &str,
        account_id: &str,
        now: i64,
    ) -> Result<Self, ReadError> {
        let windows = match reading(connection, account_id)? {
            Some((windows, _)) => {
                let kept = kept_windows(&windows)?.into_iter();
                Some(kept.map(|one| one.window).collect())
            }
            None => None,
        };
        Ok(Self {
            agent_id: agent_id.to_owned(),
            account_id: account_id.to_owned(),
            out: out_of(connection, agent_id, account_id, now)?,
            windows,
        })
    }

    /// Its room, for a model where one is named: a window past its reset has started again. None where nothing is read.
    pub fn room(&self, model: Option<&str>, now: i64) -> Option<Room> {
        let tightest = tightest_window(self.windows.as_ref()?, now, model)?;
        Some(Room {
            agent_id: self.agent_id.clone(),
            account_id: self.account_id.clone(),
            left_percent: left_of(tightest),
            resets_at: tightest.resets_at.clone(),
            kind: tightest.kind,
            label: tightest.label.clone(),
        })
    }
}
