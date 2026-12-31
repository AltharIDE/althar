//! What has become of an approval of a run on a tag, and of publishing a tag's release (`approveNow`, `publishNow`).

use althar_connectors::code_hosts::releases::{Gate, Release, ReleaseState, ReleaseWay, Run};
use althar_connectors::model::{CheckState, CodeHost};
use althar_kit::js::trim;
use althar_rt_place::errands::labels::NoteLink;
use serde_json::Value;

use super::super::places::{Projects, says};
use super::{At, Stands, happened};
use crate::errands::Step;
use crate::failed::Failed;

/// A release out: published from its draft, or, on a host with no drafts, made.
fn is_out(host: &dyn CodeHost, release: Option<&Release>) -> bool {
    release.is_some_and(|release| {
        release.state == ReleaseState::Published
            || (host.releasing() == ReleaseWay::Made && release.state != ReleaseState::Tagged)
    })
}

fn link(label: String, url: Option<&String>) -> Vec<NoteLink> {
    let link = url.map(|url| NoteLink {
        label,
        url: url.clone(),
    });
    link.into_iter().collect()
}

fn published(tag: &str, release: Option<&Release>) -> Stands {
    let links = link(
        tag.to_owned(),
        release.and_then(|release| release.url.as_ref()),
    );
    Stands::Done(happened(format!("{tag} is published already"), links))
}

/// Where a release step's repository is: the part of its target before " tag " or " release ".
pub(in super::super) fn where_of(step: &Step) -> &str {
    let target = step.said.target.as_str();
    let ends = [" tag ", " release "].map(|word| target.find(word));
    let end = ends.into_iter().flatten().min();
    end.map_or(target, |end| &target[..end])
}

/// What an approval step asks of a tag's runs: its workflow, by name, and the gate, where it names one.
pub(in super::super) struct Approval {
    pub tag: Option<String>,
    pub workflow: Option<String>,
    pub gate: Option<String>,
}

impl Approval {
    pub fn of(request: &Value) -> Self {
        let text = |field: &str| request.get(field).and_then(Value::as_str);
        let named = |field: &str| {
            let named = text(field).map(trim).filter(|named| !named.is_empty());
            named.map(str::to_lowercase)
        };
        Self {
            tag: text("tag").map(str::to_owned),
            workflow: named("workflow"),
            gate: named("gate"),
        }
    }

    /// The gate it waits for, where a run waits on it now: the newest run of its workflow, and the gate it names (any, where it
    /// names none). An approval kept without its workflow, as older versions kept one, has none: another workflow's gate is
    /// never its own, so it wakes no one and waits for its release to be out.
    pub fn waiting<'a>(&self, runs: &'a [Run]) -> Option<(&'a Run, &'a Gate)> {
        let run = self.run(runs)?;
        let asked = |gate: &&Gate| {
            let asked = self.gate.as_ref();
            asked.is_none_or(|asked| gate.name.to_lowercase() == *asked)
        };
        Some((run, run.gates.iter().find(asked)?))
    }

    fn run<'a>(&self, runs: &'a [Run]) -> Option<&'a Run> {
        let workflow = self.workflow.as_ref()?;
        runs.iter().find(|run| run.name.to_lowercase() == *workflow)
    }
}

impl Projects {
    /// An approval of a run on a tag. Due (not) while its workflow's run waits on its gate and the account may give it; the
    /// person's own where only they, or another reviewer, can. Done where the release is out, or its workflow's newest run
    /// passed: nothing waits for the approval any more, as approve_release_run's own read says. Ended where that run failed or
    /// was cancelled. A tag's other runs (tests, a tap) say nothing of it, so an approval that names no workflow is read as done
    /// only once its release is out.
    pub(super) async fn approval_now(&self, at: At<'_>) -> Result<Stands, Failed> {
        let asked = Approval::of(&at.step.said.request);
        let Some(tag) = &asked.tag else {
            return Ok(Stands::Not);
        };
        let place = Some(where_of(at.step));
        let (host, repository) = self.repository_of(at.project_id, place).await?;
        if host.releasing() == ReleaseWay::Tag {
            return Ok(Stands::Not);
        }
        let runs = host.runs(&repository, tag).await.map_err(says)?;
        if let Some((run, gate)) = asked.waiting(&runs) {
            if gate.approvable {
                return Ok(Stands::Not);
            }
            let label = format!("{} run on {tag}", run.name);
            let said = format!(
                "the {label} waits for {}, which Althar’s account can’t approve",
                gate.name
            );
            let key = format!("{}/{}", run.id, gate.id);
            return Ok(Stands::Yours(
                happened(said, link(label, gate.url.as_ref())),
                key,
            ));
        }
        let release = host.release(&repository, tag).await.map_err(says)?;
        if is_out(host.as_ref(), release.as_ref()) {
            return Ok(published(tag, release.as_ref()));
        }
        let Some(run) = asked.run(&runs) else {
            return Ok(Stands::Not);
        };
        let label = format!("{} run on {tag}", run.name);
        let (became, can) = match run.state {
            CheckState::Passed => {
                let said = format!("the {label} went through already");
                return Ok(Stands::Done(happened(said, link(label, run.url.as_ref()))));
            }
            CheckState::Cancelled => ("was cancelled", "Start it again, then ask again."),
            CheckState::Failed => ("failed", "Rerun its failed jobs, then ask again."),
            _ => return Ok(Stands::Not),
        };
        let said = format!("the {label} {became}");
        Ok(Stands::Ended(
            happened(said, link(label, run.url.as_ref())),
            can,
        ))
    }

    /// Publishing a tag's release: done where it is out already. Never ended by a run: which of a tag's runs drafts the release
    /// isn't known here, and a failed test run says nothing of it. One whose release run failed ends with its approval, where
    /// the errand has one; otherwise its quiet note says it waits, once.
    pub(super) async fn publishing_now(&self, at: At<'_>) -> Result<Stands, Failed> {
        let Some(tag) = at.step.said.request.get("tag").and_then(Value::as_str) else {
            return Ok(Stands::Not);
        };
        let place = Some(where_of(at.step));
        let (host, repository) = self.repository_of(at.project_id, place).await?;
        // Downloads hold files one by one, and a tag alone is the release: neither tells publishing done from the host.
        if !matches!(host.releasing(), ReleaseWay::Draft | ReleaseWay::Made) {
            return Ok(Stands::Not);
        }
        let release = host.release(&repository, tag).await.map_err(says)?;
        Ok(match is_out(host.as_ref(), release.as_ref()) {
            true => published(tag, release.as_ref()),
            false => Stands::Not,
        })
    }
}
