//! A helper's brief (ADR-087): what it was asked, whole, where it works, and how it ends: its last message is its result.

use crate::state::thread::{Helper, TaskThread};

/// The brief. Started again on a thread it worked on, as after a restart or asked more once its agent went, it holds its
/// thread so far too.
pub(super) fn helper_brief(thread: &TaskThread, helper: &Helper, so_far: Vec<String>) -> String {
    let (cwd, branch) = (&thread.cwd, &thread.branch);
    let change = helper.change.as_ref();
    let place = if helper.copy {
        let change = change.map_or_else(
            || "the task’s change".to_owned(),
            |change| format!("its change “{change}”"),
        );
        let writes = if helper.writes {
            "What you change there is kept as a commit for the lead to bring in once you end: change only what \
            you were asked to, and leave it, committed or not."
        } else {
            "What you change there is thrown away, never brought into the lead’s work: read, run and try what \
            you were asked, and say what you found."
        };
        format!(
            "You work in {cwd}, a copy of your own of {change} as it stood when you started, untracked files \
            too, apart from the lead's work. {writes} Push nothing and open no pull request."
        )
    } else {
        let change = change.map_or_else(
            || "the task’s change".to_owned(),
            |change| format!("its change “{change}”"),
        );
        format!(
            "You work in {cwd}, the worktree of {change}, on {branch}. You're the only one writing there until \
            you end: commit what you change there, in commits of their own with clear messages. Push nothing \
            and open no pull request: the change ships with the person's Ship, after its review."
        )
    };
    let mut said = vec![
        format!("You are a helper in Althar, \"{}\", started by the lead of the task \"{}\" to do one thing in the \
            background while the person keeps talking with the lead. You read nothing of their conversation: \
            what you were asked is below, whole.", helper.name, thread.asked.title),
        place,
        "You can't ask the person anything, and you start no helpers of your own. Where something stops \
            you, say so in your result rather than guess.".to_owned(),
        "When you are done, end your turn with your result, short: what you did or found, with paths and \
            lines, and what you couldn’t do. That last message is what the lead reads, as a new turn.".to_owned(),
        format!("What you were asked:\n\n{}", helper.brief),
    ];
    said.extend(so_far);
    said.join("\n\n")
}
