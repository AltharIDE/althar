//! Posting a review on the hosts that have no call for the whole of one: its comments, its summary and its verdict, each asked
//! for in turn, on the change as its reviewer read it. All its writes are one receipt of the runtime's: a review posted in
//! part must never be posted again, and says so.

mod diffs;
mod drafts;

use std::sync::Arc;

use serde_json::{Value, json};

use crate::errors::{ConnectorFailed, Reason};
use crate::http::Http;
use crate::json::Num;
use crate::model::{Account, Asked, NewReview, PostedReview, Product, ReviewEvent};
use crate::products::escapes::encode_component;
use crate::shape::{Either, shape};
use althar_kit::js::trim;

/// GitLab's only way to ask for changes.
const REQUEST_CHANGES: &str = "mutation($path: ID!, $iid: String!) { mergeRequestRequestChanges(input: { projectPath: $path, iid: $iid }) { errors } }";

shape! {
    /// A comment a host took, by its id.
    struct Posted { id: Either<String, Num> }

    struct GitLabAuthor { id: Num }
    struct DiffRefs { base_sha: String, start_sha: String, head_sha: String }
    struct GitLabChange {
        sha: String,
        author: GitLabAuthor,
        diff_refs: DiffRefs,
    }

    struct Hash { hash: String }
    struct Commit { commit: Hash }
    struct CloudAuthor { uuid: String }
    struct CloudChange {
        source: Commit,
        destination: Commit,
        author: CloudAuthor,
    }

    struct Reference { latest("latestCommit"): String }
    struct DataCenterAuthor { user: GitLabAuthor }
    struct DataCenterChange {
        from("fromRef"): Reference,
        to("toRef"): Reference,
        author: DataCenterAuthor,
    }

    struct Errors { errors: Vec<String> }
    struct ChangesRequested { done("mergeRequestRequestChanges"): Errors }
}

althar_kit::js::patterns! {
    /// A whole commit's id.
    WHOLE = any_case(r"^[a-f0-9]{40}$");
    /// Any part of one.
    PART = any_case(r"^[a-f0-9]+$");
}

/// Where a review is posted.
pub struct Review<'a> {
    /// The host.
    pub product: Product,
    /// The way there.
    pub http: &'a Arc<Http>,
    /// The change, in its API.
    pub at: &'a str,
    /// GitLab's GraphQL, and the merge request as it names one there: its only way to ask for changes.
    pub graphql: Option<(&'a str, Value)>,
}

/// A change as its host has it now: its head, what its diff is against, and its author.
#[derive(PartialEq, Eq)]
struct Snapshot {
    head: String,
    /// The head GitLab worked its diff out for.
    diff_head: Option<String>,
    base: String,
    start: String,
    author: String,
}

/// How far the posting of a review has come.
#[derive(Default)]
struct Progress {
    /// What others can see of it by now.
    posted: usize,
    /// Whether a write is on its way, or ended with no answer that could be used: what it asked for may be done all the same.
    writing: bool,
}

impl Progress {
    /// Waits for the answer to a write.
    async fn written<T>(
        &mut self,
        asked: impl Future<Output = Result<T, ConnectorFailed>>,
    ) -> Result<T, ConnectorFailed> {
        self.writing = true;
        let answer = asked.await?;
        self.writing = false;
        Ok(answer)
    }
}

/// A comment as it will be posted, once all of the review is known to be good.
struct Planned {
    /// Its body.
    body: Value,
}

/// Bitbucket Cloud can abbreviate a hash in a pull request's answer; only a full reviewed commit may match that prefix.
pub fn review_commit_matches(reviewed: &str, current: Option<&str>) -> bool {
    let Some(current) = current else {
        return false;
    };
    current == reviewed
        || ((12..40).contains(&current.len())
            && WHOLE.test(reviewed)
            && PART.test(current)
            && reviewed
                .to_ascii_lowercase()
                .starts_with(&current.to_ascii_lowercase()))
}

