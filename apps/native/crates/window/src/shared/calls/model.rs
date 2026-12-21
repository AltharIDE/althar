//! What waits on the person, by kind, in the words every place uses for it (`shared/calls/calls.ts`, the folder's `model`): the board's
//! cards, the dock, the bar's preview and the workspace (docs/glossary.md). One word a kind (`kind_words`, re-exported
//! from `shared::tasks::waiting`), so the same call never reads two ways.

use althar_contract::{AnsweredFrom, AttentionRequest, AttentionRequestKind, ClientIdentity};
use althar_words::words;

use crate::shared::tasks::waiting::{Reviewing, is_answered, is_undrafted, kind_words};

/// A call's kind, in its word: an agent's question; out of usage or stuck if it is about a step; else a permission.
pub fn call_kind_of(call: &AttentionRequest) -> &'static str {
    match (call.kind, &call.stuck) {
        (AttentionRequestKind::Question, _) => kind_words::question(),
        (AttentionRequestKind::Checkout, _) => kind_words::checkout(),
        (_, None) => kind_words::permission(),
        (_, Some(stuck)) => match stuck.why.as_str() {
            "usage_limit" => kind_words::limit(),
            "waiting_on_person" => kind_words::waiting(),
            _ => kind_words::stuck(),
        },
    }
}

/// Where an answer was given at the command line, said in place of the computer's name.
pub fn command_line() -> &'static str {
    words().app.conversation.calls.command_line
}

/// Where the person answered a call or a question, where it wasn't in this window: the device they answered on, by the
/// name it was paired by, or the command line. This window is the workspace's own (`here` none), or one on another
/// computer's workspace, its connection that device's; nothing for an answer given here, or from before Althar kept
/// where.
pub fn answered_elsewhere(
    from: Option<&AnsweredFrom>,
    here: Option<&ClientIdentity>,
) -> Option<String> {
    let from = from?;
    let mine = match here {
        None => from.kind.as_str() == "window",
        Some(here) => from.kind.as_str() == here.role.as_str() && from.device_id == here.device_id,
    };
    if mine {
        None
    } else if from.kind.as_str() == "command_line" {
        Some(command_line().to_string())
    } else {
        Some(from.device.clone())
    }
}

/// Where a call waits, in words: its task, or the conversation with the coordinator, for a question the coordinator
/// asks.
pub fn where_of(task_title: Option<&str>) -> String {
    task_title
        .unwrap_or(words().app.conversation.calls.coordinator)
        .to_string()
}

/// A plain task that finished, or a review answered, or one that finished with no draft to post: it waits in Needs you,
/// as Finished, counted as any work ready, until the person settles it (Done) or keeps it for later. Opening it moves
/// nothing.
pub fn is_finished(kind: &str, phase: &str, reviewing: Option<Reviewing>) -> bool {
    (kind == "plain" || (kind == "review" && (is_answered(reviewing) || is_undrafted(reviewing))))
        && phase == "ready"
}

/// Whether a task is the person's to settle with Done or Keep for later: a finished task that isn't a change, or a change
/// that built nothing (Done only), waiting in Needs you or kept for later. A review with a draft only keeps: it settles
/// as its draft is posted.
pub fn is_settleable(kind: &str, phase: &str, nothing_built: Option<bool>) -> bool {
    (kind != "change" || (nothing_built == Some(true) && phase == "ready"))
        && (phase == "ready" || phase == "kept")
}

/// Whether a finished task takes Keep for later: any kind, a prototype or a chat that ends on its branch included,
/// waiting in Needs you and not settled, with no pull request of its own open: that waits on the person on its host,
/// which a kept row doesn't show. Commits held for Ship keep too.
pub fn takes_keep(phase: &str, state: Option<&str>, pull_open: bool) -> bool {
    phase == "ready" && state != Some("done") && state != Some("abandoned") && !pull_open
}

/// What the window says where Done or Keep for later was answered and the task didn't move, by why it didn't.
pub fn unmoved_text() -> althar_words::types::AppConversationCallsUnmoved {
    words().app.conversation.calls.unmoved
}

/// Why a task Done or Keep for later didn't move, as it reads now, where that says so: its pull request open, or a call
/// of it waiting on the person. Under way reads the same for its lead at work, its turn queued, a pull request opening
/// or checks running, so it, and anything else, says only that it stays.
pub fn unmoved_why(phase: &str, pull_open: bool) -> &'static str {
    let text = unmoved_text();
    if pull_open {
        text.pull_open
    } else if phase == "waiting" {
        text.waits
    } else {
        text.other
    }
}

/// `line.replace(/^\s*(?:[-*•]|\d+[.)])\s+/, '')`.
fn without_marker(line: &str) -> &str {
    let rest = line.trim_start();
    let after = if let Some(after) = rest
        .strip_prefix('-')
        .or_else(|| rest.strip_prefix('*'))
        .or_else(|| rest.strip_prefix('•'))
    {
        after
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        match rest[digits..].chars().next() {
            Some('.' | ')') if digits > 0 => &rest[digits + 1..],
            _ => return line,
        }
    };
    let spaced = after.trim_start();
    if spaced.len() < after.len() {
        spaced
    } else {
        line
    }
}

/// What a finished lead's report leaves to the person, in a line: the last line of it that asks, else its last line.
/// None where it said nothing. Bullets and numbers its options come in are dropped.
pub fn ask_of(summary: Option<&str>) -> Option<String> {
    let lines: Vec<&str> = summary
        .unwrap_or("")
        .split('\n')
        .map(|line| without_marker(line).trim())
        .filter(|line| !line.is_empty())
        .collect();
    lines
        .iter()
        .rfind(|line| line.ends_with('?'))
        .or_else(|| lines.last())
        .map(|line| (*line).to_string())
}

/// Whether a settleable task takes Done: a plain one, a change that built nothing, a review answered, or one with no
/// draft to post; a review with a draft settles as it is posted.
pub fn takes_done(kind: &str, reviewing: Option<Reviewing>, nothing_built: Option<bool>) -> bool {
    kind == "plain"
        || nothing_built == Some(true)
        || (kind == "review" && (is_answered(reviewing) || is_undrafted(reviewing)))
}
