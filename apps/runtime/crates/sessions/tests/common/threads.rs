//! A session's thread as the TypeScript has it (`ThreadContext`, packages/runtime/src/sessions/state.ts).

use althar_record::json::Json;
use althar_rt_place::reviewing::Trust;
use althar_rt_sessions::state::thread::{
    Asked, CoordinatorThread, Helper, Merged, RepositoryCopy, ReviewThread, TaskRepository,
    TaskThread, ThreadContext, Why,
};

use super::place::read_as;
use super::support::home::list;

fn text(of: &Json, name: &str) -> String {
    of.text_of(name).unwrap_or_default().to_owned()
}

fn maybe(of: &Json, name: &str) -> Option<String> {
    of.text_of(name).map(str::to_owned)
}

fn is(of: &Json, name: &str) -> bool {
    match of.get(name) {
        None | Some(Json::Null | Json::Bool(false)) => false,
        Some(value) => value.text() != "0",
    }
}

fn something<'a>(of: &'a Json, name: &str) -> Option<&'a Json> {
    of.get(name).filter(|value| **value != Json::Null)
}

pub fn repository(of: &Json) -> TaskRepository {
    TaskRepository {
        name: text(of, "name"),
        role: text(of, "role"),
        worktree: text(of, "worktree"),
        branch: text(of, "branch"),
        branched: is(of, "branched"),
        base_ref: text(of, "baseRef"),
        base_commit: maybe(of, "baseCommit"),
        default_branch: text(of, "defaultBranch"),
        toward: maybe(of, "toward"),
        within: maybe(of, "within"),
        local: is(of, "local"),
        change: maybe(of, "change"),
    }
}

pub fn asked(of: &Json) -> Asked {
    Asked {
        title: text(of, "title"),
        description: text(of, "description"),
        request: maybe(of, "request"),
    }
}

fn task(of: &Json) -> TaskThread {
    TaskThread {
        thread_id: text(of, "threadId"),
        project_id: text(of, "projectId"),
        task_id: text(of, "taskId"),
        asked: asked(of),
        worktree: text(of, "worktree"),
        branch: text(of, "branch"),
        base_ref: text(of, "baseRef"),
        base_commit: maybe(of, "baseCommit"),
        default_branch: text(of, "defaultBranch"),
        repositories: list(of.get("repositories"))
            .iter()
            .map(repository)
            .collect(),
        cwd: text(of, "cwd"),
        review: something(of, "review").map(read_as),
        trust: match of.text_of("trust") {
            Some("safe") => Some(Trust::Safe),
            Some("full") => Some(Trust::Full),
            _ => None,
        },
        helper: something(of, "helper").map(|helper| Helper {
            name: text(helper, "name"),
            brief: text(helper, "brief"),
            change: maybe(helper, "change"),
            copy: is(helper, "copy"),
            copy_of: maybe(helper, "copyOf"),
            writes: is(helper, "writes"),
        }),
    }
}

fn reviewer(of: &Json) -> ReviewThread {
    ReviewThread {
        merged: something(of, "merged").map(|merged| Merged {
            url: text(merged, "url"),
            words: text(merged, "words"),
            only_major: merged.text_of("bringsBack") == Some("major"),
        }),
        thread_id: text(of, "threadId"),
        project_id: text(of, "projectId"),
        task_id: text(of, "taskId"),
        asked: asked(of),
        repositories: list(of.get("repositories"))
            .iter()
            .map(repository)
            .collect(),
        cwd: text(of, "cwd"),
        leads: None,
    }
}

fn coordinator(of: &Json) -> CoordinatorThread {
    let folder = of.get("folder").unwrap();
    let copy = |copy: &Json| RepositoryCopy {
        name: text(copy, "name"),
        path: text(copy, "path"),
        root: text(copy, "root"),
        within: maybe(copy, "within"),
        base: text(copy, "base"),
        hosted: is(copy, "hosted"),
    };
    CoordinatorThread {
        thread_id: text(of, "threadId"),
        project_id: text(of, "projectId"),
        project_name: text(of, "projectName"),
        folder: text(folder, "folder"),
        repositories: list(folder.get("repositories")).iter().map(copy).collect(),
    }
}

/// A session's thread, by its role.
pub fn thread(of: &Json) -> ThreadContext {
    match of.text_of("role") {
        Some("coordinator") => ThreadContext::Coordinator(coordinator(of)),
        Some("reviewer") => ThreadContext::Reviewer(reviewer(of)),
        _ => ThreadContext::Task(Box::new(task(of))),
    }
}

/// Why a brief is written; a start where a case doesn't say.
pub fn why(of: Option<&Json>) -> Why {
    let Some(of) = of else {
        return Why::Start;
    };
    match of.text_of("kind") {
        Some("compaction") => Why::Compaction,
        Some("takeover") => Why::Takeover {
            from: maybe(of, "from"),
        },
        Some("handover") => Why::Handover {
            lost: is(of, "lost"),
        },
        _ => Why::Start,
    }
}
