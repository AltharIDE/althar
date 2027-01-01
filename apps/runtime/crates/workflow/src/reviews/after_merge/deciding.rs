//! Whether a merge owes a review, and by whom: decided once for each, and kept. That none is owed is a definitive decision too:
//! choices made after must not resurrect an earlier merge.

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, params};
use althar_record::{Fact, Writing, fields, sql};
use althar_rt_read::thread::after_merge_now;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::record::{Reviewer, Row, is_commit, place_of, row_of, set_state};
use super::{Inner, MergeReviews, Place};
use crate::changes::ship::parameters::is;

const NO_REVIEW_OWED: &str = "external_link.merge_review_not_owed";

/// The reviewer a task's latest plan names.
pub(super) enum Named {
    /// None, as it has no plan, or one without a review.
    Nobody,
    /// A plan that can't be read, which is no evidence that no reviewer was configured.
    Unreadable,
    /// Who, and whether it reads only once the work merged.
    By(Reviewer, bool),
}

pub(super) fn reviewer_of(connection: &Connection, task_id: &str) -> Result<Named, ReadError> {
    let plan: Option<String> = first(
        connection,
        "SELECT parameters FROM task_plans WHERE task_id = ?1 ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let Some(plan) = plan else {
        return Ok(Named::Nobody);
    };
    let Ok(plan) = Json::parse(&plan) else {
        return Ok(Named::Unreadable);
    };
    let Some(Json::List(steps)) = plan.get("steps") else {
        return Ok(Named::Unreadable);
    };
    let after = is(&plan, "reviewAfterMerge");
    let mut reviews = steps.iter();
    let review = reviews.find(|step| step.text_of("key") == Some("review"));
    // A plan reviewed after its merge skips its review before it, and keeps its reviewer.
    let review = review.filter(|review| after || !is(review, "skipped"));
    let reviewer = review.and_then(Reviewer::planned);
    Ok(reviewer.map_or(Named::Nobody, |reviewer| Named::By(reviewer, after)))
}

/// A task's merged pull request, as its link has it.
#[derive(Clone, Debug)]
pub(super) struct Merged {
    id: String,
    project_id: String,
    revision: i64,
    snapshot: Json,
}

impl Merged {
    fn of(
        connection: &Connection,
        (task_id, url): (&str, &str),
    ) -> Result<Option<Self>, ReadError> {
        let link: Option<(String, String, i64, String)> = first(
            connection,
            "SELECT id, project_id, revision, snapshot FROM external_links
            WHERE task_id = ?1 AND kind = 'change' AND url = ?2 ORDER BY created_at DESC, rowid DESC LIMIT 1",
            [task_id, url],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )?;
        let Some((id, project_id, revision, snapshot)) = link else {
            return Ok(None);
        };
        let snapshot = Json::parse(&snapshot)
            .map_err(|error| ReadError::unreadable("a pull request's snapshot", error))?;
        Ok(Some(Self {
            id,
            project_id,
            revision,
            snapshot,
        }))
    }

    fn state(&self) -> Option<&str> {
        self.snapshot.text_of("state")
    }

    fn head(&self) -> Option<&str> {
        let head = self.snapshot.text_of("headSha");
        head.filter(|head| !head.is_empty())
    }

    fn number(&self) -> Option<i64> {
        match self.snapshot.get("number") {
            Some(Json::Number(number)) => Some(*number as i64),
            _ => None,
        }
    }

    fn decided(&self, connection: &Connection) -> Result<bool, ReadError> {
        let decided = "SELECT 1 FROM record_events WHERE aggregate_type = 'external_link' AND aggregate_id = ?1 AND type = ?2 LIMIT 1";
        let decided = first(connection, decided, [&self.id, NO_REVIEW_OWED], |_| Ok(()))?;
        Ok(decided.is_some())
    }

