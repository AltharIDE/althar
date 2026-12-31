//! What an errand's step can wait for, and what of it Althar can watch (packages/runtime/src/connections/errands/
//! errandWaits.ts).

use althar_kit::js::{patterns, trim};
use althar_record::json::Json;

use super::taking::MERGE;

patterns! {
    A_TAG = new(r"^\S+ tag \S+$");
    AN_APPROVAL = new(r"^\S+ tag \S+ approval$");
    A_RELEASE = new(r"^\S+ release \S+$");
}

/// What the record tells of a task.
pub const OF_A_TASK: [&str; 3] = ["review_settled", "checks_passed", "lead_done"];

/// Kinds read by the merge line, the pull requests' follower and the watchers of tasks and releases.
pub const WATCHED: [&str; 14] = [
    "task_pull_request",
    "task_merged",
    "merge_line",
    "merge_queue",
    "merge_train",
    "merge_in_flight",
    "checks",
    "required-check-missing",
    "post-merge",
    "run",
    "draft",
    "review_settled",
    "checks_passed",
    "lead_done",
];

/// What a release's step can wait for, by its tool; none for a tool that is no release's.
pub fn of_a_release(tool: &str) -> Option<&'static [&'static str]> {
    Some(match tool {
        "push_tag" => &[
            "task_merged",
            "checks",
            "post-merge",
            "required-check-missing",
        ],
        "approve_release_run" => &["run"],
        "publish_release" => &["draft"],
        _ => return None,
    })
}

/// The kinds a step waits for, in order.
pub(super) fn kinds_of(step: &Json) -> Vec<&str> {
    let Some(Json::List(waits)) = step.get("waits") else {
        return Vec::new();
    };
    waits
        .iter()
        .map(|wait| wait.text_of("kind").unwrap_or_default())
        .collect()
}

/// Each once, in the order they first come.
pub(super) fn once<'a>(kinds: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut each = Vec::new();
    for kind in kinds {
        if !each.contains(&kind) {
            each.push(kind);
        }
    }
    each
}

/// Why nothing of Althar's would ever see this step's waits met; none where something does: the merge line watches a merge
/// kept here by its task (`merge_pull_request` keeps and binds any other itself), the release watcher a release's step by its
/// repository and tag, and any other step only a task's recorded results. Refused as it is kept, so its agent keeps it another
/// way rather than leave it on hold.
pub fn unwatched_step(step: &Json) -> Option<String> {
    let text = |name: &str| step.text_of(name).unwrap_or_default();
    let (tool, target) = (text("tool"), text("target"));
    if tool == MERGE {
        let why = "Althar can’t find a pull request by its title or branch to watch, and a merge kept here isn’t bound to the head the merge line checks. Keep a task’s merge by its task (taskId, target task:<slug>, wait task_pull_request), or, for a pull request that is open already, call merge_pull_request on the person’s message: it keeps the merge errand itself.";
        return (!target.starts_with("task:")).then(|| why.to_owned());
    }
    // How each names what it acts on: the watcher reads its repository from the part before " tag " or " release ".
    let named = match tool {
        "push_tag" => Some((&*A_TAG, "<owner/repo> tag <tag>")),
        "approve_release_run" => Some((&*AN_APPROVAL, "<owner/repo> tag <tag> approval")),
        "publish_release" => Some((&*A_RELEASE, "<owner/repo> release <tag>")),
        _ => None,
    };
    if let Some((shape, says)) = named {
        let asked = |name: &str| {
            step.get("request")
                .and_then(|request| request.text_of(name))
        };
        if !shape.test(trim(target)) || asked("tag").is_none() {
            return Some(format!(
                "A {tool} step targets {says} with request {{tag, …}}: that is how Althar finds what to watch."
            ));
        }
        // A tag has several runs: only the one named tells whether the approval went through or can't.
        if tool == "approve_release_run"
            && asked("workflow").is_none_or(|name| trim(name).is_empty())
        {
            return Some("An approve_release_run step names the workflow whose run waits for the approval (request {tag, workflow, gate?}), as read_release or the repository’s CI files name it: the tag’s other runs say nothing of it.".to_owned());
        }
        return None;
    }
    // A kind Althar doesn't know is refused with the kinds it watches, as it is kept.
    let of_others = |kind: &&str| WATCHED.contains(kind) && !OF_A_TASK.contains(kind);
    let outside = once(kinds_of(step).into_iter().filter(of_others));
    (!outside.is_empty()).then(|| {
        format!(
            "Althar watches {} only for merge_pull_request and release steps (push_tag, approve_release_run, publish_release). A {tool} step can wait only on a task’s result: {}, targeting the task by slug.",
            outside.join(", "),
            OF_A_TASK.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why(step: &str) -> String {
        unwatched_step(&Json::parse(step).unwrap()).unwrap_or_default()
    }

    #[test]
    fn a_merge_is_kept_here_by_its_task_alone() {
        let by_branch = r#"{"tool":"merge_pull_request","target":"meridian/api pull request from release","request":{},"waits":[{"kind":"checks_passed"}]}"#;
        assert!(why(by_branch).contains("can’t find a pull request by its title or branch"));
        let by_link = r#"{"tool":"merge_pull_request","target":"https://github.com/meridian/api/pull/9","head":"abc","branch":"main","request":{},"waits":[{"kind":"checks"}]}"#;
        assert!(why(by_link).contains("call merge_pull_request on the person’s message"));
        let by_task = r#"{"tool":"merge_pull_request","target":"task:release","request":{},"waits":[{"kind":"task_pull_request"}]}"#;
        assert_eq!(why(by_task), "");
    }

    #[test]
    fn a_releases_step_names_its_repository_its_tag_and_the_run_it_approves() {
        let step = |tool: &str, target: &str, request: &str| {
            why(&format!(
                r#"{{"tool":"{tool}","target":"{target}","request":{request},"waits":[{{"kind":"run"}}]}}"#
            ))
        };
        let tag = r#"{"tag":"v0.9.0"}"#;
        assert_eq!(step("push_tag", " meridian/api tag v0.9.0 ", tag), "");
        assert!(step("push_tag", "v0.9.0", tag).contains("targets <owner/repo> tag <tag> with"));
        assert!(step("push_tag", "meridian/api tag v0.9.0", "{}").contains("request {tag, …}"));
        assert_eq!(
            step("publish_release", "meridian/api release v0.9.0", tag),
            ""
        );
        let approval = "meridian/api tag v0.9.0 approval";
        let named = r#"{"tag":"v0.9.0","workflow":"Release"}"#;
        assert_eq!(step("approve_release_run", approval, named), "");
        let blank = r#"{"tag":"v0.9.0","workflow":" "}"#;
        assert!(step("approve_release_run", approval, blank).contains("names the workflow"));
    }

    #[test]
    fn any_other_step_waits_on_a_tasks_results() {
        let step = |kinds: &str| {
            why(&format!(
                r#"{{"tool":"message_lead","target":"retry","request":{{}},"waits":[{kinds}]}}"#
            ))
        };
        assert_eq!(step(r#"{"kind":"lead_done"}"#), "");
        // One Althar doesn't know is refused as it is kept, with the kinds it does.
        assert_eq!(step(r#"{"kind":"tomorrow"}"#), "");
        let said = step(r#"{"kind":"run"},{"kind":"checks"},{"kind":"run"}"#);
        assert!(said.starts_with("Althar watches run, checks only for merge_pull_request"));
    }
}
