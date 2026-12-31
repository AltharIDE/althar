//! A review the person asked an agent to post (`post_review`): one its lead drafted, from its card, or one of the agent's own,
//! at the commit it read. Never an approval of a pull request Althar opened, or of the account's own.

use althar_connectors::code_hosts::host_reviews::review_commit_matches;
use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeRequest, LineComment, NewReview, ReviewEvent};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::code_hosts::said_words::signed;
use althar_rt_store::reads::first;
use althar_tools::failure::{Failure, Fault};

use super::hosts::{Pull, is_counted};
use super::sending::{Write, fresh};
use super::{Asked, Tools, host_failed, refused};
use crate::changes::records::json_of;
use crate::drafts::Unposted;
use crate::errands::taking::{Fresh, Now};
use crate::failed::Failed;

const NOT_ITS_OWN: &str = "An agent cannot approve its own work or a pull request Althar opened.";

/// A review as its lead drafted it.
struct Drafted {
    id: String,
    url: String,
    head: String,
    suggested: String,
    verdict: Option<String>,
    summary: String,
    comments: String,
}

/// Ready where its head is still the commit a review is of; refused in `moved` where it isn't.
fn still_at(
    commit: String,
    moved: &'static str,
) -> impl Fn(&ChangeRequest) -> Result<Fresh, Failed> + Send + Sync + 'static {
    move |now| match review_commit_matches(&commit, now.head_sha.as_deref()) {
        false => Err(Failed::Refused(moved.into())),
        true => Ok(Fresh {
            head: now.head_sha.clone(),
            ..fresh(Now::Ready)
        }),
    }
}

impl Tools {
    pub(super) async fn posts_review(self, asked: Asked) -> Result<String, Failure> {
        let own_task = asked.pull_request().is_none() && asked.access.task_id.is_some();
        match asked.text("draft").is_some() || own_task {
            true => self.posts_draft(&asked).await,
            false => self.posts_new(&asked).await,
        }
    }

    /// The draft it names, else its own review task's latest.
    async fn drafted(&self, asked: &Asked) -> Result<Option<Drafted>, Failure> {
        let (project, task) = (
            asked.access.project_id.clone(),
            asked.access.task_id.clone(),
        );
        let id = asked.text("draft").map(str::to_owned);
        self.read(move |connection| {
            let draft = "SELECT id, url, head_commit, suggested, verdict, summary, comments FROM review_drafts
              WHERE project_id = ?1 AND (?2 IS NULL OR id = ?2) AND (?2 IS NOT NULL OR task_id = ?3)
              ORDER BY created_at DESC, rowid DESC LIMIT 1";
            first(connection, draft, (&project, &id, &task), |row| {
                Ok(Drafted {
                    id: row.get(0)?,
                    url: row.get(1)?,
                    head: row.get(2)?,
                    suggested: row.get(3)?,
                    verdict: row.get(4)?,
                    summary: row.get(5)?,
                    comments: row.get(6)?,
                })
            })
        })
        .await
    }

    /// Refuses an approval of the account's own pull request, or of one Althar holds.
    async fn may_approve(&self, pull: &Pull, url: &str) -> Result<(), Failure> {
        let url = url.to_lowercase();
        let held = self.read(move |connection| {
            let held =
                "SELECT 1 FROM external_links WHERE kind = 'change' AND lower(url) = ?1 LIMIT 1";
            first(connection, held, [&url], |_| Ok(()))
        });
        let held = held.await?.is_some();
        let account = pull.host.account().await.map_err(host_failed)?;
        let author = pull.change.author.as_ref().map(|author| author.id.as_str());
        match held || author == Some(account.id.as_str()) {
            true => Err(refused(NOT_ITS_OWN)),
            false => Ok(()),
        }
    }

