//! A card of changes to issues on the person's trackers (packages/runtime/src/workflow/tasks/issueChanges.ts): what changes
//! where an issue stands, a comment, or a link to a pull request, an entry each. The person applies the card with one press, or
//! discards it. Each entry is an outward action with its receipt: a change made twice changes nothing more, so one whose answer
//! was lost can be applied again; a comment would be there twice, so it says to look first, and goes again only as the person
//! presses Apply again.

use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Issue, IssueChange, IssueField, NewLink, Product, Status};
use althar_connectors::products::info_of;
use althar_connectors::trackers::tracker_capabilities;
use althar_domain::{AggregateType, IssueChangeState as State};
use althar_kit::errors::{ChangesClosedState, ErrorCode};
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::issue_changes::move_issue_changes_from;
use althar_record::states::links::{Seen, keep_snapshot};
use althar_record::states::{Move, MoveFrom};
use althar_record::{Set, Writing, fields, set};
use althar_rt_place::code_hosts::credit::for_host_anew;
use althar_rt_place::connections::State as Connected;
use althar_rt_store::follow_ups::{DraftAbout, FollowUps, Owed};
use althar_rt_store::items::Content;
use althar_rt_store::items::change_words::{self, change_words, lines_of};
use althar_rt_store::items::changes_sent::{Card, receipt_of, sent_of, still_there, trackers_of};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use serde::{Deserialize, Serialize};

use super::told::{Of, owe_lead};
use super::{Drafts, Inner, record, show};
use crate::failed::Failed;
use crate::outward::{Action, Again};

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
    pub entries: Vec<Entry>,
    note: Option<String>,
    pub state: State,
    pub error: Option<String>,
    /// Applied at once by its agent, rather than from its card.
    pub direct: bool,
    proposed_by: String,
}

