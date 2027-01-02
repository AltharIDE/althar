//! The review a run's change had, in one of its repositories, for its pull request to tell (`reviewRecordOf`,
//! packages/runtime/src/workflow/changes/pullRequestReview.ts; `reviewFor`, changes.ts). Nothing it can't read holds the
//! pull request up: it opens without it.

use std::collections::HashMap;
use std::path::Path;

use althar_kit::js::{patterns, slice_to, trim};
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::models::names::{Named, known_model_name};
use althar_rt_place::agents::models::offered::AgentModels;
use althar_rt_place::agents::models::offered::stands_for;
use althar_rt_place::code_hosts::pull_request_words::ReviewShown;
use althar_rt_place::settings;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::review_shown::{Changed, KeptAsIs, ReviewRecord, Tiny, shown_of};
use super::turns::Listening;
use crate::failed::Failed;

patterns! {
    COMMIT = new(r"^[0-9a-f]{7,64}$");
}

/// Which review: the run's, of one of its folders, up to the head it ended on, before crediting.
#[derive(Clone, Copy)]
pub(super) struct Of<'a> {
    pub run_id: &'a str,
    pub folder_id: &'a str,
    pub path: &'a Path,
    pub end: &'a str,
    /// Whether its host shows a seal.
    pub seal: bool,
}

/// A session, as far as its model's name goes: its agent, and the model it was on.
type Ran = (String, Option<String>);

/// A pass: a review round whose reviewer said its verdict, with what it read here.
struct Pass {
    round: i64,
    ended_at: Option<String>,
    by: Option<Ran>,
    snapshot: Option<String>,
}

/// What became of a finding: fixed, or kept as it was.
struct Finding {
    round: i64,
    claim: String,
    set_aside: bool,
    response: Option<String>,
    fixed_by: Option<String>,
}

/// What the store has of a run's review.
struct Reviewed {
    passes: Vec<Pass>,
    lead: Option<Ran>,
    findings: Vec<Finding>,
    tiny: Option<Tiny>,
}

fn passes_of(
    connection: &Connection,
    run_id: &str,
    folder_id: &str,
) -> Result<Vec<Pass>, ReadError> {
    let attempts = rows(
        connection,
        "SELECT n.iteration AS round, a.ended_at, s.agent_id, s.model,
            (SELECT w.commit_sha FROM folder_snapshots w WHERE w.node_attempt_id = a.id AND w.folder_id = ?2 LIMIT 1) AS snapshot
          FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id AND n.node_key = 'review'
          JOIN node_attempts a ON a.node_id = n.id LEFT JOIN provider_sessions s ON s.id = a.provider_session_id
          WHERE e.run_id = ?1 AND a.state = 'succeeded' AND json_extract(a.output, '$.verdict') IS NOT NULL
          ORDER BY n.iteration, a.attempt_number",
        [run_id, folder_id],
        |row| {
            let agent: Option<String> = row.get(2)?;
            let model: Option<String> = row.get(3)?;
            Ok(Pass {
                round: row.get(0)?,
                ended_at: row.get(1)?,
                by: agent.map(|agent| (agent, model)),
                snapshot: row.get(4)?,
            })
        },
    )?;
    // The last attempt of each round.
    let mut passes: Vec<Pass> = Vec::new();
    for attempt in attempts {
        if passes
            .last()
            .is_some_and(|last| last.round == attempt.round)
        {
            passes.pop();
        }
        passes.push(attempt);
    }
    Ok(passes)
}

