//! What Althar keeps of a task's changes (packages/runtime/src/workflow/changes/changeRecords.ts): each one's external
//! link, and on it what its host last said of it.

use althar_connectors::json::Num;
use althar_connectors::model::{ChangeRequest, ChangeState, ChangeWords, MergeRules};
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_rt_place::code_hosts::checks::ChecksSum;
use althar_rt_place::code_hosts::said_words;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The fields that every kept change has.
const ALWAYS: [&str; 12] = [
    "number",
    "title",
    "url",
    "state",
    "draft",
    "headSha",
    "additions",
    "deletions",
    "changedFiles",
    "repository",
    "words",
    "checks",
];

/// Those one may have, in the order the TypeScript reads them back, after the rest.
const MAYBE: [&str; 12] = [
    "checksRevision",
    "target",
    "conflicts",
    "source",
    "attached",
    "maintainerEdit",
    "guarded",
    "queued",
    "leftQueue",
    "queueWaits",
    "head",
    "rules",
];

/// Anything a connector gives, as the record keeps it.
pub fn json_of(value: &impl Serialize) -> Json {
    let text = serde_json::to_string(value).unwrap_or_default();
    Json::parse(&text).unwrap_or(Json::Null)
}

pub const fn word_of(state: ChangeState) -> &'static str {
    match state {
        ChangeState::Open => "open",
        ChangeState::Merged => "merged",
        ChangeState::Closed => "closed",
    }
}

/// What Althar last saw of a change, as its external link keeps it: its fields in the order they are written, as a
/// JavaScript object has them, each read through the function of its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot(Json);

impl Snapshot {
    /// One read back as it was kept: its fields in the order the TypeScript's decoder gives them, and none it doesn't know.
    /// Where it isn't one, `link_id`'s doesn't read.
    pub fn read(link_id: &str, kept: &str) -> Result<Self, ReadError> {
        let unread = |why: &str| ReadError::unreadable(format!("the change of {link_id}"), why);
        let kept = Json::parse(kept).map_err(|error| unread(&error.to_string()))?;
        if let Some(missing) = ALWAYS.iter().find(|field| kept.get(field).is_none()) {
            return Err(unread(&format!("it has no {missing}")));
        }
        let known = ALWAYS.iter().chain(&MAYBE);
        let fields =
            known.filter_map(|field| Some(((*field).to_owned(), kept.get(field)?.clone())));
        let read = Self(Json::Fields(fields.collect()));
        let is_text = |field: &str| read.0.text_of(field).is_some();
        let words = ["noun", "short", "prefix"];
        let reads = matches!(read.0.get("number"), Some(Json::Number(_)))
            && is_text("title")
            && is_text("url")
            && matches!(read.0.text_of("state"), Some("open" | "merged" | "closed"))
            && matches!(read.0.get("draft"), Some(Json::Bool(_)))
            && read.part::<Option<String>>("headSha").is_some()
            && read.part::<Vec<String>>("repository").is_some()
            && words.iter().all(|word| read.word(word).is_some())
            && read.part::<Option<ChecksSum>>("checks").is_some();
        reads
            .then_some(read)
            .ok_or_else(|| unread("a field of it isn’t what it should be"))
    }

    /// A change as its host has it (`snapshotOf`). Where its branch is stays as last said where the host doesn't say now, and
    /// what merging it needs stays as last read until it is read again, on its own turn (DEV-204).
    pub fn of(
        change: &ChangeRequest,
        repository: &[String],
        words: &ChangeWords,
        checks: Option<&ChecksSum>,
        before: Option<&Snapshot>,
    ) -> Self {
        let mut kept = Self(althar_record::fields! {
            "number" => change.number.0,
            "title" => change.title.as_str(),
            "url" => change.url.as_str(),
            "state" => word_of(change.state),
            "draft" => change.draft,
            "headSha" => change.head_sha.clone(),
            "additions" => change.additions.map(|lines| lines.0),
            "deletions" => change.deletions.map(|lines| lines.0),
            "changedFiles" => change.changed_files.map(|files| files.0),
            "repository" => repository.to_vec(),
            "words" => json_of(words),
            "checks" => json_of(&checks),
            "target" => change.target.as_str(),
            "conflicts" => change.conflicts,
            "source" => change.source.as_str(),
        });
        if change.queued == Some(true) {
            kept.set("queued", true);
        }
        let head = change.head_repository.clone().or_else(|| before?.head());
        if let Some(head) = head {
            kept.set("head", head);
        }
        if before.is_some_and(|before| before.is("maintainerEdit")) {
            kept.set("maintainerEdit", true);
        }
        if before.is_some_and(|before| before.is("guarded")) {
            kept.set("guarded", true);
        }
        let rules = before.and_then(|before| before.0.get("rules"));
        if let Some(rules) = rules.filter(|_| change.state == ChangeState::Open) {
            kept.set("rules", rules.clone());
        }
        kept
    }

    /// A field set where it stands, or added last.
    pub fn set(&mut self, field: &'static str, value: impl Into<Json>) {
        self.0.set_before(field, value, &[]);
    }

    pub fn unset(&mut self, field: &'static str) {
        self.0.remove(field);
    }

    pub fn json(&self) -> &Json {
        &self.0
    }

    fn part<T: DeserializeOwned>(&self, field: &str) -> Option<T> {
        serde_json::from_str(&self.0.get(field)?.text()).ok()
    }

    fn word(&self, word: &str) -> Option<&str> {
        self.0.get("words")?.text_of(word)
    }