const ROW: &str = "SELECT id, project_id, thread_id, changes, note, state, error, direct, proposed_by FROM issue_changes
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

    pub fn text(&self, name: &str) -> &str {
        self.0.text_of(name).unwrap_or_default()
    }

    /// Why applying it failed; none where it didn't.
    pub fn why_not(&self) -> Option<&str> {
        self.0.text_of("error")
    }

    pub fn is_applied(&self) -> bool {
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
        change_words::Entry::of(&self.0)
    }

    /// The same once it was asked for: how it went, and the status it came to, where its tracker answered with one.
    /// `went` is its comment as it went out, whoever wrote it.
    fn after(&self, made: Result<Option<Status>, String>, went: Option<String>) -> Self {
        let Self(mut entry) = self.clone();
        if let Some(went) = went.filter(|_| made.is_ok()) {
            entry.set_before("comment", went, &[]);
        }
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
        writing.read(|connection| Self::read(connection, id))
    }

    /// The same, off a reader.
    pub fn read(connection: &Connection, id: &str) -> Result<Self, ActError> {
        {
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
        }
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

    /// What its lead is told of it, owed; nothing for the coordinator's, which it hears as news, or Althar's own.
    fn owe(
        &self,
        writing: &Writing<'_>,
        follow_ups: &FollowUps,
        words: String,
    ) -> Result<Option<Owed>, ActError> {
        if self.proposed_by != "lead" {
            return Ok(None);
        }
        let of = Of {
            about: DraftAbout::IssueChanges,
            id: &self.id,
            project_id: &self.project_id,
            thread_id: &self.thread_id,
        };
        owe_lead(writing, follow_ups, of, words)
    }

    /// Reads of its receipts, with what it changes.
    fn sent<T>(
        &self,
        writing: &Writing<'_>,
        read: impl FnOnce(&Connection, Card<'_>) -> Result<T, ReadError>,
    ) -> Result<T, ActError> {
        let entries: Vec<&Json> = self.entries.iter().map(|Entry(entry)| entry).collect();
        let card = Card {
            id: &self.id,
            project_id: &self.project_id,
            entries: &entries,
        };
        writing.read(|connection| read(connection, card).map_err(ActError::from))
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
        self.applying(actor_id, changes_id, true).await
    }

    /// Applies a card: as the person pressed Apply on it (`pressed`), or as its agent proposed it at once.
    pub(super) async fn applying(
        &self,
        actor_id: &str,
        changes_id: &str,
        pressed: bool,
    ) -> Result<(), ActError> {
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
        let mut unsure = Vec::new();
        for (index, entry) in row.entries.iter().enumerate() {
            if entry.is_applied() {
                after.push(entry.clone());
                continue;
            }
            let made = self
                .0
                .paced_entry(&row, entry, index, (paced, pressed))
                .await;
            if made.as_ref().is_err_and(is_lost) {
                unsure.push(entry.text("key").to_owned());
            }
            let comment = entry.0.text_of("comment");
            let went = comment.map(|comment| self.0.cleaned(comment));
            let made = made
                .map_err(|error| failure_words(&error, entry.text("tracker"), comment.is_some()));
            if let Err(error) = &made {
                tracing::warn!(%error, "An issue change didn't apply");
            }
            after.push(entry.after(made, went));
        }
        let (actor, id, kept) = (actor_id.to_owned(), changes_id.to_owned(), after.clone());
        // What it applied at once, its lead heard from its tool already.
        let follow_ups = (!row.direct).then(|| self.0.follow_ups.clone());
        let ending = move |writing: &Writing<'_>| {
            let applied = words_of(&kept);
            let ended = ends(writing, &actor, &id, kept, &unsure)?;
            let Some((ended, follow_ups)) = ended.zip(follow_ups) else {
                return Ok(None);
            };
            let words = match ended.state {
                State::Applied => {
                    format!("The person applied your change to the issue: {applied}.")
                }
                _ => format!(
                    "Your change to the issue didn’t all apply: {} The person can apply it again from its card.",
                    ended.error.as_deref().unwrap_or_default()
                ),
            };
            ended.owe(writing, &follow_ups, words)
        };
        let owed = self.0.ledger.write(None, ending).await?;
        // A task's own issue shows as it now stands.
        for entry in after.iter().filter(|entry| entry.is_applied()) {
            let change = entry.change();
            if change.has(IssueField::Status) || change.has(IssueField::Close) {
                self.0.refresh_own(&row, entry).await;
            }
        }
        if let Some(owed) = owed {
            self.0.follow_ups.release(owed);
        }
        Ok(())
    }

    /// Discards a card: nothing more changes on any tracker. Its lead hears what of it did, or may have.
    pub async fn discard_changes(&self, actor_id: &str, changes_id: &str) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), changes_id.to_owned());
        let follow_ups = self.0.follow_ups.clone();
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
            let row = moved.ok_or_else(|| row.closed())?;
            let there = match row.sent(writing, still_there)? {
                there if there.is_empty() => ": nothing changed on the tracker.".to_owned(),
                there => format!(".{there}"),
            };
            let words = format!(
                "The person discarded your change to the issue ({}){there} Don't propose it again unless they ask.",
                words_of(&row.entries)
            );
            row.owe(writing, &follow_ups, words)
        };
        if let Some(owed) = self.0.ledger.write(None, discarding).await? {
            self.0.follow_ups.release(owed);
        }
        Ok(())
    }
}

