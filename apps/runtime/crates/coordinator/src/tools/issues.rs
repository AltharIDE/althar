//! The issues a task comes from, as the coordinator, or another task's lead, ties them (`draftedIssues`, `setPartOf` and
//! `addIssue`, packages/runtime/src/coordinator/coordinator.ts): read before a task drafted from them is made, one more
//! added to a task there is, and whether it does only part of one.

use althar_kit::js;
use althar_rt_place::connections::IssueRead;
use althar_rt_store::reads::first;
use althar_rt_workflow::changes::issue_parts::Whose;
use althar_rt_workflow::changes::{IssueLink, issues_of};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use futures_util::stream::{self, StreamExt as _, TryStreamExt as _};

use super::planner::{Planner, Planning, parent_of, text};

/// How many of the issues a task comes from are read at once.
const READING: usize = 4;

/// An issue a task is drafted from: as its tracker has it, and whether the task does only part of it.
#[derive(Clone, Debug)]
pub(super) struct From {
    pub read: IssueRead,
    pub part_of: bool,
}

/// The issues a drafted task comes from, each once, in the order given: `issue` first, then `issues`; each with whether it
/// does only part of it.
fn drafted_issues(given: &Json) -> Vec<(String, bool)> {
    let part = |one: &Json| matches!(one.field("part_of"), Some(Json::Bool(true)));
    let first = text(given, "issue").map(|issue| (issue.to_owned(), part(given)));
    let others = given.field("issues").and_then(Json::array);
    let others = others.unwrap_or_default().iter().filter_map(|one| {
        let named = one.text().map(|issue| (issue.to_owned(), false));
        named.or_else(|| Some((text(one, "issue")?.to_owned(), part(one))))
    });
    let mut all: Vec<(String, bool)> = Vec::new();
    for (issue, part) in first.into_iter().chain(others) {
        let lower = js::trim(&issue).to_lowercase();
        let again = |(other, _): &(String, bool)| js::trim(other).to_lowercase() == lower;
        if !lower.is_empty() && !all.iter().any(again) {
            all.push((issue, part));
        }
    }
    all
}

/// Where a drafted task comes from, as its line says it: `, from DEV-1 and part of DEV-2`; empty for no issue.
pub(super) fn from_words(issues: &[From]) -> String {
    let keys = |part: bool| {
        let its = issues.iter().filter(move |one| one.part_of == part);
        its.map(|one| one.read.issue.key.as_str())
            .collect::<Vec<_>>()
    };
    let list = |how: &str, keys: &[&str]| match keys {
        [] => None,
        [one] => Some(format!("{how} {one}")),
        [others @ .., last] => Some(format!("{how} {} and {last}", others.join(", "))),
    };
    let said = [list("from", &keys(false)), list("part of", &keys(true))];
    let said: Vec<String> = said.into_iter().flatten().collect();
    match said.is_empty() {
        true => String::new(),
        false => format!(", {}", said.join(" and ")),
    }
}

impl Planner {
    /// The issues a task is drafted from, read before it is made, so one no tracker has makes no task; one named twice, by its
    /// key and its link, once.
    pub(super) async fn issues_named(
        &self,
        access: &Access,
        given: &Json,
    ) -> Result<Vec<From>, Failure> {
        let reading = drafted_issues(given)
            .into_iter()
            .map(|(named, part_of)| async move {
                let read = self
                    .moves
                    .changes
                    .read_issue(&access.project_id, &named)
                    .await;
                let read = read.map_err(|_| {
                    Failure::Refused(format!(
                        "Althar can't read {named}. Draft the task without it, or check the link."
                    ))
                })?;
                Ok::<_, Failure>(From { read, part_of })
            });
        let reading: Vec<_> = reading.collect();
        let read: Vec<From> = stream::iter(reading)
            .buffered(READING)
            .try_collect()
            .await?;
        let mut tied: Vec<From> = Vec::new();
        for one in read {
            let is = |other: &From| {
                other.read.product == one.read.product
                    && other.read.issue.reference == one.read.issue.reference
            };
            if !tied.iter().any(is) {
                tied.push(one);
            }
        }
        Ok(tied)
    }