    /// Kept: no review is owed after it, and why.
    fn owes_none(
        &self,
        writing: &Writing<'_>,
        system_id: &str,
        (url, reason): (&str, &str),
    ) -> Result<(), ActError> {
        if writing.read(|connection| self.decided(connection).map_err(ActError::from))? {
            return Ok(());
        }
        writing.record(&Fact {
            project_id: Some(&self.project_id),
            aggregate_type: AggregateType::ExternalLink,
            aggregate_id: &self.id,
            revision: self.revision,
            kind: NO_REVIEW_OWED,
            payload: fields! { "url" => url, "reason" => reason },
            actor_id: system_id,
            command_id: None,
        })?;
        Ok(())
    }
}

/// What a merge owes, as far as the store says.
enum Stands {
    /// Decided already, or nothing that can be: it isn't merged as far as its host said, or its plan can't be read.
    Nothing,
    /// Its review is kept.
    Kept,
    /// None is owed, and why.
    None(Merged, &'static str),
    /// One is, unless its last review read all of it, which only git knows.
    Reads(Merged, Reviewer),
}

fn stands(connection: &Connection, (task_id, url): (&str, &str)) -> Result<Stands, ReadError> {
    if row_of(connection, url)?.is_some() {
        return Ok(Stands::Kept);
    }
    let merged = Merged::of(connection, (task_id, url))?;
    let Some(merged) = merged.filter(|merged| merged.state() == Some("merged")) else {
        return Ok(Stands::Nothing);
    };
    if merged.decided(connection)? {
        return Ok(Stands::Nothing);
    }
    let (reviewer, after) = match reviewer_of(connection, task_id)? {
        Named::Unreadable => return Ok(Stands::Nothing),
        Named::Nobody => return Ok(Stands::None(merged, "no_reviewer")),
        Named::By(reviewer, after) => (reviewer, after),
    };
    if !after {
        return Ok(Stands::None(merged, "before_ship"));
    }
    let rule = after_merge_now(connection, (&merged.project_id, task_id))?;
    if rule == "none" {
        return Ok(Stands::None(merged, "rule_none"));
    }
    // Reviewed already in a review task of its own, as an Althar before this one did.
    let its_own = "SELECT 1 FROM external_links WHERE kind = 'review' AND url = ?1 LIMIT 1";
    if first(connection, its_own, [url], |_| Ok(()))?.is_some() {
        return Ok(Stands::None(merged, "review_task"));
    }
    Ok(Stands::Reads(merged, reviewer.bringing(&rule)))
}

/// Decides, as a pull request of a task's is heard merged, what the store alone can: that no review is owed for it, kept. Whether
/// its review starts now: one may be owed, or is, and is `landed`. One kept that landed before is tried again as its wait is over.
pub(crate) fn decides(
    writing: &Writing<'_>,
    system_id: &str,
    (task_id, url, landed): (&str, &str, bool),
) -> Result<bool, ActError> {
    let stands =
        writing.read(|connection| stands(connection, (task_id, url)).map_err(ActError::from))?;
    match stands {
        Stands::Nothing => Ok(false),
        Stands::Kept => Ok(landed),
        Stands::Reads(..) => Ok(true),
        Stands::None(merged, reason) => {
            merged.owes_none(writing, system_id, (url, reason))?;
            Ok(false)
        }
    }
}

/// A review owed, as it is first kept.
struct Owes<'a> {
    of: &'a Merged,
    url: &'a str,
    task_id: &'a str,
    base: Option<String>,
    head: Option<&'a str>,
    reviewer: &'a Reviewer,
}

impl Owes<'_> {
    /// Owed: beside one there already nothing, but where `again`, over one still owed or stopped.
    fn keep(&self, writing: &Writing<'_>, again: bool) -> Result<(), ActError> {
        let base = self.base.as_deref().filter(|base| is_commit(base));
        let at = writing.timestamp()?;
        let owed = params![
            self.url,
            self.task_id,
            self.of.project_id,
            self.of.number(),
            base,
            self.head,
            self.reviewer.json().text(),
            at
        ];
        let owe = if again {
            sql!(
                "INSERT INTO merge_reviews (url, task_id, project_id, number, base, head, state, reviewer, findings, attempts,
                  created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'owed', ?7, '[]', 0, ?8, ?8)
                ON CONFLICT (url) DO UPDATE SET state = 'owed', base = excluded.base, head = NULL, reviewer = excluded.reviewer,
                  updated_at = excluded.updated_at
                WHERE merge_reviews.state IN ('owed', 'stopped')"
            )
        } else {
            sql!(
                "INSERT INTO merge_reviews (url, task_id, project_id, number, base, head, state, reviewer, findings, attempts,
                  created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'owed', ?7, '[]', 0, ?8, ?8)
                ON CONFLICT (url) DO NOTHING"
            )
        };
        writing.run(owe, owed)?;
        Ok(())
    }
}