/// Says how applying a card ended, where it still is being applied: it then.
fn ends(
    writing: &Writing<'_>,
    actor_id: &str,
    changes_id: &str,
    after: Vec<Entry>,
    unsure: &[String],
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
            Some(partly(&keys, unsure))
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

/// Why a card applied only in part, by the keys of the issues that didn't: which didn't change, and which Althar can't tell of.
fn partly(failed: &[&str], unsure: &[String]) -> String {
    let doubts = |key: &&str| unsure.iter().any(|one| one == key);
    let (doubted, plain): (Vec<&str>, Vec<&str>) = failed.iter().copied().partition(doubts);
    let plain = (!plain.is_empty()).then(|| format!("{} didn’t change.", plain.join(", ")));
    let doubted = (!doubted.is_empty())
        .then(|| format!("Althar can’t tell whether {} changed.", doubted.join(", ")));
    let said: Vec<String> = [plain, doubted].into_iter().flatten().collect();
    said.join(" ")
}

const FAILED: &str = "issue_change.failed";

/// Why a card Althar closed while applying didn't all apply: with where to look first, for the comments that may be there.
fn cut_words(comments: &[&Json]) -> String {
    if comments.is_empty() {
        return "Althar closed while applying these. Applying them again is safe.".to_owned();
    }
    let keys = comments.iter().filter_map(|entry| entry.text_of("key"));
    format!(
        "Althar closed while applying these, so it can’t tell whether the comment on {} went through. Look on {} before you apply them again.",
        keys.collect::<Vec<_>>().join(", "),
        trackers_of(comments)
    )
}

/// A card Althar closed while applying: it may have applied in part.
pub(super) fn left_applying(
    writing: &Writing<'_>,
    system_id: &str,
    id: &str,
) -> Result<(), ActError> {
    let row = Row::load(writing, id)?;
    let error = row.sent(writing, |connection, card| {
        let mut unsure = sent_of(connection, card)?.unsure;
        unsure.retain(|entry| entry.text_of("comment").is_some());
        Ok(cut_words(&unsure))
    })?;
    let step = Step {
        to: State::Failed,
        set: set!("issue_changes"; "error" => error),
        kind: FAILED,
        by: "IssueChanges.issue_change.failed",
    };
    row.moved(writing, system_id, &[State::Applying], step, Row::error)?;
    Ok(())
}

impl Inner {
    /// An issue's change applied in a batch: after a pause its tracker's limits ask for, where the batch is big; and once more
    /// after the wait a tracker asks for, where it says how long and that isn't long.
    async fn paced_entry(
        &self,
        row: &Row,
        entry: &Entry,
        index: usize,
        (paced, pressed): (bool, bool),
    ) -> Result<Option<Status>, Failed> {
        // In a batch that big, as long as its tracker asks between writes; others' limits hold one at once.
        let product = Product::from_text(entry.text("product"));
        let pause = product.and_then(|product| info_of(product).paced);
        if let Some(pause) = pause.filter(|pause| paced && index > 0 && *pause > 0) {
            self.clock.sleep(Duration::from_millis(pause)).await;
        }
        let made = self.apply_entry(row, entry, index, pressed).await;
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
        self.apply_entry(row, entry, index, pressed).await
    }

    /// What applying does to one issue: its change, its comment or its link, as an outward action with its receipt; the status
    /// a change came to. Its words are cleaned here, as they go out, whoever proposed them and however long the card waited.
    /// `pressed` is the person's word to apply the card, once it said what didn't go through: a comment whose answer was lost
    /// goes again by it.
    async fn apply_entry(
        &self,
        row: &Row,
        entry: &Entry,
        index: usize,
        pressed: bool,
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
        let key = receipt_of(&row.id, &entry.0, index);
        let action = |operation, request, retryable| Action {
            project_id: row.project_id.clone(),
            subject: ("issue_change", row.id.clone()),
            target: format!("{}:{}", entry.text("product"), entry.text("key")),
            operation,
            key: key.clone(),
            request,
            retryable,
            again: None,
        };
        let reference = entry.text("ref");
        let done = |done: &bool| *done;
        if let Some(comment) = entry.0.text_of("comment") {
            let length = comment.encode_utf16().count() as i64;
            // Twice would post it twice: only the person, told to look first, sends one again that may be there.
            let again = pressed.then_some(Again {
                after: None,
                done: |kept| *kept == Json::Bool(true),
            });
            let action = Action {
                again,
                ..action("comment_issue", fields! { "length" => length }, false)
            };
            let comments = async {
                let issue = tracker.issue(reference).await?;
                tracker.comment(&issue, &self.cleaned(comment)).await?;
                Ok(true)
            };
            self.outside.act(action, None, done, comments).await?;
            return Ok(None);
        }
        if let Some(mut link) = entry.link() {
            let request = fields! { "url" => link.url.as_str() };
            let action = action("link_issue", request, true);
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
        let action = action("change_issue", request, true);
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
