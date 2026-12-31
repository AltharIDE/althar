//! A card of changes to issues on the person's trackers (packages/runtime/src/workflow/tasks/issueChanges.ts): what changes
//! where an issue stands, a comment, or a link to a pull request, an entry each. The person applies the card with one press, or
//! discards it. Each entry is an outward action with its receipt: a change made twice changes nothing more, so one whose answer
//! was lost can be applied again; a comment can't, and says to look first.

use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Issue, IssueChange, IssueField, NewLink, Product, Status};
use althar_connectors::products::info_of;
use althar_connectors::trackers::tracker_capabilities;
use althar_domain::{AggregateType, IssueChangeState as State};
use althar_kit::errors::{ChangesClosedState, ErrorCode};
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::states::issue_changes::move_issue_changes_from;
use althar_record::states::links::{Seen, keep_snapshot};
use althar_record::states::{Move, MoveFrom};
use althar_record::{Set, Writing, fields, set};
use althar_rt_place::code_hosts::credit::for_host_anew;
use althar_rt_place::connections::State as Connected;
use althar_rt_store::items::Content;
use althar_rt_store::items::change_words::{self, change_words, lines_of};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use serde::{Deserialize, Serialize};

use super::{Drafts, Inner, Of, record, show};
use crate::failed::Failed;
use crate::outward::Action;

/// A batch this long is paced to its trackers.
const PACED_FROM: usize = 10;

/// The longest a tracker's own limit is waited for before an entry is asked again, in milliseconds.
const WAITED: i64 = 60_000;

/// One issue on a card, as it is kept: where it is, what it was read as, what changes, and how applying it went.
#[derive(Clone, Debug)]
pub(super) struct Entry(Json);

/// A card, as its row has it.
pub(super) struct Row {
    pub id: String,
    project_id: String,
    thread_id: String,
    entries: Vec<Entry>,
    note: Option<String>,
    state: State,
    error: Option<String>,
    /// Applied at once by its agent, rather than from its card.
    direct: bool,
    proposed_by: String,
    revision: i64,
}

const ROW: &str = "SELECT id, project_id, thread_id, changes, note, state, error, direct, proposed_by, revision FROM issue_changes
    WHERE id = ?1 AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";

impl Entry {
    /// An entry as this release reads it. One kept before DEV-182 has no `assignees`: its assignee was the one person put on
    /// in place of the others, and where issues are a repository's its project was the issue's milestone.
    pub fn read(mut kept: Json) -> Self {
        if kept.get("assignees").is_some() {
            return Self(kept);
        }
        let product = kept.text_of("product").and_then(Product::from_text);
        let host = product
            .and_then(tracker_capabilities)
            .is_some_and(|can| can.repositories);
        let one = matches!(
            product,
            Some(Product::Linear | Product::JiraCloud | Product::JiraDataCenter)
        );
        if let Some(change) = kept.get_mut("change") {
            let project = change.get("project").cloned();
            let assignee = change.get("assignee").cloned();
            change.remove("project");
            change.remove("assignee");
            if let Some(project) = project {
                let field = if host { "milestone" } else { "project" };
                change.set_before(field, project, &[]);
            }
            if let Some(assignee) = assignee {
                let now = match assignee {
                    Json::Null => Json::Null,
                    one => fields! { "add" => vec![one], "remove" => Vec::<Json>::new() },
                };
                change.set_before("assignee", now, &[]);
            }
        }
        kept.set_before("assignees", if one { "one" } else { "many" }, &[]);
        Self(kept)
    }

    fn text(&self, name: &str) -> &str {
        self.0.text_of(name).unwrap_or_default()
    }

    fn is_applied(&self) -> bool {
        self.0.get("applied") == Some(&Json::Bool(true))
    }

    fn change(&self) -> IssueChange {
        let change = self.0.get("change").map(Json::text);
        let change = change.and_then(|change| serde_json::from_str(&change).ok());
        change.unwrap_or_default()
    }

