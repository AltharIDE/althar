//! Opening an artifact from a conversation: beside it, its comments kept in the conversation's draft, or as itself, in its
//! project's Artifacts.

use gpui_kit::{App, AppContext as _, Entity, Window};

use super::model::OpenCanvas;
use super::opening::ask_to_open;
use super::view::{CanvasDraft, CanvasScreen};
use crate::navigation::place::ProjectSearch;
use crate::navigation::{At, Place};
use crate::shared::composer::comments::Comments;
use crate::views::Goes;
use crate::views::live::Live;

/// The conversation an artifact opens beside.
pub struct Conversing {
    pub live: Entity<Live>,
    pub goes: Goes,
    /// The workspace and the project it is in.
    pub workspace: String,
    pub project_id: String,
    pub comments: Comments,
    /// The key its composer's draft is kept under.
    pub draft: String,
}

impl Conversing {
    /// `open` beside the conversation: comments on it wait in the conversation's draft.
    pub fn beside(
        self,
        open: OpenCanvas,
        close: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> Entity<CanvasScreen> {
        let artifact = open.canvas_id.clone();
        let draft = CanvasDraft {
            comments: self.comments,
            key: self.draft,
        };
        let (goes, workspace, project) = (self.goes, self.workspace, self.project_id);
        cx.new(|cx| {
            CanvasScreen::new(self.live, open, Some(draft), close, cx).on_artifact(move |_, cx| {
                opens_artifact(&goes, &workspace, project.clone(), &artifact, cx)
            })
        })
    }
}

/// Opens an artifact as itself, in its project's artifacts.
pub fn opens_artifact(
    goes: &Goes,
    workspace: &str,
    project_id: String,
    artifact: &str,
    cx: &mut App,
) {
    ask_to_open(workspace, &project_id, artifact);
    let search = ProjectSearch {
        room: Some("artifacts".into()),
        section: None,
        automation: None,
    };
    let place = Place::on(workspace.to_owned(), At::Project { project_id, search });
    goes.go(place, cx);
}
