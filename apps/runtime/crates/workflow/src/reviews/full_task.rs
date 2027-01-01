//! Make it a full task (`makeFullTask`, packages/runtime/src/workflow/reviews/fastLane.ts): the review of a small change's pull
//! request started now, by the reviewer its plan names, in a review task of its own.

use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Writing, fields};
use althar_rt_read::thread::small_change_of;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::of_others::{Asked, Lead, Made, Reviews};

const REQUEST: &str =
    "Review this change before it merges: the person made it a full task. Say what you find.";

/// What starts one, as its task stands.
struct Change {
    project_id: String,
    url: String,
    merged: bool,
    lead: Lead,
}

fn refused(words: &str) -> ReadError {
    ReadError::Refused {
        by: "FastLaneRefused",
        words: words.to_owned(),
    }
}

/// The change to review and who reviews it; none where a review of it was made before, open or over.
fn change_of(connection: &Connection, task_id: &str) -> Result<Option<Change>, ReadError> {
    let plan = "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1";
    let plan: Option<String> = first(connection, plan, [task_id], |row| row.get(0))?;
    let Some(review) = small_change_of(plan.as_deref()).and_then(|small| small.review) else {
        return Err(refused(
            "Its plan names no reviewer, so Althar can’t start one. Ask for a review of it instead.",
        ));
    };
    // One whose host said no state is taken as an open change.
    let change = "SELECT url, coalesce(state, 'open') = 'merged' FROM external_links WHERE task_id = ?1 AND kind = 'change'
        ORDER BY created_at DESC, rowid DESC LIMIT 1";
    let change: Option<(String, bool)> = first(connection, change, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((url, merged)) = change else {
        return Err(refused("It has no pull request to review yet."));
    };
    let reviewed = "SELECT 1 FROM external_links WHERE kind = 'review' AND url = ?1 LIMIT 1";
    if first(connection, reviewed, [&url], |_| Ok(()))?.is_some() {
        return Ok(None);
    }
    let project = "SELECT project_id FROM tasks WHERE id = ?1";
    let project: Option<String> = first(connection, project, [task_id], |row| row.get(0))?;
    let text = |name: &str| review[name].as_str().map(str::to_owned);
    Ok(Some(Change {
        project_id: project.ok_or_else(|| refused("That task isn’t here any more."))?,
        url,
        merged,
        lead: Lead {
            agent_id: text("agentId").unwrap_or_default(),
            model: text("model"),
            effort: text("effort"),
        },
    }))
}

impl Reviews {
    /// Starts the review of a small change's pull request, asked from `device_id`; nothing where it was reviewed before.
    pub async fn full_task(&self, task_id: &str, device_id: &str) -> Result<(), ActError> {
        let id = task_id.to_owned();
        let read = move |connection: &Connection| change_of(connection, &id);
        let Some(change) = self.reads().run(Lane::Interactive, read).await? else {
            return Ok(());
        };
        let Change {
            project_id,
            url,
            merged,
            lead,
        } = change;
        let instance = self.instance();
        let (when, actor) = match merged {
            true => ("after", &instance.system_id),
            false => ("before", &instance.person_id),
        };
        // The same for the same pull request of the same task, so pressed twice it starts one.
        let digest = sha256_hex(&format!("{task_id}\0{url}\0{when}"));
        let asked = Asked {
            envelope: Envelope {
                command_id: format!("cmd_{}", &digest[..32]),
                command_type: "task.review",
                actor_id: actor.clone(),
                on_behalf_of: None,
                device_id: device_id.to_owned(),
                aggregate_id: None,
                payload: fields! { "taskId" => task_id, "afterMerge" => merged },
            },
            project_id,
            pull_request: url,
            lead,
            request: Some(REQUEST.to_owned()),
            since: None,
            planned: false,
            after_merge: merged,
            posts: None,
        };
        let links = |_: &Writing<'_>, _: &str| Ok(());
        let also = |_: &Writing<'_>, _: &Made<'_>| Ok::<_, ActError>(());
        Box::pin(self.start(asked, links, also)).await.map(drop)
    }
}
