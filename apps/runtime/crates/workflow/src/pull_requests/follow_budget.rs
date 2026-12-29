//! What following every open pull request may ask of a code host (ADR-081; packages/runtime/src/workflow/pullRequests/
//! followBudget.ts): at most a fifth of what the host allows an hour, and less as what is left falls. Measured by the
//! host's own headers where it sends them, and by what Althar itself asked in the last hour where it sends none. Pure: the
//! clock and the host's answers come in as arguments, so the rule can be tested. Times and paces are milliseconds as
//! JavaScript has them, where a pace may be without end.

use std::collections::HashMap;

use althar_connectors::dates::date_parse;
use althar_connectors::http::Allowance;
use althar_connectors::model::Product;
use althar_connectors::products::product_info;

pub const HOUR: f64 = 3_600_000.0;

/// The share of a host's hourly allowance that following may use: one in this many.
pub const SHARE: f64 = 5.0;

/// What a service that isn't a code host is taken to allow an hour, where it doesn't say.
const FALLBACK: f64 = 1_000.0;

/// What the host allows an hour: by its headers where it sends them, else by what is usual for it, as its adapter says
/// (`Hosting::allowance`). A header that is a minute's figure, as GitLab's is whatever period its administrator set, is
/// scaled to an hour.
pub fn allowed_an_hour(product: Product, allowance: Option<&Allowance>) -> f64 {
    let hosting = product_info(product.as_str()).and_then(|info| info.hosting);
    let usual = hosting.map(|hosting| hosting.allowance);
    let limit = allowance.and_then(|said| said.limit).map(|limit| limit.0);
    match limit.filter(|limit| *limit > 0.0) {
        None => usual.map_or(FALLBACK, |usual| f64::from(usual.hourly)),
        Some(limit) if usual.is_some_and(|usual| usual.per_minute) => limit * 60.0,
        Some(limit) => limit,
    }
}

/// How many requests following may spend an hour on this host.
pub fn cap_of(product: Product, allowance: Option<&Allowance>) -> f64 {
    (allowed_an_hour(product, allowance) / SHARE).floor()
}

/// How many times slower following goes as the host's allowance falls, by the share it says is left: 1 while half is, then
/// 2, 4 and 8, and none at all (infinity) in the last 5%, until it renews. Without headers there is nothing to back off
/// from, and the cap alone holds. What was said before the host's reset is stale after it: the allowance has renewed, and
/// the next request finds out how much is left.
pub fn easing(allowance: Option<&Allowance>, now: f64) -> f64 {
    let Some(said) = allowance else { return 1.0 };
    let (Some(limit), Some(remaining)) = (said.limit, said.remaining) else {
        return 1.0;
    };
    let reset = said.reset_at.as_deref().and_then(date_parse);
    if limit.0 <= 0.0 || reset.is_some_and(|reset| reset as f64 <= now) {
        return 1.0;
    }
    match remaining.0 / limit.0 {
        left if left >= 0.5 => 1.0,
        left if left >= 0.3 => 2.0,
        left if left >= 0.15 => 4.0,
        left if left >= 0.05 => 8.0,
        _ => f64::INFINITY,
    }
}

/// What was spent on each connection, hour by hour.
#[derive(Default)]
pub struct Spending(HashMap<String, Vec<(f64, f64)>>);

impl Spending {
    fn within(&mut self, connection_id: &str, now: f64) -> &mut Vec<(f64, f64)> {
        let spent = self.0.entry(connection_id.to_owned()).or_default();
        spent.retain(|(at, _)| now - at < HOUR);
        spent
    }

    /// Notes that `cost` requests were asked of the connection's host at `now`.
    pub fn spend(&mut self, connection_id: &str, cost: f64, now: f64) {
        if cost > 0.0 {
            self.within(connection_id, now).push((now, cost));
        }
    }

    /// How many were asked in the hour up to `now`.
    pub fn spent_in(&mut self, connection_id: &str, now: f64) -> f64 {
        let spent = self.within(connection_id, now);
        spent.iter().map(|(_, cost)| cost).sum()
    }

    /// How many more following may ask of the connection's host now; 0 or less, none.
    pub fn room(
        &mut self,
        connection_id: &str,
        product: Product,
        allowance: Option<&Allowance>,
        now: f64,
    ) -> f64 {
        cap_of(product, allowance) - self.spent_in(connection_id, now)
    }
}

/// How long the list of a project's open pull requests waits between reads, at the least.
pub const LIST_EVERY: f64 = 5.0 * 60_000.0;

/// What a repository's list waits by.
#[derive(Clone, Copy, Debug)]
pub struct Pace<'a> {
    pub product: Product,
    pub allowance: Option<&'a Allowance>,
    /// What the last round of reading the repository took.
    pub cost: f64,
    /// How many repositories, in every project, share the connection's cap.
    pub shared: usize,
    pub now: f64,
}

/// How long a repository's list waits before it is read again: five minutes, grown to fit the cap when reading it and the
/// checks it leads to cost more than the cap lets in an hour at that pace, and by how much the host's allowance has fallen.
pub fn list_every(pace: Pace<'_>) -> f64 {
    let cap = cap_of(pace.product, pace.allowance).max(1.0);
    // A round at this pace uses `cost` of the cap's share for this repository; the pace is slow enough that all of them fit.
    let fitted = HOUR * pace.cost.max(1.0) * (pace.shared as f64).max(1.0) / cap;
    LIST_EVERY.max(fitted) * easing(pace.allowance, pace.now)
}

/// How long a failed run's checks are read again at its unchanged head: a day.
pub const FAILED_READ_FOR: f64 = 24.0 * HOUR;
