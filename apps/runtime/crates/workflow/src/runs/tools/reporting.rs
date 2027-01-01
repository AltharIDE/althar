//! What a reviewer reports (`report_review`, `reportReview`, packages/runtime/src/workflow/runs/runTools.ts): its verdict, and
//! its findings, which its task's lead settles; the task goes on to its end where there are none.

use althar_domain::{NodeAttemptState, kinds};
use althar_kit::js::{is_space, length, slice_to, trim_end};
use althar_record::json::Json;
use althar_record::{fields, set};
use althar_rt_place::policy::review_instructions::{Given, instructions_of, of_change};
use althar_rt_place::worktrees::review_copy::MERGE_REVIEW;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_tools::access::Access;
use futures_util::future::BoxFuture;

use super::finishing::DROPPED;
use super::{Tools, refuses};
use crate::reviews::after_merge::Report;
use crate::runs::record::{Run, current_run};
use crate::runs::reviewing::Found;
use crate::runs::service::Runs;
use crate::runs::steps::Now;

/// How long a finding's title may be, in JavaScript's characters.
const TITLE_LONGEST: usize = 120;

pub(crate) const NO_REVIEW: &str = "No review is waiting on you.";

/// A finding's title as kept: on one line, trimmed, none where the reviewer gave none.
fn title_of(title: &str) -> Option<String> {
    let words = title.split(is_space).filter(|word| !word.is_empty());
    let line = words.collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    if length(&line) <= TITLE_LONGEST {
        return Some(line);
    }
    let cut = slice_to(&line, TITLE_LONGEST - 1);
    let word = (cut.rfind(' ')).filter(|at| length(&cut[..*at]) > TITLE_LONGEST / 2);
    let cut = word.map_or(cut.as_str(), |at| &cut[..at]);
    Some(format!("{}…", trim_end(cut)))
}

/// A finding as the reviewer gave it, and its title, and as its thread keeps it.
struct Finding {
    severity: String,
    claim: String,
    file: Option<String>,
    line: Option<f64>,
    title: Option<String>,
}

impl Finding {
    fn of(given: &Json) -> Option<Self> {
        let text = |name: &str| given.text_of(name).map(str::to_owned);
        Some(Self {
            severity: text("severity")?,
            claim: text("claim")?,
            file: text("file"),
            line: match given.get("line") {
                Some(Json::Number(line)) => Some(*line),
                _ => None,
            },
            title: text("title").as_deref().and_then(title_of),
        })
    }

    fn json(&self) -> Json {
        fields! {
            "severity" => &self.severity,
            "file" if self.file.clone(),
            "line" if self.line,
            "claim" => &self.claim,
            "title" if self.title.clone(),
        }
    }

    /// The same, as a review after a merge keeps it: nowhere said, where it has none.
    fn json_after(&self) -> Json {
        let mut json = self.json();
        for place in ["file", "line"] {
            if json.get(place).is_none() {
                json.set_before(place, Json::Null, &[]);
            }
        }
        json
    }
}

/// The repository's own instructions its brief gave it, which its report names, so the person sees what it went by.
pub(crate) fn followed(given: Option<Given>) -> Option<Json> {
    let files = given.unwrap_or_default().files;
    let each = files.into_iter().map(|file| {
        fields! {
            "repository" => file.named.repository,
            "path" => file.named.path,
            "branch" => file.named.branch,
            "cut" => file.cut,
        }
    });
    let files: Vec<Json> = each.collect();
    (!files.is_empty()).then_some(Json::List(files))
}

/// Which review a thread's report is of.
enum Whose {
    /// A run's, on this attempt.
    Runs(Box<(Run, Now)>),
    /// One after a merge.
    Merged,
    Nobodys,
}

/// What a review said.
struct Reviewed {
    verdict: String,
    summary: String,
    findings: Vec<Finding>,
}