    async fn posts_draft(&self, asked: &Asked) -> Result<String, Failure> {
        let beside = ["body", "commit", "comments"];
        if beside.iter().any(|name| asked.given.get(name).is_some()) {
            return Err(refused(
                "Posting a draft uses the saved card. Change it with draft_review first; only verdict can be chosen here.",
            ));
        }
        let Some(draft) = self.drafted(asked).await? else {
            return Err(refused("No review draft was found in this project."));
        };
        // Posted already, it is as the person asked: its card says so, and nothing is sent. The TypeScript takes the same call
        // again for another, as what was posted is cleaned, and says it isn't known whether it went.
        let posted = self.drafts.posted_card(&draft.id).await;
        if let Some(card) = posted.map_err(|error| self.failed(error))? {
            return Ok(card);
        }
        let pull = self.pull_at(asked, &draft.url).await?;
        let verdict = match asked.text("verdict") {
            Some("request_changes") => "changes".to_owned(),
            Some(verdict) => verdict.to_owned(),
            None => draft
                .verdict
                .clone()
                .unwrap_or_else(|| draft.suggested.clone()),
        };
        if verdict == "approve" {
            self.may_approve(&pull, &draft.url).await?;
        }
        let moved = "The head moved. Review the current commit and draft again before posting.";
        let still = still_at(draft.head.clone(), moved);
        let head = draft.head.clone();
        let request = fields! {
            "draft" => draft.id.as_str(),
            "verdict" => verdict.as_str(),
            "commit" => draft.head.as_str(),
            "summary" => draft.summary.as_str(),
            "comments" => draft.comments.as_str(),
        };
        let (drafts, product, id) = (self.drafts.clone(), pull.on.product, draft.id);
        let says = self.says;
        let not_posted = move |unposted| {
            let (reason, words) = match unposted {
                Unposted::Unsent(error) => {
                    let Fault { words, message, .. } = says(error.into());
                    (Reason::Rejected, words.or(message).unwrap_or_default())
                }
                Unposted::Refused(words) => (Reason::Rejected, words),
                Unposted::Lost(words) => (Reason::InvalidResponse, words),
            };
            ConnectorFailed::new(product, reason, words)
        };
        let write = Write {
            tool: "post_review",
            target: draft.url,
            request,
            reads: pull.reads(move |now| {
                Ok(Fresh {
                    head: Some(head.clone()),
                    ..still(now)?
                })
            }),
            acts: Box::new(move || {
                Box::pin(async move { drafts.posts_asked(&id, verdict).await.map_err(not_posted) })
            }),
        };
        self.write(asked, write).await
    }

    async fn posts_new(&self, asked: &Asked) -> Result<String, Failure> {
        let given = (
            asked.pull_request(),
            asked.text("verdict"),
            asked.text("body"),
            asked.text("commit"),
        );
        let (Some(wanted), Some(verdict), Some(body), Some(commit)) = given else {
            return Err(refused(
                "Give a draft ID, or pull_request, verdict, body and commit for a new review.",
            ));
        };
        let event = ReviewEvent::from_text(verdict);
        let event =
            event.ok_or_else(|| refused("The arguments do not match this tool’s input."))?;
        let pull = self.pull_at(asked, &wanted).await?;
        if !pull.host.capabilities().reviews {
            return Err(refused(
                "This host does not yet support posting reviews through its adapter.",
            ));
        }
        if verdict == "approve" {
            self.may_approve(&pull, &pull.change.url).await?;
        }
        let given = match asked.given.get("comments") {
            Some(Json::List(all)) => &all[..],
            _ => &[],
        };
        let mut comments = Vec::new();
        for one in given {
            let line = match one.get("line") {
                Some(Json::Number(line)) if is_counted(*line) => *line,
                _ => return Err(refused("Review comment lines must be positive integers.")),
            };
            let text = |name| one.text_of(name).unwrap_or_default();
            comments.push(LineComment {
                path: text("path").to_owned(),
                line: line as u32,
                body: self.drafts.prose(text("body")),
            });
        }
        let (project, url) = (
            asked.access.project_id.clone(),
            pull.change.url.to_lowercase(),
        );
        let pending: Option<String> = self
            .read(move |connection| {
                let pending = "SELECT id FROM review_drafts WHERE project_id = ?1 AND lower(url) = ?2
                  AND state IN ('pending', 'posting', 'uncertain') ORDER BY created_at DESC, rowid DESC LIMIT 1";
                first(connection, pending, [&project, &url], |row| row.get(0))
            })
            .await?;
        if let Some(id) = pending {
            return Err(refused(format!(
                "This pull request has review draft {id}; post_review with draft posts that card without leaving another review waiting."
            )));
        }
        let body = self.drafts.prose(body);
        let moved = "The head moved. Review the current commit before posting.";
        let said = comments.iter().map(|one| {
            fields! { "path" => one.path.as_str(), "line" => i64::from(one.line), "body" => one.body.as_str() }
        });
        let request = fields! {
            "verdict" => verdict,
            "body" => body.as_str(),
            "commit" => commit,
            "comments" => said.collect::<Vec<_>>(),
        };
        let review = NewReview {
            event,
            body: signed(&body, None, None),
            commit: Some(commit.to_owned()),
            comments,
            typed: false,
        };
        let write = Write {
            tool: "post_review",
            target: pull.change.url.clone(),
            request,
            reads: pull.reads(still_at(commit.to_owned(), moved)),
            acts: Box::new(move || {
                Box::pin(async move {
                    let number = pull.change.number;
                    let posted = pull.host.post_review(&pull.repository, number, &review);
                    Ok(json_of(&posted.await?).text())
                })
            }),
        };
        self.write(asked, write).await
    }
}