/// A review owed, and whether its pull request merged.
pub(super) enum Landed {
    Yes(Row),
    /// Not yet, closed without, or, by the rule as it merged, no longer owed.
    No,
}

/// The merged head, where the review owed has none yet: what its pull request's host last said, once it merged. What is owed, and
/// what it brings back, is read by the rule now, not as it was owed.
pub(super) fn landed(writing: &Writing<'_>, system_id: &str, row: Row) -> Result<Landed, ActError> {
    if row.head.is_some() {
        return Ok(Landed::Yes(row));
    }
    let (task_id, url) = (row.task_id.clone(), row.url.clone());
    let link = writing
        .read(|connection| Merged::of(connection, (&task_id, &url)).map_err(ActError::from))?;
    let Some(link) = link else {
        return Ok(Landed::No);
    };
    if link.state() == Some("closed") {
        set_state(
            writing,
            &url,
            ("stopped", Some("It closed without merging.")),
        )?;
        return Ok(Landed::No);
    }
    let (Some("merged"), Some(head)) = (link.state(), link.head()) else {
        return Ok(Landed::No);
    };
    let (named, rule) = writing.read(|connection| {
        let rule = after_merge_now(connection, (&row.project_id, &task_id))?;
        Ok::<_, ActError>((reviewer_of(connection, &task_id)?, rule))
    })?;
    if rule == "none" && matches!(named, Named::By(_, true)) {
        link.owes_none(writing, system_id, (&url, "rule_none"))?;
        writing.run(
            sql!("DELETE FROM merge_reviews WHERE url = ?1 AND state = 'owed'"),
            [&url],
        )?;
        touch_task(writing, &task_id)?;
        return Ok(Landed::No);
    }
    let reviewer = row
        .reviewer()
        .map(|reviewer| reviewer.bringing(&rule).json().text());
    writing.run(
        sql!(
            "UPDATE merge_reviews SET head = ?2, reviewer = coalesce(?3, reviewer) WHERE url = ?1"
        ),
        params![url, head, reviewer],
    )?;
    let row = writing.read(|connection| row_of(connection, &url).map_err(ActError::from))?;
    Ok(row.map_or(Landed::No, Landed::Yes))
}

impl MergeReviews {
    /// Merge now, with commits not shipped: the pull request is owed a review after it merges, whenever its plan's is, from what
    /// the last review read in each worktree (`marks`, by path), before it is merged. A task with no reviewer gets none, nor does
    /// one reviewed after its merges whose rule says none.
    pub(crate) async fn owes(
        &self,
        task_id: &str,
        url: &str,
        marks: Vec<(String, String)>,
    ) -> Result<(), ActError> {
        let inner = &self.0;
        let (task, url, device) = (
            task_id.to_owned(),
            url.to_owned(),
            inner.instance.device_id.clone(),
        );
        let owing = inner.write(move |writing| {
            let owed = writing.read(|connection| {
                let Named::By(reviewer, after) = reviewer_of(connection, &task)? else {
                    return Ok(None);
                };
                let Some(link) = Merged::of(connection, (&task, &url))? else {
                    return Ok(None);
                };
                let rule = after_merge_now(connection, (&link.project_id, &task))?;
                if rule == "none" && after {
                    return Ok(None);
                }
                let place = place_of(connection, (&task, &url, &device))?;
                Ok::<_, ActError>(Some((link, reviewer.bringing(&rule), place)))
            })?;
            let Some((link, reviewer, place)) = owed else {
                return Ok(());
            };
            let path = place.map(|place| place.path.to_string_lossy().into_owned());
            let mut marks = marks.into_iter();
            let base = marks.find(|(at, _)| Some(at) == path.as_ref());
            let owes = Owes {
                of: &link,
                url: &url,
                task_id: &task,
                base: base.map(|(_, base)| base),
                head: None,
                reviewer: &reviewer,
            };
            owes.keep(writing, true)
        });
        inner.decisions.with_lock(task_id, owing).await
    }
}

