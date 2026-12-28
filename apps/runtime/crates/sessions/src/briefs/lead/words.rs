//! What a lead's brief says of its helpers, of a quick task, and of its plan.

use althar_agents::paths::join;
use althar_agents::system::System;
use althar_rt_place::task_kinds::ASIDE_BUILDS;
use althar_rt_store::device::this_device;

use super::read::{QuickTask, TaskHelper};
use crate::briefs::scratch_of;
use crate::state::thread::TaskThread;

fn change_of(helper: &TaskHelper) -> &str {
    helper.change.as_deref().unwrap_or("the task’s change")
}

/// Its helpers at work.
pub fn helpers_at_work(helpers: &[TaskHelper]) -> Option<String> {
    let working: Vec<String> = (helpers.iter())
        .filter(|helper| helper.working)
        .map(|helper| format!("\"{}\" on {}", helper.name, change_of(helper)))
        .collect();
    (!working.is_empty()).then(|| format!("Your helpers at work, each on a change it was handed, the only one writing there until it reports; \
        their results come to you as new turns, so don't wait or poll: {}. stop_helper stops one.", working.join(", ")))
}

/// Where a helper's last answer is kept whole, named as coordinator/helpers.ts names it (`resultFile`): its first result,
/// then each answer it was asked for.
fn answer_of(helper: &TaskHelper) -> String {
    let Some(worktree) = &helper.scratch else {
        return String::new();
    };
    let file = match helper.asks {
        0 => format!("{}.md", helper.id),
        asks => format!("{}-{}.md", helper.id, asks + 1),
    };
    let path = join(System::here(), &[&scratch_of(worktree), "helpers", &file]);
    format!(", its last answer whole in {path}")
}

/// Its helpers that ended, and are kept to be asked more.
pub fn helpers_kept(helpers: &[TaskHelper]) -> Option<String> {
    let kept: Vec<String> = (helpers.iter())
        .filter(|helper| !helper.working)
        .map(|helper| {
            let on = if helper.copy { "in a copy of" } else { "on" };
            format!(
                "\"{}\" {on} {}{}",
                helper.name,
                change_of(helper),
                answer_of(helper)
            )
        })
        .collect();
    (!kept.is_empty()).then(|| format!("Your helpers that have ended, kept until this task settles, which ask_helper asks more: {}. \
        stop_helper lets one go.", kept.join("; ")))
}

/// What a quick task's lead is told of it: for trying something out, with nothing of it leaving this computer.
pub fn quick_words(thread: &TaskThread, quick: &QuickTask) -> String {
    let device = this_device();
    let first = thread.repositories.first();
    let scratch = match thread.repositories.as_slice() {
        [only] => format!("its scratch folder, {}", scratch_of(&only.worktree)),
        _ => "each worktree's scratch folder, .althar/scratch".to_owned(),
    };
    let unbranched = thread
        .repositories
        .iter()
        .find(|repository| !repository.branched);
    let writing = match unbranched {
        None => {
            let branch = first.map_or("", |first| first.branch.as_str());
            format!(
                "Writing in the repository is fine: its work is on a branch of its own, {branch}, which stays \
                on {device}. Commit there as on any task."
            )
        }
        Some(repository) => format!(
            "Writing in the repository is fine, committed or not: it has no branch yet, and Althar puts what \
            you change there on a branch of its own, {}, when your turn ends or when you call finish_step, \
            and you carry on there in the same folder. That branch stays on {device}; commit there as on any \
            task.",
            repository.branch
        ),
    };
    let mut said = vec![
        format!("This task is for trying something out: a question, a look around, a prototype. Nothing of it \
            leaves {device}: nothing is pushed, and no pull request opens."),
        format!("Put what you'd throw away, such as prototypes, notes and screenshots, in {scratch}, which git \
            ignores."),
        writing,
        "If the person asks to make it a real change, to keep it, have it reviewed or open a pull request, \
            call make_it_a_change: it gets a title for what it does, a reviewer and a pull request to end in.".to_owned(),
    ];
    if quick.scratch {
        said.push("It is an aside: a quick chat the person opened beside the coordinator's conversation, off the \
            board, so as not to clutter that conversation. You have the coordinator's tools. Where what they \
            ask is work rather than an answer, say so in a line and start on it: once you change the \
            repository it moves to the board by itself, its tab leaves the asides, and the coordinator's \
            conversation notes it.".to_owned());
        said.push(if quick.started { "Nothing is installed in its copy yet. Where the work needs an install, a build, tests run or the \
            project running, call install_dependencies or run_project: it becomes a task at once, with its \
            worktree set up, and you carry on. Never ask the person to press anything for that." } else { ASIDE_BUILDS }.to_owned());
    }
    said.push("When it is done, it waits in their Needs you until they settle it. If they tell you it is done, to \
        keep it for later, or to discard it, call settle_task.".to_owned());
    said.push(
        "Where you changed nothing in the repository, finish_step needs only your summary."
            .to_owned(),
    );
    said.join(" ")
}

/// Its plan, entry by entry.
pub fn plan_words(plan: &[(String, String)]) -> Option<String> {
    let entries: Vec<String> = (plan.iter())
        .map(|(status, content)| format!("- [{status}] {content}"))
        .collect();
    (!entries.is_empty()).then(|| format!("The plan:\n{}", entries.join("\n")))
}
