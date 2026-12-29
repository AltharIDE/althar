//! A followed pull request's row, what is read of it and what it brings the coordinator as news (`followed_pulls`;
//! packages/runtime/src/workflow/pullRequests/follow.ts).

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row as Read, params};
use althar_record::{Fact, Set, WriteError, Writing, fields, set};
use althar_rt_place::code_hosts::pull_request_places::Place;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

/// How a head's checks stand, as kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
    Running,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Running => "running",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [Self::Passed, Self::Failed, Self::Running]
            .into_iter()
            .find(|one| one.as_str() == word)
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub project_id: String,
    pub repository: String,
    pub number: i64,
    pub url: String,
    pub state: String,
    pub head_sha: Option<String>,
    pub from_fork: bool,
    pub baseline: bool,
    pub checks_sha: Option<String>,
    pub checks_outcome: Option<Outcome>,
    pub checks_revision: i64,
    pub failed_at: Option<String>,
}

fn row_of(row: &Read<'_>) -> althar_record::rusqlite::Result<Row> {
    let outcome: Option<String> = row.get(10)?;
    Ok(Row {
        id: row.get(0)?,
        project_id: row.get(1)?,
        repository: row.get(2)?,
        number: row.get(3)?,
        url: row.get(4)?,
        state: row.get(5)?,
        head_sha: row.get(6)?,
        from_fork: row.get(7)?,
        baseline: row.get(8)?,
        checks_sha: row.get(9)?,
        checks_outcome: outcome.as_deref().and_then(Outcome::of),
        checks_revision: row.get(11)?,
        failed_at: row.get(12)?,
    })
}

/// Which of a repository's followed pull requests are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    All,
    Open,
}

/// A project's followed pull requests in one of its repositories.
pub fn followed(
    connection: &Connection,
    project_id: &str,
    connection_id: &str,
    repository: &str,
    which: Which,
) -> Result<Vec<Row>, ReadError> {
    let of = params![project_id, connection_id, repository];
    let all = "SELECT id, project_id, repository, number, url, state, head_sha, from_fork, baseline, checks_sha, checks_outcome,
          checks_revision, failed_at FROM followed_pulls
        WHERE project_id = ?1 AND connection_id = ?2 AND repository = ?3";
    let open = "SELECT id, project_id, repository, number, url, state, head_sha, from_fork, baseline, checks_sha, checks_outcome,
          checks_revision, failed_at FROM followed_pulls
        WHERE project_id = ?1 AND connection_id = ?2 AND repository = ?3 AND state = 'open'
        ORDER BY number";
    let sql = if which == Which::All { all } else { open };
    rows(connection, sql, of, row_of)
}

/// The news one followed pull request brings the coordinator: facts only, as a brief words them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Opened,
    Checks { outcome: Outcome, sha: String },
    Merged,
    Closed,
}

impl News {
    /// What a pull request no longer open brings.
    pub fn ended(state: &str) -> Self {
        if state == "merged" {
            Self::Merged
        } else {
            Self::Closed
        }
    }

    fn fields(&self) -> Json {
        match self {
            Self::Opened => fields! { "kind" => "opened" },
            Self::Checks { outcome, sha } => {
                fields! { "kind" => "checks", "outcome" => outcome.as_str(), "sha" => sha.as_str() }
            }
            Self::Merged => fields! { "kind" => "merged" },
            Self::Closed => fields! { "kind" => "closed" },
        }
    }
}

/// How a place's host names its pull requests, in the news: `PR #12`.
#[derive(Clone, Copy, Debug)]
pub struct Named {
    pub short: &'static str,
    pub prefix: &'static str,
}

impl Named {
    pub fn at(place: &Place) -> Self {
        let words = place.host.words();
        Self {
            short: words.short,
            prefix: words.prefix,
        }
    }
}