    /// Ties a task just drafted to the issues it comes from.
    pub(super) async fn ties(
        &self,
        access: &Access,
        task_id: &str,
        issues: &[From],
    ) -> Result<(), Failure> {
        for one in issues {
            let of = (access.project_id.as_str(), task_id);
            let tied = self.moves.changes.attach_issue(of, one.read.clone()).await;
            tied.map_err(|error| self.failed(error))?;
            if one.part_of {
                let which = Whose::Named(one.read.issue.reference.clone());
                let set = self
                    .moves
                    .changes
                    .set_issue_parts(task_id, true, which)
                    .await;
                set.map_err(|error| self.failed(error))?;
            }
        }
        Ok(())
    }

    async fn its_issues(&self, task_id: &str) -> Result<Vec<IssueLink>, Failure> {
        let task_id = task_id.to_owned();
        self.read(move |connection| issues_of(connection, &task_id))
            .await
    }

    /// Whether a task does only part of an issue it came from, as that issue's switch says: merged, the issue is commented
    /// on, not closed.
    async fn sets_part(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let slug = &task.slug;
        let all = self.its_issues(&task.id).await?;
        let keys = |of: &str| {
            let keys: Vec<&str> = all.iter().map(|one| one.key.as_str()).collect();
            keys.join(of)
        };
        if all.is_empty() {
            return Err(Failure::Refused(format!(
                "{slug} didn't come from an issue: there is nothing to set."
            )));
        }
        let picked = match text(&given, "issue") {
            None => None,
            Some(issue) => {
                let its: Vec<&IssueLink> = all.iter().filter(|one| one.is_named(issue)).collect();
                let [one] = its[..] else {
                    let urls: Vec<&str> = its.iter().map(|one| one.url.as_str()).collect();
                    return Err(Failure::Refused(match urls.is_empty() {
                        false => format!(
                            "{slug} came from more than one {issue}, on different trackers: name the one you mean by its link, {}.",
                            urls.join(" or ")
                        ),
                        true => {
                            format!(
                                "{slug} didn't come from {issue}: it came from {}.",
                                keys(", ")
                            )
                        }
                    }));
                };
                Some(one)
            }
        };
        let part = matches!(given.field("part_of"), Some(Json::Bool(true)));
        let which = picked.map_or(Whose::Each, |one| Whose::Named(one.id.clone()));
        let set = self
            .moves
            .changes
            .set_issue_parts(&task.id, part, which)
            .await;
        set.map_err(|error| self.failed(error))?;
        self.moves.changes.issues_changed(&task.id);
        // Said for the one named, or for its only issue; for all of several, by their keys.
        let which = match (picked, &all[..]) {
            (Some(one), _) => one.key.clone(),
            (None, [_]) => "its issue".to_owned(),
            (None, _) => keys(" and "),
        };
        let does = if part {
            "does only part of"
        } else {
            "does all of"
        };
        let how = format!("{does} {which}");
        let what = format!("“{}” {how} now", task.title);
        let here = format!("set this task as one that {how}");
        self.said_on(&access, &given, &task, (what, &here)).await?;
        let then = match part {
            true => "as its pull request merges, Althar comments on the issue and leaves it open",
            false => "its pull request merging closes the issue",
        };
        Ok(Answer::Text(format!("{slug} {how} now: {then}.")))
    }

