//! What a look keeps of a pull request: what was said on it, how its merge queue sent it back, where it stands now, and what
//! its thread shows of each, in one transaction (packages/runtime/src/workflow/changes/listening.ts, `pollThrough`; changeHost.ts,
//! `stampMerged`, `settleAsked`). So a stop leaves all of it or none.

use althar_connectors::model::{ChangeState, LeftQueue};
use althar_domain::ThreadItemKind;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, sql};
use althar_rt_place::code_hosts::queue_words::{
    QueueDetail, left_queue_for_lead, left_queue_linked, left_queue_note, left_queue_note_for_lead,
    left_queue_unclaimed, queue_own_failures, send_back_hint,
};
use althar_rt_store::follow_ups::Owed;
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::heard::{Heard, News, hear, hear_anew, show};
use super::keeping::{keep_closed, keep_seen, moved};
use super::look::Look;
use super::records::{Link, Snapshot, json_of};
use super::said::{AllSaid, ForLead, Hearing};
use crate::failed::Failed;

/// Whose write it is.
const BY: &str = "changeListening.poll";

/// How its merge queue took a pull request out.
pub(super) struct Leaving {
    pub why: Option<LeftQueue>,
    /// How many times it did, this one among them.
    pub times: i64,
    pub detail: Option<QueueDetail>,
    /// The repository's default branch, and the one it goes into.
    pub base: String,
    pub target: String,
    /// Whether a lead can be told of it now, and whether one is still to be told of it by an earlier look.
    pub hears: bool,
    pub owed: bool,
}

/// What a look saw.
pub(super) struct Seen {
    pub before: Snapshot,
    pub after: Snapshot,
    /// Its page and its head, as its host has them now.
    pub url: String,
    pub head: Option<String>,
    /// The line saying it is in its merge queue, where it went in from outside Althar.
    pub entered: Option<Content>,
    pub left: Option<Leaving>,
    pub said: AllSaid,
    /// The bots the project trusts.
    pub trusted: Vec<String>,
}

impl Look<'_> {
    /// Keeps it, giving what of it the lead hears.
    pub(super) async fn keep(&self, seen: Seen, lead: ForLead) -> Result<ForLead, Failed> {
        let link = self.link.clone();
        let (name, system_id) = (self.name.to_owned(), self.of.instance.system_id.clone());
        let follow_ups = self.of.follow_ups.clone();
        let keeping = move |writing: &Writing<'_>| {
            let mut lead = lead.clone();
            let its = Keeping {
                writing,
                system_id: &system_id,
                link: &link,
                name: &name,
                seen: &seen,
            };
            its.said(&mut lead)?;
            its.queue(&mut lead)?;
            its.state(&mut lead)?;
            let (before, after) = (&seen.before, &seen.after);
            let with = moved(writing, &link, before, after)?;
            if before.url() != after.url() {
                asked_moved(writing, &link.task_id, (before.url(), after.url()))?;
            }
            let closes = before.is_open() && after.state() == ChangeState::Closed;
            let owed: Option<Owed> = if closes {
                let kept = (&link, after);
                keep_closed(writing, &follow_ups, &system_id, kept.0, kept.1, BY, with)?
            } else {
                keep_seen(writing, &system_id, &link, after, BY, with)?;
                None
            };
            // Merged or closed, it takes no more pushes: what the lead asked to push to it is closed.
            if !after.is_open() {
                settle_asked(writing, &link.task_id, after.url(), "closed")?;
            }
            if after.state() == ChangeState::Merged && before.state() != ChangeState::Merged {
                stamp_merged(writing, &link, after)?;
            }
            Ok::<_, ActError>((lead, owed))
        };
        let (lead, owed) = self.of.ledger.write(None, keeping).await?;
        if let Some(owed) = owed {
            self.of.follow_ups.release(owed);
        }
        Ok(lead)
    }
}

/// One being kept.
struct Keeping<'a, 'w> {
    writing: &'a Writing<'w>,
    system_id: &'a str,
    link: &'a Link,
    name: &'a str,
    seen: &'a Seen,
}

impl Keeping<'_, '_> {
    fn said(&self, lead: &mut ForLead) -> Result<(), ActError> {
        let hearing = Hearing {
            writing: self.writing,
            system_id: self.system_id,
            link: self.link,
            name: self.name,
            head: self.seen.head.as_deref(),
            trusted: &self.seen.trusted,
            open: self.seen.after.is_open(),
        };
        hearing.hear_all(&self.seen.said, lead)
    }