    /// The pull request's page and title it links to.
    fn link(&self) -> Option<NewLink> {
        let link = self.0.get("link")?;
        let of = |name| link.text_of(name).unwrap_or_default().to_owned();
        Some(NewLink {
            url: of("url"),
            title: of("title"),
        })
    }

    pub fn said(&self) -> change_words::Entry<'_> {
        change_words::Entry {
            key: self.text("key"),
            change: self.0.get("change").unwrap_or(&Json::Null),
            comment: self.0.text_of("comment"),
            link: self.0.get("link").and_then(|link| link.text_of("url")),
            one_assignee: self.0.text_of("assignees") == Some("one"),
        }
    }

    /// The same once it was asked for: how it went, and the status it came to, where its tracker answered with one.
    fn after(&self, made: Result<Option<Status>, String>) -> Self {
        let Self(mut entry) = self.clone();
        let (applied, error, became) = match made {
            Ok(status) => (true, None, status.map(|status| status.name)),
            Err(error) => (false, Some(error), None),
        };
        entry.set_before("applied", applied, &[]);
        entry.set_before("error", error, &[]);
        if let Some(became) = became {
            entry.set_before("became", became, &[]);
        }
        Self(entry)
    }

    /// How a card shows it.
    fn shown(&self) -> Json {
        let of = |name: &str| self.0.get(name).cloned().unwrap_or(Json::Null);
        fields! {
            "product" => of("product"),
            "tracker" => of("tracker"),
            "key" => of("key"),
            "url" => of("url"),
            "title" => of("title"),
            "from" => of("from"),
            "became" => of("became"),
            "changes" => lines_of(&self.said()).iter().map(Json::from).collect::<Vec<_>>(),
            "applied" => of("applied"),
            "error" => of("error"),
        }
    }
}

fn words_of(entries: &[Entry]) -> String {
    let said: Vec<_> = entries.iter().map(Entry::said).collect();
    change_words(&said)
}

pub(super) fn written(entries: Vec<Entry>) -> String {
    let entries = entries.into_iter().map(|Entry(entry)| entry);
    Json::from(entries.collect::<Vec<_>>()).text()
}

/// Where a card goes, with what else changes of it, and what its fact is called.
pub(super) struct Step {
    pub to: State,
    pub set: Set,
    pub kind: &'static str,
    pub by: &'static str,
}

impl Row {
    /// Reads a card by its id: gone where it isn't there, or its project went.
    pub fn load(writing: &Writing<'_>, id: &str) -> Result<Self, ActError> {
        writing.read(|connection| {
            let found = first(connection, ROW, [id], |row| {
                let its = Self {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    thread_id: row.get(2)?,
                    entries: Vec::new(),
                    note: row.get(4)?,
                    state: State::Pending,
                    error: row.get(6)?,
                    direct: row.get(7)?,
                    proposed_by: row.get(8)?,
                    revision: row.get(9)?,
                };
                Ok((its, row.get::<_, String>(3)?, row.get::<_, String>(5)?))
            })?;
            let (mut its, changes, state) =
                found.ok_or_else(|| ActError::not_found("issue changes", id))?;
            let unread = |why: String| ReadError::unreadable("issue changes", why);
            its.state =
                State::from_word(&state).ok_or_else(|| unread(format!("in state {state}")))?;
            let Json::List(entries) =
                Json::parse(&changes).map_err(|error| unread(error.to_string()))?
            else {
                return Err(unread("no list of changes".to_owned()).into());
            };
            its.entries = entries.into_iter().map(Entry::read).collect();
            Ok(its)
        })
    }

    fn closed(&self) -> ActError {
        let state = match self.state {
            State::Applied => Some(ChangesClosedState::Applied),
            State::Discarded => Some(ChangesClosedState::Discarded),
            State::Applying => Some(ChangesClosedState::Applying),
            _ => None,
        };
        ErrorCode::ChangesClosed { state }.into()
    }