impl Tools {
    pub(super) async fn report_review(
        self,
        access: Access,
        given: Json,
    ) -> Result<String, ActError> {
        let findings = match given.get("findings") {
            Some(Json::List(findings)) => findings.iter().filter_map(Finding::of).collect(),
            _ => Vec::new(),
        };
        let reviewed = Reviewed {
            verdict: given.text_of("verdict").unwrap_or_default().to_owned(),
            summary: given.text_of("summary").unwrap_or_default().to_owned(),
            findings,
        };
        let (thread, task) = (access.thread_id.clone(), access.task_id.clone());
        let read = self.read(move |connection| {
            let key = "SELECT node_key FROM threads WHERE id = ?1";
            let key: Option<Option<String>> = first(connection, key, [&thread], |row| row.get(0))?;
            if key.flatten().as_deref() == Some(MERGE_REVIEW) {
                return Ok(Whose::Merged);
            }
            let run = match &task {
                Some(task) => current_run(connection, task)?,
                None => None,
            };
            let Some(run) = run else {
                return Ok(Whose::Nobodys);
            };
            let now = run.running(connection, &["review"])?;
            Ok(now.map_or(Whose::Nobodys, |now| Whose::Runs(Box::new((run, now)))))
        });
        let (run, now) = match read.await? {
            Whose::Runs(its) => *its,
            Whose::Nobodys => return Err(refuses(NO_REVIEW)),
            // A review after a merge reports in its own thread, to the person rather than the lead.
            Whose::Merged => {
                let report = Report {
                    verdict: reviewed.verdict,
                    summary: reviewed.summary,
                    findings: reviewed.findings.iter().map(Finding::json_after).collect(),
                };
                let by = (access.thread_id.as_str(), access.session_id.as_str());
                return self.runs.merge_reviews.reported(by, report).await;
            }
        };
        // Read as its brief read them. Where git can't read them the report fails as where the store can't, and the reviewer tries
        // again.
        let instructions = followed(self.instructed(&run).await?);
        let passes = reviewed.verdict == "pass" || reviewed.findings.is_empty();
        let (its, attempt) = (run.clone(), now.attempt.clone());
        let (system, session) = (self.runs.instance.system_id.clone(), access.session_id);
        let round = now.iteration;
        let recorded = self.write(move |writing| {
            let Reviewed {
                verdict,
                summary,
                findings,
            } = &reviewed;
            let report = fields! { "step" => "review", "verdict" => verdict, "summary" => summary };
            if !its.keeps(writing, &system, &attempt.id, report)? {
                return Ok(None);
            }
            its.unstuck(writing, &system)?;
            let mut recorded = Vec::new();
            for finding in findings {
                let id = writing.id::<kinds::Finding>()?;
                let location = fields! { "file" => finding.file.clone(), "line" => finding.line };
                writing.insert(&set!("findings";
                    "id" => id.clone(),
                    "project_id" => its.project.clone(),
                    "review_attempt_id" => attempt.id.clone(),
                    "severity" => finding.severity.clone(),
                    "location" => location.text(),
                    "claim" => finding.claim.clone(),
                    "title" => finding.title.clone(),
                    "state" => "open".to_owned(),
                    "created_at" => writing.timestamp()?,
                ))?;
                recorded.push(Found {
                    id,
                    severity: finding.severity.clone(),
                    claim: finding.claim.clone(),
                    file: finding.file.clone(),
                    line: finding.line,
                });
            }
            let output = fields! {
                "verdict" => verdict,
                "summary" => summary,
                "findings" => findings.len() as i64,
            };
            its.ended(
                writing,
                &system,
                &attempt,
                (NodeAttemptState::Succeeded, output),
            )?;
            let on: Option<(String, Option<String>)> = writing.read(|connection| {
                let on = "SELECT agent_id, model FROM provider_sessions WHERE id = ?1";
                let on = first(connection, on, [&session], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                });
                on.map_err(ActError::from)
            })?;
            let (agent, model) = on.unzip();
            its.say(
                writing,
                &content!(StepResult;
                    "step" => "review",
                    // Which review this is, so its report opens its own findings, whatever ran after.
                    "attemptId" => attempt.id.as_str(),
                    "round" => round,
                    "verdict" => verdict,
                    "summary" => summary,
                    "findings" => Json::List(findings.iter().map(Finding::json).collect()),
                    "instructions" if instructions,
                    "agentId" => agent,
                    "model" if model.flatten(),
                ),
            )?;
            Ok(Some(recorded))
        });
        let Some(recorded) = recorded.await? else {
            return Err(refuses(DROPPED));
        };
        if passes {
            let runs = Runs(self.runs.clone());
            let concluding: BoxFuture<'_, _> = Box::pin(runs.conclude(&run));
            concluding.await?;
            return Ok("Althar has your review. The change passes.".to_owned());
        }
        let settling: BoxFuture<'_, _> = Box::pin(self.runs.settle(&run, round, &recorded));
        if let Err(error) = settling.await {
            self.runs
                .asks_where_none(&run, (round, recorded.len()), error)
                .await?;
            return Ok("Althar has your review. What follows it couldn’t start, so the person decides what comes next.".to_owned());
        }
        Ok("Althar has your review. The lead settles your findings; you may be asked to look again.".to_owned())
    }

    async fn instructed(&self, run: &Run) -> Result<Option<Given>, ActError> {
        let (task, device) = (run.task.clone(), self.runs.instance.device_id.clone());
        let repositories = self.read(move |connection| of_change(connection, &task, &device));
        let repositories = repositories.await?;
        let given = instructions_of(self.runs.changes.git(), &repositories);
        given.await.map_err(|failed| ReadError::Git(failed).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_one_line_cut_at_a_word() {
        assert_eq!(title_of(" \n "), None);
        assert_eq!(title_of("a \n b").as_deref(), Some("a b"));
        let long = format!("{} {}", "a".repeat(100), "b".repeat(40));
        assert_eq!(title_of(&long), Some(format!("{}…", "a".repeat(100))));
        let one = "c".repeat(200);
        assert_eq!(title_of(&one), Some(format!("{}…", "c".repeat(119))));
    }
}
