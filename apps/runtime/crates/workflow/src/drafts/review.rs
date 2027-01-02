//! The review a lead drafted of someone else's pull request (packages/runtime/src/workflow/reviews/reviews.ts): the person
//! chooses its verdict, keeps or drops each comment and changes its words, and posts it, or discards it. Posted, its task is
//! done, in the same transaction.

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::json::Num;
use althar_connectors::model::{LineComment, NewReview, PostedReview, Product, ReviewEvent};
use althar_connectors::products::info_of;
use althar_domain::{AggregateType, ReviewDraftState as State, ReviewVerdict, TaskState};
use althar_kit::errors::{
    DraftChangedWhat, ErrorCode, ReviewDraftClosedState, ReviewDraftIncompleteMissing,
};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::review_drafts::move_review_draft_from;
use althar_record::states::tasks::move_task;
use althar_record::states::{Move, MoveFrom};
use althar_record::{Set, Writing, fields, set};
use althar_rt_place::code_hosts::said_words::signed;
use althar_rt_place::connections::State as Connected;
use althar_rt_place::reviewing::review_of;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::Content;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};
use serde::{Deserialize, Serialize};

use super::typed::Typed;
use super::{Drafts, Inner, is_uncertain, record, show};
use crate::failed::Failed;

/// A comment on a line of the change, as its draft keeps it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Comment {
    pub id: String,
    pub path: String,
    pub line: u32,
    pub body: String,
    pub severity: String,
    pub kept: bool,
}

/// One of the repository's own instructions its lead was given as it drafted it.
#[derive(Deserialize)]
struct Instructions {
    repository: String,
    path: String,
    branch: String,
    cut: bool,
}

/// A draft, as its row has it.
pub(super) struct Row {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    thread_id: String,
    pub state: State,
    connection_id: String,
    product: String,
    repository: String,
    number: i64,
    url: String,
    title: String,
    author: String,
    outside: bool,
    head_commit: String,
    drafter: Option<String>,
    account: Option<String>,
    suggested: String,
    verdict: Option<String>,
    summary: String,
    comments: Vec<Comment>,
    error: Option<String>,
    review_url: Option<String>,
    decided_at: Option<String>,
    revision: i64,
    instructions: String,
    /// The automation whose run drafted it: its id, its name now, and whether its reviews post themselves.
    automation: Option<(String, String, bool)>,
}

const ROW: &str = "SELECT r.id, r.project_id, r.task_id, r.thread_id, r.state, r.connection_id, r.product, r.repository, r.number,
      r.url, r.title, r.author, r.outside, r.head_commit, r.drafter, r.account, r.suggested, r.verdict, r.summary, r.comments,
      r.error, r.review_url, r.decided_at, r.revision, r.instructions, a.id, d.name, a.posts_reviews
    FROM review_drafts r
    LEFT JOIN automation_occurrences o ON o.task_id = r.task_id
    LEFT JOIN automations a ON a.id = o.automation_id
    LEFT JOIN automation_definitions d ON d.automation_id = a.id AND d.number = a.definition
    WHERE r.id = ?1 AND r.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)";

impl Row {
    /// Reads a draft by its id: gone where it isn't there, or its project went.
    pub fn load(writing: &Writing<'_>, id: &str) -> Result<Self, ActError> {
        writing.read(|connection| Self::read(connection, id))
    }

    fn read(connection: &Connection, id: &str) -> Result<Self, ActError> {
        let found = first(connection, ROW, [id], |row| {
            let state: String = row.get(4)?;
            let comments: String = row.get(19)?;
            let automation = match (row.get(25)?, row.get(26)?) {
                (Some(id), Some(name)) => {
                    Some((id, name, row.get::<_, Option<bool>>(27)? == Some(true)))
                }
                _ => None,
            };
            let its = Self {
                id: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                thread_id: row.get(3)?,
                state: State::Pending,
                connection_id: row.get(5)?,
                product: row.get(6)?,
                repository: row.get(7)?,
                number: row.get(8)?,
                url: row.get(9)?,
                title: row.get(10)?,
                author: row.get(11)?,
                outside: row.get(12)?,
                head_commit: row.get(13)?,
                drafter: row.get(14)?,
                account: row.get(15)?,
                suggested: row.get(16)?,
                verdict: row.get(17)?,
                summary: row.get(18)?,
                comments: Vec::new(),
                error: row.get(20)?,
                review_url: row.get(21)?,
                decided_at: row.get(22)?,
                revision: row.get(23)?,
                instructions: row.get(24)?,
                automation,
            };
            Ok((its, state, comments))
        })?;
        let (mut its, state, comments) =
            found.ok_or_else(|| ActError::not_found("review draft", id))?;
        let unread = || ReadError::unreadable("review draft", format!("in state {state}"));
        its.state = State::from_word(&state).ok_or_else(unread)?;
        its.comments = serde_json::from_str(&comments)
            .map_err(|error| ReadError::unreadable("review draft", error))?;
        Ok(its)
    }

