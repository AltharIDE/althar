//! A review's notes on GitLab, which publishes every draft an account has on a merge request in one call: staged as drafts no
//! one else sees, published together, and taken back where that comes to nothing, or is let go of halfway.

use std::collections::BTreeSet;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use althar_kit::background::{Background, Scope};
use serde_json::Value;
use tokio::runtime::Handle;

use super::{Progress, Review};
use crate::errors::{ConnectorFailed, Reason};
use crate::http::{Http, together};
use crate::json::Num;
use crate::model::{Asked, Product};
use crate::shape::shape;

/// How many drafts are taken back at once.
const AT_ONCE: usize = 4;

shape! {
    struct DraftNote { id: Num }
}

/// The merge requests a review is being staged on: one at a time, as publishing takes every draft there is.
static STAGING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Where the drafts of a review let go of are taken back: past whoever let go of it.
static TAKING_BACK: LazyLock<Scope> = LazyLock::new(Scope::new);

/// A merge request held for one review, until this is let go of.
struct Held(String);

impl Held {
    fn hold(at: &str) -> Option<Self> {
        let mut staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
        staging.insert(at.to_owned()).then(|| Self(at.to_owned()))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut staging = STAGING.lock().unwrap_or_else(PoisonError::into_inner);
        staging.remove(&self.0);
    }
}

/// The drafts a review has staged, taken back if it is let go of before they are published.
struct Staged {
    http: Arc<Http>,
    /// Where a merge request's drafts are.
    drafts: String,
    ids: Vec<Num>,
    held: Option<Held>,
    /// Whether they are being published, or done with: nothing is taken back then.
    settled: bool,
}

/// Takes drafts back; whether every one of them is gone.
async fn take_back(http: &Http, drafts: &str, ids: &[Num]) -> bool {
    let mut asking: Vec<Asked<'_, bool, ()>> = Vec::new();
    for id in ids {
        asking.push(Box::pin(async move {
            let at = format!("{drafts}/{id}");
            Ok(http.json::<Value>("DELETE", &at, None).await.is_ok())
        }));
    }
    let gone = together(AT_ONCE, asking).await.unwrap_or_default();
    gone.into_iter().all(|gone| gone)
}

impl Drop for Staged {
    fn drop(&mut self) {
        // Where nothing runs any more, the drafts stay, seen by their account alone.
        if self.settled || self.ids.is_empty() || Handle::try_current().is_err() {
            return;
        }
        let (http, held) = (Arc::clone(&self.http), self.held.take());
        let (drafts, ids) = (
            std::mem::take(&mut self.drafts),
            std::mem::take(&mut self.ids),
        );
        let work = async move {
            take_back(&http, &drafts, &ids).await;
            drop(held);
        };
        drop(Background::process().fork("gitlab-drafts", &TAKING_BACK, work));
    }
}

fn rejected(message: &str) -> ConnectorFailed {
    ConnectorFailed::new(Product::GitLab, Reason::Rejected, message)
}

fn uncertain(message: &str) -> ConnectorFailed {
    ConnectorFailed::new(Product::GitLab, Reason::InvalidResponse, message)
}

impl Staged {
    async fn listed(&self) -> Result<Vec<Num>, ConnectorFailed> {
        let drafts: Vec<DraftNote> = self.http.get(&self.drafts).await?;
        Ok(drafts.into_iter().map(|draft| draft.id).collect())
    }

    async fn publish(
        &mut self,
        notes: &[Value],
        still: impl Future<Output = Result<(), ConnectorFailed>>,
        progress: &mut Progress,
    ) -> Result<(), ConnectorFailed> {
        if !self.listed().await?.is_empty() {
            let why = "You have unpublished notes on this merge request. Publish or discard them in GitLab, then try again.";
            return Err(rejected(why));
        }
        for note in notes {
            let asked = self.http.json("POST", &self.drafts, Some(note));
            let draft: DraftNote = progress.written(asked).await?;
            if !self.ids.contains(&draft.id) {
                self.ids.push(draft.id);
            }
        }
        still.await?;
        let mut pending: Vec<Num> = Vec::new();
        for id in self.listed().await? {
            if !pending.contains(&id) {
                pending.push(id);
            }
        }
        if self.ids.iter().any(|id| !pending.contains(id)) {
            let why = "Some draft notes disappeared in GitLab while the review was being prepared. They may already be public.";
            return Err(uncertain(why));
        }
        if pending.len() > self.ids.len() {
            let why = "Your unpublished notes changed in GitLab while the review was being prepared. Check them and try again.";
            return Err(rejected(why));
        }
        self.settled = true;
        let at = format!("{}/bulk_publish", self.drafts);
        let asked = self.http.json::<Value>("POST", &at, None);
        progress.written(asked).await?;
        Ok(())
    }
}

/// Stages a review's notes, checks that the change still stands, and publishes them all at once.
pub(super) async fn publish(
    review: &Review<'_>,
    notes: &[Value],
    still: impl Future<Output = Result<(), ConnectorFailed>>,
    progress: &mut Progress,
) -> Result<(), ConnectorFailed> {
    let held = Held::hold(review.at);
    let held =
        held.ok_or_else(|| rejected("Another review of this merge request is being posted."))?;
    let mut staged = Staged {
        http: Arc::clone(review.http),
        drafts: format!("{}/draft_notes", review.at),
        ids: Vec::new(),
        held: Some(held),
        settled: false,
    };
    let Err(refused) = staged.publish(notes, still, progress).await else {
        return Ok(());
    };
    // GitLab may still be publishing. Deleting drafts here could interrupt that review.
    let unsure = matches!(
        refused.reason,
        Reason::Unreachable | Reason::InvalidResponse
    );
    if staged.settled && (unsure || refused.size_limit.is_some()) {
        return Err(refused);
    }
    // Let go of while it takes them back, it begins again: one already gone is no loss.
    staged.settled = false;
    let gone = take_back(&staged.http, &staged.drafts, &staged.ids).await;
    staged.settled = true;
    if gone {
        return Err(refused);
    }
    let why = "Althar could not remove all of its draft notes. Check the merge request in GitLab before trying again.";
    Err(uncertain(why))
}
