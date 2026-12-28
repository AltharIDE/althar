//! What a reading that failed says in Plan usage: one short line, in fixed words. Never the provider's answer, an address,
//! a status or an error's own words: those go to the log only.

use althar_kit::js::patterns;

/// The agent's own sign-in is gone or refused: the person signs in again.
pub const SIGNED_OUT: &str = "Signed out. Sign in again to read usage.";
/// The provider asked Althar to wait.
pub const RATE_LIMITED: &str = "Rate limited. Tries again later.";
/// Nothing answered.
pub const NO_REPLY: &str = "No reply. Tries again soon.";
/// The provider failed.
pub const PROVIDER_ERROR: &str = "Provider error. Tries again soon.";
/// Any other failure: an answer Althar doesn't know, a moved address, an error it can't name.
pub const UNKNOWN: &str = "Couldn’t read usage.";
/// None has been read.
pub const NOT_YET: &str = "Not read yet.";
/// Claude Code's sign-in wasn't where Althar reads it: a session says its windows instead.
pub const AFTER_TURN: &str = "Not read yet. Shows after its next turn.";
/// There is no sign-in to read it with.
pub const NO_SIGN_IN: &str = "Couldn’t find its sign-in to read usage.";

/// The provider refused a sign-in the agent renews itself, the next time it runs.
pub fn expired(agent: &str) -> String {
    format!("Sign-in expired. {agent} renews it on its next run.")
}

patterns! {
    A_SIGN_IN = any_case(r"not (logged|signed) in|sign in|log in|unauthori[sz]ed|\b40[13]\b|token_expired|auth");
    A_LIMIT = any_case(r"\b429\b|rate.?limit|too many requests");
    THE_NETWORK = any_case(r"didn’t answer|timed? ?out|ETIMEDOUT|ECONNREFUSED|ECONNRESET|ENOTFOUND|EAI_AGAIN|network|stopped (before|listening)");
    AN_ERROR = new(r"\b5\d\d\b");
}

/// A failure, as Plan usage says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageFailure {
    /// Whether the agent's sign-in is what failed.
    pub signed_out: bool,
    /// The short line for it.
    pub said: &'static str,
}

/// A failure in an agent's or a command's own words (Codex's app-server, OpenCode's CLI), as Plan usage says it.
pub fn usage_failure_of(raw: &str) -> UsageFailure {
    let said = if A_SIGN_IN.test(raw) {
        SIGNED_OUT
    } else if A_LIMIT.test(raw) {
        RATE_LIMITED
    } else if THE_NETWORK.test(raw) {
        NO_REPLY
    } else if AN_ERROR.test(raw) {
        PROVIDER_ERROR
    } else {
        UNKNOWN
    };
    UsageFailure {
        signed_out: said == SIGNED_OUT,
        said,
    }
}