    /// Whether it can still change, or be posted: waiting on the person, not posted the last time, or perhaps posted.
    fn is_open(&self) -> bool {
        matches!(
            self.state,
            State::Pending | State::Failed | State::Uncertain
        )
    }

    fn closed(&self) -> ActError {
        let state = match self.state {
            State::Posted => Some(ReviewDraftClosedState::Posted),
            State::Discarded => Some(ReviewDraftClosedState::Discarded),
            State::Posting => Some(ReviewDraftClosedState::Posting),
            _ => None,
        };
        ErrorCode::ReviewDraftClosed { state }.into()
    }

    /// The card its item shows, with whether its pull request came from a fork.
    pub fn card(&self, fork: bool) -> Content {
        let posted = match (self.state, &self.review_url, &self.decided_at) {
            (State::Posted, Some(url), Some(at)) => {
                Some(fields! { "url" => url.as_str(), "at" => at.as_str() })
            }
            _ => None,
        };
        let automation = self.automation.as_ref().map(|(id, name, posts)| {
            fields! { "id" => id.as_str(), "name" => name.as_str(), "postsReviews" => *posts }
        });
        let comments = self.comments.iter().map(|one| {
            fields! {
                "id" => one.id.as_str(),
                "path" => one.path.as_str(),
                "line" => i64::from(one.line),
                "body" => one.body.as_str(),
                "severity" => one.severity.as_str(),
                "kept" => one.kept,
            }
        });
        let instructions: Vec<Instructions> =
            serde_json::from_str(&self.instructions).unwrap_or_default();
        let followed: Vec<Json> = instructions
            .into_iter()
            .map(|one| {
                fields! {
                    "repository" => one.repository,
                    "path" => one.path,
                    "branch" => one.branch,
                    "cut" => one.cut,
                }
            })
            .collect();
        content!(ReviewDraft;
            "draftId" => self.id.as_str(),
            "product" => self.product.as_str(),
            "repository" => self.repository.as_str(),
            "number" => self.number,
            "url" => self.url.as_str(),
            "title" => self.title.as_str(),
            "author" => self.author.as_str(),
            "outside" => self.outside,
            "fork" => fork,
            "drafter" => self.drafter.as_deref(),
            "account" => self.account.as_deref(),
            "suggested" => self.suggested.as_str(),
            "verdict" => self.verdict.as_deref(),
            "summary" => self.summary.as_str(),
            "comments" => comments.collect::<Vec<_>>(),
            "state" => self.state.as_str(),
            "error" => self.error.as_deref(),
            "review" => posted,
            "automation" => automation,
            "revision" => self.revision,
            "instructions" if (!followed.is_empty()).then_some(followed),
        )
    }

