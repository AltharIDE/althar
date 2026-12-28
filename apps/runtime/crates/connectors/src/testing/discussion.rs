//! What is said on the fake's changes: comments, reviews, pictures, and a change read for a review.

use super::FakeService;
use super::state::{PostedOn, Uploaded, number_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    Activity, ChangeState, ChangeToReview, Comment, NewReview, PictureUpload, PostedReview, Reply,
    Repository, no_pictures, no_reviews,
};
use crate::products::escapes::encode_component;

impl FakeService {
    pub(super) async fn activity(
        &self,
        _repository: &Repository,
        number: Num,
        cursor: Option<&str>,
    ) -> Result<Activity, ConnectorFailed> {
        self.called("activity").await?;
        let mut state = self.lock();
        let about = state.about(number_of(number));
        let after = |at: &str| cursor.is_none_or(|cursor| at >= cursor);
        let mut comments = about.comments.clone();
        comments.retain(|comment| after(&comment.at));
        let mut reviews = about.reviews.clone();
        reviews.retain(|review| after(&review.at));
        let said = comments.iter().map(|comment| comment.at.as_str());
        let reviewed = reviews.iter().map(|review| review.at.as_str());
        let latest = said.chain(reviewed).max().unwrap_or_default();
        let cursor = latest.max(cursor.unwrap_or_default()).to_owned();
        Ok(Activity {
            comments,
            reviews,
            cursor,
        })
    }

    pub(super) async fn reply(
        &self,
        _repository: &Repository,
        number: Num,
        reply: &Reply,
    ) -> Result<Comment, ConnectorFailed> {
        self.called("reply").await?;
        let mut state = self.lock();
        let comment = Comment {
            id: state.next_id(),
            author: self.me(),
            member: true,
            body: reply.body.clone(),
            at: state.now(),
            url: None,
            thread_id: reply.thread_id.clone(),
            path: None,
            line: None,
        };
        let about = state.about(number_of(number));
        about.comments.push(comment.clone());
        Ok(comment)
    }

    pub(super) async fn upload_picture(
        &self,
        repository: &Repository,
        picture: &PictureUpload,
    ) -> Result<String, ConnectorFailed> {
        self.called("uploadPicture").await?;
        if !self.host.pictures {
            return Err(no_pictures(self.product));
        }
        let mut state = self.lock();
        let url = format!(
            "https://fake.example/{}/assets/{}/{}",
            repository.path.join("/"),
            state.next_id(),
            encode_component(&picture.name)
        );
        state.uploaded.push(Uploaded {
            name: picture.name.clone(),
            media_type: picture.media_type.clone(),
            bytes: picture.bytes.len(),
            url: url.clone(),
        });
        Ok(url)
    }

    pub(super) async fn edit_comment(
        &self,
        number: Num,
        comment_id: &str,
        body: &str,
    ) -> Result<Comment, ConnectorFailed> {
        self.called("editComment").await?;
        let mut state = self.lock();
        let comments = &mut state.about(number_of(number)).comments;
        let is = |comment: &&Comment| comment.id == comment_id && comment.thread_id.is_none();
        let Some(found) = comments.iter().find(is) else {
            return Err(self.missing(format!("comment {comment_id}")));
        };
        // As a host: only its author edits it.
        if found.author.id != self.account.id {
            let failed = self.failed(Reason::Forbidden, "Only its author edits a comment");
            return Err(failed.with_status(403));
        }
        let mut edited = found.clone();
        edited.body = body.to_owned();
        edited.at = state.now();
        let comments = &mut state.about(number_of(number)).comments;
        for comment in comments
            .iter_mut()
            .filter(|comment| comment.id == comment_id)
        {
            comment.clone_from(&edited);
        }
        Ok(edited)
    }

    pub(super) async fn change_to_review(
        &self,
        _repository: &Repository,
        number: Num,
    ) -> Result<ChangeToReview, ConnectorFailed> {
        self.called("changeToReview").await?;
        if !self.host.reviews {
            return Err(no_reviews(self.product, self.change_words()));
        }
        let mut state = self.lock();
        let change = self.here(&state, number_of(number))?;
        let about = state.about(number_of(number));
        Ok(ChangeToReview {
            change,
            member: !about.outsider,
            fork: about.fork.clone(),
            base_sha: about.base.clone(),
        })
    }

    pub(super) async fn post_review(
        &self,
        _repository: &Repository,
        number: Num,
        review: &NewReview,
    ) -> Result<PostedReview, ConnectorFailed> {
        self.called("postReview").await?;
        if !self.host.reviews {
            return Err(no_reviews(self.product, self.change_words()));
        }
        let mut state = self.lock();
        let change = self.here(&state, number_of(number))?;
        // As GitHub: a change merged or closed takes no review.
        if change.state != ChangeState::Open {
            return Err(self.refused_as(422, "Pull request is closed"));
        }
        let id = state.next_id();
        state.posted.push(PostedOn {
            number: number_of(number),
            id: id.clone(),
            review: review.clone(),
        });
        Ok(PostedReview {
            url: Some(format!("{}#pullrequestreview-{id}", change.url)),
            id,
        })
    }
}
