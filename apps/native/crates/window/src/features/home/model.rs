//! The home's view model (`useHome`): every project, and across them what waits on the person, what runs, and what the
//! loop did since they last left the home. Its cards and calls are the window's store's, every project's open cards
//! held while it shows (`data::boards`); what the loop did the window reads, and reads again as a change touches it
//! (the window's feed). What the loop did is read from one moment for as long as the home is open, so nothing the
//! person hasn't seen goes while they look; on leaving, the runtime is told, and the home is read again from then,
//! ready for the next visit. Its screen stays while the person is elsewhere, hidden and doing nothing: hiding is
//! leaving, and showing again is opening.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::reads::keys::{self, HomeSince};
use althar_client::reads::{Again, Watch};
use althar_client::{Workspace, command_id};
use althar_contract::{HomeSnapshot, Lane, LeftHomePayload, ProjectList, calls};
use althar_store::screens::HomeScreen;
use althar_store::wire::CollectionKey;

use super::glance::HomeCards;
use crate::data::Holds;
use crate::data::boards::{Of, held_error, home_board_of};
use crate::data::merges::Merges;
use crate::features::board::work_actions::WorkActions;
use crate::model::Scope;

/// The home as its screen reads it: what the runtime read of it (the projects, what the loop did, when the person last
/// looked), with the tasks and the calls the store holds in the read's place.
#[derive(Clone, Debug, PartialEq)]
pub struct HomeRead {
    pub read: Rc<HomeSnapshot>,
    pub cards: HomeCards,
}

/// What the home was last made of, the same while the read and the store's home are.
type Made = (Rc<HomeSnapshot>, Arc<HomeScreen>, Option<Rc<HomeRead>>);

pub struct HomeModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    since: HomeSince,
    read: Watch<HomeSnapshot>,
    projects: Watch<ProjectList>,
    holds: Holds,
    actions: WorkActions,
    shown: bool,
    made: RefCell<Option<Made>>,
}

impl HomeModel {
    /// The home of `workspace`, hidden until it is shown; `merges` are the window's, so a merge pressed anywhere shows
    /// on its lines.
    pub fn new(workspace: Rc<Workspace>, merges: Merges, scope: &Scope) -> HomeModel {
        let since = HomeSince::default();
        let told = |scope: &Scope| {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        HomeModel {
            read: reads.watch(&keys::home(&since), false, told(scope)),
            projects: reads.watch(&keys::projects(), false, told(scope)),
            holds: Holds::new(workspace.clone()),
            actions: WorkActions::new(workspace.clone(), merges, scope),
            workspace,
            scope: scope.clone(),
            since,
            shown: false,
            made: RefCell::new(None),
        }
    }

    /// What the person does from the home's lines.
    pub fn actions(&self) -> &WorkActions {
        &self.actions
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// It shows, or no longer does. Hiding is leaving: what it holds of the store goes, the runtime is told the person
    /// last looked now, and the home is read again from then, ready for the next visit.
    pub fn set_shown(&mut self, shown: bool) {
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        self.read.set_shown(shown);
        self.projects.set_shown(shown);
        if shown {
            self.refresh();
        } else {
            self.holds.set(Vec::new());
            self.leave();
        }
    }

    /// Leaving the home is when the person last looked.
    fn leave(&self) {
        self.since.clear();
        let reads = self.workspace.reads().clone();
        let key = self.read.key().clone();
        // Kept hidden while the person is elsewhere, the home hears nothing. Stale at once, so that showing it again
        // reads it anew, as it is: not once the runtime answers, which may be after they are back.
        reads.invalidate(&key, Again::None, Lane::Background);
        let left = self
            .workspace
            .calls()
            .call::<calls::LeftHome>(LeftHomePayload {
                command_id: command_id(),
                extra: Default::default(),
            });
        self.scope.detach(async move {
            if left.await.is_ok() {
                reads.invalidate(&key, Again::All, Lane::Background);
            }
        });
    }

    /// The projects whose open cards the home holds: every one as listed, and as the home's read names them, which may
    /// be read first.
    fn project_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        let listed = self.projects.data();
        let read = self.read.data();
        let all = listed
            .iter()
            .flat_map(|list| list.projects.iter())
            .chain(read.iter().flat_map(|home| home.projects.iter()));
        for project in all {
            if !ids.contains(&project.id) {
                ids.push(project.id.clone());
            }
        }
        ids
    }

    /// Follows what was read and what the store holds, as either moves: what it holds of the store while it shows, the
    /// tasks its actions act on, and where what the loop did is read from.
    pub fn refresh(&mut self) {
        if self.shown {
            self.holds.set(self.wanted());
        }
        let home = self.home();
        self.actions.set_tasks(
            home.iter()
                .flat_map(|home| home.cards.tasks.iter().map(|work| work.task.clone()))
                .collect(),
        );
        // What the loop did is read from where the read the home opened on started, as long as it is open. Shown again
        // while the home is read anew from when the person left, from where that read starts.
        if let Some(home) = &home
            && self.shown
            && !self.read.reading()
        {
            self.since.or(&home.read.since);
        }
    }

    /// Every project's open cards, held while the home shows: its cards and calls, the person's presses over them.
    fn wanted(&self) -> Vec<CollectionKey> {
        let mut wanted = vec![CollectionKey::Projects];
        wanted.extend(self.project_ids().into_iter().map(CollectionKey::open));
        wanted
    }

    /// Its reads moved: where they name other projects than it holds, their cards are held too. The store may say nothing
    /// more until they are, as on a launch whose projects land after everything it had said.
    pub fn read_moved(&mut self) {
        if self.shown && self.holds.held() != self.wanted() {
            self.refresh();
        }
    }

    /// The home's cards as the store holds them now.
    fn stored(&self) -> Arc<HomeScreen> {
        let synced = self.workspace.synced();
        let snapshot = synced.snapshot();
        let home = synced.store().screens().home();
        home.read(&snapshot)
    }

    /// The home, once both its read and the store's cards are here: nothing shows before then, never an empty home.
    pub fn home(&self) -> Option<Rc<HomeRead>> {
        let read = self.read.data()?;
        let stored = self.stored();
        let mut made = self.made.borrow_mut();
        if let Some((was_read, was_stored, home)) = made.as_ref()
            && Rc::ptr_eq(was_read, &read)
            && Arc::ptr_eq(was_stored, &stored)
        {
            return home.clone();
        }
        let home = home_board_of(&stored).map(|(tasks, calls)| {
            Rc::new(HomeRead {
                cards: HomeCards {
                    projects: read.projects.clone(),
                    tasks,
                    calls,
                },
                read: read.clone(),
            })
        });
        *made = Some((read, stored, home.clone()));
        home
    }

    /// What went wrong: an action's, else why the home couldn't be read, else why its cards couldn't.
    pub fn error(&self) -> Option<String> {
        self.actions
            .error()
            .or_else(|| self.read.failed().map(|failed| failed.words()))
            .or_else(|| {
                held_error(&self.stored().held, Of::Project, None).map(|error| error.words())
            })
    }
}

impl Drop for HomeModel {
    fn drop(&mut self) {
        // The window going is leaving too.
        if self.shown {
            self.leave();
        }
    }
}
