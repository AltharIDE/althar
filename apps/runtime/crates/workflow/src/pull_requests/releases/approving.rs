//! `approve_release_run` (`approveRun`, packages/runtime/src/workflow/pullRequests/coordinatorReleases.ts): what a run on a tag
//! waits on, given on the person's word: GitHub's environment, GitLab's deployment or manual job. Where the account may not, or
//! only the person can (Bitbucket's manual steps), it says so with the host's button, and nothing is done.

use std::sync::Arc;

use althar_connectors::code_hosts::releases::{Gate, ReleaseWay, Run};
use althar_connectors::model::{CheckState, CodeHost, Repository};
use althar_kit::js::trim;
use althar_record::fields;
use althar_record::json::Json;
use futures_util::future::BoxFuture;

use super::super::acting::refused;
use super::super::places::{Projects, says};
use super::asked::{Wanted, done, fresh, told, waiting};
use super::reading::{gate_line, stand};
use super::tag_name;
use crate::errands::taking::{Answer, Fresh, NotTaken, Now, Sending, Takes};
use crate::failed::Failed;

struct Approving {
    host: Arc<dyn CodeHost>,
    repository: Repository,
    tag: String,
    gate: Option<String>,
    workflow: Option<String>,
    /// What waits on the gate, as last read.
    found: Option<(Run, Gate)>,
}

impl Approving {
    /// What it is to give, in words.
    fn what(&self) -> String {
        let gate = self.gate.as_deref().unwrap_or("what it waits on");
        match &self.workflow {
            None => gate.to_owned(),
            Some(workflow) => format!("{gate} in {workflow}"),
        }
    }

    /// The runs on the tag of the workflow asked, newest first; and, where one waits on the gate asked now, that it is to
    /// approve: still waiting after a lost answer is proof it wasn't given.
    async fn waits(&mut self) -> Result<(Vec<Run>, Option<Fresh>), Failed> {
        let runs = self.host.runs(&self.repository, &self.tag).await;
        let mut runs = runs.map_err(says)?;
        let same = |name: &str, asked: &Option<String>| {
            let asked = asked.as_ref().map(|asked| asked.to_lowercase());
            asked.is_none_or(|asked| name.to_lowercase() == asked)
        };
        runs.retain(|run| same(&run.name, &self.workflow));
        let gate_of = |run: &Run| {
            let gate = run.gates.iter().find(|gate| same(&gate.name, &self.gate));
            gate.cloned()
        };
        let found = (runs.iter()).find_map(|run| gate_of(run).map(|gate| (run.clone(), gate)));
        let Some((run, gate)) = found else {
            return Ok((runs, None));
        };
        if !gate.approvable {
            let (name, tag, waits) = (&run.name, &self.tag, gate_line(&gate));
            return refused(format!(
                "{name} on {tag} {waits}. Nothing was approved: tell the person, with that link."
            ));
        }
        let waits = Fresh {
            head: run.sha.clone(),
            ..fresh(Now::Absent)
        };
        self.found = Some((run, gate));
        Ok((runs, Some(waits)))
    }
}

impl Takes for Approving {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(async {
            let (runs, waits) = self.waits().await?;
            if let Some(waits) = waits {
                return Ok(waits);
            }
            let (tag, what) = (&self.tag, self.what());
            if runs.is_empty() {
                let of = self.workflow.as_ref();
                let of = of.map_or_else(String::new, |workflow| format!(" of {workflow}"));
                return Ok(waiting(format!(
                    "No run{of} on {tag} yet: nothing waits for {what}."
                )));
            }
            let goes_on = |run: &Run| matches!(run.state, CheckState::Queued | CheckState::Running);
            if runs.iter().any(goes_on) {
                return Ok(waiting(format!(
                    "The run on {tag} goes on, and waits for {what} not yet, or no longer."
                )));
            }
            Ok(done(format!(
                "Nothing on {tag} waits for {what}: its runs are done ({}).",
                stand(&runs)
            )))
        })
    }

    /// Asked for and its answer lost, nothing waiting for it any more is its answer, whoever gave it: the run goes on past it.
    fn read_back(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(async {
            let (_, waits) = self.waits().await?;
            Ok(waits.unwrap_or_else(|| {
                done(format!(
                    "Nothing on {} waits for {} any more: it was given, or its run ended. read_release shows how the run goes.",
                    self.tag,
                    self.what()
                ))
            }))
        })
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let Some((run, gate)) = &self.found else {
                let words = "Read the run again before approving it.";
                return Err(NotTaken::Unsent(words.to_owned()));
            };
            let calling = async {
                let after = self.host.approve_run(&self.repository, run, gate).await;
                let after = after.map_err(told)?;
                let at = after
                    .url
                    .map_or_else(String::new, |url| format!(" ({url})"));
                Ok(Answer::Done(format!(
                    "Approved {} for {} on {}: it goes on now{at}.",
                    gate.name, run.name, self.tag
                )))
            };
            sending.send(Box::new(|_| Ok(())), calling).await
        })
    }
}

impl Projects {
    pub(super) async fn approve_run(
        &self,
        project_id: &str,
        given: &Json,
    ) -> Result<Wanted, Failed> {
        let tag = tag_name(given.text_of("tag").unwrap_or_default())?;
        let named = given.text_of("repository");
        let (host, repository) = self.repository_of(project_id, named).await?;
        let text = |name: &str| {
            let text = given.text_of(name).map(trim);
            text.filter(|text| !text.is_empty()).map(str::to_owned)
        };
        let (gate, workflow) = (text("gate"), text("workflow"));
        if host.releasing() == ReleaseWay::Tag {
            return refused("Bitbucket Data Center's builds are another service's (Jenkins, Bamboo or the like): whoever runs them approves them there. read_release links each.".to_owned());
        }
        let request = fields! {
            "tag" => tag.as_str(),
            "gate" if gate.as_deref(),
            "workflow" if workflow.as_deref(),
        };
        Ok(Wanted {
            target: format!("{} tag {tag} approval", repository.path.join("/")),
            branch: None,
            request,
            recurs: true,
            by: Box::new(Approving {
                host,
                repository,
                tag,
                gate,
                workflow,
                found: None,
            }),
        })
    }
}
