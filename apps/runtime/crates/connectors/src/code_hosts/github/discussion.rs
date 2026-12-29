//! What is said on a pull request: its comments and reviews, and those Althar posts, with their pictures.

use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use url::Url;
use url::form_urlencoded::Serializer;

use super::answers::{CommentAnswer, ReviewAnswer, User, member_of, person_of};
use super::{GitHub, Heard, PRODUCT, failed, lock};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Page, host_of, paged};
use crate::json::{Num, fields};
use crate::model::{
    Activity, Comment, NewReview, PictureUpload, PostedReview, Reply, Repository, Review,
    ReviewEvent, Verdict, no_pictures,
};
use crate::products::escapes::encode_component;
use crate::shape::{Shape, shape};

/// How long whether an author can write to a repository is kept.
const PERMISSION_KEPT_MS: i64 = 300_000;

shape! {
    struct PostedAnswer {
        id: Num,
        html_url?: Option<String>,
    }

    struct Permission { permission: String }

    /// What GitHub says of a picture it took for a repository's conversations: where it is served from.
    struct AssetAnswer { url: String }
}

impl CommentAnswer {
    /// It as Althar has a comment: on a line of the diff where `review` says so.
    fn comment(&self, review: bool) -> Comment {
        Comment {
            id: self.id.to_string(),
            author: person_of(self.user.as_ref()),
            member: member_of(self.author_association.as_deref()),
            body: self.body.clone().flatten().unwrap_or_default(),
            at: self.updated_at.clone(),
            url: self.html_url.clone().flatten(),
            // A reply to a line's comment goes to the thread's first comment.
            thread_id: review.then(|| self.in_reply_to_id.unwrap_or(self.id).to_string()),
            path: self.path.clone(),
            line: self.line.flatten().or(self.original_line.flatten()),
        }
    }
}

fn verdict_of(state: &str) -> Option<Verdict> {
    match state {
        "APPROVED" => Some(Verdict::Approved),
        "CHANGES_REQUESTED" => Some(Verdict::ChangesRequested),
        "COMMENTED" => Some(Verdict::Commented),
        _ => None,
    }
}

impl GitHub {
    /// Whether an author can write to a repository: as GitHub says beside their words, or else as it says of them there,
    /// kept a while.
    async fn writes(
        &self,
        repository: &Repository,
        user: Option<&User>,
        association: Option<&str>,
    ) -> bool {
        if member_of(association) {
            return true;
        }
        let Some(user) = user.filter(|user| !user.is_bot()) else {
            return false;
        };
        let here = self.repo(&repository.path);
        let key = format!("{here}/{}", user.login).to_lowercase();
        let now = self.http.now();
        let known = lock(&self.permissions).get(&key).copied();
        if let Some(member) = known.and_then(|known| known.within(now, PERMISSION_KEPT_MS)) {
            return member;
        }
        let login = encode_component(&user.login);
        let at = format!("{here}/collaborators/{login}/permission");
        let said = match self.http.get::<Permission>(&at).await {
            Ok(answer) => matches!(answer.permission.as_str(), "admin" | "maintain" | "write"),
            Err(refused) => {
                if refused.status != Some(404)
                    && !self.warned_permissions.swap(true, Ordering::Relaxed)
                {
                    tracing::warn!(
                        "GitHub repository permission lookup failed; falling back to author association"
                    );
                }
                false
            }
        };
        let mut permissions = lock(&self.permissions);
        // Discard expired entries as new authors arrive, keeping the cache bounded by recent activity.
        permissions.retain(|_, known| now - known.at < PERMISSION_KEPT_MS);
        permissions.insert(key, Heard { at: now, said });
        said
    }

    /// Every page of one of a pull request's lists, from its first page's address, by ETag as it is asked again: a quiet pull
    /// request answers 304, which GitHub doesn't count against the rate limit. A short page is the last.
    async fn every_hundred<T: Shape>(&self, first: &str) -> Result<Vec<T>, ConnectorFailed> {
        paged(1, |page: u32| async move {
            let at = match page {
                1 => first.to_owned(),
                page => format!("{first}&page={page}"),
            };
            let items: Vec<T> = self.http.cached(&at).await?;
            let next = (items.len() >= 100).then_some(page + 1);
            Ok(Page { items, next })
        })
        .await
    }