fn reviewed(connection: &Connection, run_id: &str, folder_id: &str) -> Result<Reviewed, ReadError> {
    let passes = passes_of(connection, run_id, folder_id)?;
    let lead = first(
        connection,
        "SELECT s.agent_id, s.model FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id AND n.node_key IN ('implement', 'settle')
          JOIN node_attempts a ON a.node_id = n.id JOIN provider_sessions s ON s.id = a.provider_session_id
          WHERE e.run_id = ?1 ORDER BY a.admitted_at DESC LIMIT 1",
        [run_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let findings = rows(
        connection,
        "SELECT n.iteration AS round, f.claim, f.state = 'set_aside', f.response,
            (SELECT json_extract(r.payload, '$.commit') FROM record_events r
              WHERE r.aggregate_type = 'finding' AND r.aggregate_id = f.id AND r.type = 'finding.fixed' ORDER BY r.sequence DESC LIMIT 1) AS fixed_by
          FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
          JOIN workflow_executions e ON e.id = n.execution_id
          WHERE e.run_id = ?1 AND f.state IN ('fixed', 'set_aside')
          ORDER BY n.iteration, f.created_at",
        [run_id],
        |row| {
            Ok(Finding {
                round: row.get(0)?,
                claim: row.get(1)?,
                set_aside: row.get(2)?,
                response: row.get(3)?,
                fixed_by: row.get(4)?,
            })
        },
    )?;
    // The tiny fixes the run's last settle made, which no check read.
    let tiny: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(a.output, '$.tiny') AS tiny FROM workflow_executions e
          JOIN nodes n ON n.execution_id = e.id AND n.node_key = 'settle' JOIN node_attempts a ON a.node_id = n.id
          WHERE e.run_id = ?1 AND a.state = 'succeeded' ORDER BY a.ended_at DESC, a.rowid DESC LIMIT 1",
        [run_id],
        |row| row.get(0),
    )?;
    Ok(Reviewed {
        passes,
        lead,
        findings,
        tiny: (tiny.flatten()).and_then(|tiny| serde_json::from_str(&tiny).ok()),
    })
}

/// Whether the run went on with fixes no review read: after its rounds of review ran out, the lead's last, or past a later
/// check that was skipped. A first pass skipped before its verdict made no review record.
fn is_unreviewed(connection: &Connection, run_id: &str) -> Result<bool, ReadError> {
    let found: Option<i64> = first(
        connection,
        "SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
          WHERE e.run_id = ?1 AND ((n.node_key = 'settle' AND a.state = 'succeeded' AND json_extract(a.output, '$.unreviewed') = 1)
            OR (n.node_key = 'review' AND n.iteration > 0 AND a.state = 'cancelled' AND json_extract(a.output, '$.skipped') = 1))
          LIMIT 1",
        [run_id],
        |row| row.get(0),
    )?;
    Ok(found.is_some())
}

/// Names a session's model as people know it ("GPT-6.1 Sol"), its agent's own default as the model it stands for; else its
/// id, or its agent.
fn named(
    (agent_id, model): &Ran,
    catalog: &[AgentModels],
    names: &HashMap<String, String>,
) -> String {
    let agent = names.get(agent_id).unwrap_or(agent_id);
    let offered = catalog.iter().find(|one| one.agent_id == *agent_id);
    let offered = offered.map_or(&[][..], |one| &one.models);
    let known = stands_for(offered, model.as_deref())
        .and_then(|id| offered.iter().find(|model| model.id == id));
    match known {
        None => model.as_ref().unwrap_or(agent).clone(),
        Some(model) => {
            let (id, name) = (agent_id.as_str(), agent.as_str());
            let model = Named {
                id: &model.id,
                name: &model.name,
            };
            known_model_name(Named { id, name }, model)
        }
    }
}

impl Listening {
    /// What the pull request says of the review its change had, where the person has it on and the run had one: the folded
    /// section, and the seal where the host shows one; and, whatever the person has on, a note where the task went on with
    /// fixes no review read.
    pub(super) async fn review_for(&self, of: Of<'_>) -> Option<ReviewShown> {
        let run = of.run_id.to_owned();
        let read = self.read(move |connection| {
            let setting = settings::switches(connection)?.review_seal;
            Ok((setting, is_unreviewed(connection, &run)?))
        });
        let (setting, unreviewed) = match read.await {
            Ok(read) => read,
            Err(error) => {
                tracing::warn!(%error, "The pull request opens without its review");
                return None;
            }
        };
        // The fold and seal are optional: a failure to read them leaves the note, which is not.
        let record = if setting.on {
            let record = self.review_record_of(of, unreviewed).await;
            record.unwrap_or_else(|error| {
                tracing::warn!(%error, "The pull request opens without its review record");
                None
            })
        } else {
            None
        };
        shown_of(
            record.as_ref(),
            unreviewed,
            of.seal.then_some(setting.style),
        )
    }

    /// The review, or none where it had none: no review step, or one skipped before any pass ended. Its commits are as they
    /// were sent, credited.
    async fn review_record_of(
        &self,
        of: Of<'_>,
        unreviewed: bool,
    ) -> Result<Option<ReviewRecord>, Failed> {
        let (git, path) = (&self.git, of.path);
        let (run, folder) = (of.run_id.to_owned(), of.folder_id.to_owned());
        let read = self.read(move |connection| reviewed(connection, &run, &folder));
        let Reviewed {
            passes,
            lead,
            findings,
            tiny,
        } = read.await?;
        let (Some(last), Some(lead)) = (passes.last(), lead) else {
            return Ok(None);
        };
        let Some(reviewer) = &last.by else {
            return Ok(None);
        };
        let catalog = (self.models)().await;
        let names = self.agents.all().into_iter();
        let names = names.map(|agent| (agent.id.clone(), agent.entry().name.clone()));
        let names: HashMap<_, _> = names.collect();

        // Where each pass started: the head its copy was made on, which the lead's settling went on from.
        let mut starts = Vec::new();
        for pass in &passes {
            let start = match &pass.snapshot {
                Some(snapshot) => git.commit_of(path, &format!("{snapshot}^")).await.ok(),
                None => None,
            };
            starts.push((pass.round, start));
        }
        let read = match &last.snapshot {
            Some(snapshot) => self.reviewed_commit(path, snapshot, of.end).await,
            None => None,
        };
        let (mut changed, mut kept) = (Vec::new(), Vec::new());
        for finding in findings {
            let response = finding.response.as_deref().map(trim);
            let response = response.filter(|said| !said.is_empty()).map(str::to_owned);
            if finding.set_aside {
                let point = finding.claim;
                kept.push(KeptAsIs {
                    point,
                    why: response,
                });
                continue;
            }
            // Where its round started, and where the next started, or the end.
            let started = starts.iter().find(|(round, _)| *round == finding.round);
            let next = starts.iter().find(|(round, _)| *round > finding.round);
            let from = started.and_then(|(_, start)| start.as_deref());
            let to = next.map_or(Some(of.end), |(_, start)| start.as_deref());
            let fixed_by = finding.fixed_by.as_deref();
            let commit = match (fixed_by, from, to) {
                (Some(fixed_by), Some(from), Some(to)) => {
                    self.fixed_by(path, fixed_by, (from, to)).await
                }
                _ => None,
            };
            changed.push(Changed {
                // Fixed without a word on what changed, as a lead may: what the reviewer said, as fixed.
                what: response.unwrap_or_else(|| format!("Fixed: {}", finding.claim)),
                commits: commit.into_iter().collect(),
            });
        }
        let commits = changed.iter().flat_map(|one| &one.commits).chain(&read);
        let commits: Vec<String> = commits.cloned().collect();
        let sent = self.memory.recall(&commits).await;
        let as_sent = |sha: String| sent.get(&sha).cloned().unwrap_or(sha);
        for one in &mut changed {
            one.commits = std::mem::take(&mut one.commits)
                .into_iter()
                .map(as_sent)
                .collect();
        }
        let ended = last.ended_at.clone();
        let ended = ended.unwrap_or_else(|| althar_kit::clock::iso_of_millis(self.now()));
        Ok(Some(ReviewRecord {
            reviewer: named(reviewer, &catalog, &names),
            lead: named(&lead, &catalog, &names),
            passes: passes.len(),
            sha: read.map(as_sent),
            date: slice_to(&ended, 10),
            changed,
            kept,
            unreviewed,
            tiny,
        }))
    }

    /// The commit the lead said fixed a finding, `named`, where it is one it made settling that finding's round: after where
    /// the round started, and by where the next started, or the end. Anything else names nothing.
    async fn fixed_by(&self, path: &Path, named: &str, (from, to): (&str, &str)) -> Option<String> {
        if !COMMIT.test(named) {
            return None;
        }
        let commit = (self.git.commits_of(path, &[named]).await.into_iter()).next()??;
        let within = commit != from
            && self.git.is_under(path, from, &commit).await
            && self.git.is_under(path, &commit, to).await;
        within.then_some(commit)
    }

    /// The commit that holds exactly what a review pass read, or none. A pass reads a copy of the worktree, uncommitted work
    /// and all, made as a commit on the head: that head, where nothing was left uncommitted; else the first commit after it,
    /// up to `end`, that the lead made of the same files, Althar's own folder aside.
    pub(super) async fn reviewed_commit(
        &self,
        path: &Path,
        snapshot: &str,
        end: &str,
    ) -> Option<String> {
        let git = &self.git;
        let head = git.commit_of(path, &format!("{snapshot}^")).await.ok()?;
        let range = format!("{head}..{end}");
        let after = git
            .git(path, ["rev-list", "--reverse", &range])
            .await
            .ok()?;
        let after = after.split('\n').filter(|line| !line.is_empty());
        for commit in std::iter::once(head.as_str()).chain(after) {
            if git.same_work(path, snapshot, commit).await {
                return Some(commit.to_owned());
            }
        }
        None
    }
}