    fn said(&self, field: &str) -> &str {
        self.0.text_of(field).unwrap_or_default()
    }

    pub fn number(&self) -> Num {
        match self.0.get("number") {
            Some(Json::Number(number)) => Num(*number),
            _ => Num(0.0),
        }
    }

    /// As a line names it: `PR #12`.
    pub fn name(&self) -> String {
        let word = |word| self.word(word).unwrap_or_default();
        said_words::name_of(word("short"), word("prefix"), self.number())
    }

    /// What its host calls it, and its number as the host writes it: `pull request`, `#12`.
    pub fn called(&self) -> (&str, String) {
        let word = |word| self.word(word).unwrap_or_default();
        (word("noun"), format!("{}{}", word("prefix"), self.number()))
    }

    pub fn title(&self) -> &str {
        self.said("title")
    }

    pub fn url(&self) -> &str {
        self.said("url")
    }

    pub fn state(&self) -> ChangeState {
        match self.said("state") {
            "merged" => ChangeState::Merged,
            "closed" => ChangeState::Closed,
            _ => ChangeState::Open,
        }
    }

    pub fn is_open(&self) -> bool {
        self.state() == ChangeState::Open
    }

    pub fn is_merged(&self) -> bool {
        self.state() == ChangeState::Merged
    }

    pub fn draft(&self) -> bool {
        self.is("draft")
    }

    pub fn head_sha(&self) -> Option<&str> {
        self.0.text_of("headSha")
    }

    pub fn repository(&self) -> Vec<String> {
        self.part("repository").unwrap_or_default()
    }

    pub fn checks(&self) -> Option<ChecksSum> {
        self.part("checks")
    }

    /// The branch it merges into; none in one kept before this was.
    pub fn target(&self) -> Option<&str> {
        self.0.text_of("target")
    }

    /// Whether the host says it conflicts with that branch, where it said.
    pub fn conflicts(&self) -> Option<bool> {
        match self.0.get("conflicts") {
            Some(Json::Bool(conflicts)) => Some(*conflicts),
            _ => None,
        }
    }

    /// The branch a change's commits go to on its host: its own, as last seen, else the task's, `branch`, as one Althar opened
    /// has.
    pub fn source_or<'a>(&'a self, branch: &'a str) -> &'a str {
        self.0.text_of("source").unwrap_or(branch)
    }

    /// The repository its branch is on, as its host last said (ADR-085): a fork's path, or null for a branch of its own
    /// repository; none where the host hasn't said.
    pub fn head(&self) -> Option<Option<Vec<String>>> {
        self.part("head")
    }

    /// Whether it is `attached`, `queued`, on a fork whose `maintainerEdit` Althar uses, or `guarded`: only the person pushes to it.
    pub fn is(&self, field: &str) -> bool {
        self.0.get(field) == Some(&Json::Bool(true))
    }

    /// How many times its checks ended (`checksRevision`), the queue took it out (`leftQueue`), or a send-back waited
    /// (`queueWaits`).
    pub fn times(&self, field: &str) -> i64 {
        match self.0.get(field) {
            Some(Json::Number(times)) => *times as i64,
            _ => 0,
        }
    }

    /// What merging it needs, with the head it was read at and when.
    pub fn rules(&self) -> Option<(MergeRules, Option<String>, String)> {
        let rules = self.0.get("rules")?;
        let sha = rules.text_of("sha").map(ToOwned::to_owned);
        Some((self.part("rules")?, sha, rules.text_of("at")?.to_owned()))
    }
}

/// A task's change on its host, as its external link keeps it.
#[derive(Clone, Debug)]
pub struct Link {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub connection_id: Option<String>,
    pub product: String,
    pub snapshot: String,
    pub cursor: Option<String>,
    pub listening: bool,
    /// When the last look at it was over.
    pub polled_at: Option<String>,
}

impl Link {
    /// The columns [`Link::from`] reads, in order.
    pub const COLUMNS: &str =
        "id, project_id, task_id, connection_id, product, snapshot, cursor, listening, polled_at";

    pub fn from(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            task_id: row.get(2)?,
            connection_id: row.get(3)?,
            product: row.get(4)?,
            snapshot: row.get(5)?,
            cursor: row.get(6)?,
            listening: row.get::<_, i64>(7)? == 1,
            polled_at: row.get(8)?,
        })
    }

    /// What was last seen of it.
    pub fn seen(&self) -> Result<Snapshot, ReadError> {
        Snapshot::read(&self.id, &self.snapshot)
    }
}

/// A task's changes, in the order they came.
pub fn links_of(connection: &Connection, task_id: &str) -> Result<Vec<Link>, ReadError> {
    let columns = Link::COLUMNS;
    let of_task = format!(
        "SELECT {columns} FROM external_links WHERE task_id = ?1 AND kind = 'change' ORDER BY created_at"
    );
    rows(connection, &of_task, [task_id], Link::from)
}

/// A task's changes as last seen, those that read, oldest first.
pub fn seen_of(connection: &Connection, task_id: &str) -> Result<Vec<Snapshot>, ReadError> {
    let links = links_of(connection, task_id)?;
    Ok(links.iter().filter_map(|link| link.seen().ok()).collect())
}

/// Whether two paths on a host are one repository's: GitHub and GitLab don't mind the case.
pub fn same_path(a: &[String], b: &[String]) -> bool {
    a.join("/").to_lowercase() == b.join("/").to_lowercase()
}
