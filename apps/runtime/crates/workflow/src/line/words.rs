//! How the merge line says where a merge stands (`rowOf`, `notMerged`, `standsOf`, packages/runtime/src/coordinator/
//! mergeLine.ts): a word its task's card is worked out from, its row on the line's own card, and why a press came back.

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{CodeHost, MergeWays, QueueKind};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::errands::step_words::plain_reason;

use super::look::{Look, Next, On};
use crate::errands::taking::Now;

pub const FAILED: &str = "Not merged: its checks failed.";
const CANCELLED: &str = "Not merged: its checks were cancelled.";
/// Why one its host won't let go of would have come back: it isn't said not to be merged, as its host may still merge it.
pub fn still_set(why: &str, host: &str) -> String {
    let said = why.strip_prefix("Not merged: ").unwrap_or(why);
    let (first, rest) = said.split_at(said.chars().next().map_or(0, char::len_utf8));
    let first = first.to_uppercase();
    format!("{first}{rest} {host} still has it set to merge: take it out on {host}.")
}

const QUEUE: &str = "Not merged: the merge queue sent it back.";
pub const PUSHED: &str = "Not merged: new commits were pushed after you pressed.";
pub const HELD: &str = "Not merged: commits wait for Ship.";
/// Its lead's turn left commits Althar was to send, which wait for the person's push instead.
pub const UNSENT: &str = "Not merged: commits here aren’t on it yet. Push them, then press Merge when checks pass again.";
pub const STACKED: &str = "It’s stacked on another open pull request: merge that one first, or press Merge once its checks pass.";

/// It would merge where its work isn't to go, as into the branch of one beneath it that merged already.
pub fn astray(into: &str, target: &str) -> String {
    format!("Not merged: it goes into {target}, not {into}.")
}

/// A commit's short name.
pub fn short(sha: Option<&str>) -> &str {
    sha.map_or("no commit", |sha| sha.get(..12).unwrap_or(sha))
}

pub fn queue_words(ways: &MergeWays) -> &'static str {
    match ways.queue {
        Some(QueueKind::MergeTrain) => "merge train",
        _ => "merge queue",
    }
}

pub fn ordinal(n: usize) -> String {
    match n {
        1 => "1st".to_owned(),
        2 => "2nd".to_owned(),
        3 => "3rd".to_owned(),
        n => format!("{n}th"),
    }
}

/// Its last stop off, for a sentence to go on from.
pub fn unstopped(said: &str) -> &str {
    said.strip_suffix('.').unwrap_or(said)
}

/// A reason said of a pull request by its name, as said under its row, where the row already names it: "It was closed."
pub fn without_name(reason: &str, name: &str) -> String {
    match reason.find(name) {
        None => reason.to_owned(),
        Some(at) => {
            let it = if at == 0 { "It" } else { "it" };
            let rest = format!("{}{it}{}", &reason[..at], &reason[at + name.len()..]);
            rest.replace(name, "it")
        }
    }
}

/// Why the host's own update of a branch was refused, in a few words, and whether that passes: one that didn't answer, or was
/// busy.
pub fn update_refused(host: &dyn CodeHost, failed: &ConnectorFailed) -> (String, bool) {
    let host = host_name(host);
    let said = match failed.message.as_str() {
        "" => String::new(),
        said => format!(": {said}"),
    };
    match failed.reason {
        Reason::Forbidden => (
            format!(
                "{host} won’t let Althar’s account update its branch (a fork that doesn’t allow edits by maintainers, or a protected branch){said}"
            ),
            false,
        ),
        Reason::Rejected | Reason::NotFound => {
            (format!("{host} refused to update its branch{said}"), false)
        }
        Reason::Unauthorized => (format!("{host} refused Althar’s sign-in"), true),
        _ => (format!("{host} didn’t answer{said}"), true),
    }
}

