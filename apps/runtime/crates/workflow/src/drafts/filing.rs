//! Filing an issue an agent drafted, on its tracker, because the person said to (packages/runtime/src/coordinator/
//! issueDrafts.ts, `file`): marked as waiting first, so a second press files nothing more, it waits its turn on the tracker's
//! account ([`super::pace`]), and is marked as being filed just before the tracker is asked, so one left waiting was never sent.
//! Discarded while it waits, it is never sent at all. Where the tracker may have taken it without Althar hearing so, it is
//! uncertain, not unfiled, and never filed again unasked.

use std::sync::Arc;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{Issue, IssueChange, NewIssue, Priority, Product, Tracker};
use althar_connectors::products::info_of;
use althar_connectors::trackers::jira::jira_label_of;
use althar_domain::IssueDraftState as State;
use althar_kit::clock::iso_of_millis;
use althar_kit::errors::{DraftChangedWhat, ErrorCode};
use althar_kit::js::{date_parse, trim};
use althar_record::json::Json;
use althar_record::{Writing, fields, set};
use althar_rt_place::connections::{ConnectionInfo, State as Connected, hostname_of};
use althar_rt_store::items::change_words::{Entry, Line, lines_of};
use althar_rt_store::{ActError, ReadError};

use super::issue::{Row, Step, error_of, of, one_assignee};
use super::pace::Filing;
use super::told::owe_lead;
use super::typed::Typed;
use super::{Drafts, Inner, is_uncertain};
use crate::changes::records::json_of;
use crate::failed::Failed;

/// An issue as its tracker took it, its words as they went out, and what the tracker left off, a line each.
struct Filed {
    issue: Issue,
    title: String,
    body: String,
    left_off: Vec<String>,
}

/// A draft on its account's turn.
struct Turn<'a> {
    of: &'a Inner,
    actor_id: &'a str,
    row: &'a Row,
    typed: &'a Typed,
    tracker: Arc<dyn Tracker>,
}

fn waiting(error: Option<String>, until: Option<String>) -> Step {
    Step {
        to: State::Waiting,
        set: set!("issue_drafts"; "error" => error, "waiting_until" => until),
        kind: "issue_draft.waiting",
        by: "IssueDrafts.issue_draft.waiting",
    }
}

impl Filing for Turn<'_> {
    type Filed = Filed;

    /// The tracker said to wait: its card says until when.
    async fn waiting(&self, until: i64) -> Result<(), Failed> {
        let (actor, id) = (self.actor_id.to_owned(), self.row.id.clone());
        let until = iso_of_millis(until);
        let waits = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if !matches!(row.state, State::Waiting | State::Filing) {
                return Ok::<_, ActError>(());
            }
            let step = Step {
                set: set!("issue_drafts"; "waiting_until" => until),
                ..waiting(None, None)
            };
            row.moved(writing, &actor, step, |now| {
                fields! { "until" => now.waiting_until.as_deref() }
            })?;
            Ok(())
        };
        Ok(self.of.ledger.write(None, waits).await?)
    }

    /// Discarded while it waited, it stops here, and the tracker is never asked.
    async fn start(&self) -> Result<bool, Failed> {
        let (actor, id) = (self.actor_id.to_owned(), self.row.id.clone());
        let starts = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if row.state != State::Waiting {
                return Ok::<_, ActError>(false);
            }
            let filing = Step {
                to: State::Filing,
                set: set!("issue_drafts"; "waiting_until" => None::<String>),
                kind: "issue_draft.filing",
                by: "IssueDrafts.issue_draft.filing",
            };
            let moved = row.moved(writing, &actor, filing, |_| fields! {})?;
            Ok(moved.is_some())
        };
        Ok(self.of.ledger.write(None, starts).await?)
    }

    async fn attempt(&self) -> Result<Filed, Failed> {
        let cleaned = |part: &str, words: &str| match self.typed.has(part) {
            true => words.to_owned(),
            false => self.of.cleaned(words),
        };
        let title = cleaned("title", &self.row.title);
        let body = cleaned("body", &self.row.body);
        Ok(file_on(&*self.tracker, self.row, title, body).await?)
    }
}