    /// The card its item shows: with what its note links to and whose task it is, where a pull request moved its issue.
    pub fn card(&self) -> Content {
        let why = self.entries.iter().find_map(|entry| entry.0.get("why"));
        let of = |name: &str| why.map(|why| why.get(name).cloned().unwrap_or(Json::Null));
        content!(IssueChanges;
            "changesId" => self.id.as_str(),
            "note" => self.note.as_deref(),
            "noteUrl" if of("url"),
            "task" if of("task"),
            "state" => self.state.as_str(),
            "error" => self.error.as_deref(),
            "direct" => self.direct,
            "issues" => self.entries.iter().map(Entry::shown).collect::<Vec<_>>(),
        )
    }

    /// Moves it from one of `from`, with its card: it then, or none where it stands elsewhere.
    pub fn moved(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        from: &[State],
        Step { to, set, kind, by }: Step,
        payload: impl FnOnce(&Self) -> Json,
    ) -> Result<Option<Self>, ActError> {
        let set = set.and(set!("issue_changes"; "updated_at" => writing.timestamp()?));
        let edge = Move { to, set, by };
        let moving = MoveFrom { from, edge };
        let Some(revision) = move_issue_changes_from(writing, &self.id, moving)? else {
            return Ok(None);
        };
        let after = Self::load(writing, &self.id)?;
        let of = (AggregateType::IssueChange, self.id.as_str(), revision);
        let by = (self.project_id.as_str(), actor_id);
        record(writing, by, of, kind, payload(&after))?;
        let shown = (self.project_id.as_str(), self.thread_id.as_str());
        show(writing, shown, &after.card())?;
        Ok(Some(after))
    }

    /// What a fact says of one that didn't apply.
    pub fn error(&self) -> Json {
        fields! { "error" => self.error.as_deref() }
    }
}

/// What the person may still decide.
const OPEN: &[State] = &[State::Pending, State::Failed];

/// Whether a failure leaves it unknown if the tracker made the change: its answer, not the request, was lost.
fn is_lost(error: &Failed) -> bool {
    match error {
        Failed::Host(failed) => {
            matches!(failed.reason, Reason::Unreachable | Reason::InvalidResponse)
        }
        Failed::Act(ActError::Refused(code)) => matches!(**code, ErrorCode::OutwardUncertain),
        _ => false,
    }
}

/// Why applying an issue's change failed, in words its card shows.
fn failure_words(error: &Failed, tracker: &str, comment: bool) -> String {
    if is_lost(error) {
        return match comment {
            true => format!(
                "Its answer was lost, so Althar can’t tell whether {tracker} took the comment. Look on {tracker} before you try again."
            ),
            false => format!(
                "Its answer was lost, so it may have changed on {tracker}. Applying again is safe."
            ),
        };
    }
    let Failed::Host(failed) = error else {
        return format!("The connection to {tracker} is gone. Connect it again, then try again.");
    };
    match (failed.reason, failed.message.as_str()) {
        (Reason::Unauthorized, _) => format!(
            "{tracker} didn’t take Althar’s sign-in. Sign in again in Settings, then try again."
        ),
        (Reason::Forbidden, "") => format!("{tracker} says this account may not change it."),
        (Reason::Forbidden, said) => {
            format!("{tracker} says this account may not change it: {said}")
        }
        (Reason::NotFound, _) => {
            format!("{tracker} doesn’t have it any more, or this account can’t see it.")
        }
        (Reason::RateLimited, _) => format!("{tracker} asks Althar to wait before trying again."),
        (_, "") => format!("{tracker} refused it."),
        (_, said) => said.to_owned(),
    }
}

/// What a tracker answered a change with, as its receipt keeps it.
#[derive(Serialize, Deserialize)]
struct Changed {
    status: Status,
}

