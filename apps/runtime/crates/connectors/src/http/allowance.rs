//! What a service lets an account ask of it, as its headers say.

use althar_kit::js::trim;
use serde::{Deserialize, Serialize};

use super::fetch::Headers;
use crate::dates::{date_parse, iso};
use crate::json::{Num, number_in};

/// What a service lets an account ask of it, as far as Althar knows: the requests it counted against the account since this
/// connection began, and, where the service says so in its headers, how many it allows an hour, how many are left and when
/// that renews. A 304 isn't counted where the service doesn't count one (GitHub's), so asking "anything new?" costs nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Allowance {
    /// How many it counted.
    #[serde(default)]
    pub counted: u64,
    /// How many it allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Num>,
    /// How many are left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining: Option<Num>,
    /// When the allowance renews, as ISO 8601.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<String>,
}

impl Allowance {
    /// Counts an answer, and takes what its headers say of the rest.
    pub(super) fn count(&mut self, free: bool, headers: &Headers, now: i64) {
        self.counted += u64::from(!free);
        let said = allowance_headers(headers, now);
        self.limit = said.limit.or(self.limit);
        self.remaining = said.remaining.or(self.remaining);
        self.reset_at = said.reset_at.or(self.reset_at.take());
    }
}

/// The number the first of these headers that has one says.
fn number_header(headers: &Headers, names: &[&str]) -> Option<f64> {
    let number = |name: &&str| {
        let value = headers.get(name)?;
        (!trim(&value).is_empty()).then(|| number_in(&value))?
    };
    names.iter().find_map(number)
}

/// `new Date(at).toISOString()`, of a time that may have a fraction.
fn iso_date(at: f64) -> Option<String> {
    const FURTHEST: f64 = 8.64e15;
    (at.abs() <= FURTHEST).then(|| iso(at.trunc() as i64))?
}

fn quota_reset_at(headers: &Headers, now: i64) -> Option<String> {
    let reset = number_header(headers, &["x-ratelimit-reset", "ratelimit-reset"])?;
    // A time in seconds since the epoch (GitHub's, GitLab's), or the seconds left (Bitbucket's).
    if reset < 1_000_000_000.0 {
        iso_date(now as f64 + reset * 1000.0)
    } else {
        iso_date(reset * 1000.0)
    }
}

/// The numbers a service's rate-limit headers carry, under either of the names services use.
pub fn allowance_headers(headers: &Headers, now: i64) -> Allowance {
    let number = |names: &[&str]| number_header(headers, names).map(Num);
    Allowance {
        counted: 0,
        limit: number(&["x-ratelimit-limit", "ratelimit-limit"]),
        remaining: number(&["x-ratelimit-remaining", "ratelimit-remaining"]),
        reset_at: quota_reset_at(headers, now),
    }
}

althar_kit::js::patterns! {
    /// `Retry-After` as seconds to wait.
    SECONDS = new(r"^\d+$");
    /// `Retry-After` as an HTTP date, which starts with a weekday.
    WEEKDAY = any_case(r"^[a-z]{3}");
}

/// When a rate-limited call may be tried again, from whichever header the service sends.
pub(super) fn retry_at_of(headers: &Headers, now: i64) -> Option<String> {
    let after = |after: String| {
        if SECONDS.test(&after) {
            iso_date(now as f64 + number_in(&after)? * 1000.0)
        } else if WEEKDAY.test(&after) {
            iso(date_parse(&after)?)
        } else {
            None
        }
    };
    if let Some(at) = headers.get("retry-after").and_then(after) {
        return Some(at);
    }
    // Linear's resets are times in milliseconds since the epoch: of the endpoint's own limit, of all requests, or of
    // complexity.
    let linear = [
        "x-ratelimit-endpoint-requests-reset",
        "x-ratelimit-requests-reset",
        "x-ratelimit-complexity-reset",
    ];
    quota_reset_at(headers, now).or_else(|| iso_date(number_header(headers, &linear)?))
}