/// Where a step stands, in one word a task's card says (errand_words.rs): its next move, and for one that waits, on what.
pub fn stands(seen: &Look, first: bool) -> &'static str {
    match seen.next {
        Next::Behind if first => "ahead",
        Next::Behind => "behind",
        Next::Wait(on) => match on {
            On::Queue => "queued",
            On::Checks => "checks",
            On::AutoMerge => "automerge",
            On::Merging => "merging",
            On::Commits => "empty",
            On::ChecksStarting => "wait",
        },
        // One Althar tries again itself goes on.
        Next::Stuck { passing: true } => "wait",
        Next::Stuck { .. } => "stuck",
        // Landed, its step only has to say so: what comes after it goes on.
        Next::Settle if seen.now == Now::Done => "merged",
        Next::Settle => "settle",
        Next::Merge => "merge",
        Next::Auto => "auto",
        Next::Enqueue => "enqueue",
        Next::Update => "update",
        Next::Red { .. } => "red",
        Next::Held => "held",
        Next::Conflict => "conflict",
        // Its host has it until it lets go.
        Next::Withdraw => "wait",
    }
}

/// Why a merge can't go on by itself, for the person, under its pull request: what a press is sent back with, and what any
/// other kept merge's card says beside Merge. None where it goes on.
pub fn not_merged(seen: &Look, branch: &str) -> Option<String> {
    let said = match seen.next {
        Next::Red { .. } if !seen.missing.is_empty() => {
            let names = seen.missing.join(", ");
            return Some(format!(
                "Not merged: {names} didn’t run on its latest commits."
            ));
        }
        Next::Red { queue: true, .. } => QUEUE,
        Next::Red {
            cancelled: true, ..
        } => CANCELLED,
        Next::Red { .. } => FAILED,
        Next::Conflict => return Some(format!("Not merged: it conflicts with {branch}.")),
        Next::Stuck { passing: false } => {
            return Some(format!(
                "Not merged: it can’t be brought up to date with {branch}."
            ));
        }
        Next::Held => HELD,
        Next::Settle if seen.now != Now::Done => {
            let why = plain_reason(Some(&without_name(seen.said(), &seen.name)));
            return Some(format!("Not merged: {why}."));
        }
        Next::Wait(On::Commits) => "Not merged: it has no commits.",
        _ => return None,
    };
    Some(said.to_owned())
}

/// Where a pull request stands in the line, and for one that needs someone, what to do: as its row says it.
pub fn row(seen: &Look) -> (&'static str, Option<String>) {
    let why = || Some(without_name(seen.said(), &seen.name));
    match seen.next {
        Next::Settle if seen.now == Now::Done => ("merged", None),
        Next::Settle => ("sent_back", why()),
        Next::Red { .. } if !seen.missing.is_empty() => {
            let names = seen.missing.join(", ");
            let why = format!(
                "Didn’t run on its latest commits: {names}. It goes back in once they pass."
            );
            ("sent_back", Some(why))
        }
        Next::Red { queue, cancelled } => {
            let why = if queue {
                "The merge queue sent it back. This head waits for you to put it back."
            } else if cancelled {
                "Checks were cancelled. They must run and pass before it merges."
            } else {
                "Checks failed. It goes back in once they pass."
            };
            ("sent_back", Some(why.to_owned()))
        }
        Next::Held => ("waiting", why()),
        Next::Conflict => ("conflict", Some("Its task’s lead settles it.".to_owned())),
        Next::Withdraw => {
            let its = host_name(seen.host.as_ref());
            let why = format!("{its} has it set to merge: Althar is taking it out.");
            ("queued", Some(why))
        }
        Next::Stuck { passing } => {
            let why = match passing {
                true => "Couldn’t be brought up to date just now. Trying again in a few minutes.",
                false => "Can’t be brought up to date. Its task’s lead merges the branch in.",
            };
            ("sent_back", Some(why.to_owned()))
        }
        Next::Enqueue | Next::Wait(On::Queue | On::AutoMerge) => ("queued", None),
        Next::Wait(On::Merging) => {
            let its = host_name(seen.host.as_ref());
            (
                "merging",
                Some(format!("Waiting for {its} to say it merged.")),
            )
        }
        Next::Merge | Next::Auto => ("merging", None),
        Next::Wait(On::Checks | On::ChecksStarting) => ("checks", None),
        Next::Update | Next::Behind | Next::Wait(On::Commits) => ("waiting", None),
    }
}