/// Files a draft on its tracker: with what `create` takes as it files, then the rest set by `update` right after, as a Jira
/// status by its workflow. Once the tracker has taken it, it is filed: what it then left off, a field it refused or a label
/// it hasn't, is said, never a reason to file it again.
async fn file_on(
    tracker: &dyn Tracker,
    row: &Row,
    title: String,
    body: String,
) -> Result<Filed, ConnectorFailed> {
    let can = tracker.capabilities();
    let fields: IssueChange = serde_json::from_str(&row.fields).unwrap_or_default();
    let (on_create, after) = fields.split_for_create(&can.creates);
    let has = |change: &IssueChange| !change.fields().is_empty();
    let asked = NewIssue {
        title,
        body,
        labels: row.labels.clone(),
        priority: row.priority.as_deref().and_then(Priority::from_text),
        fields: has(&on_create).then_some(on_create),
    };
    let filed = tracker.create(&row.container, &asked).await?;
    let name = info_of(tracker.product()).name;
    let mut now = filed;
    let mut not_set = None;
    if has(&after) {
        match tracker.update(&now, &after).await {
            Ok(set) => now = set,
            Err(error) => {
                tracing::warn!(%error, "A filed issue's other fields could not be set");
                let lines = lines_of(&Entry {
                    key: "",
                    change: &json_of(&after),
                    comment: None,
                    link: None,
                    one_assignee: one_assignee(can),
                });
                let fields: Vec<&str> = lines.iter().map(Line::field).collect();
                let why = match error.message.as_str() {
                    "" => format!("{name} refused it"),
                    said => said.to_owned(),
                };
                not_set = Some(format!("{} not set: {why}", fields.join(", ")));
            }
        }
    }
    let mut left_off = Vec::new();
    let missing = labels_left_off(tracker.product(), &row.labels, &now.labels);
    if !missing.is_empty() {
        let quoted: Vec<String> = missing.iter().map(|label| format!("“{label}”")).collect();
        let (labels, them) = match missing.len() {
            1 => ("Label", "it"),
            _ => ("Labels", "them"),
        };
        left_off.push(format!(
            "{labels} {}: {name} left {them} off.",
            quoted.join(", ")
        ));
    }
    left_off.extend(not_set);
    Ok(Filed {
        issue: now,
        title: asked.title,
        body: asked.body,
        left_off,
    })
}

/// The labels a filed issue hasn't of those asked for, each as its tracker keeps it: Jira's with a hyphen for each space
/// (“needs test”, needs-test).
fn labels_left_off<'a>(product: Product, asked: &'a [String], stored: &[String]) -> Vec<&'a str> {
    let same = |a: &str, b: &str| trim(a).to_lowercase() == trim(b).to_lowercase();
    let kept = |label: &str| match product {
        Product::JiraCloud | Product::JiraDataCenter => jira_label_of(label),
        _ => label.to_owned(),
    };
    let missing = |label: &&str| !stored.iter().any(|had| same(had, &kept(label)));
    asked.iter().map(String::as_str).filter(missing).collect()
}

/// The account a connection's calls count against, for pacing its filings: its tracker, its site, and who it signs in as. Two
/// connections of one account share its limits; others are paced apart. Its workspace is left out on purpose: trackers count
/// calls by who makes them, not where.
fn account_of(row: &Row, info: &ConnectionInfo) -> String {
    let named = [&info.account_id, &info.login, &row.connection_id];
    let account = named.into_iter().find(|one| !one.is_empty());
    let account = account.map_or("", String::as_str);
    format!("{} {} {account}", row.product, hostname_of(&info.web_url))
}

