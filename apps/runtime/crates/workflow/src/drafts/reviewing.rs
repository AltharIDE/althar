//! `draft_review`: a review's lead drafts what it found of someone else's pull request (`draft`, packages/runtime/src/
//! workflow/reviews/reviews.ts), as a card the person posts. Drafting again changes the draft that waits rather than adding
//! another; the person's own setting posts their team's at once, never one from outside the project.

use std::path::Path;

use althar_domain::{AggregateType, ReviewDraftState as State, kinds};
use althar_git::Git;
use althar_kit::js::{patterns, trim};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::states::review_drafts::new_review_draft;
use althar_record::{Set, Writing, fields, set};
use althar_rt_place::policy::review_instructions::{instructions_of, of_pull_request};
use althar_rt_place::reviewing::{ReviewOf, pull_request_words, review_of};
use althar_rt_place::settings::switches;
use althar_rt_store::cards::{off_scratch, touch_card};
use althar_rt_store::items::{At, add_item, move_to_end};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_tools::access::Access;
use serde::Deserialize;

use super::review::{Comment, Row, Step};
use super::{Drafts, Inner, record};
use crate::failed::Failed;

/// Comments a review holds at most: the ones that matter.
const COMMENTS: usize = 50;

patterns! {
    /// A path as an agent may write it, from the repository's root or from here.
    FROM_ROOT = new(r"^(\.\/|\/)+");
    /// The lines each hunk of a diff shows on its new side.
    HUNK = new(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@");
}

/// What the lead hands it.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Drafted {
    verdict: String,
    summary: String,
    #[serde(default)]
    comments: Option<Vec<Said>>,
}

/// A comment as the lead writes it.
#[derive(Clone, Debug, Deserialize)]
struct Said {
    path: String,
    line: i64,
    body: String,
    #[serde(default)]
    severity: Option<String>,
}

fn refused(words: impl Into<String>) -> Failed {
    Failed::Refused(words.into().into())
}

/// The verdict a draft starts with: the lead's, but never Approve chosen for the person on an outside pull request.
fn starting_verdict(suggested: &str, outside: bool) -> Option<&str> {
    (!(outside && suggested == "approve")).then_some(suggested)
}

/// A verdict, in the words its lead is told it by.
fn verdict_words(verdict: &str) -> &str {
    match verdict {
        "changes" => "request changes",
        verdict => verdict,
    }
}

/// The lines of a file each hunk of a diff shows on its new side: where a comment can go.
fn shown_lines(diff: &str) -> Vec<(i64, i64)> {
    let hunks = diff.split('\n').filter_map(|line| HUNK.exec::<3>(line));
    let shown = hunks.filter_map(|[_, start, count]| {
        let start: i64 = start?.parse().ok()?;
        let count: i64 = count.map_or(Some(1), |count| count.parse().ok())?;
        (count > 0).then_some((start, start + count - 1))
    });
    shown.collect()
}

/// Why each comment can't go where it is: no such file in the pull request's code, or a line the change doesn't show, which the
/// host would refuse, and the whole review with it.
async fn misplaced(
    git: &Git,
    (copy, base_commit): (&Path, &str),
    comments: &[Comment],
) -> Vec<String> {
    let mut shown: Vec<(&str, Vec<(i64, i64)>)> = Vec::new();
    let mut wrong = Vec::new();
    for comment in comments {
        let (path, line) = (comment.path.as_str(), comment.line);
        // A path out of the copy is in no pull request.
        let line = i64::from(line);
        let is_inside = !path.is_empty() && !path.split('/').any(|part| part == "..");
        let there = copy.join(path);
        if !is_inside || line < 1 || !tokio::fs::try_exists(&there).await.unwrap_or(false) {
            wrong.push(format!("{path}:{line} isn’t in the pull request’s code"));
            continue;
        }
        if !shown.iter().any(|(one, _)| *one == path) {
            let asked = [
                "diff",
                "--unified=3",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                base_commit,
                "HEAD",
                "--",
                path,
            ];
            // A diff git couldn't give shows nothing: every line of it is refused, rather than guessed.
            let diff = git.outcome(copy, asked).await;
            shown.push((path, shown_lines(&diff.stdout)));
        }
        let lines = shown.iter().find(|(one, _)| *one == path);
        let is_shown = lines.is_some_and(|(_, lines)| {
            let has = |(from, to): &(i64, i64)| line >= *from && line <= *to;
            lines.iter().any(has)
        });
        if !is_shown {
            wrong.push(format!(
                "{path}:{line} isn’t a line the pull request changes, or shows beside a change"
            ));
        }
    }
    wrong
}

