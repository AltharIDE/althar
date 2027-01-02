//! Whether each canvas comment waiting in a draft is still on a version its canvas has (`draftVersions.ts`, ADR-104):
//! one whose version is gone, or whose canvas is, is marked as on an earlier version, which its chip says and which
//! keeps it out of what the message sends the runtime to keep. Read beside the draft, never holding up its first draw.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use althar_client::{Workspace, refusal_of};

use althar_client::reads::Watch;
use althar_contract::CanvasDetail;

use super::model::{canvas, number_of};
use crate::model::Scope;
use crate::shared::composer::comments::{CommentOn, Comments, Hearing};

/// The canvases a draft's comments are on, read for their versions.
pub struct DraftVersions {
    workspace: Rc<Workspace>,
    comments: Comments,
    key: String,
    canvases: BTreeMap<String, Watch<CanvasDetail>>,
    scope: Scope,
    _hearing: Hearing,
}

impl DraftVersions {
    /// Those of the draft at `key`; `scope` is told as its comments or a canvas of theirs move, to check again.
    pub fn new(
        workspace: Rc<Workspace>,
        comments: &Comments,
        key: &str,
        scope: &Scope,
    ) -> DraftVersions {
        let told = scope.clone();
        DraftVersions {
            workspace,
            _hearing: comments.subscribe(key, move || told.changed()),
            comments: comments.clone(),
            key: key.to_owned(),
            canvases: BTreeMap::new(),
            scope: scope.clone(),
        }
    }

    /// Marks each canvas comment as its canvas now reads; one not read yet is left as it is.
    pub fn check(&mut self) {
        let comments = self.comments.comments_of(&self.key);
        let spots = || {
            comments.iter().filter_map(|one| match &one.on {
                CommentOn::Canvas(spot) => Some((&one.id, spot)),
                _ => None,
            })
        };
        let wanted: BTreeSet<&str> = spots().map(|(_, spot)| spot.canvas_id.as_str()).collect();
        self.canvases.retain(|id, _| wanted.contains(id.as_str()));
        for id in wanted {
            if !self.canvases.contains_key(id) {
                let told = self.scope.clone();
                let watch =
                    (self.workspace.reads()).watch(&canvas(id), true, move || told.changed());
                self.canvases.insert(id.to_owned(), watch);
            }
        }
        let mut earlier = BTreeMap::new();
        for (id, spot) in spots() {
            let Some(read) = self.canvases.get(&spot.canvas_id) else {
                continue;
            };
            let gone = read.failed().is_some_and(|failed| {
                refusal_of(failed.error()).is_some_and(|refusal| refusal.is("NotFound", &[]))
            });
            if gone {
                earlier.insert(id.clone(), true);
            } else if let Some(detail) = read.data() {
                let has = (detail.versions.iter())
                    .any(|version| f64::from(number_of(version)) == spot.version);
                earlier.insert(id.clone(), !has);
            }
        }
        if !earlier.is_empty() {
            self.comments.mark_earlier(&self.key, &earlier);
        }
    }
}
