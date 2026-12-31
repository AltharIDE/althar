//! What has become of a merge (`mergeNow`): done where its pull request merged, each of its task's where it names only the task;
//! ended where it was closed. Met where it is open, not a draft, and every wait of the step is an opening of that same pull
//! request: named by its link, number or branch, or by the task it is of. A wait on its checks, its review, or another pull
//! request, an open one doesn't prove.

use althar_connectors::model::ChangeState;
use althar_kit::js::{patterns, trim};
use althar_rt_place::errands::labels::NoteLink;

use super::super::places::{Projects, Unplaced, says};
use super::{At, OPENED, Stands, happened, kind_of, pull_said, word};
use crate::failed::Failed;

patterns! {
    LINK = new(r"^https?:\/\/");
}

/// Several names as people say them: #5 and #30.
fn listed(links: &[NoteLink]) -> String {
    let names: Vec<&str> = links.iter().map(|link| link.label.as_str()).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

impl Projects {
    pub(super) async fn merge_now(&self, at: At<'_>) -> Result<Stands, Failed> {
        let target = at.step.said.target.as_str();
        let (change, task) = if LINK.test(target) {
            let place = self.place_of(at.project_id, target, false).await;
            let place = place.map_err(Unplaced::act)?;
            let repository = place.host.repository(&place.path).await.map_err(says)?;
            let change = place.host.change(&repository, place.number, false).await;
            (Some(change.map_err(says)?), None)
        } else {
            let named = at.step.task_id.as_deref();
            let task = match self.task_of(at.project_id, named).await? {
                None => self.task_of(at.project_id, Some(target)).await?,
                task => task,
            };
            let mut pulls = match &task {
                None => Vec::new(),
                Some(task) => self.pulls_of(at, task).await,
            };
            // Several merge one after another: done once all are in, and until then none of them says more.
            if pulls.len() > 1 {
                if pulls
                    .iter()
                    .any(|one| one.change.state != ChangeState::Merged)
                {
                    return Ok(Stands::Not);
                }
                let links: Vec<_> = pulls.iter().map(|one| pull_said(&one.change)).collect();
                let said = format!("{} merged already", listed(&links));
                return Ok(Stands::Done(happened(said, links)));
            }
            (pulls.pop().map(|one| one.change), task)
        };
        let Some(change) = change else {
            return Ok(Stands::Not);
        };
        let link = pull_said(&change);
        let name = link.label.clone();
        match change.state {
            ChangeState::Merged => {
                let said = format!("{name} merged already");
                return Ok(Stands::Done(happened(said, vec![link])));
            }
            ChangeState::Closed => {
                let said = format!("{name} was closed without merging");
                let can = "Reopen it and ask again.";
                return Ok(Stands::Ended(happened(said, vec![link]), can));
            }
            ChangeState::Open if change.draft => return Ok(Stands::Not),
            ChangeState::Open => {}
        }
        let number = change.number;
        let names = [
            change.url.to_lowercase(),
            format!("#{number}"),
            number.to_string(),
            change.source.to_lowercase(),
        ];
        let waits = &at.step.waits;
        for wait in waits {
            if !OPENED.contains(&kind_of(wait).as_str()) {
                return Ok(Stands::Not);
            }
            let asked = word(wait, "target");
            if names.contains(&trim(asked).to_lowercase()) {
                continue;
            }
            if task.is_none() || self.task_of(at.project_id, Some(asked)).await? != task {
                return Ok(Stands::Not);
            }
        }
        if waits.is_empty() {
            return Ok(Stands::Not);
        }
        Ok(Stands::Met(happened(format!("{name} is open"), vec![link])))
    }
}