/// What a draft is made on, as the store has it.
struct On {
    review: ReviewOf,
    /// The copy it reads here.
    copy: Option<String>,
    /// The agent on its thread, where one is.
    agent_id: Option<String>,
}

fn on(
    connection: &Connection,
    (task_id, thread_id, device_id): (&str, &str, &str),
) -> Result<Option<On>, ReadError> {
    let Some(review) = review_of(connection, task_id)? else {
        return Ok(None);
    };
    let copy = "SELECT path FROM folders WHERE task_id = ?1 AND device_id = ?2 AND access = 'read' AND state = 'ready' LIMIT 1";
    let agent = "SELECT agent_id FROM provider_sessions WHERE thread_id = ?1 AND ended_at IS NULL
        ORDER BY started_at DESC, rowid DESC LIMIT 1";
    Ok(Some(On {
        review,
        copy: first(connection, copy, [task_id, device_id], |row| row.get(0))?,
        agent_id: first(connection, agent, [thread_id], |row| row.get(0))?,
    }))
}

/// Whether the reviews of a task's run post themselves, where an automation started it; else as the person's setting says.
fn posts_itself(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let run = "SELECT a.posts_reviews FROM automation_occurrences o JOIN automations a ON a.id = o.automation_id
        WHERE o.task_id = ?1 LIMIT 1";
    let run: Option<bool> = first(connection, run, [task_id], |row| row.get(0))?;
    match run {
        Some(posts) => Ok(posts),
        None => Ok(switches(connection)?.post_team_reviews),
    }
}

/// What a draft says, as its row keeps it.
struct Content {
    suggested: String,
    verdict: Option<String>,
    summary: String,
    comments: Vec<Comment>,
    head_commit: String,
    drafter: Option<String>,
    account: Option<String>,
    instructions: String,
}

impl Content {
    fn columns(&self) -> Set {
        set!("review_drafts";
            "suggested" => self.suggested.clone(),
            "verdict" => self.verdict.clone(),
            "summary" => self.summary.clone(),
            "comments" => as_given(&self.comments),
            "head_commit" => self.head_commit.clone(),
            "drafter" => self.drafter.clone(),
            "account" => self.account.clone(),
            "instructions" => self.instructions.clone(),
        )
    }
}

/// Its comments as they are first kept: each as its lead gave it, then its id.
fn as_given(comments: &[Comment]) -> String {
    let given = comments.iter().map(|comment| {
        fields! {
            "path" => comment.path.as_str(),
            "line" => i64::from(comment.line),
            "body" => comment.body.as_str(),
            "severity" => comment.severity.as_str(),
            "id" => comment.id.as_str(),
            "kept" => comment.kept,
        }
    });
    Json::List(given.collect()).text()
}

/// A draft kept: its id, or why it isn't one now.
type Kept = Result<String, String>;

