//! What a sign-in that failed says beside its Try again: one short line, in fixed words. Never the agent's own words, an
//! address or an error's text: those are for the log only (`SignInEvent::Failed`'s `detail`).

use althar_kit::js::patterns;

patterns! {
    SUBSCRIPTION = new(r"SUBSCRIPTION_REQUIRED");
    INELIGIBLE = any_case(r"ineligible|onboarding failed");
    DENIED = any_case(r"access_denied|denied access|cancell?ed|not approved");
    IN_USE = any_case(r"EADDRINUSE|already in use");
    STOPPED = any_case(r"stopped (signing in|listening)");
    NETWORK = any_case(r"error sending request|couldn.t (be )?reach|could not (be )?reach|ECONN|ENOTFOUND|EAI_AGAIN|ETIMEDOUT|EHOSTUNREACH|ENETUNREACH|network|dns|(connect|connection|operation|request) timed out|connection (error|failed|refused|reset|closed)");
    LATE = any_case(r"in time|expired|timed? ?out");
}

/// The provider, or the way to it, gave no answer.
pub const NO_REPLY: &str = "No reply. Check the connection.";
/// The person didn't finish it.
pub const TIMED_OUT: &str = "Not finished in time.";
/// The person, or the provider, turned it down.
pub const NOT_APPROVED: &str = "Not approved.";
/// Codex's login listens on one port for the browser: another login there (Codex's own app, a terminal) holds it.
pub const BUSY: &str = "Another sign-in is open. Close it first.";
/// Anything else.
pub const UNKNOWN: &str = "Couldn’t sign in.";

/// The agent went before it was done.
pub fn stopped(agent: &str) -> String {
    format!("{agent} stopped before signing in.")
}

/// The agent never ran.
pub fn not_started(agent: &str) -> String {
    format!("{agent} didn’t start.")
}

/// The account has no plan the agent works on.
pub fn subscription(agent: &str) -> String {
    format!("{agent} needs an eligible subscription on this account.")
}

/// The agent doesn't take the account.
pub fn ineligible(agent: &str) -> String {
    format!("This account can't use {agent}. Sign in with another.")
}

/// A sign-in's failure in the agent's own words, as the person is told it. A connection that timed out is the network's;
/// any other timeout is the person's sign-in left unfinished.
pub fn sign_in_failure_of(agent: &str, raw: &str) -> String {
    if SUBSCRIPTION.test(raw) {
        return subscription(agent);
    }
    if INELIGIBLE.test(raw) {
        return ineligible(agent);
    }
    if DENIED.test(raw) {
        NOT_APPROVED
    } else if IN_USE.test(raw) {
        BUSY
    } else if STOPPED.test(raw) {
        return stopped(agent);
    } else if NETWORK.test(raw) {
        NO_REPLY
    } else if LATE.test(raw) {
        TIMED_OUT
    } else {
        UNKNOWN
    }
    .to_owned()
}