    /// Says what became of it, and shows it as it now stands: it then.
    fn became(
        &self,
        writing: &Writing<'_>,
        actor_id: &str,
        (kind, revision): (&'static str, i64),
        payload: impl FnOnce(&Self) -> Json,
    ) -> Result<Self, ActError> {
        let after = Self::load(writing, &self.id)?;
        let of = (AggregateType::ReviewDraft, self.id.as_str(), revision);
        let by = (self.project_id.as_str(), actor_id);
        record(writing, by, of, kind, payload(&after))?;
        let review =
            writing.read(|connection| Ok::<_, ActError>(review_of(connection, &self.task_id)?))?;
        let fork = review.is_some_and(|review| review.reviewed.fork.is_some());
        let shown = (self.project_id.as_str(), self.thread_id.as_str());
        show(writing, shown, &after.card(fork))?;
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
        let (from, edge) = (&[self.state], Move { to, set, by });
        let moving = MoveFrom { from, edge };
        let Some(revision) = move_review_draft_from(writing, &self.id, moving)? else {
            return Ok(None);
        };
        let after = self.became(writing, actor_id, (kind, revision), payload)?;
        Ok(Some(after))
    }
}

/// Where a draft goes, with what else changes of it, and what its fact is called.
pub(super) struct Step {
    pub to: State,
    pub set: Set,
    pub kind: &'static str,
    pub by: &'static str,
}

/// It may be posted, or not: its answer was lost, or Althar closed as it was being posted.
pub(super) fn uncertain(writing: &Writing<'_>, error: String) -> Result<Step, ActError> {
    Ok(Step {
        to: State::Uncertain,
        set: set!("review_drafts"; "error" => error, "updated_at" => writing.timestamp()?),
        kind: "review_draft.uncertain",
        by: "Reviews.review_draft.uncertain",
    })
}

/// What a fact says of one that wasn't sent, or perhaps was.
pub(super) fn error_of(row: &Row) -> Json {
    fields! { "error" => row.error.as_deref() }
}

/// Settles a review's task, its review posted (`settle`): whether it did. One with work of its own settles once that is done,
/// not as a review it holds posts; one not open stays as it is.
pub(super) fn settle(writing: &Writing<'_>, actor_id: &str, row: &Row) -> Result<bool, ActError> {
    let open = "SELECT 1 FROM tasks k WHERE k.id = ?1 AND k.state = 'open'
        AND NOT EXISTS (SELECT 1 FROM folders WHERE task_id = k.id AND access = 'write' AND state <> 'cleaned')";
    let open: Option<i64> = writing.read(|connection| {
        first(connection, open, [&row.task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    if open.is_none() {
        return Ok(false);
    }
    let done = Move {
        to: TaskState::Done,
        set: set!("tasks"; "settled_at" => writing.timestamp()?),
        by: "Reviews.settle",
    };
    let revision = move_task(writing, &row.task_id, done)?;
    let of = (AggregateType::Task, row.task_id.as_str(), revision);
    let payload = fields! { "reviewed" => row.review_url.as_deref() };
    let by = (row.project_id.as_str(), actor_id);
    record(writing, by, of, "task.done", payload)?;
    Ok(true)
}

/// Why a review wasn't posted, in words its card shows.
fn failure_words(error: &Failed, product: Option<Product>) -> String {
    let hosting = product.and_then(|product| info_of(product).hosting);
    let service = hosting.map_or("Bitbucket", |hosting| hosting.service);
    if is_uncertain(error) {
        return format!(
            "Its answer was lost, so Althar can’t tell whether {service} took it. Look on the pull request before you post it again."
        );
    }
    let Failed::Host(failed) = error else {
        return format!("The connection to {service} is gone. Connect it again, then try again.");
    };
    match failed.reason {
        Reason::Unauthorized => format!(
            "{service} didn’t take Althar’s sign-in. Sign in again in Settings, then try again."
        ),
        Reason::Forbidden => format!(
            "{service} says this account may not review it: {}",
            failed.message
        ),
        Reason::RateLimited => format!("{service} asks Althar to wait before trying again."),
        _ => failed.message.clone(),
    }
}

/// What the person changes of a comment: whether it is kept, and its words.
#[derive(Clone, Debug)]
pub struct CommentEdit {
    pub id: String,
    pub kept: Option<bool>,
    pub body: Option<String>,
}

/// What they change of a review: what is left out stays.
#[derive(Clone, Debug, Default)]
pub struct ReviewEdit {
    pub verdict: Option<String>,
    pub summary: Option<String>,
    pub comments: Vec<CommentEdit>,
}

/// Why a review an agent was asked to post wasn't, as far as is known.
pub(crate) enum Unposted {
    /// It can't be posted now: nothing was sent.
    Unsent(ActError),
    /// Its host refused it, in these words.
    Refused(String),
    /// It may have been posted.
    Lost(String),
}

/// A review as its host took it, with what it was posted as.
struct Posted {
    review: PostedReview,
    verdict: String,
    summary: String,
}

fn typed_of(writing: &Writing<'_>, draft_id: &str) -> Result<Typed, ActError> {
    let of = AggregateType::ReviewDraft;
    writing.read(|connection| Typed::of(connection, of, draft_id).map_err(ActError::from))
}

pub(super) fn written(comments: &[Comment]) -> String {
    serde_json::to_string(comments).unwrap_or_default()
}

impl Drafts {
    /// Changes what a draft says before it is posted.
    pub async fn change_review(
        &self,
        actor_id: &str,
        draft_id: &str,
        edit: ReviewEdit,
    ) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let summary = edit
            .summary
            .as_deref()
            .map(|summary| trim(summary).to_owned());
        let missing = |missing| Err(ErrorCode::ReviewDraftIncomplete { missing }.into());
        if summary.as_deref() == Some("") {
            return missing(ReviewDraftIncompleteMissing::Summary);
        }
        let mut bodies = edit.comments.iter().filter_map(|one| one.body.as_deref());
        if bodies.any(|body| trim(body).is_empty()) {
            return missing(ReviewDraftIncompleteMissing::Comment);
        }
        let changing = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if !row.is_open() {
                return Err(row.closed());
            }
            let mut comments = row.comments.clone();
            for comment in &mut comments {
                let Some(asked) = edit.comments.iter().find(|one| one.id == comment.id) else {
                    continue;
                };
                comment.kept = asked.kept.unwrap_or(comment.kept);
                if let Some(body) = &asked.body {
                    comment.body = trim(body).to_owned();
                }
            }
            let set = set!("review_drafts";
                "verdict" if edit.verdict,
                "summary" if summary,
                "comments" => written(&comments),
                "updated_at" => writing.timestamp()?,
            );
            let revision = writing.change(&id, &set)?;
            let were = typed_of(writing, &id)?;
            let kind = "review_draft.changed";
            row.became(writing, &actor, (kind, revision), |after| {
                let summary = ("summary", after.summary != row.summary);
                let both = after.comments.iter().zip(&row.comments);
                let bodies = both.map(|(now, was)| (now.id.as_str(), now.body != was.body));
                let typed = were.and([summary].into_iter().chain(bodies));
                fields! { "verdict" => after.verdict.as_deref(), "typed" if typed.said() }
            })?;
            touch_card(writing, &row.task_id)
        };
        self.0.ledger.write(None, changing).await
    }

    /// Posts a draft on its host, because the person said to; one that failed, again. Its card says how it went. `seen` is the
    /// revision their window showed: changed since, nothing is posted. Marked first, so a second press posts nothing more.
    pub async fn post_review(
        &self,
        actor_id: &str,
        draft_id: &str,
        seen: Option<i64>,
    ) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let marking = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if row.is_open() && row.verdict.is_none() {
                let missing = ReviewDraftIncompleteMissing::Verdict;
                return Err(ErrorCode::ReviewDraftIncomplete { missing }.into());
            }
            if row.state == State::Posting {
                return Ok(None);
            }
            // Only as the person saw it, checked as it is marked: a change since, a socket's or its lead's, posts nothing.
            if row.is_open() && seen.is_some_and(|seen| seen != row.revision) {
                let what = DraftChangedWhat::Review;
                return Err(ErrorCode::DraftChanged { what }.into());
            }
            if !row.is_open() {
                return Err(row.closed());
            }
            let marked = Step {
                to: State::Posting,
                set: set!("review_drafts"; "error" => None::<String>, "updated_at" => writing.timestamp()?),
                kind: "review_draft.posting",
                by: "Reviews.review_draft.posting",
            };
            let marked = row.moved(writing, &actor, marked, |_| fields! {})?;
            touch_card(writing, &row.task_id)?;
            let typed = typed_of(writing, &id)?;
            Ok::<_, ActError>(marked.map(|row| (row, typed)))
        };
        let Some((row, typed)) = self.0.ledger.write(None, marking).await? else {
            return Ok(());
        };
        // Its lead's words are cleaned here too, as they go out: a draft may have waited since before they were as it was
        // drafted. The person's own go as they typed them.
        let cleaned = |part: &str, words: &str| match typed.has(part) {
            true => words.to_owned(),
            false => self.0.cleaned(words),
        };
        let mut comments = row.comments.clone();
        for comment in &mut comments {
            comment.body = cleaned(&comment.id, &comment.body);
        }
        let said = cleaned("summary", &row.summary);
        let posted = self.0.post(&row, said, &comments).await;
        if let Err(error) = &posted {
            tracing::warn!(%error, "A review could not be posted");
        }
        let product = Product::from_text(&row.product);
        let posted = posted.map_err(|error| (is_uncertain(&error), failure_words(&error, product)));
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let ending = move |writing: &Writing<'_>| ends(writing, &actor, &id, posted, &comments);
        if let Some((project_id, task_id)) = self.0.ledger.write(None, ending).await? {
            // Its lead stops once its turn ends, with what it left running.
            self.0.going.task_settled(project_id, task_id, false).await;
        }
        Ok(())
    }

    /// Posts a draft as `verdict`, as the person asked an agent to, on the card they would have pressed: that card, once it is
    /// posted.
    pub(crate) async fn posts_asked(
        &self,
        draft_id: &str,
        verdict: String,
    ) -> Result<String, Unposted> {
        let actor = self.0.instance.person_id.as_str();
        let edit = ReviewEdit {
            verdict: Some(verdict),
            ..ReviewEdit::default()
        };
        let changed = self.change_review(actor, draft_id, edit).await;
        changed.map_err(Unposted::Unsent)?;
        let posted = self.post_review(actor, draft_id, None).await;
        posted.map_err(Unposted::Unsent)?;
        let lost = |words: Option<String>| {
            Unposted::Lost(
                words.unwrap_or_else(|| "The review was not confirmed posted.".to_owned()),
            )
        };
        let Ok((state, error, card)) = self.review_card(draft_id).await else {
            return Err(lost(None));
        };
        match state {
            State::Posted => Ok(card),
            State::Failed => {
                Err(Unposted::Refused(error.unwrap_or_else(|| {
                    "The host refused the review.".to_owned()
                })))
            }
            _ => Err(lost(error)),
        }
    }

    /// A draft's card as it stands, in JSON: none that isn't posted.
    pub(crate) async fn posted_card(&self, draft_id: &str) -> Result<Option<String>, ActError> {
        let (state, _, card) = self.review_card(draft_id).await?;
        Ok((state == State::Posted).then_some(card))
    }

    async fn review_card(
        &self,
        draft_id: &str,
    ) -> Result<(State, Option<String>, String), ActError> {
        let id = draft_id.to_owned();
        let read = self.0.reads.run(Lane::Background, move |connection| {
            let row = match Row::read(connection, &id) {
                Ok(row) => row,
                Err(error) => return Ok(Err(error)),
            };
            let review = review_of(connection, &row.task_id)?;
            let fork = review.is_some_and(|review| review.reviewed.fork.is_some());
            Ok(Ok((
                row.state,
                row.error.clone(),
                row.card(fork).json().text(),
            )))
        });
        read.await?
    }

    /// Discards a draft: nothing is posted.
    pub async fn discard_review(&self, actor_id: &str, draft_id: &str) -> Result<(), ActError> {
        let (actor, id) = (actor_id.to_owned(), draft_id.to_owned());
        let discarding = move |writing: &Writing<'_>| {
            let row = Row::load(writing, &id)?;
            if !row.is_open() {
                return Err(row.closed());
            }
            let at = writing.timestamp()?;
            let discarded = Step {
                to: State::Discarded,
                set: set!("review_drafts"; "error" => None::<String>, "decided_at" => at.clone(), "updated_at" => at),
                kind: "review_draft.discarded",
                by: "Reviews.review_draft.discarded",
            };
            row.moved(writing, &actor, discarded, |_| fields! {})?;
            touch_card(writing, &row.task_id)
        };
        self.0.ledger.write(None, discarding).await
    }
}