/// How long a wait is, in a few words: 40 seconds, about 20 minutes, about 3 hours.
fn wait_words(millis: i64) -> String {
    let seconds = (millis as f64 / 1000.0).ceil();
    let rounded = |seconds: f64, by: f64| (seconds / by + 0.5).floor();
    match seconds {
        ..=1.0 => "a second".to_owned(),
        ..90.0 => format!("{seconds} seconds"),
        ..5400.0 => format!("about {} minutes", rounded(seconds, 60.0)),
        _ => format!("about {} hours", rounded(seconds, 3600.0)),
    }
}

/// Why filing failed, in words the card shows. `sent` says whether the tracker was being asked as it failed: one that wasn't
/// filed nothing, whatever stopped it.
fn failure_words(error: &Failed, tracker: &str, sent: bool, now: i64) -> String {
    if sent && is_uncertain(error) {
        return format!(
            "Its answer was lost, so Althar can’t tell whether {tracker} filed it. Look on {tracker} before you file it again."
        );
    }
    let failed = match error {
        Failed::Act(ActError::Read(ReadError::NotFound { .. })) => {
            return format!(
                "The connection to {tracker} is gone. Connect it again, then try again."
            );
        }
        Failed::Host(failed) if !is_uncertain(error) => failed,
        _ => {
            return format!(
                "Althar stopped before it asked {tracker}, so nothing was filed. File it again."
            );
        }
    };
    match failed.reason {
        Reason::Unauthorized => format!(
            "{tracker} didn’t take Althar’s sign-in. Sign in again in Settings, then try again."
        ),
        Reason::Forbidden => {
            let why = match failed.message.as_str() {
                "" => String::new(),
                said => format!(": {said}"),
            };
            format!("{tracker} says this account may not file issues there{why}")
        }
        Reason::RateLimited => {
            let until = failed.retry_at.as_deref().and_then(date_parse);
            match until.filter(|until| *until > now) {
                Some(until) => format!(
                    "{tracker} asks Althar to wait {} before it files more, so nothing was filed. File it again then.",
                    wait_words(until - now)
                ),
                None => format!(
                    "{tracker} asks Althar to wait before trying again, so nothing was filed."
                ),
            }
        }
        _ if failed.message.is_empty() => format!("{tracker} refused it."),
        _ => failed.message.clone(),
    }
}

/// Settles a filing that ended: filed, not filed, or perhaps filed; it then, or none where it stands elsewhere. Only a draft
/// being filed as it ended may have reached its tracker; one still waiting was never sent.
fn settle(
    writing: &Writing<'_>,
    actor_id: &str,
    draft_id: &str,
    made: Result<Filed, Failed>,
) -> Result<Option<Row>, ActError> {
    let row = Row::load(writing, draft_id)?;
    let sent = row.state == State::Filing;
    if !sent && !(row.state == State::Waiting && made.is_err()) {
        return Ok(None);
    }
    let step = match made {
        // Its card, and what its drafter hears, say what is on the tracker.
        Ok(Filed {
            issue,
            title,
            body,
            left_off,
        }) => Step {
            to: State::Filed,
            set: set!("issue_drafts";
                "title" => title,
                "body" => body,
                "issue_ref" => issue.reference,
                "issue_key" => issue.key,
                "issue_url" => issue.url,
                "left_off" => Json::from(left_off).text(),
                "waiting_until" => None::<String>,
                "decided_at" => writing.timestamp()?,
            ),
            kind: "issue_draft.filed",
            by: "IssueDrafts.issue_draft.filed",
        },
        Err(error) => {
            let words = failure_words(&error, &row.tracker, sent, writing.millis());
            not_filed(sent && is_uncertain(&error), words)
        }
    };
    row.moved(writing, actor_id, step, |now| match now.state {
        State::Filed => fields! { "key" => now.key.as_deref(), "url" => now.url.as_deref() },
        _ => error_of(now),
    })
}