    /// Into its merge queue or out of it.
    fn queue(&self, lead: &mut ForLead) -> Result<(), ActError> {
        if let Some(entered) = &self.seen.entered {
            show(self.writing, self.link, entered)?;
        }
        let Some(left) = &self.seen.left else {
            return Ok(());
        };
        let (why, detail) = (left.why, left.detail.as_ref());
        let mut payload = fields! {
            "reason" => why.map_or(Json::from("other"), |why| json_of(&why)),
            "sha" => self.seen.head.clone(),
        };
        if let Some(detail) = detail {
            payload.set_before("queueSha", detail.queue_sha.clone(), &[]);
            payload.set_before("failed", detail.failing.clone(), &[]);
            payload.set_before("detail", detail.logs.clone(), &[]);
            if let Some(main) = &detail.main {
                payload.set_before("main", main.as_str(), &[]);
            }
            payload.set_before("jobs", json_of(&detail.jobs), &[]);
        }
        if !left.hears {
            payload.set_before("untold", true, &[]);
        }
        // Its lead is put to work only where Althar knows the reason is the pull request's own: a job its build failed that the
        // default branch doesn't, or a conflict with what is ahead of it. Else the person hears that nothing names it, and its
        // lead reads it with its next turn, so it doesn't guess and push.
        let own = why == Some(LeftQueue::Conflict) || !queue_own_failures(why, detail).is_empty();
        let id = format!("queue_left:{}", left.times);
        let heard = Heard::new("queue_left", id, payload);
        let shown = Some(self.taken(left, own));
        let known = hear_anew(self.writing, self.system_id, self.link, &heard, shown)?;
        if known == News::Old && !left.owed {
            return Ok(());
        }
        lead.happened = true;
        if own {
            let said = match detail {
                Some(_) => left_queue_for_lead(self.name, why, detail),
                None => left_queue_note(self.name, why),
            };
            // Not a conflict: an update from its target is update_branch or the queue, not a new round.
            let said = if why == Some(LeftQueue::Conflict) {
                said
            } else {
                format!("{said}\n\n{}", send_back_hint(&left.target))
            };
            lead.tell(said);
            lead.addressed = true;
        } else if why == Some(LeftQueue::Removed) {
            lead.notes.push(left_queue_note(self.name, why));
        } else {
            lead.notes
                .push(left_queue_note_for_lead(self.name, why, detail));
        }
        Ok(())
    }

    /// The person's line names what failed, each linked to its page, and folds the logs' ends under it; what the lead is told
    /// (the logs as text, their framing, its tools) stays the lead's. Where the build couldn't be read, the host's answer folds.
    fn taken(&self, left: &Leaving, own: bool) -> Content {
        let (why, detail) = (left.why, left.detail.as_ref());
        let (title, links) = left_queue_linked(self.name, &self.seen.url, why, detail);
        let explains = !own && why != Some(LeftQueue::Removed);
        let description = explains.then(|| left_queue_unclaimed(why, detail, &left.base));
        let unread = detail.filter(|detail| detail.failing.is_empty() && !detail.logs.is_empty());
        let details = unread.map(|detail| detail.logs.join("\n\n"));
        let links: Vec<Json> = links
            .into_iter()
            .map(|link| {
                fields! { "label" => link.label, "url" => link.url, "at" => link.at as i64 }
            })
            .collect();
        let logs: Vec<Json> = detail
            .map(|detail| detail.jobs.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|job| {
                fields! {
                    "name" => job.name.as_str(),
                    "url" => json_of(&job.url),
                    "log" => json_of(&job.tail),
                    "missing" => json_of(&job.missing),
                }
            })
            .collect();
        content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" if description,
            "details" if details,
            "links" if Some(links).filter(|links| !links.is_empty()),
            "logs" if Some(logs).filter(|logs| !logs.is_empty()),
        )
    }

    /// Merged, closed, or ready for review now.
    fn state(&self, lead: &mut ForLead) -> Result<(), ActError> {
        let Seen { before, after, .. } = self.seen;
        let arrival = |kind: &'static str| {
            content!(Arrival;
                "source" => self.link.product.as_str(),
                "kind" => kind,
                "from" => Json::Null,
                "where" => self.name,
                "url" => self.seen.url.as_str(),
            )
        };
        if after.state() == before.state() {
            if before.draft() && !after.draft() {
                lead.happened = true;
                show(self.writing, self.link, &arrival("ready"))?;
            }
            return Ok(());
        }
        lead.happened = true;
        let kind = match after.state() {
            ChangeState::Merged => "merged",
            ChangeState::Closed => "closed",
            ChangeState::Open => return Ok(()),
        };
        let head = self.seen.head.as_deref();
        let id = format!("{kind}:{}", head.unwrap_or("null"));
        let heard = Heard::new(kind, id, fields! { "sha" => head });
        hear(self.writing, self.system_id, self.link, &heard, None)?;
        show(self.writing, self.link, &arrival(kind))
    }
}