impl Drafts {
    /// Applies a card, because the person said to; one that didn't all apply, again: what did stays applied. Each issue on its
    /// own, and its card says how each went.
    pub async fn apply_changes(&self, actor_id: &str, changes_id: &str) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), changes_id.to_owned());
        let marking = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            let applying = Step {
                to: State::Applying,
                set: set!("issue_changes"; "error" => None::<String>),
                kind: "issue_change.applying",
                by: "IssueChanges.issue_change.applying",
            };
            match row.moved(writing, &actor, OPEN, applying, |_| fields! {})? {
                Some(row) => Ok(Some(row)),
                None if row.state == State::Applying => Ok(None),
                None => Err(row.closed()),
            }
        };
        let Some(row) = self.0.ledger.write(None, marking).await? else {
            return Ok(());
        };
        let paced = row.entries.len() >= PACED_FROM;
        let mut after = Vec::new();
        for (index, entry) in row.entries.iter().enumerate() {
            if entry.is_applied() {
                after.push(entry.clone());
                continue;
            }
            let made = self.0.paced_entry(&row, entry, index, paced).await;
            let comment = entry.0.text_of("comment").is_some();
            let made = made.map_err(|error| failure_words(&error, entry.text("tracker"), comment));
            if let Err(error) = &made {
                tracing::warn!(%error, "An issue change didn't apply");
            }
            after.push(entry.after(made));
        }
        let (actor, id, kept) = (actor_id.to_owned(), changes_id.to_owned(), after.clone());
        let ending = move |writing: &Writing<'_>| ends(writing, &actor, &id, kept);
        let ended = self.0.ledger.write(None, ending).await?;
        // A task's own issue shows as it now stands.
        for entry in after.iter().filter(|entry| entry.is_applied()) {
            let change = entry.change();
            if change.has(IssueField::Status) || change.has(IssueField::Close) {
                self.0.refresh_own(&row, entry).await;
            }
        }
        // What it applied at once, its lead heard from its tool already.
        if let Some(ended) = ended.filter(|_| !row.direct) {
            let words = match ended.state {
                State::Applied => {
                    format!(
                        "The person applied your change to the issue: {}.",
                        words_of(&after)
                    )
                }
                _ => format!(
                    "Your change to the issue didn’t all apply: {} The person can apply it again from its card.",
                    ended.error.as_deref().unwrap_or_default()
                ),
            };
            self.0.tell_of(&ended, words).await;
        }
        Ok(())
    }

    /// Discards a card: nothing changes on any tracker.
    pub async fn discard_changes(&self, actor_id: &str, changes_id: &str) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), changes_id.to_owned());
        let discarding = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            let discarded = Step {
                to: State::Discarded,
                set: set!("issue_changes";
                    "error" => None::<String>,
                    "decided_at" => writing.timestamp()?,
                ),
                kind: "issue_change.discarded",
                by: "IssueChanges.issue_change.discarded",
            };
            let moved = row.moved(writing, &actor, OPEN, discarded, |_| fields! {})?;
            moved.ok_or_else(|| row.closed())
        };
        let row = self.0.ledger.write(None, discarding).await?;
        let words = format!(
            "The person discarded your change to the issue ({}): nothing changed on the tracker. Don't propose it again unless they ask.",
            words_of(&row.entries)
        );
        self.0.tell_of(&row, words).await;
        Ok(())
    }
}

/// Says how applying a card ended, where it still is being applied: it then.
fn ends(
    writing: &Writing<'_>,
    actor_id: &str,
    changes_id: &str,
    after: Vec<Entry>,
) -> Result<Option<Row>, ActError> {
    let row = Row::load(writing, changes_id)?;
    let failed: Vec<&Entry> = after.iter().filter(|entry| !entry.is_applied()).collect();
    let error = match failed.first() {
        None => None,
        Some(first) if failed.len() == after.len() => {
            let error = first.0.text_of("error").unwrap_or("It didn’t apply.");
            Some(error.to_owned())
        }
        Some(_) => {
            let keys: Vec<&str> = failed.iter().map(|entry| entry.text("key")).collect();
            Some(format!("{} didn’t change.", keys.join(", ")))
        }
    };
    let (to, kind, by) = match &error {
        None => (
            State::Applied,
            "issue_change.applied",
            "IssueChanges.issue_change.applied",
        ),
        Some(_) => (State::Failed, FAILED, "IssueChanges.issue_change.failed"),
    };
    let decided = error.is_none().then(|| writing.timestamp()).transpose()?;
    let set = set!("issue_changes";
        "changes" => written(after),
        "error" => error,
        "decided_at" if decided,
    );
    let step = Step { to, set, kind, by };
    row.moved(writing, actor_id, &[State::Applying], step, |now| {
        fields! { "changes" => words_of(&now.entries), "error" => now.error.as_deref() }
    })
}