/// Keeps a draft: the latest that waits, changed, or one added.
fn keep(
    writing: &Writing<'_>,
    (access, system_id): (&Access, &str),
    review: &ReviewOf,
    content: &Content,
    began: &str,
) -> Result<Kept, ActError> {
    let task_id = access.task_id.as_deref().unwrap_or_default();
    let latest = "SELECT id, state, updated_at FROM review_drafts WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1";
    let latest: Option<(String, String, String)> = writing.read(|connection| {
        let latest = first(connection, latest, [task_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        });
        latest.map_err(ActError::from)
    })?;
    let count = content.comments.len() as i64;
    let reviewed = &review.reviewed;
    if let Some((id, state, updated_at)) = latest {
        match State::from_word(&state) {
            Some(State::Posting) => {
                return Ok(Err("Your last draft is being posted now. Wait for it, then draft again if the person asks.".to_owned()));
            }
            Some(State::Uncertain) => {
                return Ok(Err("Your last draft may be on GitHub already: its answer was lost. Ask the person to look there before you draft again.".to_owned()));
            }
            Some(State::Posted) if updated_at.as_str() >= began => {
                let name = pull_request_words(reviewed);
                return Ok(Err(format!(
                    "Your review of {name} was posted while you drafted this, from another draft_review call or by the person. Draft again only if the person asks for more."
                )));
            }
            Some(State::Pending | State::Failed) => {
                let row = Row::load(writing, &id)?;
                let again = Step {
                    to: State::Pending,
                    set: (content.columns())
                        .with("error", None::<String>)
                        .with("updated_at", writing.timestamp()?),
                    kind: "review_draft.redrafted",
                    by: "Reviews.review_draft.redrafted",
                };
                row.moved(
                    writing,
                    system_id,
                    again,
                    |_| fields! { "verdict" => content.suggested.as_str(), "comments" => count },
                )?;
                // Its card moves to the end of the thread, as if drafted now, so the person finds the amended review below the
                // lead's words rather than far up; the one card, so there is only one to post.
                let cards = "SELECT id FROM thread_items WHERE thread_id = ?1 AND kind = 'review_draft' AND subject_id = ?2";
                let cards: Vec<String> = writing.read(|connection| {
                    let of = [access.thread_id.as_str(), id.as_str()];
                    rows(connection, cards, of, |row| row.get(0)).map_err(ActError::from)
                })?;
                for card in cards {
                    let (project, thread) = (&access.project_id, &access.thread_id);
                    move_to_end(writing, project, thread, &card, &[])?;
                }
                return Ok(Ok(id));
            }
            _ => {}
        }
    }
    let (id, at) = (writing.id::<kinds::ReviewDraft>()?, writing.timestamp()?);
    let columns = (content.columns())
        .with("id", id.clone())
        .with("project_id", access.project_id.clone())
        .with("task_id", task_id.to_owned())
        .with("thread_id", access.thread_id.clone())
        .with("connection_id", review.connection_id.clone())
        .with("product", review.product.clone())
        .with("repository", reviewed.repository.join("/"))
        .with("number", reviewed.number)
        .with("url", reviewed.url.clone())
        .with("title", reviewed.title.clone())
        .with("author", reviewed.author.clone())
        .with("outside", i64::from(reviewed.outside))
        .with("drafted_by_actor_id", system_id.to_owned())
        .with("created_at", at.clone())
        .with("updated_at", at);
    new_review_draft(writing, columns, "Reviews.draft")?;
    let payload = fields! {
        "url" => reviewed.url.as_str(),
        "verdict" => content.suggested.as_str(),
        "comments" => count,
        "outside" => reviewed.outside,
    };
    let of = (AggregateType::ReviewDraft, id.as_str(), 1);
    let by = (access.project_id.as_str(), system_id);
    record(writing, by, of, "review_draft.drafted", payload)?;
    let card = Row::load(writing, &id)?.card(reviewed.fork.is_some());
    let at = At::of(&access.project_id, &access.thread_id);
    add_item(writing, &at, &card)?;
    Ok(Ok(id))
}