/// Says how posting one ended, where it still is being posted. Posted, the review's task is done, in the same transaction: a
/// stop between them can't leave it open. Which task settled so.
fn ends(
    writing: &Writing<'_>,
    actor_id: &str,
    draft_id: &str,
    posted: Result<Posted, (bool, String)>,
    comments: &[Comment],
) -> Result<Option<(String, String)>, ActError> {
    let row = Row::load(writing, draft_id)?;
    if row.state != State::Posting {
        return Ok(None);
    }
    let at = writing.timestamp()?;
    let step = match posted {
        Ok(posted) => Step {
            to: State::Posted,
            set: set!("review_drafts";
                "verdict" => posted.verdict,
                "summary" => posted.summary,
                "comments" => written(comments),
                "review_ref" => posted.review.id,
                "review_url" => posted.review.url.unwrap_or_else(|| row.url.clone()),
                "decided_at" => at.clone(),
                "updated_at" => at,
            ),
            kind: "review_draft.posted",
            by: "Reviews.review_draft.posted",
        },
        Err((true, error)) => uncertain(writing, error)?,
        Err((false, error)) => Step {
            to: State::Failed,
            set: set!("review_drafts"; "error" => error, "updated_at" => at),
            kind: "review_draft.failed",
            by: "Reviews.review_draft.failed",
        },
    };
    let ended = row.moved(writing, actor_id, step, |after| match after.state {
        State::Posted => fields! {
            "url" => after.review_url.as_deref(),
            "verdict" => after.verdict.as_deref(),
            "comments" => comments.iter().filter(|comment| comment.kept).count() as i64,
        },
        _ => error_of(after),
    })?;
    let Some(ended) = ended else { return Ok(None) };
    let settled = ended.state == State::Posted && settle(writing, actor_id, &ended)?;
    touch_card(writing, &ended.task_id)?;
    Ok(settled.then_some((ended.project_id, ended.task_id)))
}

