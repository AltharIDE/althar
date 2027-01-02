//! When what Althar listens to is asked about again (packages/runtime/src/workflow/changes/changeRecords.ts). Times are
//! milliseconds, as JavaScript has them.

/// How long after its last news a pull request is quiet.
pub const QUIET_AFTER: f64 = 10.0 * 60_000.0;

/// How many times less often a quiet one is asked.
pub const QUIET_SLOWER: f64 = 10.0;

/// When something listened to was last asked, and had news.
#[derive(Clone, Copy, Debug)]
pub struct Listened {
    pub now: f64,
    pub polled_at: Option<f64>,
    pub news_at: f64,
    /// How long a turn is.
    pub every: f64,
}

/// Whether a listened change is due to be asked again: every turn while something has happened on it lately, every few turns
/// once it is quiet.
pub fn listen_due(of: &Listened) -> bool {
    let Some(polled_at) = of.polled_at else {
        return true;
    };
    let quiet = of.now - of.news_at >= QUIET_AFTER;
    let every = if quiet {
        of.every * QUIET_SLOWER
    } else {
        of.every
    };
    // Half a turn's slack, so a change asked every turn isn't skipped for a few milliseconds.
    let since = of.now - polled_at;
    // Asked at a time yet to come, by a clock set back since: it is due, rather than quiet until that time comes again.
    since < 0.0 || since >= every - of.every / 2.0
}
