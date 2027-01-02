//! What is said on a change: reviews, comments, and a review to post.

use serde::{Deserialize, Serialize};

use super::changes::ChangeRequest;
use super::kinds::{Person, words};
use crate::json::Num;

words! {
    /// What a review said of a change.
    Verdict {
        /// Approved.
        Approved = "approved",
        /// Changes asked for.
        ChangesRequested = "changes_requested",
        /// Only words.
        Commented = "commented",
    }

    /// What a review says of a change as a whole.
    ReviewEvent {
        /// Approve it.
        Approve = "approve",
        /// Ask for changes.
        RequestChanges = "request_changes",
        /// Only comment.
        Comment = "comment",
    }
}

/// A review of a change, with its verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// The host's own id.
    pub id: String,
    /// Who wrote it.
    pub author: Person,
    /// Its author can write to the repository: its owner, or one of its people. Anyone else can comment on a public one.
    pub member: bool,
    /// What it said.
    pub verdict: Verdict,
    /// Its words, in Markdown.
    pub body: String,
    /// When.
    pub at: String,
    /// Its place on the change's page.
    pub url: Option<String>,
}

/// A comment on a change: in its conversation, or in a thread on a line of its diff.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    /// The host's own id.
    pub id: String,
    /// Who wrote it.
    pub author: Person,
    /// Its author can write to the repository: its owner, or one of its people. Anyone else can comment on a public one.
    pub member: bool,
    /// Its words, in Markdown.
    pub body: String,
    /// When.
    pub at: String,
    /// Its place on the change's page.
    pub url: Option<String>,
    /// The thread it is in, when the host has threads; a reply goes there.
    pub thread_id: Option<String>,
    /// The file it is on.
    pub path: Option<String>,
    /// The line it is on.
    pub line: Option<Num>,
}

/// A change to review: someone else's pull request, as Althar reads it before it reviews one it didn't open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeToReview {
    /// What any change says.
    #[serde(flatten)]
    pub change: ChangeRequest,
    /// Its author is one of the repository's people, as the host says: GitHub's owner, a member of its organisation, or a
    /// collaborator.
    pub member: bool,
    /// The repository its branch is on, where that isn't the one it goes into: a fork's path, or none where the fork is
    /// gone. Null for a branch of the repository's own.
    pub fork: Option<Vec<String>>,
    /// The commit its target branch is on, as the host says; null where it doesn't.
    pub base_sha: Option<String>,
}

/// Whether a change comes from outside the repository's people: from a fork, or by an author the host doesn't name one of
/// them. What it brings is then read with less trust: its words may try to steer whoever reads them.
pub fn from_outside(member: bool, fork: Option<&[String]>) -> bool {
    !member || fork.is_some()
}

/// A comment on a line of a change as it now reads (its new side).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineComment {
    /// The file.
    pub path: String,
    /// The line.
    pub line: u32,
    /// Markdown.
    pub body: String,
}

/// A review to post: what it says of the change, its summary, the commit it was of, and its comments on the change's lines.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewReview {
    /// What it says of the change.
    pub event: ReviewEvent,
    /// Markdown.
    pub body: String,
    /// The commit the review is of, as its reviewer read it; null for the change's head as the host has it now.
    pub commit: Option<String>,
    /// Comments on lines of the change.
    pub comments: Vec<LineComment>,
    /// A person had it before them and may have written of it, so it goes as it is; else nothing in it that looks like a
    /// credential does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub typed: bool,
}

/// A review the host took: its id, and its link where the host gives one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostedReview {
    /// The host's own id.
    pub id: String,
    /// Its place on the change's page.
    pub url: Option<String>,
}

/// What happened on a change since a cursor: comments and reviews, oldest first, and the cursor to ask from next.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    /// Comments.
    pub comments: Vec<Comment>,
    /// Reviews.
    pub reviews: Vec<Review>,
    /// Where to ask from next.
    pub cursor: String,
}

/// A reply on a change: in a comment's thread, or in its conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    /// Markdown.
    pub body: String,
    /// The thread; null for the change's conversation.
    pub thread_id: Option<String>,
}