impl Drafts {
    /// `draft_review`: keeps what a review's lead found as a card, and posts it where the person's setting says so.
    pub(crate) async fn draft_review(
        &self,
        access: &Access,
        asked: Drafted,
    ) -> Result<String, Failed> {
        let inner = &self.0;
        // When the call came in: a draft posted since was posted while it was drafted, by another call at once with it or by the
        // person, and isn't drafted over with a review of its own.
        let began = inner
            .ledger
            .write(None, |writing| Ok::<_, ActError>(writing.timestamp()?))
            .await?;
        let task_id = access.task_id.clone().unwrap_or_default();
        let (task, thread) = (task_id.clone(), access.thread_id.clone());
        let device = inner.instance.device_id.clone();
        let read = move |connection: &Connection| on(connection, (&task, &thread, &device));
        let Some(on) = inner.reads.run(Lane::Interactive, read).await? else {
            return Err(refused(
                "This task doesn’t review someone else’s pull request: draft_review is for one that does.",
            ));
        };
        let reviewed = &on.review.reviewed;
        let (summary, mut comments) = inner.checked(&asked)?;
        if let Some(copy) = &on.copy {
            let of = (Path::new(copy), reviewed.base_commit.as_str());
            let wrong = misplaced(&inner.git, of, &comments).await;
            if !wrong.is_empty() {
                let wrong = wrong.join("; ");
                return Err(refused(format!(
                    "{wrong}. Review comments must address lines the change shows. Put each on a line of the change as it now reads, or say it in the summary, and call draft_review again."
                )));
            }
        }
        let verdict = starting_verdict(&asked.verdict, reviewed.outside).map(str::to_owned);
        let content = Content {
            suggested: asked.verdict.clone(),
            verdict: verdict.clone(),
            summary,
            comments: Vec::new(),
            head_commit: reviewed.head.clone(),
            drafter: on.agent_id.as_deref().map(|id| inner.agent_name(id)),
            account: inner.account_of(&on.review).await,
            instructions: inner.followed(&task_id, &on.review).await?,
        };
        let name = pull_request_words(reviewed);
        let counted = match comments.len() {
            1 => "1 comment".to_owned(),
            count => format!("{count} comments"),
        };
        let (access, system) = (access.clone(), inner.instance.system_id.clone());
        let (outside, review) = (reviewed.outside, on.review.clone());
        // One at a time: the latest draft read and replaced, or one added, in one transaction; and one the person's setting
        // posts is posted before the next call reads it.
        let instance = inner.instance.clone();
        let keeping = inner.ledger.write(None, move |writing: &Writing<'_>| {
            for comment in &mut comments {
                let id = writing.id::<kinds::ThreadItem>()?;
                comment.id = format!("c{}", &id[id.len().saturating_sub(12)..]);
            }
            let content = Content {
                comments,
                ..content
            };
            let kept = keep(writing, (&access, &system), &review, &content, &began)?;
            if let (Ok(_), Some(task_id)) = (&kept, &access.task_id) {
                // A chat on Scratch that drafted a review moves to the board.
                off_scratch(writing, &instance, task_id)?;
                touch_card(writing, task_id)?;
            }
            Ok::<_, ActError>(kept)
        });
        let task = task_id.clone();
        let drafted = async {
            let id = keeping.await?.map_err(refused)?;
            let posts = move |connection: &Connection| posts_itself(connection, &task);
            // The person's own setting posts their team's reviews at once, an automation's where they let its reviews post; an
            // outside one always waits for them.
            if outside || !inner.reads.run(Lane::Interactive, posts).await? {
                return Ok::<_, Failed>(None);
            }
            Box::pin(self.post_review(&inner.instance.system_id, &id, None)).await?;
            let state = "SELECT state = 'posted' FROM review_drafts WHERE id = ?1";
            let posted = move |connection: &Connection| {
                first(connection, state, [&id], |row| row.get::<_, bool>(0))
            };
            let posted = inner.reads.run(Lane::Interactive, posted).await?;
            Ok(Some(posted == Some(true)))
        };
        let posted = inner
            .drafting
            .with_lock(&task_id, Box::pin(drafted))
            .await?;
        let said = verdict_words(&asked.verdict);
        match posted {
            Some(true) => {
                return Ok(format!(
                    "Posted your review of {name} ({said}, {counted}): the person posts their team's reviews without asking. Say in a sentence or two what you found."
                ));
            }
            Some(false) => {
                return Ok(format!(
                    "Drafted your review of {name}. The person's setting posts their team's reviews at once, but it didn't post; they see why on its card."
                ));
            }
            None => {}
        }
        let theirs = match verdict {
            None => " It comes from outside the project, so Approve is theirs to choose.",
            Some(_) => "",
        };
        Ok(format!(
            "Drafted your review of {name} (you suggest {said}, {counted}). Nothing is posted until the person posts it from its card, where they choose the verdict and keep or drop each comment; they see it there, so don't repeat it. Say in a sentence or two what you found.{theirs}"
        ))
    }
}