/// A push the lead asked for.
pub(super) struct Asked {
    pub id: String,
    pub project_id: String,
    pub content: Content,
}

/// The pushes the lead asked for on a pull request that still wait for the person, oldest first.
pub(super) fn asked_of(
    connection: &Connection,
    task_id: &str,
    url: &str,
) -> Result<Vec<Asked>, ReadError> {
    let asked: Vec<(String, String, String)> = rows(
        connection,
        "SELECT i.id, i.project_id, i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id
            WHERE t.task_id = ?1 AND t.kind = 'task' AND i.kind = 'push_request'
              AND json_extract(i.content, '$.url') = ?2 AND json_extract(i.content, '$.state') = 'open'
            ORDER BY i.sequence",
        [task_id, url],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let read = asked.into_iter().filter_map(|(id, project_id, kept)| {
        let content = Content::read(ThreadItemKind::PushRequest, &kept)?;
        Some(Asked {
            id,
            project_id,
            content,
        })
    });
    Ok(read.collect())
}

fn open_asked(writing: &Writing<'_>, task_id: &str, url: &str) -> Result<Vec<Asked>, ActError> {
    writing.read(|connection| Ok(asked_of(connection, task_id, url)?))
}

/// They go with their pull request, whose page moved.
fn asked_moved(
    writing: &Writing<'_>,
    task_id: &str,
    (was, is): (&str, &str),
) -> Result<(), ActError> {
    for mut asked in open_asked(writing, task_id, was)? {
        asked.content.set("url", is);
        update_item(writing, &asked.project_id, &asked.id, &asked.content)?;
    }
    Ok(())
}

/// They are settled: pushed, asked for again, or their pull request closed.
pub fn settle_asked(
    writing: &Writing<'_>,
    task_id: &str,
    url: &str,
    state: &'static str,
) -> Result<(), ActError> {
    for asked in open_asked(writing, task_id, url)? {
        settle_one(writing, asked, state)?;
    }
    Ok(())
}

pub(super) fn settle_one(
    writing: &Writing<'_>,
    mut asked: Asked,
    state: &'static str,
) -> Result<(), ActError> {
    asked.content.set("state", state);
    asked.content.set("settledAt", writing.timestamp()?);
    update_item(writing, &asked.project_id, &asked.id, &asked.content)?;
    Ok(())
}

/// A merged change of several, a stamped row of the thread's: "Merged · Lane heights into main." With one change, the
/// thread's line on the pull request says it.
pub(super) fn stamp_merged(
    writing: &Writing<'_>,
    link: &Link,
    merged: &Snapshot,
) -> Result<(), ActError> {
    type Row = (String, Option<String>, Option<String>, String, i64);
    let one: Option<Row> = writing.read(|connection: &Connection| {
        let found: Result<_, ReadError> = first(
            connection,
            "SELECT w.project_id, t.id AS thread_id, w.name, w.branch,
              (SELECT count(DISTINCT coalesce(o.name, '')) FROM folders o WHERE o.task_id = w.task_id AND o.access = 'write'
                AND o.reviewing IS NULL AND o.state IN ('ready', 'away')) AS changes
            FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            LEFT JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task'
            WHERE c.pull_request_url = ?1 AND w.task_id = ?2 LIMIT 1",
            [merged.url(), &link.task_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        );
        found.map_err(ActError::from)
    })?;
    let Some((project_id, Some(thread_id), name, branch, changes)) = one else {
        return Ok(());
    };
    if changes < 2 {
        return Ok(());
    }
    let name = name.unwrap_or(branch);
    let into = merged.target().unwrap_or("main");
    let stamped = content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => format!("Merged · {name} into {into}."),
        "description" => Json::Null,
        "step" => fields! {
            "kind" => "merged",
            "name" => name.as_str(),
            "branch" => into,
            "toward" => Json::Null,
        },
    );
    add_item(writing, &At::of(&project_id, &thread_id), &stamped)?;
    Ok(())
}

/// A look over, its lead told and what follows done: where the next starts from, and, merged or closed, that it is listened
/// to no more. Only now: until it is written, a look cut short is taken up again whole.
pub(super) fn look_ended(
    writing: &Writing<'_>,
    link: &Link,
    cursor: Option<String>,
    settled: bool,
) -> Result<(), ActError> {
    writing.run(
        sql!(
            "UPDATE external_links SET polled_at = ?1, cursor = coalesce(?2, cursor), listening = CASE WHEN ?3 THEN 0 ELSE listening END
            WHERE id = ?4"
        ),
        (writing.timestamp()?, cursor, settled, &link.id),
    )?;
    Ok(())
}
