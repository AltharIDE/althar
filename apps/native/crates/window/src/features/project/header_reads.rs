//! What the project's header says beside its board: what the project is made of, whether something its work goes to waits
//! on the person, and what its artifacts have that is new (the renderer's `ProjectView`, its header's reads).

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Watch, keys};
use althar_contract::{ArtifactDrawing, CanvasSummary, ProjectRepository};

use super::front::{
    Host, PartsInput, ProjectPart, RepositoryPart, Tracker, parts_of, tasks_of, trackers_of,
    trackers_with_binding,
};
use crate::features::board::lanes::Lanes;
use crate::features::connections::model::ConnectionsModel;
use crate::features::project_settings::standing::connections_need_you;
use crate::features::project_settings::tracker::ProjectTrackerModel;
use crate::model::Scope;

/// What a project's artifacts have for the person: one finished they haven't opened, or one being drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtifactsNews {
    New,
    Drawing,
}

/// A canvas's latest version is new to the person. A runtime that says nothing of what was seen leaves it out: the same,
/// here, as never seen.
fn is_new(canvas: &CanvasSummary) -> bool {
    !canvas.archived && canvas.latest.number.get() > canvas.seen.map_or(0., |seen| seen.get())
}

/// What the artifacts' view says from its tab: one new first, then one a chat is at work on.
pub fn news_of(canvases: &[CanvasSummary], drawing: &[ArtifactDrawing]) -> Option<ArtifactsNews> {
    if canvases.iter().any(is_new) {
        return Some(ArtifactsNews::New);
    }
    let working = drawing.iter().any(|one| one.working == Some(true));
    working.then_some(ArtifactsNews::Drawing)
}

pub struct HeaderReads {
    connections: Rc<ConnectionsModel>,
    bound: Rc<ProjectTrackerModel>,
    canvases: Watch<Vec<CanvasSummary>>,
    drawing: Watch<Vec<ArtifactDrawing>>,
}

impl HeaderReads {
    pub fn new(workspace: &Rc<Workspace>, project_id: &str, scope: &Scope) -> HeaderReads {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        HeaderReads {
            connections: ConnectionsModel::new(workspace.clone(), scope, false),
            bound: ProjectTrackerModel::new(workspace.clone(), project_id, scope),
            canvases: reads.watch(&keys::canvases(project_id), false, told()),
            drawing: reads.watch(&keys::artifacts_drawing(project_id), false, told()),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.connections.set_shown(shown);
        self.canvases.set_shown(shown);
        self.drawing.set_shown(shown);
    }

    /// The trackers it is on: the one it is bound to first, then those its tasks' issues are on.
    pub fn trackers(&self, lanes: Option<&Lanes>) -> Vec<Tracker> {
        let list = self.connections.list();
        let list = list.as_ref();
        let learned = lanes.map(|lanes| trackers_of(&tasks_of(lanes), list));
        trackers_with_binding(
            &learned.unwrap_or_default(),
            self.bound.bound().as_ref(),
            list,
            self.bound.container_key(list).as_deref(),
        )
    }

    /// Something the project's work goes to waits on the person: a dot on Settings.
    pub fn settings_need_you(
        &self,
        repositories: Option<&[ProjectRepository]>,
        trackers: &[Tracker],
    ) -> bool {
        connections_need_you(repositories, trackers, self.connections.list().as_ref())
    }

    pub fn artifacts(&self) -> Option<ArtifactsNews> {
        let (canvases, drawing) = (self.canvases.data(), self.drawing.data());
        news_of(
            canvases.as_deref().map_or(&[], Vec::as_slice),
            drawing.as_deref().map_or(&[], Vec::as_slice),
        )
    }
}

/// What the project is made of, each part opened where it lives by `open`.
pub fn made_of(
    repositories: Option<&[ProjectRepository]>,
    names: &[String],
    host: Option<&Host>,
    trackers: &[Tracker],
    open: Rc<dyn Fn(&str)>,
) -> Vec<ProjectPart> {
    let repositories: Option<Vec<RepositoryPart>> =
        repositories.map(|all| all.iter().map(RepositoryPart::from).collect());
    parts_of(PartsInput {
        repositories: repositories.as_deref(),
        names,
        host,
        trackers,
        open,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn canvas(latest: u32, seen: Option<u32>, archived: bool) -> CanvasSummary {
        serde_json::from_value(json!({
            "id": "c1", "projectId": "p1", "name": "Flow", "group": null, "archived": archived,
            "openComments": 0, "versions": latest, "seen": seen,
            "latest": {
                "number": latest, "at": "2026-01-01T00:00:00.000Z", "base": null, "bytes": 1, "entry": "flow.html",
                "by": { "role": "chat", "taskId": null, "taskTitle": null }, "entrySha256": "", "files": 1,
                "kind": "html", "manifest": "", "note": null, "title": "Flow"
            }
        }))
        .expect("a canvas")
    }

    fn drawing(working: bool) -> ArtifactDrawing {
        serde_json::from_value(json!({
            "projectId": "p1", "taskId": "t1", "threadId": "th1", "title": "Flow",
            "startedAt": "2026-01-01T00:00:00.000Z", "working": working
        }))
        .expect("a drawing")
    }

    #[test]
    fn an_artifact_not_seen_yet_is_new_before_one_being_drawn() {
        let seen = canvas(2, Some(2), false);
        assert_eq!(news_of(std::slice::from_ref(&seen), &[]), None);
        assert_eq!(
            news_of(&[seen.clone(), canvas(2, Some(1), false)], &[drawing(true)]),
            Some(ArtifactsNews::New)
        );
        assert_eq!(
            news_of(&[canvas(1, None, false)], &[]),
            Some(ArtifactsNews::New)
        );
        // One archived is put away, seen or not.
        assert_eq!(news_of(&[canvas(1, None, true)], &[]), None);
        assert_eq!(
            news_of(std::slice::from_ref(&seen), &[drawing(true)]),
            Some(ArtifactsNews::Drawing)
        );
        assert_eq!(news_of(&[seen], &[drawing(false)]), None);
    }
}