impl Review<'_> {
    fn rejected(&self, message: impl Into<String>) -> ConnectorFailed {
        ConnectorFailed::new(self.product, Reason::Rejected, message)
    }

    async fn snapshot(&self) -> Result<Snapshot, ConnectorFailed> {
        Ok(match self.product {
            Product::GitLab => {
                let one: GitLabChange = self.http.get(self.at).await?;
                Snapshot {
                    head: one.sha,
                    diff_head: Some(one.diff_refs.head_sha),
                    base: one.diff_refs.base_sha,
                    start: one.diff_refs.start_sha,
                    author: one.author.id.to_string(),
                }
            }
            Product::BitbucketCloud => {
                let one: CloudChange = self.http.get(self.at).await?;
                Snapshot {
                    head: one.source.commit.hash,
                    diff_head: None,
                    base: one.destination.commit.hash.clone(),
                    start: one.destination.commit.hash,
                    author: one.author.uuid,
                }
            }
            _ => {
                let one: DataCenterChange = self.http.get(self.at).await?;
                Snapshot {
                    head: one.from.latest,
                    diff_head: None,
                    base: one.to.latest.clone(),
                    start: one.to.latest,
                    author: one.author.user.id.to_string(),
                }
            }
        })
    }

    /// What a review can't be, whatever the host: said before anything is asked for or posted.
    fn refused(&self, review: &NewReview, now: &Snapshot, me: &Account) -> Option<ConnectorFailed> {
        let says_nothing = trim(&review.body).is_empty() && review.comments.is_empty();
        if review.event == ReviewEvent::Comment && says_nothing {
            let why = "A comment review needs a summary or inline comments.";
            return Some(self.rejected(why));
        }
        let commit = review.commit.as_ref();
        if commit.is_some_and(|commit| !review_commit_matches(commit, Some(&now.head))) {
            let why = "The head moved. Review the current commit before posting.";
            return Some(self.rejected(why));
        }
        if review.event == ReviewEvent::Approve && now.author == me.id {
            return Some(self.rejected("An account cannot approve its own change."));
        }
        let strays = |path: &str| {
            path.is_empty()
                || path.starts_with('/')
                || path.contains('\\')
                || path.split('/').any(|part| part == "." || part == "..")
        };
        if review.comments.iter().any(|one| strays(&one.path)) {
            let why = "Review paths must be relative repository files without traversal.";
            return Some(self.rejected(why));
        }
        if review.comments.iter().any(|one| one.line == 0) {
            return Some(self.rejected("Review lines must be positive integers."));
        }
        None
    }

    /// Each comment and the summary as the host takes them, its lines found in the change's own diff.
    async fn planned(
        &self,
        review: &NewReview,
        now: &Snapshot,
    ) -> Result<Vec<Planned>, ConnectorFailed> {
        let mut planned = match self.product {
            Product::GitLab => self.on_merge_request(review, now).await?,
            Product::BitbucketCloud => {
                let comments = review.comments.iter().map(|comment| Planned {
                    body: json!({
                        "content": { "raw": comment.body },
                        "inline": { "path": comment.path, "to": comment.line },
                    }),
                });
                comments.collect()
            }
            _ => self.on_segments(review, now).await?,
        };
        if !review.body.is_empty() {
            let body = match self.product {
                Product::GitLab => json!({ "note": review.body }),
                Product::BitbucketCloud => json!({ "content": { "raw": review.body } }),
                _ => json!({ "text": review.body }),
            };
            planned.push(Planned { body });
        }
        Ok(planned)
    }

    /// Whether the change still stands as it was read, asked right before anything of the review is shown to anyone.
    async fn still(&self, now: &Snapshot, inline: bool) -> Result<(), ConnectorFailed> {
        let fresh = self.snapshot().await?;
        if fresh.head != now.head {
            let why = "The head moved while preparing the review. Read the current change before posting.";
            return Err(self.rejected(why));
        }
        let same_diff = (&fresh.diff_head, &fresh.base, &fresh.start)
            == (&now.diff_head, &now.base, &now.start);
        if self.product == Product::GitLab && inline && !same_diff {
            let why = "The diff changed while preparing the review. Read the current change before posting.";
            return Err(self.rejected(why));
        }
        Ok(())
    }

    /// The verdict, held to the commit the review is of where the host takes one.
    async fn verdict(
        &self,
        approves: bool,
        now: &Snapshot,
        me: &Account,
        progress: &mut Progress,
    ) -> Result<(), ConnectorFailed> {
        let base = self.at;
        match self.product {
            Product::GitLab if !approves => {
                let Some((url, change)) = &self.graphql else {
                    let why = "GitLab needs its GraphQL review operation to request changes.";
                    return Err(self.rejected(why));
                };
                let asked = self.http.graphql(url, REQUEST_CHANGES, change.clone());
                let ChangesRequested { done } = progress.written(asked).await?;
                if !done.errors.is_empty() {
                    return Err(self.rejected(done.errors.join("; ")));
                }
            }
            Product::GitLab | Product::BitbucketCloud => {
                let (at, body) = if self.product == Product::GitLab {
                    (format!("{base}/approve"), json!({ "sha": now.head }))
                } else if approves {
                    (format!("{base}/approve"), json!({}))
                } else {
                    (format!("{base}/request-changes"), json!({}))
                };
                let asked = self.http.json::<Value>("POST", &at, Some(&body));
                progress.written(asked).await?;
            }
            _ => {
                let at = format!("{base}/participants/{}", encode_component(&me.login));
                let status = if approves { "APPROVED" } else { "NEEDS_WORK" };
                let body = json!({ "status": status, "lastReviewedCommit": now.head });
                let asked = self.http.json::<Value>("PUT", &at, Some(&body));
                progress.written(asked).await?;
            }
        }
        Ok(())
    }

    /// Posts it all, saying as it goes how far it has come.
    async fn post(
        &self,
        review: &NewReview,
        account: Asked<'_, Account>,
        progress: &mut Progress,
    ) -> Result<PostedReview, ConnectorFailed> {
        let now = self.snapshot().await?;
        let me = account.await?;
        if let Some(refused) = self.refused(review, &now, &me) {
            return Err(refused);
        }
        let planned = self.planned(review, &now).await?;
        let inline = !review.comments.is_empty();
        let mut id = format!("{}:{}", now.head, review.event);
        if self.product == Product::GitLab && !planned.is_empty() {
            let notes: Vec<Value> = planned.into_iter().map(|one| one.body).collect();
            drafts::publish(self, &notes, self.still(&now, inline), progress).await?;
            progress.posted += 1;
        } else {
            self.still(&now, inline).await?;
            let at = format!("{}/comments", self.at);
            for one in &planned {
                let asked = self.http.json("POST", &at, Some(&one.body));
                let taken: Posted = progress.written(asked).await?;
                id = match taken.id {
                    Either::A(id) => id,
                    Either::B(id) => id.to_string(),
                };
                progress.posted += 1;
            }
        }
        if review.event != ReviewEvent::Comment {
            if self.snapshot().await?.head != now.head {
                let why = "The head moved before the verdict. Read the current change before trying again.";
                return Err(self.rejected(why));
            }
            let approves = review.event == ReviewEvent::Approve;
            self.verdict(approves, &now, &me, progress).await?;
            progress.posted += 1;
            if self.snapshot().await?.head != now.head {
                let why = "The head moved while the verdict was being posted; its outcome needs checking.";
                return Err(self.rejected(why));
            }
        }
        Ok(PostedReview { id, url: None })
    }
}

/// Posts a review, or says why none of it was, or that only part of it was.
pub async fn post_host_review(
    at: Review<'_>,
    review: &NewReview,
    account: Asked<'_, Account>,
) -> Result<PostedReview, ConnectorFailed> {
    let mut progress = Progress::default();
    let done = at.post(review, account, &mut progress).await;
    done.map_err(|refused| {
        // An answer too large to read says something was posted only where it is a write's: a read's says nothing was.
        let unsure = progress.writing && refused.size_limit.is_some();
        if progress.posted == 0 && !unsure {
            return refused;
        }
        let message = format!(
            "Part of this review was posted; do not repeat it. Read its comments and verdict before continuing. {}",
            refused.message
        );
        ConnectorFailed::new(at.product, Reason::InvalidResponse, message)
    })
}
