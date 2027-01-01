//! A task's issues moved on with its pull request (`followPullRequest`, packages/runtime/src/workflow/tasks/issueChanges.ts):
//! to its tracker's own review status as the pull request opens, closed as it merges, and told what landed where the task did
//! only part of it. Each move is a card of its own, applied at once: one the tracker refuses stays there to try again.

use althar_connectors::model::{ChosenField, IssueField, StatusCategory, unstarted};
use althar_kit::js::{patterns, trim};
use althar_record::rusqlite::Connection;
use althar_rt_place::issues::fields::Wanted;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_store::evidence::task_shown;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};

use super::Drafts;
use super::proposing::{By, Found, Target, Why};
use crate::changes::{IssueLink, issues_of};
use crate::failed::Failed;

patterns! {
    /// What a tracker calls its review status, whatever else it says of it: In Review, Ready for review.
    REVIEW = any_case(r"\breview\b");
}

/// What a pull request came to, as its task's issues follow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    Opened,
    Merged,
}

/// A pull request as the issues it moves say it.
#[derive(Clone, Debug)]
pub(crate) struct Pulled {
    pub name: String,
    pub url: String,
}

/// A task whose issues follow its pull request.
struct Its {
    title: String,
    thread_id: String,
    /// Its project's coordinator's thread.
    coordinator: Option<String>,
    /// What its lead last said it built.
    built: Option<String>,
}

impl Its {
    /// None for a task with no thread, or none at all.
    fn read(
        connection: &Connection,
        task_id: &str,
    ) -> Result<Option<(Self, Vec<IssueLink>)>, ReadError> {
        let links = issues_of(connection, task_id)?;
        let task = "SELECT k.title, t.id, (SELECT c.id FROM threads c WHERE c.project_id = k.project_id AND c.kind = 'coordinator' LIMIT 1)
          FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1";
        let found = first(connection, task, [task_id], |row| {
            Ok(Self {
                title: row.get(0)?,
                thread_id: row.get(1)?,
                coordinator: row.get(2)?,
                built: None,
            })
        })?;
        let Some(mut its) = found else {
            return Ok(None);
        };
        // What it built is said only of an issue it did part of.
        if links.iter().any(|link| link.part_of) {
            its.built = (task_shown(connection, &its.thread_id).unwrap_or_default()).built;
        }
        Ok(Some((its, links)))
    }

    /// What landed of it: what its lead said it built, else its title.
    fn landed(&self) -> &str {
        let built = self.built.as_deref().map(trim);
        built
            .filter(|built| !built.is_empty())
            .unwrap_or(&self.title)
    }
}

/// What moves an issue on with its pull request; none where it is there already, or further along, or its tracker has no such
/// place.
async fn moved_on(at: &Found, came: Came) -> Result<Option<Wanted>, Failed> {
    let (issue, can) = (&at.issue, &at.tracker.capabilities().changes);
    let now = issue.status.category;
    if matches!(now, StatusCategory::Done | StatusCategory::Cancelled) {
        return Ok(None);
    }
    if came == Came::Merged {
        return Ok(can.contains(&IssueField::Close).then(|| Wanted {
            close: true,
            ..Wanted::default()
        }));
    }
    if !can.contains(&IssueField::Status) {
        return Ok(None);
    }
    // Its tracker's own review status, where it has one.
    let statuses = (at.tracker).choices(issue, ChosenField::Status, None);
    let statuses = statuses.await?;
    let Some(review) = statuses.iter().find(|one| REVIEW.test(&one.name)) else {
        return Ok(None);
    };
    let is_there = trim(&review.name).to_lowercase() == trim(&issue.status.name).to_lowercase();
    // Not back from further along, as a status after In Review would be: only from where work is under way, or hasn't started.
    let is_before = unstarted(now) || now == StatusCategory::Started;
    Ok((!is_there && is_before).then(|| Wanted {
        status: Some(review.name.clone()),
        ..Wanted::default()
    }))
}

impl Drafts {
    /// Moves each issue a task came from on with its pull request, on whichever tracker: one that can't be moved leaves the
    /// others to move.
    pub(crate) async fn follow_pull_request(
        &self,
        policies: &Policies,
        task_id: &str,
        (came, pulled): (Came, &Pulled),
    ) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let read = (self.0.reads).run(Lane::Background, move |connection| {
            Its::read(connection, &task)
        });
        let Some((its, links)) = read.await? else {
            return Ok(());
        };
        for link in &links {
            let following = self.follow_one(policies, (&its, link), (came, pulled));
            if let Err(error) = Box::pin(following).await {
                tracing::warn!(%error, "Could not move a task’s issue with its pull request");
            }
        }
        Ok(())
    }

    async fn follow_one(
        &self,
        policies: &Policies,
        (its, link): (&Its, &IssueLink),
        (came, pulled): (Came, &Pulled),
    ) -> Result<(), Failed> {
        let Some(connection_id) = link.connection_id.clone() else {
            return Ok(());
        };
        // A merged task settles as done, so what it says goes where the person reads about the project: the coordinator's
        // thread.
        let coordinator = (its.coordinator.as_ref()).filter(|_| came == Came::Merged);
        let by = By {
            project_id: link.project_id.clone(),
            thread_id: coordinator.unwrap_or(&its.thread_id).clone(),
            actor_id: self.0.instance.system_id.clone(),
            word: "althar",
            // The project moves issues along with its tasks: it doesn't wait on the person.
            direct: true,
        };
        let target = Target::At {
            connection_id,
            reference: link.reference.clone(),
        };
        let Pulled { name, url } = pulled;
        // A task that did only part of its issue leaves it open: its merge says on the issue what landed, whether or not issues
        // move.
        if came == Came::Merged && link.part_of {
            let landed = its.landed();
            let body = format!("Part of this landed in [{name}]({url}), merged:\n\n{landed}");
            self.comment(by, &target, &body).await?;
            return Ok(());
        }
        if !policies
            .current(&link.project_id)
            .await?
            .rules
            .moves_issues()
        {
            return Ok(());
        }
        let at = self.0.found(&link.project_id, &target).await?;
        let Some(wanted) = moved_on(&at, came).await? else {
            return Ok(());
        };
        let came = match came {
            Came::Opened => "opened",
            Came::Merged => "merged",
        };
        let why = Why {
            url: url.clone(),
            task: its.title.clone(),
        };
        let about = (Some(format!("{name} {came}")), Some(why));
        self.propose(by, vec![(target, wanted)], about).await?;
        Ok(())
    }
}
