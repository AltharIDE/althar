//! What is said on a merge request: its threads' notes, the verdicts GitLab says as notes of its own, and those Althar posts,
//! with their pictures.

use std::fmt::Write as _;

use serde_json::json;
use sha2::{Digest as _, Sha256};

use super::answers::{NoteAnswer, User, said};
use super::{DEVELOPER, GitLab, PRODUCT, failed};
use crate::code_hosts::host_reviews::{Review as Posting, post_host_review};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    Activity, Comment, NewReview, PictureUpload, PostedReview, Reply, Repository, Review, Verdict,
};
use crate::products::escapes::encode_component;
use crate::shape::shape;

/// How many pages of a merge request's threads are read: a hundred threads each.
const THREAD_PAGES: u32 = 10;

/// How much of a picture's hash its form is told apart by, in bytes.
const BOUNDARY_BYTES: usize = 12;

shape! {
    struct Discussion {
        id: String,
        individual_note: bool,
        notes: Vec<NoteAnswer>,
    }

    struct Member { access_level: Num }

    /// What GitLab says of a file it took for a project's notes: where it is, from the project's own page.
    struct UploadAnswer { url: String }
}

althar_kit::js::patterns! {
    /// The system note that is an approval, by how it starts: read loosely, as GitLab's wording has moved between versions.
    /// "unapproved" is no verdict.
    APPROVED = any_case(r"^approved\b");
    /// The one that asks for changes.
    ASKED = any_case(r"^requested changes\b");
}

/// The verdict a system note is, where it is a review's.
pub fn verdict_of(note: &NoteAnswer) -> Option<Verdict> {
    if !note.system {
        None
    } else if APPROVED.test(&note.body) {
        Some(Verdict::Approved)
    } else if ASKED.test(&note.body) {
        Some(Verdict::ChangesRequested)
    } else {
        None
    }
}

/// A file as a form sends it, the way GitLab's uploads take one: its bytes as `file`, with its name and type.
fn form_with(picture: &PictureUpload, boundary: &str) -> Vec<u8> {
    // A name in quotes can't hold a quote or a line's end.
    let name = picture.name.replace(['"', '\r', '\n'], "-");
    let kind = &picture.media_type;
    let head = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n"
    );
    let foot = format!("\r\n--{boundary}--\r\n");
    [head.as_bytes(), &picture.bytes, foot.as_bytes()].concat()
}

/// A note's place on its merge request's page.
fn place(repository: &Repository, number: Num, note: &NoteAnswer) -> String {
    format!(
        "{}/-/merge_requests/{number}#note_{}",
        repository.web_url, note.id
    )
}

fn comment(
    repository: &Repository,
    number: Num,
    note: &NoteAnswer,
    thread_id: Option<String>,
    member: bool,
) -> Comment {
    let at = note.position.iter().flatten().next();
    Comment {
        id: note.id.to_string(),
        author: note.author.person(),
        member,
        body: note.body.clone(),
        at: note.updated_at.clone(),
        url: Some(place(repository, number, note)),
        thread_id,
        path: at.and_then(|at| said(&at.new_path).or_else(|| said(&at.old_path))),
        line: at.and_then(|at| said(&at.new_line).or_else(|| said(&at.old_line))),
    }
}

impl GitLab {
    /// Whether someone can write to the project: a member, inherited or invited, with the Developer role or above.
    pub(super) async fn member_of(
        &self,
        repository: &Repository,
        user: &User,
    ) -> Result<bool, ConnectorFailed> {
        let at = format!("{}/members/all/{}", self.project(repository), user.id);
        match self.http.cached::<Member>(&at).await {
            Ok(member) => Ok(member.access_level >= DEVELOPER),
            Err(refused) if refused.reason == Reason::NotFound => Ok(false),
            Err(refused) => Err(refused),
        }
    }

    /// Every thread on a merge request, a hundred to a page, oldest first.
    async fn threads(
        &self,
        repository: &Repository,
        number: Num,
    ) -> Result<Vec<Discussion>, ConnectorFailed> {
        let at = self.request(repository, number);
        let mut all = Vec::new();
        for page in 1..=THREAD_PAGES {
            let at = format!("{at}/discussions?per_page=100&page={page}");
            let batch: Vec<Discussion> = self.http.cached(&at).await?;
            let last = batch.len() < 100;
            all.extend(batch);
            if last {
                break;
            }
        }
        Ok(all)
    }