impl Inner {
    /// What the lead wrote, as the person reads it and it is posted: what looks like a credential goes before.
    fn checked(&self, asked: &Drafted) -> Result<(String, Vec<Comment>), Failed> {
        let summary = self.cleaned(trim(&asked.summary));
        if summary.is_empty() {
            return Err(refused(
                "Write a summary: what the pull request does, and what you found.",
            ));
        }
        let given = asked.comments.as_deref().unwrap_or_default();
        if given.len() > COMMENTS {
            let count = given.len();
            return Err(refused(format!(
                "That’s {count} comments; keep to {COMMENTS}, the ones that matter most."
            )));
        }
        let comments: Vec<Comment> = given
            .iter()
            .map(|one| Comment {
                id: String::new(),
                path: FROM_ROOT.without_first(trim(&one.path)),
                line: u32::try_from(one.line).unwrap_or_default(),
                body: self.cleaned(trim(&one.body)),
                severity: one.severity.clone().unwrap_or_else(|| "minor".to_owned()),
                kept: true,
            })
            .collect();
        if comments.iter().any(|one| one.body.is_empty()) {
            return Err(refused(
                "Every comment needs words: say what is wrong, or drop it.",
            ));
        }
        Ok((summary, comments))
    }

    fn agent_name(&self, agent_id: &str) -> String {
        let mut agents = self.agents.all().into_iter();
        let agent = agents.find(|agent| agent.entry().id == agent_id);
        agent.map_or_else(|| agent_id.to_owned(), |agent| agent.entry().name.clone())
    }

    /// Who a review posts as: the connection's account.
    async fn account_of(&self, review: &ReviewOf) -> Option<String> {
        let adapters = self.connections.adapters(&review.connection_id).await;
        adapters.ok().map(|(info, _)| info.login)
    }

    /// The repository's own instructions its lead was given for this pull request, which its card names.
    async fn followed(&self, task_id: &str, review: &ReviewOf) -> Result<String, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let reviewed = &review.reviewed;
        let url = reviewed.url.clone();
        let merged = reviewed.merged.then(|| reviewed.base_commit.clone());
        let read = move |connection: &Connection| {
            of_pull_request(connection, &task, &url, merged.as_deref(), &device)
        };
        let places = self.reads.run(Lane::Interactive, read).await?;
        let given = instructions_of(&self.git, &places).await?;
        let files = given.map(|given| given.files).unwrap_or_default();
        let files = files.into_iter().map(|file| {
            fields! {
                "repository" => file.named.repository,
                "path" => file.named.path,
                "branch" => file.named.branch,
                "cut" => file.cut,
            }
        });
        Ok(Json::List(files.collect()).text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_goes_on_the_lines_each_hunk_shows() {
        let diff = "diff --git a/a.ts b/a.ts\n@@ -1,3 +1,4 @@ top\n line\n@@ -9 +10 @@\n-x\n+y\n@@ -20,2 +22,0 @@\n-gone";
        assert_eq!(shown_lines(diff), [(1, 4), (10, 10)]);
        assert_eq!(shown_lines(""), []);
    }

    #[test]
    fn approve_is_never_chosen_for_the_person_on_an_outside_one() {
        assert_eq!(starting_verdict("approve", true), None);
        assert_eq!(starting_verdict("approve", false), Some("approve"));
        assert_eq!(starting_verdict("changes", true), Some("changes"));
    }
}
