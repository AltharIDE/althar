//! What is said on a pull request on Bitbucket Data Center: its comments, from its activities, each with its thread, its
//! verdicts, and those Althar posts.

use serde_json::json;

use super::answers::{Listed, Moment, UserAnswer};
use super::{BitbucketDataCenter, PRODUCT, key_of, slug_of};
use crate::code_hosts::host_reviews::{Review as Posting, post_host_review};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, as_number, fields};
use crate::model::{
    Activity, Comment, NewReview, PostedReview, Reply, Repository, Review, Verdict,
};
use crate::products::escapes::encode_component;
use crate::shape::{Either, shape};

/// How far up from a reply its thread's top-level comment is looked for.
const DEPTH: usize = 10;

shape! {
    struct Components { components: Vec<String> }

    /// A place in the diff. Data Center's answers give its path as text; its reference describes it in parts, so either is read.
    struct Anchor {
        path?: Option<Either<String, Components>>,
        line?: Option<Num>,
    }

    struct Parent { id: Num }

    struct CommentAnswer {
        id: Num,
        text?: Option<String>,
        author: UserAnswer,
        updated("updatedDate"): Moment,
        // A comment of a review not yet finished, which only its author sees.
        pending?: bool,
        // A reply's: the comment it answers.
        parent?: Option<Parent>,
        // A top-level comment's place in the diff, when it has one.
        anchor?: Option<Anchor>,
        // Its replies, and theirs.
        comments?: Vec<CommentAnswer>,
    }

    struct ActivityAnswer {
        id: Num,
        action: String,
        created("createdDate"): Moment,
        user: UserAnswer,
        did("commentAction")?: String,
        comment?: CommentAnswer,
        anchor("commentAnchor")?: Option<Anchor>,
    }
}

/// Where a comment sits: its thread, the top-level comment's id, and that comment's place in the diff.
#[derive(Clone, Default)]
struct Thread {
    id: String,
    path: Option<String>,
    line: Option<Num>,
}

impl Thread {
    fn at(id: Num, anchor: Option<Anchor>) -> Self {
        let (path, line) = anchor.map_or((None, None), |at| (at.path.flatten(), at.line.flatten()));
        Self {
            id: id.to_string(),
            path: path.map(|path| match path {
                Either::A(path) => path,
                Either::B(path) => path.components.join("/"),
            }),
            line,
        }
    }
}

/// A comment as it was said, and where.
struct Said {
    id: Num,
    author: UserAnswer,
    body: String,
    at: String,
    thread: Thread,
}

/// A comment and all under it, each in the thread, but for those of a review not yet finished.
fn walk(
    comment: CommentAnswer,
    thread: &Thread,
    said: &mut Vec<Said>,
) -> Result<(), ConnectorFailed> {
    if comment.pending != Some(true) {
        said.push(Said {
            id: comment.id,
            author: comment.author,
            body: comment.text.flatten().unwrap_or_default(),
            at: comment.updated.at,
            thread: thread.clone(),
        });
    }
    for reply in comment.comments.unwrap_or_default() {
        walk(reply, thread, said)?;
    }
    Ok(())
}

impl Said {
    fn comment(self, repository: &Repository, number: Num, member: bool) -> Comment {
        let page = &repository.web_url;
        let url = format!(
            "{page}/pull-requests/{number}/overview?commentId={}",
            self.id
        );
        Comment {
            id: self.id.to_string(),
            author: self.author.person(),
            member,
            body: self.body,
            at: self.at,
            url: Some(url),
            thread_id: Some(self.thread.id),
            path: self.thread.path,
            line: self.thread.line,
        }
    }
}

impl BitbucketDataCenter {
    /// Whether someone can write to the repository, as Data Center's search of its users by permission says.
    pub(super) async fn member_of(
        &self,
        repository: &Repository,
        user: &UserAnswer,
    ) -> Result<bool, ConnectorFailed> {
        let at = format!(
            "{}/users?filter={}&permission=REPO_WRITE&permission.projectKey={}&permission.repositorySlug={}&limit=100",
            self.api,
            encode_component(&user.name),
            encode_component(key_of(repository)),
            encode_component(slug_of(repository))
        );
        let users: Listed<UserAnswer> = self.http.cached(&at).await?;
        Ok(users.values.iter().any(|found| found.id == user.id))
    }

    /// A thread's top-level comment, with all its replies, from one of them: by its parents, within a bound. None for one since
    /// deleted.
    async fn top_of(
        &self,
        repository: &Repository,
        number: Num,
        id: Num,
    ) -> Result<Option<CommentAnswer>, ConnectorFailed> {
        let pull = self.pull(repository, number);
        let mut wanted = Some(id);
        let mut top = None;
        for _ in 0..=DEPTH {
            let Some(id) = wanted else { break };
            let comment = format!("{pull}/comments/{id}");
            let comment: CommentAnswer = match self.http.get(&comment).await {
                Ok(comment) => comment,
                Err(refused) if refused.reason == Reason::NotFound => return Ok(None),
                Err(refused) => return Err(refused),
            };
            wanted = comment.parent.iter().flatten().next().map(|up| up.id);
            top = Some(comment);
        }
        Ok(top)
    }

