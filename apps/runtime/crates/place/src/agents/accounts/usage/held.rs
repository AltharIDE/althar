//! What is held of an account's plan, and how the store keeps it: its last reading, whole, and its week as it moves.

use std::collections::BTreeMap;

use althar_agents::dates::{date_parse, iso};
use althar_agents::registry::PaidBy;
use althar_agents::usage::{UsageSource, UsageWindow, WindowKind};
use althar_record::json::Json;
use althar_record::{Writing, set, sql};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::UsageFaultKind;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

/// A window as it is held: with when it was read, as an account's windows may come from a session and its endpoint at
/// different times.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Dated {
    #[serde(flatten)]
    pub window: UsageWindow,
    pub observed_at: String,
}

/// A window as it was kept: one from before windows had a time of their own has none.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeptWindow {
    #[serde(flatten)]
    pub window: UsageWindow,
    #[serde(default)]
    pub observed_at: Option<String>,
}

/// How each provider of an account is paid, by its id: none where Althar can't tell.
pub type Paid = BTreeMap<String, Option<PaidBy>>;

/// What went wrong with a reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fault {
    pub kind: UsageFaultKind,
    /// The short line the person reads.
    pub message: String,
}

/// What is held of an account.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Held {
    pub agent_id: String,
    pub source: Option<UsageSource>,
    pub plan: Option<String>,
    pub windows: Vec<Dated>,
    /// When the newest of its windows was read.
    pub observed_at: Option<String>,
    pub fault: Option<Fault>,
    /// How the account is paid for where the agent's status can't say (OpenCode's can't, by account).
    pub paid_by: Option<PaidBy>,
    /// Why it has no reading, where the agent reports none anyone can read: said calmly, not a fault.
    pub no_reading: Option<String>,
    /// For an agent whose providers each have a sign-in (OpenCode): how each listed is paid.
    pub providers: Option<Paid>,
}

/// What tells one of an account's windows from its others.
pub(super) fn key_of(window: &UsageWindow) -> (WindowWord, Option<String>) {
    (window_word(window.kind), window.label.clone())
}

type WindowWord = &'static str;

fn window_word(kind: WindowKind) -> WindowWord {
    match kind {
        WindowKind::FiveHour => "five_hour",
        WindowKind::Weekly => "weekly",
        WindowKind::Monthly => "monthly",
        WindowKind::Other => "other",
    }
}

/// Windows read together, each with when they were.
pub(super) fn dated(windows: &[UsageWindow], observed_at: &str) -> Vec<Dated> {
    let one = |window: &UsageWindow| Dated {
        window: window.clone(),
        observed_at: observed_at.to_owned(),
    };
    windows.iter().map(one).collect()
}

/// Whether a reset time has passed: the window it belongs to has started again.
pub(super) fn past(resets_at: Option<&str>, now: i64) -> bool {
    resets_at.and_then(date_parse).is_some_and(|at| at <= now)
}

/// The windows a reading was kept with; refused where they can't be read. One of a kind this Althar doesn't know, kept by
/// a newer one, is left out, and the account's others still count.
pub(crate) fn kept_windows(kept: &str) -> Result<Vec<KeptWindow>, ReadError> {
    let kept: Vec<serde_json::Value> = serde_json::from_str(kept)
        .map_err(|error| ReadError::unreadable("a plan's windows", error))?;
    let known = kept
        .into_iter()
        .filter_map(|window| serde_json::from_value(window).ok());
    Ok(known.collect())
}

/// The words of a source, as the store and the view have it.
pub(super) fn source_word(source: UsageSource) -> &'static str {
    match source {
        UsageSource::Acp => "acp",
        UsageSource::AcpExtension => "acp_extension",
        UsageSource::Agent => "agent",
        UsageSource::Endpoint => "endpoint",
    }
}

fn source_of(word: &str) -> Option<UsageSource> {
    let all = [
        UsageSource::Acp,
        UsageSource::AcpExtension,
        UsageSource::Agent,
        UsageSource::Endpoint,
    ];
    all.into_iter().find(|source| source_word(*source) == word)
}

/// What the store kept of the accounts' last readings, by account.
pub(super) fn kept(connection: &Connection) -> Result<Vec<(String, Held)>, ReadError> {
    let kept = rows(
        connection,
        "SELECT account_id, agent_id, source, plan, windows, observed_at FROM plan_usage_readings",
        [],
        |row| {
            let source: String = row.get(2)?;
            let held = Held {
                agent_id: row.get(1)?,
                source: source_of(&source),
                plan: row.get(3)?,
                observed_at: row.get(5)?,
                ..Held::default()
            };
            Ok((row.get::<_, String>(0)?, held, row.get::<_, String>(4)?))
        },
    )?;
    let one = |(id, held, windows): (String, Held, String)| {
        let read_at = held.observed_at.clone().unwrap_or_default();
        // Each with its own time, as kept; one kept before windows had their own, with the reading's.
        let dated = |one: KeptWindow| Dated {
            window: one.window,
            observed_at: one.observed_at.unwrap_or_else(|| read_at.clone()),
        };
        let windows = kept_windows(&windows)?.into_iter().map(dated).collect();
        Ok((id, Held { windows, ..held }))
    };
    kept.into_iter().map(one).collect()
}

