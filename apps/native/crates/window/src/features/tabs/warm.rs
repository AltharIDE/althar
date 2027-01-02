//! The open tabs, kept warm (the renderer's `features/tabs/warm.ts`, and what `data/open.ts` reads once the window has
//! opened): what each tab's place shows is read once the first screen shows, or as the tab opens, and kept for as long
//! as the tab is, never let go for being out of sight, so going to it never waits on the runtime. The feed marks what is
//! kept out of date; it is read again as its screen shows. Home's own reads are its screen's, which the window keeps.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Read, Watch, keys};
use althar_contract::{
    AutomationsSnapshot, ConnectionList, CoordinatorSnapshot, ProjectRulesView, ProjectSummary,
    ThreadSnapshot,
};

use crate::data::models::Models;
use crate::data::open::{Opened, ReadAhead};
use crate::navigation::tabs::{Kept, TabPlace};

/// What a project's tab shows: its project's screen, and the task it was last on, if it was.
struct Tab {
    _head: Watch<CoordinatorSnapshot>,
    _rules: Watch<ProjectRulesView>,
    _automations: Watch<AutomationsSnapshot>,
    thread: Option<(String, Watch<ThreadSnapshot>)>,
}

/// A workspace's open tabs, kept warm.
pub struct Warm {
    workspace: Rc<Workspace>,
    opened: Option<Opened>,
    tabs: BTreeMap<String, Tab>,
    /// Read by every project's screen.
    connections: Option<Watch<ConnectionList>>,
}

/// Holds a read, hidden: read now, behind everything else, where nothing is kept of it.
fn held<T: 'static>(workspace: &Workspace, read: &Read<T>) -> Watch<T> {
    workspace.reads().watch(read, false, || {})
}

impl Warm {
    pub fn new(workspace: Rc<Workspace>) -> Warm {
        Warm {
            workspace,
            opened: None,
            tabs: BTreeMap::new(),
            connections: None,
        }
    }

    /// Whether it is `workspace`'s: one connected again is another.
    pub fn of(&self, workspace: &Rc<Workspace>) -> bool {
        Rc::ptr_eq(&self.workspace, workspace)
    }

    /// The tabs as they are now, of the projects the workspace lists: reads those new to it, lets go of those closed.
    /// The first time, it reads the agents' status and their models too. Gives the threads whose items are to be read
    /// ahead, the first time only: a tab opened later is shown as it opens.
    pub fn keep(&mut self, kept: Option<&Kept>, projects: &[ProjectSummary]) -> Vec<String> {
        let listed: HashSet<&str> = projects.iter().map(|one| one.id.as_str()).collect();
        let open: Vec<&String> = kept
            .iter()
            .flat_map(|kept| &kept.open)
            .filter(|id| listed.contains(id.as_str()))
            .collect();
        self.tabs.retain(|id, _| open.contains(&id));
        if open.is_empty() {
            self.connections = None;
        } else if self.connections.is_none() {
            self.connections = Some(held(&self.workspace, &keys::connections()));
        }
        for id in open {
            let thread = match kept.and_then(|kept| kept.places.get(id)) {
                Some(TabPlace::Thread { thread_id }) => Some(thread_id),
                _ => None,
            };
            let workspace = &self.workspace;
            let tab = self.tabs.entry(id.clone()).or_insert_with(|| Tab {
                _head: held(workspace, &keys::coordinator(id)),
                _rules: held(workspace, &keys::rules(id)),
                _automations: held(workspace, &keys::automations(id)),
                thread: None,
            });
            if tab.thread.as_ref().map(|(id, _)| id) != thread {
                tab.thread = thread.map(|id| (id.clone(), held(workspace, &keys::thread(id))));
            }
        }
        self.opens(kept, projects)
    }

    /// What is read once, as the window has opened.
    fn opens(&mut self, kept: Option<&Kept>, projects: &[ProjectSummary]) -> Vec<String> {
        let ids = || {
            projects
                .iter()
                .map(|one| one.id.clone())
                .collect::<Vec<_>>()
        };
        let opened = self.opened.get_or_insert_with(|| Opened::new(&ids(), kept));
        let Some(after) = opened.after_open() else {
            return Vec::new();
        };
        if after.status {
            self.workspace.reads().read_ahead(&keys::status());
        }
        if after.models {
            Models::of(&self.workspace).read_ahead();
        }
        after
            .places
            .into_iter()
            .filter_map(|place| match place {
                ReadAhead::Thread(thread_id) => Some(thread_id),
                ReadAhead::Project(id) => projects
                    .iter()
                    .find(|one| one.id == id)
                    .and_then(|one| one.coordinator_thread_id.clone()),
            })
            .collect()
    }
}