/// It wasn't filed, or perhaps was.
pub(super) fn not_filed(perhaps: bool, error: String) -> Step {
    let (to, kind, by) = match perhaps {
        true => (
            State::Uncertain,
            "issue_draft.uncertain",
            "IssueDrafts.issue_draft.uncertain",
        ),
        false => (
            State::Failed,
            "issue_draft.failed",
            "IssueDrafts.issue_draft.failed",
        ),
    };
    let set = set!("issue_drafts"; "error" => error, "waiting_until" => None::<String>);
    Step { to, set, kind, by }
}

impl Drafts {
    /// Files a draft on its tracker, because the person said to; one that failed, again. Its card says how it went. `seen` is
    /// the revision their window showed: changed since, nothing is filed.
    pub async fn file_issue(
        &self,
        actor_id: &str,
        draft_id: &str,
        seen: Option<i64>,
    ) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let marking = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if matches!(row.state, State::Waiting | State::Filing) {
                return Ok(None);
            }
            if !row.is_open() {
                return Err(row.closed());
            }
            // Only as the person saw it, checked as it is marked: a change since, a socket's or its drafter's, files nothing.
            if seen.is_some_and(|seen| seen != row.revision) {
                let what = DraftChangedWhat::Issue;
                return Err(ErrorCode::DraftChanged { what }.into());
            }
            let marked = row.moved(writing, &actor, waiting(None, None), |_| fields! {})?;
            let typed = row.typed(writing)?;
            Ok::<_, ActError>(marked.map(|row| (row, typed)))
        };
        let Some((row, typed)) = self.0.ledger.write(None, marking).await? else {
            return Ok(());
        };
        let made = match self.0.file(actor_id, &row, &typed).await {
            // Discarded while it waited.
            Ok(None) => return Ok(()),
            Ok(Some(filed)) => Ok(filed),
            Err(error) => {
                tracing::warn!(%error, "An issue draft could not be filed");
                Err(error)
            }
        };
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let person = actor_id == self.0.instance.person_id;
        let follow_ups = self.0.follow_ups.clone();
        let settling = move |writing: &Writing<'_>| {
            let ended = settle(writing, &actor, &id, made)?;
            // Filed at once by its lead, it heard so from its tool already; filed by the person, it hears it here.
            let heard = |row: &Row| row.state == State::Filed && (!row.direct || person);
            let Some(row) = ended.filter(heard) else {
                return Ok(None);
            };
            let left_off = match row.left_off.is_empty() {
                true => String::new(),
                false => format!(" {}", row.left_off.join(" ")),
            };
            let words = format!(
                "The person filed your issue “{}” on {}, in {}, as {}: {}. Refer to it by that key and link.{left_off}",
                row.title,
                row.tracker,
                row.container_name,
                row.key.as_deref().unwrap_or_default(),
                row.url.as_deref().unwrap_or_default(),
            );
            owe_lead(writing, &follow_ups, of(&row), words)
        };
        if let Some(owed) = self.0.ledger.write(None, settling).await? {
            self.0.follow_ups.release(owed);
        }
        Ok(())
    }
}

impl Inner {
    /// Files one marked as waiting, on its account's turn; none where it was discarded before its tracker was asked.
    async fn file(
        &self,
        actor_id: &str,
        row: &Row,
        typed: &Typed,
    ) -> Result<Option<Filed>, Failed> {
        let (info, adapters) = self.connections.adapters(&row.connection_id).await?;
        let Some(tracker) = adapters.tracker else {
            return Err(ReadError::not_found("connection", &row.connection_id).into());
        };
        // Wanting its sign-in again, the tracker isn't asked: it would refuse.
        if info.state != Connected::Ready {
            let product = tracker.product();
            return Err(ConnectorFailed::new(product, Reason::Unauthorized, "").into());
        }
        let turn = Turn {
            of: self,
            actor_id,
            row,
            typed,
            tracker,
        };
        self.pace.run(&account_of(row, &info), &turn).await
    }
}