/// Keeps what is held of an account now.
pub(super) fn keep(writing: &Writing<'_>, account_id: &str, next: &Held) -> Result<(), ActError> {
    let key = next.paid_by == Some(PaidBy::Key);
    if !key {
        keep_week(writing, account_id, &next.windows)?;
    }
    // A key has no windows, nor a plan nothing reads now (Copilot's, where its SDK's server can't answer; OpenCode Go
    // connected without the Console sign-in its usage is read through): one read before no longer steers work, nor says it
    // is on one (SignIns).
    if key || (next.no_reading.is_some() && next.windows.is_empty()) {
        writing.run(
            sql!("DELETE FROM plan_usage_readings WHERE account_id = ?1"),
            [account_id],
        )?;
        return Ok(());
    }
    let (Some(source), Some(observed_at)) = (next.source, &next.observed_at) else {
        return Ok(());
    };
    if next.windows.is_empty() {
        return Ok(());
    }
    let windows = serde_json::to_string(&next.windows)
        .and_then(|windows| Json::parse(&windows))
        .map_err(|error| ReadError::unreadable("a plan's windows", error))?;
    writing.run(
        sql!(
            "INSERT INTO plan_usage_readings (account_id, agent_id, source, plan, windows, observed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (account_id) DO UPDATE SET agent_id = excluded.agent_id, source = excluded.source,
               plan = excluded.plan, windows = excluded.windows, observed_at = excluded.observed_at"
        ),
        params![
            account_id,
            next.agent_id,
            source_word(source),
            next.plan,
            windows.text(),
            observed_at
        ],
    )?;
    Ok(())
}

/// A week as it was kept.
#[derive(PartialEq)]
struct Week {
    used_percent: f64,
    resets_at: Option<String>,
}

/// The account's week, kept as it moves (ADR-084): a task's share of it is the rise between two of these, put on the turns
/// that ran on the account then. Only the plan's own week, every model's: a reading that carries only a model's week, or
/// extra usage's (a rate-limit event near that limit), would put another window in the series. A week that hasn't moved
/// keeps where it started standing still and its latest reading, so a task that runs after a quiet stretch has a reading
/// from just before it.
fn keep_week(writing: &Writing<'_>, account_id: &str, windows: &[Dated]) -> Result<(), ActError> {
    let own = |one: &&Dated| {
        let window = &one.window;
        window.kind == WindowKind::Weekly
            && window.spend != Some(true)
            && window.label.is_none()
            && window.model.is_none()
    };
    let Some(week) = windows.iter().find(own) else {
        return Ok(());
    };
    let Some(observed_at) = date_parse(&week.observed_at).and_then(iso) else {
        return Ok(());
    };
    let mut before = writing.read(|connection| {
        let kept = rows(
            connection,
            "SELECT used_percent, resets_at, observed_at FROM plan_usage_weeks WHERE account_id = ?1
             ORDER BY observed_at DESC LIMIT 2",
            [account_id],
            |row| {
                let week = Week {
                    used_percent: row.get(0)?,
                    resets_at: row.get(1)?,
                };
                Ok((week, row.get::<_, String>(2)?))
            },
        );
        Ok::<_, ActError>(kept?.into_iter())
    })?;
    let now = Week {
        used_percent: week.window.used_percent,
        resets_at: week.window.resets_at.clone(),
    };
    if let Some((last, last_at)) = before.next() {
        if observed_at <= last_at {
            return Ok(());
        }
        // Standing still since a reading that already repeats the one before: that one moves up to now.
        let repeats = before.next().is_some_and(|(before, _)| before == last);
        if last == now && repeats {
            writing.run(
                sql!(
                    "UPDATE plan_usage_weeks SET observed_at = ?1 WHERE account_id = ?2 AND observed_at = ?3"
                ),
                params![observed_at, account_id, last_at],
            )?;
            return Ok(());
        }
    }
    writing.insert(&set!("plan_usage_weeks";
        "account_id" => account_id.to_owned(),
        "used_percent" => now.used_percent,
        "resets_at" => now.resets_at,
        "observed_at" => observed_at,
    ))?;
    Ok(())
}

/// Whether an account was last said to be out of usage (`Limits`): a session's error, or a reading.
pub(super) fn limited(connection: &Connection, account_id: &str) -> Result<bool, ReadError> {
    let state: Option<String> = connection
        .query_row(
            "SELECT s.state FROM account_statuses s JOIN principals p ON p.id = s.principal_id
             WHERE p.account_id = ?1 ORDER BY s.observed_at DESC LIMIT 1",
            [account_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(state.as_deref() == Some("limited"))
}

/// Whether a turn is at work on an account now.
pub(super) fn working(connection: &Connection, account_id: &str) -> Result<bool, ReadError> {
    let found = connection
        .query_row(
            "SELECT 1 FROM provider_sessions s JOIN turn_deliveries d ON d.provider_session_id = s.id
             WHERE s.account_id = ?1 AND d.state IN ('pending', 'delivered') LIMIT 1",
            [account_id],
            |_| Ok(()),
        )
        .optional()?;
    Ok(found.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_a_window_a_newer_althar_kept() {
        let kept = r#"[
            {"kind":"quarterly","usedPercent":100,"resetsAt":null},
            {"kind":"weekly","usedPercent":40,"resetsAt":null,"observedAt":"2026-11-02T09:00:00.000Z"}
        ]"#;
        let kinds: Vec<_> = (kept_windows(kept).unwrap().iter())
            .map(|one| (one.window.kind, one.observed_at.is_some()))
            .collect();
        assert_eq!(kinds, [(WindowKind::Weekly, true)]);
        assert_eq!(kept_windows(r#"[{"kind":"quarterly"}]"#).unwrap().len(), 0);
        assert!(kept_windows("no windows").is_err());
    }
}
