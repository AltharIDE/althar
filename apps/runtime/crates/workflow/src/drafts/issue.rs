//! An issue an agent drafted (packages/runtime/src/coordinator/issueDrafts.ts): the person changes what it says, files it
//! ([`super::filing`]) or discards it.

use althar_connectors::model::Product;
use althar_connectors::trackers::tracker_capabilities;
use althar_domain::{AggregateType, IssueDraftState as State};
use althar_kit::errors::{DraftClosedState, ErrorCode};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::issue_drafts::move_issue_draft_from;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Set, Writing, fields, set};
use althar_rt_store::follow_ups::DraftAbout;
use althar_rt_store::items::Content;
use althar_rt_store::items::change_words::{Entry, lines_of};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::told::{Of, owe_lead};
use super::typed::Typed;
use super::{Drafts, record, show};

/// A draft, as its row has it.
#[derive(Clone, Debug)]
pub(super) struct Row {
    pub id: String,
    pub project_id: String,
    pub thread_id: String,
    pub connection_id: String,
    pub product: String,
    pub tracker: String,
    pub container: String,
    pub container_name: String,
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub priority: Option<String>,
    pub state: State,
    pub error: Option<String>,
    pub key: Option<String>,
    pub url: Option<String>,
    /// What else it is filed with, by the tracker's own ids: an `IssueChange`, as JSON.
    pub fields: String,
    /// Filed at once by its agent, as the person prefers, rather than from its card.
    pub direct: bool,
    /// What its tracker left off once filed, a line each.
    pub left_off: Vec<String>,
    pub waiting_until: Option<String>,
    pub revision: i64,
}

const ROW: &str = "SELECT id, project_id, thread_id, connection_id, product, tracker_name, container, container_name, title, body,
      labels, priority, state, error, issue_key, issue_url, fields, direct, left_off, waiting_until, revision
    FROM issue_drafts WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";

impl Row {
    /// Reads a draft by its id: gone where it isn't there, or its project went.
    pub fn load(writing: &Writing<'_>, id: &str) -> Result<Self, ActError> {
        writing.read(|connection| Self::read(connection, id))
    }

    /// The same, off a reader.
    pub fn read(connection: &Connection, id: &str) -> Result<Self, ActError> {
        let found = first(connection, ROW, [id], |row| {
            let its = Self {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                connection_id: row.get(3)?,
                product: row.get(4)?,
                tracker: row.get(5)?,
                container: row.get(6)?,
                container_name: row.get(7)?,
                title: row.get(8)?,
                body: row.get(9)?,
                labels: Vec::new(),
                priority: row.get(11)?,
                state: State::Pending,
                error: row.get(13)?,
                key: row.get(14)?,
                url: row.get(15)?,
                fields: row.get(16)?,
                direct: row.get(17)?,
                left_off: Vec::new(),
                waiting_until: row.get(19)?,
                revision: row.get(20)?,
            };
            let kept: [String; 3] = [row.get(10)?, row.get(12)?, row.get(18)?];
            Ok((its, kept))
        })?;
        let (mut its, [labels, state, left_off]) =
            found.ok_or_else(|| ActError::not_found("issue draft", id))?;
        let unread = |why: String| ReadError::unreadable("issue draft", why);
        let texts = |kept: &str| {
            serde_json::from_str(kept).map_err(|error: serde_json::Error| unread(error.to_string()))
        };
        its.labels = texts(&labels)?;
        its.left_off = texts(&left_off)?;
        its.state = State::from_word(&state).ok_or_else(|| unread(format!("in state {state}")))?;
        Ok(its)
    }

    /// Whether it can still change, or be filed: waiting on the person, not filed the last time, or perhaps filed, for the
    /// person to look.
    pub fn is_open(&self) -> bool {
        matches!(
            self.state,
            State::Pending | State::Failed | State::Uncertain
        )
    }