    pub(super) async fn activity(
        &self,
        repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Activity, ConnectorFailed> {
        let threads = self.threads(repository, number).await?;
        let mut notes: Vec<(&NoteAnswer, Option<&String>)> = Vec::new();
        for thread in &threads {
            let id = (!thread.individual_note).then_some(&thread.id);
            let since = |note: &&NoteAnswer| cursor.is_none_or(|at| note.updated_at.as_str() >= at);
            notes.extend(thread.notes.iter().filter(since).map(|note| (note, id)));
        }
        // Asked once per author: whether they can write to the project.
        let mut members: Vec<(Num, bool)> = Vec::new();
        for (note, _) in &notes {
            let author = &note.author;
            let speaks = !note.system || verdict_of(note).is_some();
            if speaks && members.iter().all(|(known, _)| *known != author.id) {
                members.push((author.id, self.member_of(repository, author).await?));
            }
        }
        let member = |note: &NoteAnswer| members.contains(&(note.author.id, true));
        let mut comments = Vec::new();
        let mut reviews = Vec::new();
        for (note, thread) in notes {
            if !note.system {
                let thread = thread.cloned();
                comments.push(comment(repository, number, note, thread, member(note)));
            } else if let Some(verdict) = verdict_of(note) {
                reviews.push(Review {
                    id: note.id.to_string(),
                    author: note.author.person(),
                    member: member(note),
                    verdict,
                    body: String::new(),
                    at: note.created_at.clone(),
                    url: Some(place(repository, number, note)),
                });
            }
        }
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
        let at = self.request(repository, number);
        let at = match &reply.thread_id {
            None => format!("{at}/notes"),
            Some(thread) => format!("{at}/discussions/{}/notes", encode_component(thread)),
        };
        let body = json!({ "body": reply.body });
        let note: NoteAnswer = self.http.json("POST", &at, Some(&body)).await?;
        // Althar's own reply: whether it counts as a member's doesn't matter, it is known by its receipt.
        let thread = reply.thread_id.clone();
        Ok(comment(repository, number, &note, thread, true))
    }

    pub(super) async fn edit_comment(
        &self,
        repository: &Repository,
        number: Num,
        comment_id: &str,
        body: &str,
    ) -> Result<Comment, ConnectorFailed> {
        let at = self.request(repository, number);
        let at = format!("{at}/notes/{}", encode_component(comment_id));
        let body = json!({ "body": body });
        let note: NoteAnswer = self.http.json("PUT", &at, Some(&body)).await?;
        Ok(comment(repository, number, &note, None, true))
    }

    pub(super) async fn upload_picture(
        &self,
        repository: &Repository,
        picture: &PictureUpload,
    ) -> Result<String, ConnectorFailed> {
        let hash = Sha256::digest(&picture.bytes);
        let mut boundary = "althar-".to_owned();
        for byte in hash.iter().take(BOUNDARY_BYTES) {
            // Writing to a text can't fail.
            let _ = write!(boundary, "{byte:02x}");
        }
        let at = format!("{}/uploads", self.project(repository));
        let form = form_with(picture, &boundary);
        let kind = format!("multipart/form-data; boundary={boundary}");
        let UploadAnswer { url } = self.http.upload(&at, &form, &kind).await?;
        // From the project's own page, which serves it to those who can see the project: never an address elsewhere.
        if !url.starts_with("/uploads/") {
            let message = format!("GitLab gave the picture an address elsewhere: {url}");
            return Err(failed(Reason::InvalidResponse, message));
        }
        Ok(format!("{}/{}{url}", self.web, repository.path.join("/")))
    }

    pub(super) async fn post_review(
        &self,
        repository: &Repository,
        number: Num,
        review: &NewReview,
    ) -> Result<PostedReview, ConnectorFailed> {
        let changes = json!({
            "path": repository.path.join("/"),
            "iid": number.to_string(),
        });
        let posting = Posting {
            product: PRODUCT,
            http: &self.http,
            at: &self.request(repository, number),
            graphql: Some((&self.graphql, changes)),
        };
        post_host_review(posting, review, Box::pin(self.account())).await
    }
}