    pub(super) async fn activity(
        &self,
        repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Activity, ConnectorFailed> {
        let at = self.pull(repository, number);
        let since = cursor.map(|cursor| format!("&since={}", encode_component(cursor)));
        let since = since.unwrap_or_default();
        let here = self.repo(&repository.path);
        let conversation = format!("{here}/issues/{number}/comments?per_page=100{since}");
        let conversation: Vec<CommentAnswer> = self.every_hundred(&conversation).await?;
        let lines: Vec<CommentAnswer> = self
            .every_hundred(&format!("{at}/comments?per_page=100{since}"))
            .await?;
        let reviews: Vec<ReviewAnswer> = self
            .every_hundred(&format!("{at}/reviews?per_page=100"))
            .await?;
        let mut comments = Vec::new();
        for (rows, inline) in [(conversation, false), (lines, true)] {
            for row in &rows {
                let association = row.author_association.as_deref();
                let member = self.writes(repository, row.user.as_ref(), association);
                comments.push(Comment {
                    member: member.await,
                    ..row.comment(inline)
                });
            }
        }
        let mut reviewed = Vec::new();
        for review in reviews {
            let submitted = review.submitted_at.flatten();
            let submitted =
                submitted.filter(|at| cursor.is_none_or(|cursor| at.as_str() >= cursor));
            let (Some(verdict), Some(at)) = (verdict_of(&review.state), submitted) else {
                continue;
            };
            let body = review.body.flatten().unwrap_or_default();
            // A "commented" review is its line comments, which come as comments; its own body only when it has one.
            if verdict == Verdict::Commented && body.is_empty() {
                continue;
            }
            let association = review.author_association.as_deref();
            let member = self.writes(repository, review.user.as_ref(), association);
            reviewed.push(Review {
                id: review.id.to_string(),
                author: person_of(review.user.as_ref()),
                member: member.await,
                verdict,
                body,
                at,
                url: review.html_url.flatten(),
            });
        }
        let times = comments.iter().map(|one| one.at.as_str());
        let times = times.chain(reviewed.iter().map(|one| one.at.as_str()));
        let next = times
            .fold(cursor.unwrap_or_default(), std::cmp::max)
            .to_owned();
        comments.sort_by(|a, b| a.at.cmp(&b.at));
        reviewed.sort_by(|a, b| a.at.cmp(&b.at));
        Ok(Activity {
            comments,
            reviews: reviewed,
            cursor: next,
        })
    }

    pub(super) async fn reply(
        &self,
        repository: &Repository,
        number: Num,
        reply: &Reply,
    ) -> Result<Comment, ConnectorFailed> {
        let here = self.repo(&repository.path);
        let at = match &reply.thread_id {
            None => format!("{here}/issues/{number}/comments"),
            Some(thread) => format!("{here}/pulls/{number}/comments/{thread}/replies"),
        };
        let body = json!({ "body": reply.body });
        let posted: CommentAnswer = self.http.json("POST", &at, Some(&body)).await?;
        Ok(posted.comment(reply.thread_id.is_some()))
    }

    pub(super) async fn edit_comment(
        &self,
        repository: &Repository,
        comment_id: &str,
        body: &str,
    ) -> Result<Comment, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/issues/comments/{}", encode_component(comment_id));
        let body = json!({ "body": body });
        let edited: CommentAnswer = self.http.json("PATCH", &at, Some(&body)).await?;
        Ok(edited.comment(false))
    }

    pub(super) async fn post_review(
        &self,
        repository: &Repository,
        number: Num,
        review: &NewReview,
    ) -> Result<PostedReview, ConnectorFailed> {
        let event = match review.event {
            ReviewEvent::Approve => "APPROVE",
            ReviewEvent::RequestChanges => "REQUEST_CHANGES",
            ReviewEvent::Comment => "COMMENT",
        };
        // On the change as it now reads: the right side of its diff.
        let comments = review.comments.iter().map(|comment| {
            json!({
                "path": comment.path,
                "line": comment.line,
                "side": "RIGHT",
                "body": comment.body,
            })
        });
        let body = fields([
            ("commit_id", review.commit.as_ref().map(|sha| json!(sha))),
            ("body", Some(json!(review.body))),
            ("event", Some(json!(event))),
            ("comments", Some(comments.collect::<Value>())),
        ]);
        let at = format!("{}/reviews", self.pull(repository, number));
        let posted: PostedAnswer = self.http.json("POST", &at, Some(&body)).await?;
        Ok(PostedReview {
            id: posted.id.to_string(),
            url: posted.html_url.flatten(),
        })
    }

    pub(super) async fn upload_picture(
        &self,
        repository: &Repository,
        picture: &PictureUpload,
    ) -> Result<String, ConnectorFailed> {
        let uploads = self.uploads.as_ref().ok_or_else(|| no_pictures(PRODUCT))?;
        // By the repository's own number, so it is served to those who can see the repository: its id, as GitHub gave it.
        let query = Serializer::new(String::new())
            .append_pair("name", &picture.name)
            .append_pair("content_type", &picture.media_type)
            .append_pair("repository_id", &repository.id)
            .finish();
        let at = format!("{uploads}?{query}");
        let bytes = &picture.bytes;
        let sent = self.http.upload(&at, bytes, "application/octet-stream");
        let asset: AssetAnswer = sent.await.map_err(|refused| match refused.reason {
            // GitHub answers a token that can't write to the repository as if it weren't there.
            Reason::NotFound => ConnectorFailed {
                status: refused.status,
                ..failed(
                    Reason::Forbidden,
                    "Uploading a picture needs write access to the repository",
                )
            },
            _ => refused,
        })?;
        // It is shown by its address in a comment anyone with the repository reads: never one off GitHub's own.
        let own = Url::parse(&asset.url).is_ok_and(|at| {
            let host = host_of(&at);
            at.scheme() == "https"
                && (Some(&host) == self.host.as_ref() || host.ends_with(".githubusercontent.com"))
        });
        if own {
            return Ok(asset.url);
        }
        let message = format!(
            "GitHub gave the picture an address off GitHub: {}",
            asset.url
        );
        Err(failed(Reason::InvalidResponse, message))
    }
}
