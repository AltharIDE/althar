//! What a task is, as SQL over its row, and what an aside is told of a build (packages/runtime/src/workspace/tasks/kinds.ts
//! and scratch.ts), as far as a brief reads them. Each is the one rule for it, so no two reads tell a task apart another way.

/// What an aside's lead is told where it asks for an install, a build or the project running.
pub const ASIDE_BUILDS: &str = "This is an aside: its copy has nothing installed, and an aside never installs, upgrades dependencies, \
    runs the project's setup or builds, so it answers fast. Answer from what you can read. Where the person's \
    question needs an install, a build, tests run or the project running, tell them it becomes a task, which \
    they make with Make it a task over the composer, then call wait_for_person with that as your question and \
    make_it_a_task true, and end your turn: once they press it, your worktree is set up and you carry on by \
    yourself.";

/// Whether the task `task` (a table alias) is an aside, a chat on Scratch: none is listed or counted as a task.
pub fn aside_in(task: &str) -> String {
    format!("coalesce({task}.shelf, '') = 'scratch'")
}

/// Whether the task `task` (a table alias) is an aside the coordinator started at once with start_task, where it left it:
/// work, which becomes a task by itself as it needs an install or a run. One put on Scratch since, by anyone, stays there.
/// It is marked as it starts; one from before that was is the one the coordinator made on Scratch, which nothing else is but
/// an artifact's chat.
pub fn started_at_once_in(task: &str) -> String {
    let shelved = format!(
        "SELECT max(sh.sequence) FROM record_events sh
    WHERE sh.aggregate_type = 'task' AND sh.aggregate_id = {task}.id AND sh.type = 'task.shelved'"
    );
    let aside = aside_in(task);
    format!(
        "({aside} AND {task}.artifact_chat = 0 AND (EXISTS (SELECT 1 FROM record_events se
      WHERE se.aggregate_type = 'task' AND se.aggregate_id = {task}.id AND se.type = 'task.started_at_once'
        AND se.sequence > coalesce(({shelved}), 0))
    OR EXISTS (SELECT 1 FROM record_events sm JOIN actors sa ON sa.id = sm.actor_id AND sa.agent_id = 'coordinator'
      WHERE sm.sequence = ({shelved}) AND sm.aggregate_revision = 1)))"
    )
}

/// Whether the task `task` (a table alias) is a quick task still: its latest plan says it stays on this computer and ends in
/// nothing, and it has no pull request of its own.
pub fn quick_in(task: &str) -> String {
    format!(
        "(coalesce((SELECT json_extract(qp.parameters, '$.here') = 1
      AND coalesce(json_extract(qp.parameters, '$.end'), '') NOT IN ('draft', 'ready', 'none')
    FROM task_plans qp WHERE qp.task_id = {task}.id AND qp.state IN ('proposed', 'accepted') ORDER BY qp.proposed_at DESC LIMIT 1), 0) = 1
    AND NOT EXISTS (SELECT 1 FROM external_links ql WHERE ql.task_id = {task}.id AND ql.kind = 'change'))"
    )
}