impl Inner {
    /// Posts a review as its host takes it, on the commit its lead read, with the comments kept.
    async fn post(&self, row: &Row, said: String, comments: &[Comment]) -> Result<Posted, Failed> {
        let (info, adapters) = self.connections.adapters(&row.connection_id).await?;
        // Wanting its sign-in again, or gone, the host isn't asked: it would refuse.
        let Some(host) = adapters.host.filter(|_| info.state == Connected::Ready) else {
            let product = Product::from_text(&row.product).unwrap_or(Product::GitHub);
            return Err(ConnectorFailed::new(product, Reason::Unauthorized, "").into());
        };
        let chosen = row.verdict.as_deref().unwrap_or(&row.suggested);
        let verdict = ReviewVerdict::from_word(chosen).unwrap_or(ReviewVerdict::Comment);
        // GitHub refuses approvals and change requests from the pull request's author: the verdict chosen is said in the
        // review's text, and its comments post as a comment review.
        let own =
            !host.hosting().own_verdicts && row.author.to_lowercase() == info.login.to_lowercase();
        let (verdict, summary) = match verdict {
            verdict if !own || verdict == ReviewVerdict::Comment => (verdict, said),
            verdict => {
                let chosen = match verdict {
                    ReviewVerdict::Approve => "Approved",
                    _ => "Changes requested",
                };
                let summary = format!(
                    "**{chosen}** (posted as a comment because GitHub does not allow authors to approve or request changes on their own pull requests).\n\n{said}"
                );
                (ReviewVerdict::Comment, summary)
            }
        };
        let automation = row.automation.as_ref().map(|(_, name, _)| name.as_str());
        let kept = comments.iter().filter(|comment| comment.kept);
        let review = NewReview {
            event: match verdict {
                ReviewVerdict::Approve => ReviewEvent::Approve,
                ReviewVerdict::Changes => ReviewEvent::RequestChanges,
                _ => ReviewEvent::Comment,
            },
            body: signed(&summary, row.drafter.as_deref(), automation),
            commit: Some(row.head_commit.clone()),
            comments: kept
                .map(|comment| LineComment {
                    path: comment.path.clone(),
                    line: comment.line,
                    body: comment.body.clone(),
                })
                .collect(),
            // Cleaned already, all but what the person typed.
            typed: true,
        };
        let path: Vec<String> = row.repository.split('/').map(str::to_owned).collect();
        let repository = host.repository(&path).await?;
        let number = Num(row.number as f64);
        let review = host.post_review(&repository, number, &review).await?;
        Ok(Posted {
            review,
            verdict: verdict.as_str().to_owned(),
            summary,
        })
    }
}