    /// Ties a task to another issue it comes from, on any tracker, beside those it came from already: its card and thread show
    /// it, its pull request names it, and its merge closes it, or comments where it does only part. One added to a task under
    /// way moves to In Progress too.
    async fn adds_issue(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let Some(named) = text(&given, "task").or(parent_of(&access)) else {
            return Err(Failure::Refused(
                "Name the task: its slug, as list_tasks shows it.".to_owned(),
            ));
        };
        let task = self.task_of(&access, named).await?;
        let slug = &task.slug;
        let issue = text(&given, "issue").unwrap_or_default();
        let read = self
            .moves
            .changes
            .read_issue(&access.project_id, issue)
            .await;
        let read = read.map_err(|unread| Failure::Refused(unread.refusal(issue)))?;
        let (key, title) = (read.issue.key.clone(), read.issue.title.clone());
        let (product, reference) = (read.product, read.issue.reference.clone());
        // By the tie, not its key: another tracker's issue of this task may share it.
        let is = |one: &IssueLink| one.product == product.as_str() && one.reference == reference;
        let again = self.its_issues(&task.id).await?.iter().any(is);
        let of = (access.project_id.as_str(), task.id.as_str());
        let tied = self.moves.changes.attach_issue(of, read).await;
        tied.map_err(|error| self.failed(error))?;
        let part = match given.field("part_of") {
            Some(Json::Bool(part)) => Some(*part),
            _ => None,
        };
        let all = self.its_issues(&task.id).await?;
        if let (Some(part), Some(tie)) = (part, all.iter().find(|one| is(one))) {
            let which = Whose::Named(tie.id.clone());
            let set = self
                .moves
                .changes
                .set_issue_parts(&task.id, part, which)
                .await;
            set.map_err(|error| self.failed(error))?;
        }
        // An open pull request names it, and its tracker links back to it, as one opened now would.
        self.moves.changes.issues_changed(&task.id);
        if again {
            let now = match part {
                None => "",
                Some(true) => ": it does only part of it now",
                Some(false) => ": it does all of it now",
            };
            return Ok(Answer::Text(format!(
                "{slug} came from {key} already{now}."
            )));
        }
        // A task whose work has begun moves it as it moved the others; one not started moves each as it starts.
        let id = task.id.clone();
        let begun = self.read(move |connection| {
            let begun = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
              JOIN runs r ON r.id = e.run_id JOIN tasks k ON k.id = r.task_id
              WHERE r.task_id = ?1 AND k.state = 'open' LIMIT 1";
            first(connection, begun, [&id], |_| Ok(()))
        });
        let begun = begun.await?.is_some();
        if begun {
            self.moves.changes.issues_started(&task.id);
        }
        let only = if part == Some(true) {
            ", only part of it"
        } else {
            ""
        };
        let what = format!("“{}” comes from {key} too{only}", task.title);
        let here = format!("added {key} to the issues this task comes from{only}");
        self.said_on(&access, &given, &task, (what, &here)).await?;
        let merged = match part {
            Some(true) => "comments on it with what landed and leaves it open",
            _ => "closes it, where the project moves issues",
        };
        let moves = match begun {
            true => " Althar moves it to In Progress now, where the project moves issues.",
            false => "",
        };
        Ok(Answer::Text(format!(
            "{slug} comes from {key} too{only}: {title}. Its card and thread show it, its pull request names it, and as it merges Althar {merged}.{moves}"
        )))
    }
}

/// `set_part_of_issue`.
pub(super) async fn set_part_of_issue(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.sets_part(call)).await
}

/// `add_issue`.
pub(super) async fn add_issue(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.adds_issue(call)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_drafted_from_each_issue_once_in_the_order_given() {
        let given = r#"{"issue":" DEV-1 ","part_of":true,"issues":["dev-1","DEV-2",{"issue":"DEV-3","part_of":true},{"issue":"  "}]}"#;
        let given = serde_json::from_str::<Json>(given).unwrap();
        let named = [(" DEV-1 ", true), ("DEV-2", false), ("DEV-3", true)];
        let named = named.map(|(issue, part)| (issue.to_owned(), part));
        assert_eq!(drafted_issues(&given), named);
    }
}