const FAILED: &str = "issue_change.failed";

/// A card Althar closed while applying: it may have applied in part.
pub(super) fn left_applying(
    writing: &Writing<'_>,
    system_id: &str,
    id: &str,
) -> Result<(), ActError> {
    const ERROR: &str = "Althar closed while applying these. Applying them again is safe.";
    let step = Step {
        to: State::Failed,
        set: set!("issue_changes"; "error" => ERROR.to_owned()),
        kind: FAILED,
        by: "IssueChanges.issue_change.failed",
    };
    let row = Row::load(writing, id)?;
    row.moved(writing, system_id, &[State::Applying], step, Row::error)?;
    Ok(())
}

impl Inner {
    /// Tells a lead what the person decided about a card of its; nothing for the coordinator's, which it hears as news, or
    /// Althar's own.
    async fn tell_of(&self, row: &Row, words: String) {
        if row.proposed_by != "lead" {
            return;
        }
        let of = Of {
            about: "issueChanges",
            id: &row.id,
            revision: row.revision,
            thread_id: &row.thread_id,
        };
        self.tell_lead(of, words).await;
    }

    /// An issue's change applied in a batch: after a pause its tracker's limits ask for, where the batch is big; and once more
    /// after the wait a tracker asks for, where it says how long and that isn't long.
    async fn paced_entry(
        &self,
        row: &Row,
        entry: &Entry,
        index: usize,
        paced: bool,
    ) -> Result<Option<Status>, Failed> {
        // In a batch that big, as long as its tracker asks between writes; others' limits hold one at once.
        let product = Product::from_text(entry.text("product"));
        let pause = product.and_then(|product| info_of(product).paced);
        if let Some(pause) = pause.filter(|pause| paced && index > 0 && *pause > 0) {
            self.clock.sleep(Duration::from_millis(pause)).await;
        }
        let made = self.apply_entry(row, entry, index).await;
        let again = match &made {
            Err(Failed::Host(failed)) if failed.reason == Reason::RateLimited => {
                failed.retry_at.as_deref().and_then(date_parse)
            }
            _ => None,
        };
        let wait = again.map(|at| at - self.clock.now_millis());
        let Some(wait) = wait.filter(|wait| *wait <= WAITED) else {
            return made;
        };
        let wait = u64::try_from(wait).unwrap_or_default();
        self.clock.sleep(Duration::from_millis(wait)).await;
        self.apply_entry(row, entry, index).await
    }