    pub fn closed(&self) -> ActError {
        let state = match self.state {
            State::Filed => Some(DraftClosedState::Filed),
            State::Discarded => Some(DraftClosedState::Discarded),
            State::Filing => Some(DraftClosedState::Filing),
            _ => None,
        };
        ErrorCode::DraftClosed { state }.into()
    }

    /// What else it is filed with, a line each, as a tracker with one assignee an issue, or several, says it.
    pub fn lines(&self, one_assignee: bool) -> Vec<Json> {
        let change = Json::parse(&self.fields).unwrap_or(Json::Null);
        let entry = Entry {
            key: "",
            change: &change,
            comment: None,
            link: None,
            one_assignee,
        };
        lines_of(&entry).iter().map(Json::from).collect()
    }

    /// The card its item shows.
    pub fn card(&self) -> Content {
        let product = Product::from_text(&self.product);
        let one = product
            .and_then(tracker_capabilities)
            .is_some_and(one_assignee);
        let issue = self.key.as_deref().zip(self.url.as_deref());
        let waiting = (self.state == State::Waiting).then_some(self.waiting_until.as_deref());
        content!(IssueDraft;
            "draftId" => self.id.as_str(),
            "product" => self.product.as_str(),
            "tracker" => self.tracker.as_str(),
            "container" => self.container_name.as_str(),
            "title" => self.title.as_str(),
            "body" => self.body.as_str(),
            "labels" => self.labels.clone(),
            "priority" => self.priority.as_deref(),
            "state" => self.state.as_str(),
            "error" => self.error.as_deref(),
            "issue" => issue.map(|(key, url)| fields! { "key" => key, "url" => url }),
            "fields" => self.lines(one),
            "direct" => self.direct,
            "leftOff" => self.left_off.clone(),
            "waitingUntil" => waiting.flatten(),
            "revision" => self.revision,
        )
    }

    /// Says what became of it, and shows it as it now stands: it then.
    pub fn became(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        (kind, revision): (&'static str, i64),
        payload: impl FnOnce(&Self) -> Json,
    ) -> Result<Self, ActError> {
        let after = Self::load(writing, &self.id)?;
        let of = (AggregateType::IssueDraft, self.id.as_str(), revision);
        let by = (self.project_id.as_str(), actor_id);
        record(writing, by, of, kind, payload(&after))?;
        let shown = (self.project_id.as_str(), self.thread_id.as_str());
        show(writing, shown, &after.card())?;
        Ok(after)
    }

    /// Moves it from where it was read, with its card: it then, or none where it stands elsewhere.
    pub fn moved(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        Step { to, set, kind, by }: Step,
        payload: impl FnOnce(&Self) -> Json,
    ) -> Result<Option<Self>, ActError> {
        let set = set.and(set!("issue_drafts"; "updated_at" => writing.timestamp()?));
        let (from, edge) = (&[self.state], Move { to, set, by });
        let moving = MoveFrom { from, edge };
        let Some(revision) = move_issue_draft_from(writing, &self.id, moving)? else {
            return Ok(None);
        };
        let after = self.became(writing, actor_id, (kind, revision), payload)?;
        Ok(Some(after))
    }

    pub fn typed(&self, writing: &Writing<'_>) -> Result<Typed, ActError> {
        let of = AggregateType::IssueDraft;
        writing.read(|connection| Typed::of(connection, of, &self.id).map_err(ActError::from))
    }
}

/// Whether an issue on a tracker has one assignee, rather than several.
pub(super) fn one_assignee(can: &althar_connectors::model::TrackerCapabilities) -> bool {
    can.assignees == althar_connectors::model::Assignees::One
}

/// Where a draft goes, with what else changes of it, and what its fact is called.
pub(super) struct Step {
    pub to: State,
    pub set: Set,
    pub kind: &'static str,
    pub by: &'static str,
}

/// What a fact says of one that wasn't filed, or perhaps was.
pub(super) fn error_of(row: &Row) -> Json {
    fields! { "error" => row.error.as_deref() }
}

/// What the person makes a draft say. A priority left out stays; `none`, or null, takes it off.
#[derive(Clone, Debug, Default)]
pub struct IssueEdit {
    pub title: String,
    pub body: String,
    pub labels: Vec<String>,
    pub priority: Option<Option<String>>,
}

/// Labels as a person means them: trimmed, without blanks, each once.
pub(super) fn labels_of(labels: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for label in labels.iter().map(|label| trim(label)) {
        if !label.is_empty() && !kept.iter().any(|one| one == label) {
            kept.push(label.to_owned());
        }
    }
    kept
}

impl Drafts {
    /// Changes what a draft says, before it is filed.
    pub async fn change_issue(
        &self,
        actor_id: &str,
        draft_id: &str,
        edit: IssueEdit,
    ) -> Result<(), ActError> {
        let title = trim(&edit.title).to_owned();
        if title.is_empty() {
            return Err(ErrorCode::DraftUntitled.into());
        }
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let changing = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if !row.is_open() {
                return Err(row.closed());
            }
            let labels = Json::from(labels_of(&edit.labels)).text();
            let priority = edit
                .priority
                .map(|priority| priority.filter(|priority| priority != "none"));
            let set = set!("issue_drafts";
                "title" => title,
                "body" => trim(&edit.body).to_owned(),
                "labels" => labels,
                "priority" if priority,
                "updated_at" => writing.timestamp()?,
            );
            let revision = writing.change(&id, &set)?;
            let were = row.typed(writing)?;
            row.became(
                writing,
                &actor,
                ("issue_draft.changed", revision),
                |after| {
                    let title = ("title", after.title != row.title);
                    let typed = were.and([title, ("body", after.body != row.body)]);
                    fields! { "title" => after.title.as_str(), "typed" if typed.said() }
                },
            )?;
            Ok(())
        };
        self.0.ledger.write(None, changing).await
    }

