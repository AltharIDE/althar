//! A review after a merge, as the store keeps it (`merge_reviews`), and who reads it.

use std::path::PathBuf;

use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row as Kept};
use althar_record::{Writing, fields, sql};
use althar_rt_place::worktrees::review_copy::MERGE_REVIEW;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::Place;

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub url: String,
    pub task_id: String,
    pub project_id: String,
    pub number: Option<i64>,
    pub head: Option<String>,
    pub state: String,
    reviewer: Option<String>,
    pub findings: String,
    pub attempts: i64,
}

const ROW: &str = "SELECT url, task_id, project_id, number, head, state, reviewer, findings, attempts FROM merge_reviews";

impl Row {
    fn of(row: &Kept<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            url: row.get(0)?,
            task_id: row.get(1)?,
            project_id: row.get(2)?,
            number: row.get(3)?,
            head: row.get(4)?,
            state: row.get(5)?,
            reviewer: row.get(6)?,
            findings: row.get(7)?,
            attempts: row.get(8)?,
        })
    }

    /// Whether it is owed before its pull request merged, which it waits for.
    pub fn waits_for_merge(&self) -> bool {
        self.head.is_none() && self.is_under_way()
    }

    pub fn is_under_way(&self) -> bool {
        matches!(self.state.as_str(), "owed" | "running")
    }

    /// The pull request as its host's words name it: `#715`.
    pub fn words(&self) -> String {
        match self.number {
            Some(number) => format!("#{number}"),
            None => {
                let last = self.url.rsplit('/').next();
                last.unwrap_or("the pull request").to_owned()
            }
        }
    }

    /// Who reads it; none where that can't be read.
    pub fn reviewer(&self) -> Option<Reviewer> {
        Reviewer::kept(&Json::parse(self.reviewer.as_deref()?).ok()?)
    }
}

pub(super) fn row_of(connection: &Connection, url: &str) -> Result<Option<Row>, ReadError> {
    first(connection, &format!("{ROW} WHERE url = ?1"), [url], Row::of)
}

/// A task's reviews after its merges, oldest first.
pub(super) fn rows_of(connection: &Connection, task_id: &str) -> Result<Vec<Row>, ReadError> {
    let all = format!("{ROW} WHERE task_id = ?1 ORDER BY created_at, rowid");
    rows(connection, &all, [task_id], Row::of)
}

/// Who reads what merged: the plan's reviewer; and what its findings bring back to the person, as the rule said when the merge was
/// heard, `major` for one owed before that was kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reviewer {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    brings_back: Option<String>,
}

impl Reviewer {
    /// The one a plan's step names; none where it names no agent.
    pub fn planned(step: &Json) -> Option<Self> {
        let text = |name: &str| step.text_of(name).map(str::to_owned);
        Some(Self {
            agent_id: text("agentId")?,
            model: text("model"),
            effort: text("effort"),
            brings_back: None,
        })
    }

    fn kept(kept: &Json) -> Option<Self> {
        let known = |rule: &&str| matches!(*rule, "major" | "all");
        let rule = kept.text_of("bringsBack");
        Some(Self {
            brings_back: rule.filter(known).map(str::to_owned),
            ..Self::planned(kept)?
        })
    }

    /// The same, bringing back what `rule` says; what a rule of none would is what `major` does.
    pub fn bringing(mut self, rule: &str) -> Self {
        let rule = if rule == "all" { "all" } else { "major" };
        self.brings_back = Some(rule.to_owned());
        self
    }

    pub fn json(&self) -> Json {
        fields! {
            "agentId" => &self.agent_id,
            "model" => self.model.clone(),
            "effort" => self.effort.clone(),
            "bringsBack" if self.brings_back.clone(),
        }
    }

    /// Whether findings of these severities come back to the person: any where the rule says all, else a blocking or a major one.
    pub fn brings_back<'a>(&self, mut severities: impl Iterator<Item = &'a str>) -> bool {
        match self.brings_back.as_deref() {
            Some("all") => severities.next().is_some(),
            _ => severities.any(|severity| matches!(severity, "blocking" | "major")),
        }
    }
}