/// A row changed, with what it brings the coordinator as news, and the errands that wait on it told: all of it or none.
pub fn update(
    writing: &Writing<'_>,
    row: &Row,
    set: Set,
    named: Named,
    said: Option<&News>,
    errands: &[String],
    system_id: &str,
) -> Result<(), WriteError> {
    let at = writing.timestamp()?;
    let revision = writing.change(&row.id, &set.with("updated_at", at.clone()))?;
    if let Some(said) = said {
        let mut payload = said.fields();
        let number = row.number;
        let name = format!("{} {}{number}", named.short, named.prefix);
        let more = fields! {
            "name" => name,
            "repository" => row.repository.as_str(),
            "fromFork" => row.from_fork,
        };
        if let (Json::Fields(payload), Json::Fields(more)) = (&mut payload, more) {
            payload.extend(more);
        }
        writing.record(&Fact {
            project_id: Some(&row.project_id),
            aggregate_type: AggregateType::FollowedPull,
            aggregate_id: &row.id,
            revision,
            kind: "followed_pull.news",
            payload,
            actor_id: system_id,
            command_id: None,
        })?;
    }
    for errand in errands {
        writing.change(errand, &set!("errands"; "news_at" => at.clone()))?;
    }
    Ok(())
}

/// An errand's step that waits, by the words that name what it waits on.
#[derive(Clone, Debug)]
pub struct Waited {
    pub errand_id: String,
    pub texts: Vec<String>,
}

/// The project's open errands, by what each step still to do names.
pub fn waited_on(connection: &Connection, project_id: &str) -> Result<Vec<Waited>, ReadError> {
    #[derive(serde::Deserialize)]
    struct Wait {
        target: Option<String>,
    }
    let steps = rows(
        connection,
        "SELECT e.id AS errand_id, s.target, s.waits FROM errands e JOIN errand_steps s ON s.errand_id = e.id
        WHERE e.project_id = ?1 AND e.state = 'open' AND s.state <> 'done'",
        [project_id],
        |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    let waited = |(errand_id, target, waits): (String, String, String)| {
        let waits: Vec<Wait> = serde_json::from_str(&waits)
            .map_err(|error| ReadError::unreadable("an errand's waits", error))?;
        let named = waits.into_iter().filter_map(|wait| wait.target);
        Ok(Waited {
            errand_id,
            texts: [target].into_iter().chain(named).collect(),
        })
    };
    steps.into_iter().map(waited).collect()
}

/// The links of the project's pull requests its tasks listen to, in small letters: those are heard as the tasks' own.
pub fn task_urls(connection: &Connection, project_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT url FROM external_links WHERE project_id = ?1 AND kind = 'change' AND listening = 1",
        [project_id],
        |row| Ok(row.get::<_, String>(0)?.to_lowercase()),
    )
}

/// Whether some words name a pull request: its link, or its repository and number (`owner/repo#12`, `group/project!4`).
pub fn names_pull(text: &str, url: &str, repository: &str, number: i64) -> bool {
    let lower = text.to_lowercase();
    let said = |name: &str, ends: &dyn Fn(char) -> bool| {
        let mut found = lower.match_indices(name);
        found.any(|(at, name)| {
            let after = lower[at + name.len()..].chars().next();
            after.is_none_or(ends)
        })
    };
    let url = url.to_lowercase();
    let repository = repository.to_lowercase();
    let not_digit = |c: char| !c.is_ascii_digit();
    said(url.trim_end_matches('/'), &|c| {
        !c.is_ascii_digit() && !c.is_ascii_lowercase()
    }) || ['#', '!']
        .iter()
        .any(|mark| said(&format!("{repository}{mark}{number}"), &not_digit))
}

/// Every project not archived.
pub fn projects(connection: &Connection) -> Result<Vec<String>, ReadError> {
    let sql = "SELECT id FROM projects WHERE archived_at IS NULL";
    rows(connection, sql, [], |row| row.get(0))
}
