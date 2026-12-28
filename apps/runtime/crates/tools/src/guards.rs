//! What a session may not call of its role's tools, and why, in the words its agent reads: a helper only what is a
//! helper's, a review from outside only what reads and drafts it, a chat with no project only what is about none. A tool a
//! guard refuses isn't listed to that session, and is refused if it is called all the same.
//!
//! In the TypeScript each area adds its own guard (packages/runtime/src: workflow/reviews/reviews.ts, coordinator/helpers.ts,
//! coordinator/coordinator.ts, workflow/tasks/computerChats.ts); the first that refuses is the one the agent hears. Here
//! they are one, asked in that order, of what the areas know of the session ([`Situation`]).

use crate::catalog::{Role, Tool};

/// Something of a session that couldn't be told.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Untold;

/// What a session is at now, as far as it says which tools it may call: read again for each listing and each call.
#[derive(Clone, Debug)]
pub struct Situation {
    /// The session is a lead's helper, by its thread.
    pub helper: bool,
    /// The helpers of its task at work now, by name, for its lead.
    pub helpers_at_work: Vec<String>,
    /// Its task reviews a pull request from outside the team, with no work of its own and no word yet to run it.
    pub outside_review: Result<bool, Untold>,
    /// Its project is this computer's place for chats with no project.
    pub no_project: bool,
    /// Why its task may not be made a change, where it may not: it isn't a quick one.
    pub not_a_quick_task: Result<Option<String>, Untold>,
}

impl Default for Situation {
    /// A session nothing is refused to.
    fn default() -> Self {
        Self {
            helper: false,
            helpers_at_work: Vec::new(),
            outside_review: Ok(false),
            no_project: false,
            not_a_quick_task: Ok(None),
        }
    }
}

/// Why a session of `role` may not call `tool`, in words for its agent: none where it may.
pub fn refusal(tool: &Tool, role: Role, has_task: bool, at: &Situation) -> Option<String> {
    let lead = role == Role::Lead;
    let no_project = || {
        (at.no_project && !tool.in_chat).then(|| {
            format!(
                "This is a chat with no project: {} isn't one of its tools.",
                tool.name
            )
        })
    };
    if !lead {
        return no_project();
    }
    review(tool, at)
        .or_else(|| helper(tool, has_task, at))
        .or_else(|| quick(tool, at))
        .or_else(no_project)
}

/// A review of someone else's pull request reads it and drafts its review, and nothing else.
fn review(tool: &Tool, at: &Situation) -> Option<String> {
    if tool.in_review {
        return None;
    }
    match at.outside_review {
        Ok(false) => None,
        Ok(true) => Some(format!(
            "This task reviews someone else’s pull request: you read it, with read_pull_request for what it says, and finish it with draft_review, which the person posts. {} isn’t for a review.",
            tool.name
        )),
        Err(Untold) => Some(
            "Althar couldn’t tell whether this task may use that. Try again, or tell the person."
                .to_owned(),
        ),
    }
}

/// A helper ships nothing, asks nothing and starts no helpers; and its lead's report waits for it.
fn helper(tool: &Tool, has_task: bool, at: &Situation) -> Option<String> {
    if at.helper {
        return (!tool.in_helper).then(|| {
            format!(
                "You are a helper: {} isn't yours. Do what you were asked in your folder, and end your turn with your result.",
                tool.name
            )
        });
    }
    if tool.name != "finish_step" || !has_task || at.helpers_at_work.is_empty() {
        return None;
    }
    let names: Vec<String> = (at.helpers_at_work.iter())
        .map(|name| format!("\"{name}\""))
        .collect();
    Some(format!(
        "Your helpers are still at work: {}. Their results come as new turns; wait for them, or stop them with stop_helper, then call finish_step.",
        names.join(", ")
    ))
}

/// Only a quick task is made a change where it stands.
fn quick(tool: &Tool, at: &Situation) -> Option<String> {
    if tool.name != "make_it_a_change" {
        return None;
    }
    match &at.not_a_quick_task {
        Ok(why) => why.clone(),
        Err(Untold) => Some(
            "Althar couldn’t tell whether this task may be made a change. Try again, or tell the person."
                .to_owned(),
        ),
    }
}