/// Puts a review where it stands now, with what is said of it.
pub(super) fn set_state(
    writing: &Writing<'_>,
    url: &str,
    (state, message): (&str, Option<&str>),
) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    writing.run(
        sql!("UPDATE merge_reviews SET state = ?2, message = ?3, updated_at = ?4 WHERE url = ?1"),
        (url, state, message, at),
    )?;
    Ok(())
}

/// Owed again, for a later try, with why.
pub(super) fn owed_again(writing: &Writing<'_>, url: &str, why: &str) -> Result<(), ActError> {
    let at = writing.timestamp()?;
    writing.run(
        sql!(
            "UPDATE merge_reviews SET state = 'owed', attempts = attempts + 1, message = ?2, updated_at = ?3 WHERE url = ?1"
        ),
        (url, why, at),
    )?;
    Ok(())
}

/// The task's own thread, where its lines go.
pub(super) fn thread_of(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task' LIMIT 1";
    first(connection, thread, [task_id], |row| row.get(0))
}

/// The thread the task's reviews after its merges run in, where one was made.
pub(super) fn reviews_thread(
    connection: &Connection,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    let thread =
        "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'step' AND node_key = ?2 LIMIT 1";
    first(connection, thread, [task_id, MERGE_REVIEW], |row| {
        row.get(0)
    })
}

/// Says something of a review in its task's thread.
pub(super) fn say(writing: &Writing<'_>, row: &Row, said: &Content) -> Result<(), ActError> {
    let thread =
        writing.read(|connection| thread_of(connection, &row.task_id).map_err(ActError::from))?;
    if let Some(thread) = thread {
        add_item(writing, &At::of(&row.project_id, &thread), said)?;
    }
    Ok(())
}

/// The worktree the pull request came from, the repository's checkout here its commits live in, and what Althar pushed of it.
pub(super) fn place_of(
    connection: &Connection,
    (task_id, url, device_id): (&str, &str, &str),
) -> Result<Option<Place>, ReadError> {
    first(
        connection,
        "SELECT w.id, w.path, coalesce(w.base_commit, w.base_ref), coalesce(c.branch, w.branch), c.head_commit,
          (SELECT l.path FROM repository_locations l WHERE l.binding_id = w.binding_id AND l.device_id = ?3)
        FROM folders w LEFT JOIN repository_changes c ON c.folder_id = w.id AND c.pull_request_url = ?2
        WHERE w.task_id = ?1 AND w.device_id = ?3
        ORDER BY c.id IS NULL, w.created_at, w.rowid LIMIT 1",
        [task_id, url, device_id],
        |row| {
            Ok(Place {
                id: row.get(0)?,
                path: row.get::<_, String>(1)?.into(),
                base: row.get(2)?,
                branch: row.get(3)?,
                pushed: row.get(4)?,
                repository: row.get::<_, Option<String>>(5)?.map(PathBuf::from),
            })
        },
    )
}

/// Whether it is a whole commit's id, as git writes one.
pub(super) fn is_commit(said: &str) -> bool {
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    matches!(said.len(), 40 | 64) && said.bytes().all(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads(rule: &str) -> Reviewer {
        let step = fields! { "agentId" => "a", "model" => "m" };
        Reviewer::planned(&step).unwrap().bringing(rule)
    }

    #[test]
    fn brings_back_what_its_rule_says() {
        assert!(reads("all").brings_back(["nit"].into_iter()));
        assert!(!reads("all").brings_back([].into_iter()));
        assert!(!reads("major").brings_back(["nit", "minor"].into_iter()));
        assert!(reads("major").brings_back(["nit", "major"].into_iter()));
        assert!(reads("none").brings_back(["blocking"].into_iter()));
        assert!(!reads("none").brings_back(["minor"].into_iter()));
    }

    #[test]
    fn a_reviewer_is_kept_and_read_again() {
        let kept = reads("all");
        assert_eq!(Reviewer::kept(&kept.json()), Some(kept));
        let before = fields! { "agentId" => "a", "model" => Json::Null };
        assert!(
            !Reviewer::kept(&before)
                .unwrap()
                .brings_back(["minor"].into_iter())
        );
        assert_eq!(Reviewer::kept(&fields! { "model" => "m" }), None);
    }
}
