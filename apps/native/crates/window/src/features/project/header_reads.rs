//! What the project's header says beside its board: what the project is made of, and whether something its work goes to
//! waits on the person (the renderer's `ProjectView`, its header's reads).

use std::rc::Rc;

use althar_client::Workspace;
use althar_contract::ProjectRepository;

use super::front::{
    Host, PartsInput, ProjectPart, RepositoryPart, Tracker, parts_of, tasks_of, trackers_of,
    trackers_with_binding,
};
use crate::features::board::lanes::Lanes;
use crate::features::connections::model::ConnectionsModel;
use crate::features::project_settings::standing::connections_need_you;
use crate::features::project_settings::tracker::ProjectTrackerModel;
use crate::model::Scope;

pub struct HeaderReads {
    connections: Rc<ConnectionsModel>,
    bound: Rc<ProjectTrackerModel>,
}

impl HeaderReads {
    pub fn new(workspace: &Rc<Workspace>, project_id: &str, scope: &Scope) -> HeaderReads {
        HeaderReads {
            connections: ConnectionsModel::new(workspace.clone(), scope, false),
            bound: ProjectTrackerModel::new(workspace.clone(), project_id, scope),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.connections.set_shown(shown);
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