    /// Discards a draft: nothing is filed. While it waits its turn it still can be, and nothing is sent.
    pub async fn discard_issue(&self, actor_id: &str, draft_id: &str) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let follow_ups = self.0.follow_ups.clone();
        let discarding = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if !row.is_open() && row.state != State::Waiting {
                return Err(row.closed());
            }
            let discarded = Step {
                to: State::Discarded,
                set: set!("issue_drafts";
                    "error" => None::<String>,
                    "waiting_until" => None::<String>,
                    "decided_at" => writing.timestamp()?,
                ),
                kind: "issue_draft.discarded",
                by: "IssueDrafts.issue_draft.discarded",
            };
            let Some(row) = row.moved(writing, &actor, discarded, |_| fields! {})? else {
                return Ok(None);
            };
            // A filing that ended unsure may have reached the tracker, even if a later try failed plainly: discarding closes
            // only the draft here, and the lead isn't told the issue doesn't exist.
            let unsure: Option<i64> = writing.read(|connection| {
                let sql = "SELECT 1 FROM record_events WHERE aggregate_type = 'issue_draft' AND aggregate_id = ?1
                    AND type = 'issue_draft.uncertain' LIMIT 1";
                first(connection, sql, [&row.id], |row| row.get(0)).map_err(ActError::from)
            })?;
            let title = &row.title;
            let words = match unsure {
                None => format!(
                    "The person discarded your issue “{title}”: nothing was filed, so don't refer to it."
                ),
                Some(_) => format!(
                    "The person discarded your issue “{title}” in Althar, but an attempt to file it ended unsure, so it may be on {}, in {}, all the same. Don't say it doesn't exist, and look for it with find_issues before you draft it again.",
                    row.tracker, row.container_name
                ),
            };
            owe_lead(writing, &follow_ups, of(&row), words)
        };
        if let Some(owed) = self.0.ledger.write(None, discarding).await? {
            self.0.follow_ups.release(owed);
        }
        Ok(())
    }
}

/// Which draft its lead is told of.
pub(super) fn of(row: &Row) -> Of<'_> {
    Of {
        about: DraftAbout::IssueDraft,
        id: &row.id,
        project_id: &row.project_id,
        thread_id: &row.thread_id,
    }
}