    /// What applying does to one issue: its change, its comment or its link, as an outward action with its receipt; the status
    /// a change came to. Its words are cleaned here, as they go out, whoever proposed them and however long the card waited.
    async fn apply_entry(
        &self,
        row: &Row,
        entry: &Entry,
        index: usize,
    ) -> Result<Option<Status>, Failed> {
        let connection_id = entry.text("connectionId");
        let (info, adapters) = self.connections.adapters(connection_id).await?;
        let Some(tracker) = adapters.tracker else {
            return Err(ReadError::not_found("connection", connection_id).into());
        };
        // Wanting its sign-in again, the tracker isn't asked: it would refuse.
        if info.state != Connected::Ready {
            let product = tracker.product();
            return Err(ConnectorFailed::new(product, Reason::Unauthorized, "").into());
        }
        let own = format!("issue_change:{}:{index}", row.id);
        let action = |operation, key, request, retryable| Action {
            project_id: row.project_id.clone(),
            subject: ("issue_change", row.id.clone()),
            target: format!("{}:{}", entry.text("product"), entry.text("key")),
            operation,
            key,
            request,
            retryable,
            again: None,
        };
        let reference = entry.text("ref");
        let done = |done: &bool| *done;
        if let Some(comment) = entry.0.text_of("comment") {
            let length = comment.encode_utf16().count() as i64;
            // Twice would post it twice.
            let action = action("comment_issue", own, fields! { "length" => length }, false);
            let comments = async {
                let issue = tracker.issue(reference).await?;
                tracker.comment(&issue, &self.cleaned(comment)).await?;
                Ok(true)
            };
            self.outside.act(action, None, done, comments).await?;
            return Ok(None);
        }
        if let Some(mut link) = entry.link() {
            // Shared with another action where it is one: a pull request's link, which Althar may have made as it opened.
            let key = entry.0.text_of("receipt").map_or(own, str::to_owned);
            let request = fields! { "url" => link.url.as_str() };
            let action = action("link_issue", key, request, true);
            link.title = self.cleaned(&link.title);
            let links = async {
                let issue = tracker.issue(reference).await?;
                tracker.link(&issue, &link).await?;
                Ok(true)
            };
            self.outside.act(action, None, done, links).await?;
            return Ok(None);
        }
        let change = entry.change();
        let touched = change.fields().into_iter().map(|field| field.as_str());
        let request = fields! { "fields" => touched.collect::<Vec<_>>() };
        // Made twice, a change changes nothing more.
        let action = action("change_issue", own, request, true);
        let changes = async {
            let issue = tracker.issue(reference).await?;
            let change = self.for_tracker(&issue, change);
            let status = tracker.update(&issue, &change).await?.status;
            Ok(Changed { status })
        };
        let changed = self.outside.act(action, None, |_| true, changes).await?;
        Ok(Some(changed.status))
    }

    /// A change an agent asks of an issue, as its tracker gets it: its title and description cleaned, what was read of that
    /// description as it was.
    fn for_tracker(&self, issue: &Issue, mut change: IssueChange) -> IssueChange {
        change.title = change.title.map(|title| self.cleaned(&title));
        change.description = change
            .description
            .map(|description| for_host_anew(&issue.body, &description, &self.agent_names()));
        change
    }

    /// The issue a task came from, as its card shows it, read again where a card changed its status.
    async fn refresh_own(&self, row: &Row, entry: &Entry) {
        let reads = async {
            let (_, adapters) = self
                .connections
                .adapters(entry.text("connectionId"))
                .await?;
            let tracker = match adapters.tracker {
                Some(tracker) => tracker,
                None => return Ok(None),
            };
            let issue = tracker.issue(entry.text("ref")).await?;
            Ok::<_, Failed>(Some(issue.status))
        };
        let Ok(Some(status)) = reads.await else {
            return;
        };
        let of = [
            row.thread_id.clone(),
            entry.text("connectionId").to_owned(),
            entry.text("ref").to_owned(),
        ];
        let keeping = move |writing: &Writing<'_>| {
            let link: Option<(String, String)> = writing.read(|connection| {
                let sql = "SELECT x.id, x.snapshot FROM external_links x JOIN threads t ON t.task_id = x.task_id
                    WHERE t.id = ?1 AND x.kind = 'issue' AND x.connection_id = ?2 AND x.ref = ?3";
                let read = first(connection, sql, of, |row| Ok((row.get(0)?, row.get(1)?)));
                read.map_err(ActError::from)
            })?;
            let Some((id, snapshot)) = link else {
                return Ok(());
            };
            let mut snapshot = Json::parse(&snapshot)
                .map_err(|error| ReadError::unreadable("issue", error.to_string()))?;
            let status = crate::changes::records::json_of(&status);
            snapshot.set_before("status", status, &[]);
            let seen = Seen {
                snapshot,
                set: set!("external_links"; "updated_at" => writing.timestamp()?),
                by: "IssueChanges.refreshOwn",
            };
            keep_snapshot(writing, &id, seen)?;
            Ok::<_, ActError>(())
        };
        if let Err(error) = self.ledger.write(None, keeping).await {
            tracing::warn!(%error, "Could not show a task's issue as it now stands");
        }
    }
}
