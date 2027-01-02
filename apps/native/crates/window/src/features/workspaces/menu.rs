//! The workspaces' menu, worked out (the renderer's `WorkspaceConnections.tsx` and `shared/computers/otherWorkspaces.ts`):
//! every workspace but the window's own, this computer first, each with what it last said of its projects, and how each
//! stands after its name.

use althar_client::elsewhere::model::WorkspacesOverview;
use althar_words::words;

use crate::shared::words::device;

use super::manage::{Liveness, liveness_of};

/// A workspace the menu offers (`AHome`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AHome {
    /// What the app opens it by: `local`, or its saved id.
    pub id: String,
    /// What its window and projects are filed under: `local`, or its identity.
    pub key: String,
    pub name: String,
    pub local: bool,
    /// Calls waiting on the person there, where a window on it reads them now; 0 where none does.
    pub yours: u32,
    /// Tasks under way there, the same.
    pub working: u32,
    /// A window on it reads it now, parked or shown.
    pub live: bool,
}

/// Every workspace but the one filed under `own` (`local`, or a workspace's identity), this computer first (`othersOf`).
pub fn others_of(own: &str, overview: Option<&WorkspacesOverview>) -> Vec<AHome> {
    let of = |key: &str| {
        let projects = overview.and_then(|overview| overview.projects.get(key));
        let live = projects.is_some_and(|projects| projects.live);
        let sum =
            |pick: fn(&althar_client::elsewhere::model::WorkspaceProject) -> u32| match projects {
                Some(projects) if live => projects.list.iter().map(pick).sum(),
                _ => 0,
            };
        (live, sum(|one| one.yours), sum(|one| one.working))
    };
    let home = |id: &str, key: &str, name: &str, local: bool| {
        let (live, yours, working) = of(key);
        AHome {
            id: id.to_owned(),
            key: key.to_owned(),
            name: name.to_owned(),
            local,
            yours,
            working,
            live,
        }
    };
    let this = device().This;
    std::iter::once(home("local", "local", this, true))
        .chain(overview.into_iter().flat_map(|overview| {
            overview
                .workspaces
                .iter()
                .map(|one| home(&one.id, &one.workspace_id, &one.name, false))
        }))
        .filter(|one| one.key != own)
        .collect()
}

/// What the windows draw of the overview: where all of them are on one workspace, nothing of its own projects, which its menu
/// and Home leave out ([`others_of`]) and Manage workspaces alone says (`managed`, where it is open). Those change with every
/// task that moves, and are no reason to draw a window again.
pub fn drawn_of(mut overview: WorkspacesOverview, managed: bool) -> WorkspacesOverview {
    let mut on = overview.windows.keys();
    if !managed && let (Some(own), None) = (on.next(), on.next()) {
        overview.projects.remove(own);
    }
    overview
}

/// Whether the window has another workspace to go to: a saved one, or this computer from a workspace's window.
pub fn goes_elsewhere(own: &str, overview: Option<&WorkspacesOverview>) -> bool {
    own != "local" || overview.is_some_and(|overview| !overview.workspaces.is_empty())
}

/// How a workspace stands after its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// How many calls wait on the person there: the tabs' violet dot, and the number.
    Yours(u32),
    /// How many tasks run there, that its connection dropped, or when it was last opened.
    Words(String),
}

/// How `workspace` stands in the menu (`standingOf`); nothing for this computer with nothing going on.
pub fn standing_of(
    workspace: &AHome,
    overview: Option<&WorkspacesOverview>,
    ago: impl Fn(Option<i64>) -> String,
) -> Option<Standing> {
    let text = words().app.connections.workspace_menu;
    if workspace.yours > 0 {
        return Some(Standing::Yours(workspace.yours));
    }
    if workspace.working > 0 {
        return Some(Standing::Words(text.running(workspace.working.into())));
    }
    if workspace.local {
        return None;
    }
    let saved = overview.and_then(|overview| {
        overview
            .workspaces
            .iter()
            .find(|one| one.id == workspace.id)
    });
    if saved.is_some_and(|saved| liveness_of(overview, saved) == Liveness::Down) {
        return Some(Standing::Words(text.disconnected.to_owned()));
    }
    Some(Standing::Words(ago(overview.and_then(|overview| {
        overview.opened.get(&workspace.id).copied()
    }))))
}
