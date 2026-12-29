//! What is said on a pull request on Bitbucket Cloud: its comments, each in the thread it began or answers, its verdicts, from
//! its activity, and those Althar posts.

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use super::answers::{Listed, PerhapsPage, User, person_of, time_of};
use super::{BitbucketCloud, PAGES, PRODUCT};
use crate::code_hosts::host_reviews::{Review as Posting, post_host_review};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::{Num, as_number, fields};
use crate::model::{
    Activity, Comment, NewReview, PostedReview, Reply, Repository, Review, Verdict,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

shape! {
    struct Content { raw?: Option<String> }
    struct Parent { id: Num }

    struct Inline {
        path: String,
        to?: Option<Num>,
        from?: Option<Num>,
    }

    struct CommentAnswer {
        id: Num,
        content: Content,
        user?: Option<User>,
        updated_on: String,
        deleted?: bool,
        // A comment of a review not yet published, which only its author sees.
        pending?: bool,
        parent?: Option<Parent>,
        inline?: Option<Inline>,
        links?: PerhapsPage,
    }

    struct Said {
        date: String,
        user?: Option<User>,
    }

    struct Updated { date: String }
    struct Commented { created_on: String }

    /// An entry of a pull request's activity: an update, a comment, an approval or changes requested, newest first.
    struct ActivityAnswer {
        approval?: Said,
        changes_requested?: Said,
        update?: Updated,
        comment?: Commented,
    }
}

impl ActivityAnswer {
    /// When it was.
    fn at(&self) -> Option<&String> {
        let verdict = self.approval.as_ref().or(self.changes_requested.as_ref());
        let at = verdict.map(|said| &said.date);
        let at = at.or_else(|| self.update.as_ref().map(|update| &update.date));
        at.or_else(|| self.comment.as_ref().map(|comment| &comment.created_on))
    }
}

fn user_of(user: &Option<Option<User>>) -> Option<&User> {
    user.iter().flatten().next()
}

impl CommentAnswer {
    fn comment(&self, thread: String, member: bool) -> Result<Comment, ConnectorFailed> {
        let inline = self.inline.iter().flatten().next();
        let page = self.links.as_ref().and_then(|links| links.html.as_ref());
        Ok(Comment {
            id: self.id.to_string(),
            author: person_of(user_of(&self.user)),
            member,
            body: self.content.raw.clone().flatten().unwrap_or_default(),
            at: time_of(&self.updated_on)?,
            url: page.map(|page| page.href.clone()),
            thread_id: Some(thread),
            path: inline.map(|at| at.path.clone()),
            line: inline.and_then(|at| at.to.flatten().or(at.from.flatten())),
        })
    }
}

/// Each comment's parent, by its id: whichever each answers, the thread is the one the first of them began.
struct Threads(HashMap<u64, Option<Num>>);

impl Threads {
    fn of(comments: &[CommentAnswer]) -> Self {
        let parent = |one: &CommentAnswer| {
            let parent = one.parent.iter().flatten().next();
            (one.id.0.to_bits(), parent.map(|parent| parent.id))
        };
        Self(comments.iter().map(parent).collect())
    }

    fn root_of(&self, id: Num) -> Num {
        let parent = |at: Num| {
            let parent = self.0.get(&at.0.to_bits()).copied().flatten();
            parent.filter(|parent| self.0.contains_key(&parent.0.to_bits()))
        };
        let mut at = id;
        // No deeper than there are comments, should an answer ever loop.
        for _ in 0..self.0.len() {
            let Some(above) = parent(at) else { break };
            at = above;
        }
        at
    }
}

impl BitbucketCloud {
    /// Whether someone is one of the repository's people: a member of its workspace. Bitbucket tells only an admin who can write
    /// to a repository, so membership, which only a group or a grant gives, stands in for it. Where it can't be read, everyone
    /// counts as an outsider: what they say still arrives, marked, and listening goes on.
    pub(super) async fn member_of(
        &self,
        repository: &Repository,
        uuid: &str,
    ) -> Result<bool, ConnectorFailed> {
        let workspace = repository.path.first().map(String::as_str);
        let at = format!(
            "{}/workspaces/{}/members/{}",
            self.api,
            encode_component(workspace.unwrap_or_default()),
            encode_component(uuid)
        );
        match self.http.cached::<Value>(&at).await {
            Ok(_) => Ok(true),
            Err(refused) if refused.reason == Reason::NotFound => Ok(false),
            Err(refused) if refused.reason == Reason::Forbidden => {
                if !self.membership_unread.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        "Bitbucket wouldn't say who is in the workspace, so everyone counts as an outsider: {}",
                        refused.message
                    );
                }
                Ok(false)
            }
            Err(refused) => Err(refused),
        }
    }

    /// Verdicts since a cursor, from the activity, which is newest first: read until it is older.
    async fn verdicts(
        &self,
        repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Vec<(Verdict, Said, String)>, ConnectorFailed> {
        let mut found = Vec::new();
        let mut at = Some(format!(
            "{}/activity?pagelen=50",
            self.pull(repository, number)
        ));
        for _ in 0..PAGES {
            let Some(from) = at else { break };
            let answer: Listed<ActivityAnswer> = self.http.cached(&from).await?;
            let oldest = answer.values.last().and_then(ActivityAnswer::at);
            let older = match (cursor, oldest) {
                (Some(cursor), Some(oldest)) => time_of(oldest)?.as_str() < cursor,
                _ => false,
            };
            for entry in answer.values {
                let approved = entry.approval.map(|said| (Verdict::Approved, said));
                let asked = entry.changes_requested;
                let asked = asked.map(|said| (Verdict::ChangesRequested, said));
                found.extend(approved.into_iter().chain(asked));
            }
            at = self.on_api(answer.next).filter(|_| !older);
        }
        let mut since = Vec::new();
        for (verdict, said) in found {
            let when = time_of(&said.date)?;
            if cursor.is_none_or(|cursor| when.as_str() >= cursor) {
                since.push((verdict, said, when));
            }
        }
        Ok(since)
    }

    pub(super) async fn activity(
        &self,
        repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Activity, ConnectorFailed> {
        // Read whole, to find each reply's thread; by ETag, so a quiet pull request costs little.
        let at = format!("{}/comments?pagelen=100", self.pull(repository, number));
        let mut every: Vec<CommentAnswer> = self.all(at).await?;
        every.retain(|one| one.deleted != Some(true) && one.pending != Some(true));
        let threads = Threads::of(&every);
        let mut fresh = Vec::new();
        for comment in &every {
            let when = time_of(&comment.updated_on)?;
            if cursor.is_none_or(|cursor| when.as_str() >= cursor) {
                fresh.push(comment);
            }
        }
        let said = self.verdicts(repository, number, cursor).await?;
        // Asked once per author: whether they can write to the repository.
        let mut members: HashMap<&str, bool> = HashMap::new();
        let commented = fresh.iter().map(|comment| &comment.user);
        let spoke = commented.chain(said.iter().map(|(_, said, _)| &said.user));
        for user in spoke {
            let uuid = user_of(user).and_then(|user| user.uuid.as_deref());
            if let Some(uuid) = uuid
                && !members.contains_key(uuid)
            {
                members.insert(uuid, self.member_of(repository, uuid).await?);
            }
        }
        let member = |user: &Option<Option<User>>| {
            let uuid = user_of(user).and_then(|user| user.uuid.as_deref());
            uuid.is_some_and(|uuid| members.get(uuid) == Some(&true))
        };
        let comment = |one: &CommentAnswer| {
            let root = threads.root_of(one.id).to_string();
            one.comment(root, member(&one.user))
        };
        let comments = fresh.into_iter().map(comment);
        let mut comments = comments.collect::<Result<Vec<Comment>, _>>()?;
        let review = |(verdict, said, when): &(Verdict, Said, String)| {
            let uuid = user_of(&said.user).and_then(|user| user.uuid.as_deref());
            let who = uuid.unwrap_or("ghost");
            Review {
                id: format!("{}:{who}:{}", verdict.as_str(), said.date),
                author: person_of(user_of(&said.user)),
                member: member(&said.user),
                verdict: *verdict,
                body: String::new(),
                at: when.clone(),
                url: Some(format!("{}/pull-requests/{number}", repository.web_url)),
            }
        };
        let mut reviews: Vec<Review> = said.iter().map(review).collect();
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
            ("content", Some(json!({ "raw": reply.body }))),
            (
                "parent",
                thread.map(|thread| json!({ "id": as_number(thread) })),
            ),
        ]);
        let at = format!("{}/comments", self.pull(repository, number));
        let comment: CommentAnswer = self.http.json("POST", &at, Some(&body)).await?;
        // Althar's own reply: whether it counts as a member's doesn't matter, it is known by its receipt.
        let thread = thread.cloned().unwrap_or_else(|| comment.id.to_string());
        comment.comment(thread, true)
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
