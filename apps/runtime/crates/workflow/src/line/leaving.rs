//! `leave_queue` (packages/runtime/src/coordinator/mergeLine.ts): one of the project's pull requests taken out of Althar's line,
//! out of its branch's queue or train, and its auto-merge turned off, before it merges. It can be undone, on the person's word.

use althar_connectors::model::{CodeHost, MergeWays, Repository};
use althar_record::fields;
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_place::code_hosts::said_words::name_of;

use super::reporting::is_held;
use super::words::queue_words;
use super::{Line, MergeLine};
use crate::failed::Failed;
use crate::outward::lost;
use crate::pull_requests::places::{Unplaced, says};

/// Why an errand of a merge taken out waits.
const TAKEN_OUT: &str =
    "It was taken out of the merge line. It goes back in on the person’s word (resume_errand).";

impl MergeLine {
    /// Takes the pull request `named` out. Under the project's lock, so no step merges it meanwhile; Althar's line first, which
    /// never fails on the host.
    pub(crate) async fn leave(
        &self,
        (project_id, thread_id): (&str, &str),
        named: &str,
    ) -> Result<String, Failed> {
        let line = &self.0;
        let leaving = Box::pin(line.leave((project_id, thread_id), named));
        let left = line.locks.with_lock(project_id, leaving).await;
        line.poke.offer(());
        left
    }
}

impl Line {
    async fn leave(
        &self,
        (project_id, thread_id): (&str, &str),
        named: &str,
    ) -> Result<String, Failed> {
        let place = self.projects.place_of(project_id, named, false).await;
        let place = place.map_err(Unplaced::act)?;
        let host = place.host.as_ref();
        let repository = host.repository(&place.path).await.map_err(says)?;
        let words = host.words();
        let name = name_of(words.short, words.prefix, place.number);
        let change = host.change(&repository, place.number, true).await;
        let change = change.map_err(says)?;
        let url = change.url.to_lowercase();
        let (mut said, mut mine) = (Vec::new(), Vec::new());
        for entry in self.entries(project_id).await? {
            let is_it = entry.target.to_lowercase() == url;
            if !is_it || entry.thread_id != thread_id || !entry.open {
                continue;
            }
            self.errands.pause(&entry.errand_id, TAKEN_OUT).await?;
            said.push(format!(
                "Took {name} out of Althar’s line for {}: resume_errand puts it back on the person’s word.",
                entry.branch
            ));
            mine.push(entry);
        }
        if is_held(&change) {
            let (its, target) = (host_name(host), &change.target);
            let queue = self.queue_said(host, &repository, target).await;
            said.push(match host.leave_queue(&repository, &change).await {
                Err(failed) if lost(&failed) => format!(
                    "{its} didn’t say whether it took {name} out: the person looks on {}",
                    change.url
                ),
                Err(_) => format!(
                    "{its} didn’t take {name} out: the person takes it out on {}",
                    change.url
                ),
                Ok(after) if is_held(&after) => format!(
                    "{its} still has {name} set to merge. The person takes it out on {}",
                    change.url
                ),
                Ok(_) => {
                    // A merge it had only taken isn't waited for, nor taken for one someone else called off: asked for again, it is
                    // asked anew.
                    self.errands.let_go(project_id, &change.url).await?;
                    for entry in &mine {
                        let head = change.head_sha.as_deref().unwrap_or("null");
                        let id = format!("left:{head}:{}", self.timestamp());
                        let settled = fields! { "reason" => TAKEN_OUT, "merged" => false };
                        self.note(project_id, entry.step(), "flight_settled", id, settled)
                            .await?;
                    }
                    match change.queued {
                        Some(true) => format!("Took {name} out of {target}’s {queue}."),
                        _ => format!("Turned auto-merge off for {name}."),
                    }
                }
            });
        }
        Ok(match said.is_empty() {
            true => format!("{name} is in no queue, train or line."),
            false => format!(
                "{} merge_pull_request puts it back in, on the person’s word.",
                said.join(" ")
            ),
        })
    }

    /// What a branch's own queue is called; a merge queue, where its host doesn't say.
    async fn queue_said(
        &self,
        host: &dyn CodeHost,
        repository: &Repository,
        branch: &str,
    ) -> &'static str {
        let ways = self.ways_of(host, repository, branch).await;
        ways.map_or("merge queue", |ways: MergeWays| queue_words(&ways))
    }
}