impl Inner {
    /// A pull request merged: what it owes is decided and kept, and what is owed starts. Its caller holds the task's lock.
    pub(super) async fn merged(&self, task_id: &str, url: &str) -> Result<(), ActError> {
        let (task, at, device) = (
            task_id.to_owned(),
            url.to_owned(),
            self.instance.device_id.clone(),
        );
        let read = self.read(move |connection| {
            let stands = stands(connection, (&task, &at))?;
            Ok((stands, place_of(connection, (&task, &at, &device))?))
        });
        let (merged, reviewer, place) = match read.await? {
            (Stands::Nothing, _) => return Ok(()),
            (Stands::Kept, _) => return Box::pin(self.start(url)).await,
            (Stands::None(merged, reason), _) => {
                return self.owes_none(merged, (url, reason)).await;
            }
            (Stands::Reads(merged, reviewer), place) => (merged, reviewer, place),
        };
        let read = match &place {
            Some(place) => self.read_of(place, &merged).await?,
            None => ReadSoFar::Unknown,
        };
        let base = match read {
            // What the last review read is the merged head itself, and nothing is owed.
            ReadSoFar::All => return self.owes_none(merged, (url, "already_reviewed")).await,
            ReadSoFar::UpTo(commit) => Some(commit),
            ReadSoFar::Unknown => place.and_then(|place| place.base),
        };
        let (task, at) = (task_id.to_owned(), url.to_owned());
        let owing = self.write(move |writing| {
            let owes = Owes {
                of: &merged,
                url: &at,
                task_id: &task,
                base,
                head: merged.head(),
                reviewer: &reviewer,
            };
            owes.keep(writing, false)
        });
        owing.await?;
        Box::pin(self.start(url)).await
    }

    async fn owes_none(
        &self,
        merged: Merged,
        (url, reason): (&str, &'static str),
    ) -> Result<(), ActError> {
        let (url, system) = (url.to_owned(), self.instance.system_id.clone());
        self.write(move |writing| merged.owes_none(writing, &system, (&url, reason)))
            .await
    }

    async fn read_of(&self, place: &Place, merged: &Merged) -> Result<ReadSoFar, ActError> {
        let Some(dir) = place.git_dir().await else {
            return Ok(ReadSoFar::Unknown);
        };
        let said = (merged.head(), merged.number());
        let Some(head) = self.merged_commit(&dir, said, place).await else {
            return Ok(ReadSoFar::Unknown);
        };
        Ok(match self.reviewed_up_to(&place.id, &dir, &head).await? {
            Some(up_to) if up_to == head => ReadSoFar::All,
            Some(up_to) => ReadSoFar::UpTo(up_to),
            None => ReadSoFar::Unknown,
        })
    }

    /// The merges of tasks reviewed after them with no review owed, kept or done, nor one decided against: what a stop between a
    /// merge's snapshot and its owing leaves.
    pub(super) async fn missed(&self) -> Result<Vec<(String, String)>, ActError> {
        self.read(|connection| {
            rows(
                connection,
                "SELECT x.task_id, x.url FROM external_links x JOIN tasks k ON k.id = x.task_id
                WHERE x.kind = 'change' AND x.state = 'merged' AND k.state <> 'abandoned'
                  AND k.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)
                  AND EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = x.task_id
                    AND json_extract(p.parameters, '$.reviewAfterMerge') = 1)
                  AND NOT EXISTS (SELECT 1 FROM merge_reviews m WHERE m.url = x.url)
                  AND NOT EXISTS (SELECT 1 FROM external_links rv WHERE rv.kind = 'review' AND rv.url = x.url)
                  AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'external_link' AND e.aggregate_id = x.id
                    AND e.type = 'external_link.merge_review_not_owed')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .await
    }
}

/// What of a merge its task's last review read.
enum ReadSoFar {
    All,
    UpTo(String),
    /// None of it, or nothing that can be found here.
    Unknown,
}
