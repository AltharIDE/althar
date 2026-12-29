//! Why a push failed, read from what git wrote (packages/runtime/src/store/words/pushFailure.ts): the common refusals each
//! by name, for the window to say in a sentence with its way out, and the server's own one line where it gave one. Hosts
//! word these differently (GitHub, GitLab, Bitbucket, a plain SSH server), so each is matched on the phrases they share.
//! Checked in order: a protected branch before a missing permission, a refused sign-in before either, as their words
//! overlap.

use std::time::Duration;

use althar_git::GitFailure;
use althar_git::said::redacted;
use althar_kit::errors::PushRefusal;
use althar_kit::js::{patterns, trim};

patterns! {
    /// The branch is protected there: GitHub's GH006, GitLab's protected branches, a hook saying so.
    PROTECTED = any_case(r"protected branch|GH006|protected ref");
    /// The sign-in was missing or not taken: no password to give, a key or token refused.
    SIGN_IN = any_case(r"authentication failed|could not read (username|password)|terminal prompts disabled|permission denied \((publickey|password|keyboard-interactive)|HTTP Basic: Access denied|invalid (username|credentials)|returned error: 401|bad credentials|password authentication was removed");
    /// Signed in, but the account may not push there.
    FORBIDDEN = any_case(r"permission to \S+ denied|not allowed to push|permission denied|returned error: 403|(do not|don't) have permission|write access to repository not granted|access denied");
    /// The host couldn't be reached at all.
    UNREACHABLE = any_case(r"could not resolve host|could not resolve hostname|failed to connect to|connection (refused|timed out|reset)|network is unreachable|operation timed out|no route to host|temporary failure in name resolution|name or service not known|nodename nor servname");
    REMOTE = any_case(r"^remote:\s*(.*)$");
    PREFIX = any_case(r"^(GitLab:|error:|GH\d+:)\s*");
    LETTER = any_case(r"[a-z]");
    BEHIND = any_case(r"! \[rejected\].*\((fetch first|non-fast-forward)\)");
    REJECTED = any_case(r"\[remote rejected\][^(]*\(([^)]*)\)");
    NO_ADDRESS = any_case(r"'([^'/\\:]*)' does not appear to be a git repository");
}

/// The first thing the remote said, without git's `remote:` and the host's own prefixes.
fn remote_line(stderr: &str) -> Option<String> {
    stderr.split('\n').find_map(|line| {
        let [_, said] = REMOTE.exec::<2>(trim(line))?;
        let said = PREFIX.without_first(said.unwrap_or_default());
        Some(trim(&said).to_owned()).filter(|said| LETTER.test(said))
    })
}

/// Why a push failed, and what is quoted of it, where git's output says so: none where it says something else, for git's
/// own failure to stand.
pub fn push_failure_of(failed: &GitFailure) -> Option<(PushRefusal, Option<String>)> {
    // What the remote said goes on the card: one that echoes a credential, as in a `remote:` line or a traced header, has it
    // hidden.
    let stderr = redacted(&failed.stderr);
    let said = remote_line(&stderr);
    if PROTECTED.test(&stderr) {
        return Some((PushRefusal::Protected, said));
    }
    if SIGN_IN.test(&stderr) {
        return Some((PushRefusal::Denied, None));
    }
    if FORBIDDEN.test(&stderr) {
        return Some((PushRefusal::Forbidden, said));
    }
    if BEHIND.test(&stderr) {
        return Some((PushRefusal::Behind, None));
    }
    // The remote said no on its own terms, as a hook does: its one line, else git's note of which hook it was.
    if let Some([_, hook]) = REJECTED.exec::<2>(&stderr) {
        let said = said.unwrap_or_else(|| hook.unwrap_or_default().to_owned());
        return Some((PushRefusal::Refused, Some(said)));
    }
    if UNREACHABLE.test(&stderr) {
        return Some((PushRefusal::Unreachable, None));
    }
    // A push address that is no path or URL at all, as one set to DISABLED so nothing goes there.
    if let Some([_, Some(address)]) = NO_ADDRESS.exec::<2>(&stderr) {
        return Some((PushRefusal::NoPushAddress, Some(address.to_owned())));
    }
    // Stopped with no answer: git was likely waiting on a sign-in it had no way to ask for.
    let unanswered = failed.timed_out.is_some();
    unanswered.then_some((PushRefusal::Unanswered, None))
}

/// All git said and how it ended, for a quiet Details: what the sentence leaves out, with no secret in it.
pub fn push_detail_of(failed: &GitFailure) -> String {
    let reason = failed.reason.as_deref().unwrap_or_default();
    let said = [trim(&failed.stderr), trim(reason)].map(redacted);
    let lines = said.into_iter().chain(ended_of(failed));
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

/// How a git command ended, where it failed: past its time, stopped by a signal, or its exit code.
pub fn ended_of(failed: &GitFailure) -> Option<String> {
    let signal = failed.signal.as_deref().filter(|signal| !signal.is_empty());
    match (failed.timed_out, signal, failed.code) {
        (Some(time), ..) => {
            let time = seconds_of(time);
            Some(format!("Stopped waiting after {time} with no answer."))
        }
        (None, Some(signal), _) => Some(format!("Stopped by {signal}.")),
        (None, None, code) => code.map(|code| format!("Exit code {code}.")),
    }
}

/// A time limit in words: a second, 15 seconds, a minute, 2 minutes.
pub fn seconds_of(time: Duration) -> String {
    let seconds = (time.as_millis() + 500) / 1000;
    match seconds {
        0 | 1 => "a second".to_owned(),
        60 => "a minute".to_owned(),
        _ if seconds.is_multiple_of(60) => format!("{} minutes", seconds / 60),
        _ => format!("{seconds} seconds"),
    }
}