    /// Everything said, from the activities: each top-level comment's holds it as it is now, with every reply: one thread, at
    /// its place in the diff.
    async fn said_in(
        &self,
        repository: &Repository,
        number: Num,
        activities: &mut [ActivityAnswer],
        cursor: Option<&str>,
    ) -> Result<Vec<Said>, ConnectorFailed> {
        let mut said = Vec::new();
        let mut replies = Vec::new();
        for activity in activities
            .iter_mut()
            .filter(|one| one.action == "COMMENTED")
        {
            let comment = activity.comment.take();
            match (activity.did.as_deref(), comment) {
                (Some("ADDED"), Some(comment)) => {
                    let thread = Thread::at(comment.id, activity.anchor.take().flatten());
                    walk(comment, &thread, &mut said)?;
                }
                (Some("REPLIED"), Some(comment)) => {
                    replies.push((comment.id, activity.created.at.clone()));
                }
                _ => {}
            }
        }
        // A reply since the cursor in a thread begun before the activities read: its top-level comment is found from it, up.
        for (id, created) in replies {
            let known = said.iter().any(|one: &Said| one.id == id);
            if known || !since(&created, cursor) {
                continue;
            }
            if let Some(mut top) = self.top_of(repository, number, id).await? {
                let thread = Thread::at(top.id, top.anchor.take().flatten());
                walk(top, &thread, &mut said)?;
            }
        }
        Ok(said)
    }

    pub(super) async fn activity(
        &self,
        repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Activity, ConnectorFailed> {
        let at = format!("{}/activities", self.pull(repository, number));
        let mut activities: Vec<ActivityAnswer> = self.all(&at).await?;
        let said = self.said_in(repository, number, &mut activities, cursor);
        let mut fresh = said.await?;
        fresh.retain(|one| since(&one.at, cursor));
        let mut verdicts = Vec::new();
        for activity in activities {
            let verdict = match activity.action.as_str() {
                "APPROVED" => Verdict::Approved,
                "REVIEWED" => Verdict::ChangesRequested,
                _ => continue,
            };
            let at = activity.created.at.clone();
            if since(&at, cursor) {
                verdicts.push((verdict, activity, at));
            }
        }
        // Asked once per author: whether they can write to the repository.
        let mut members: Vec<(Num, bool)> = Vec::new();
        let spoke = fresh.iter().map(|one| &one.author);
        for user in spoke.chain(verdicts.iter().map(|(_, one, _)| &one.user)) {
            if members.iter().all(|(known, _)| *known != user.id) {
                members.push((user.id, self.member_of(repository, user).await?));
            }
        }
        let member = |user: &UserAnswer| members.contains(&(user.id, true));
        let comment = |one: Said| {
            let member = member(&one.author);
            one.comment(repository, number, member)
        };
        let mut comments: Vec<Comment> = fresh.into_iter().map(comment).collect();
        let review = |(verdict, activity, at): (Verdict, ActivityAnswer, String)| Review {
            id: activity.id.to_string(),
            author: activity.user.person(),
            member: member(&activity.user),
            verdict,
            body: String::new(),
            at,
            url: Some(format!(
                "{}/pull-requests/{number}/overview",
                repository.web_url
            )),
        };
        let mut reviews: Vec<Review> = verdicts.into_iter().map(review).collect();
        let times = comments.iter().map(|one| one.at.as_str());
        let times = times.chain(reviews.iter().map(|one| one.at.as_str()));
        let next = times.fold(cursor.unwrap_or_default(), std::cmp::max);
        let next = next.to_owned();
        comments.sort_by(|a, b| a.at.cmp(&b.at));
        reviews.sort_by(|a, b| a.at.cmp(&b.at));
        Ok(Activity {
            comments,
            reviews,
            cursor: next,
        })
    }

    pub(super) async fn reply(
        &self,
        repository: &Repository,
        number: Num,
        reply: &Reply,
    ) -> Result<Comment, ConnectorFailed> {
        let thread = reply.thread_id.as_ref();
        let body = fields([
            ("text", Some(json!(reply.body))),
            (
                "parent",
                thread.map(|thread| json!({ "id": as_number(thread) })),
            ),
        ]);
        let at = format!("{}/comments", self.pull(repository, number));
        let comment: CommentAnswer = self.http.json("POST", &at, Some(&body)).await?;
        let said = Said {
            id: comment.id,
            author: comment.author,
            body: comment.text.flatten().unwrap_or_default(),
            at: comment.updated.at,
            thread: Thread {
                id: thread.cloned().unwrap_or_else(|| comment.id.to_string()),
                ..Thread::default()
            },
        };
        // Althar's own reply: whether it counts as a member's doesn't matter, it is known by its receipt.
        Ok(said.comment(repository, number, true))
    }

    pub(super) async fn post_review(
        &self,
        repository: &Repository,
        number: Num,
        review: &NewReview,
    ) -> Result<PostedReview, ConnectorFailed> {
        let posting = Posting {
            product: PRODUCT,
            http: &self.http,
            at: &self.pull(repository, number),
            graphql: None,
        };
        post_host_review(posting, review, Box::pin(self.account())).await
    }
}

/// Whether something was at or after a cursor.
fn since(at: &str, cursor: Option<&str>) -> bool {
    cursor.is_none_or(|cursor| at >= cursor)
}
