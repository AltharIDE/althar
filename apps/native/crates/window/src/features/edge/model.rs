//! The edge's view model (`useEdge`): across every project, what waits on the person and what is in progress, as the home
//! lists it, from the same store. A call that comes in while the edge is followed is said for a moment (`SAY_FOR`); the
//! ones there when it opened are not. A call answered here folds to a line until the edge closes, as on the home; one
//! whose answer didn't go through comes back, with what went wrong.
//!
//! The renderer's edge is a page of its own, so it read the whole home again as things changed, at most once a second.
//! Here it holds what the window's store holds, every project's open cards, while it is followed, and is current as the
//! store is. Unlike the home, closing it isn't leaving the home: the runtime isn't told the person looked.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::Workspace;
use althar_client::reads::{Watch, keys};
use althar_contract::{Machine, ProjectList, ProjectSummary, Status};
use althar_store::screens::HomeScreen;
use althar_store::wire::CollectionKey;

use crate::data::Holds;
use crate::data::boards::home_board_of;
use crate::data::merges::Merges;
use crate::data::models::{Models, Watching};
use crate::features::board::work_actions::WorkActions;
use crate::features::home::glance::{HomeCards, ref_of, waits_of};
use crate::features::home::needs::{AnsweredCall, ProjectRef, call_kind};
use crate::model::{Scope, Task};
use crate::shared::calls::Reply;
use crate::shared::computers::chat_place::{chat_place, place_refs, watch_machine};
use crate::shared::models::model_names::ModelNames;
use crate::shared::tasks::waiting::{ReadyTask, issues_word_of, ready_word_of};

/// How long a call that just came in is said beside the notch.
pub const SAY_FOR: u64 = 4_200;

/// What just came in: its project and its kind, in the glossary's word.
#[derive(Clone, Debug, PartialEq)]
pub struct Saying {
    pub project: ProjectRef,
    pub kind: String,
}

/// What the edge says as it comes, by id: each call, each task that waits on issues to file, and each task ready, as the
/// home lists them. Not a task that stopped: it waits, counted, but the person stopped it, or saw it stop, so it isn't
/// news.
pub fn sayable(home: &HomeCards) -> Vec<(String, String, String)> {
    let waits = waits_of(Some(home), &HashSet::new());
    let calls = waits.calls.iter().map(|asked| {
        (
            asked.call.id.clone(),
            asked.project_id.clone(),
            call_kind(&asked.call).to_owned(),
        )
    });
    let issues = waits.issues.iter().map(|work| {
        (
            work.task.task_id.clone(),
            work.project_id.clone(),
            issues_word_of(work.task.issues.as_ref()).to_owned(),
        )
    });
    let ready = waits.ready.iter().map(|work| {
        (
            work.task.task_id.clone(),
            work.project_id.clone(),
            ready_word_of(&ReadyTask::of(&work.task)),
        )
    });
    calls.chain(issues).chain(ready).collect()
}

/// What came in since what was `seen`, to be said: the first not there before, where its project is known. Nothing on the
/// first look, when nothing was seen yet.
pub fn came_in(home: &HomeCards, seen: Option<&HashSet<String>>) -> Option<Saying> {
    let seen = seen?;
    let (_, project_id, kind) = sayable(home)
        .into_iter()
        .find(|(id, ..)| !seen.contains(id))?;
    let project = home
        .projects
        .iter()
        .find(|project| project.id == project_id)?;
    Some(Saying {
        project: ref_of(project),
        kind,
    })
}

/// The home, and the cards and the projects it was put together of.
type Made = (Arc<HomeScreen>, Rc<ProjectList>, Rc<HomeCards>);

pub struct EdgeModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    projects: Watch<ProjectList>,
    status: Watch<Status>,
    /// This computer, for the place of the person's chats on no project; none where the workspace can't be asked.
    machine: Option<Watch<Machine>>,
    models: Models,
    watching: Option<Watching>,
    holds: Holds,
    actions: WorkActions,
    /// Whether it is followed: held of the store, and read.
    followed: bool,
    answered: Vec<AnsweredCall>,
    /// The store's cards as they last were, which another project's thread leaves as they are.
    stood: Option<Arc<HomeScreen>>,
    /// The home as it was last put together, and what of: cloning every project's cards costs more than drawing them.
    made: RefCell<Option<Made>>,
    /// The home last looked at for what came in.
    looked: Option<Rc<HomeCards>>,
    /// What waited the last time it was looked at.
    seen: Option<HashSet<String>>,
    saying: Option<Saying>,
    /// Until when it is said, on the scope's clock; and the wait until then.
    until: u64,
    said: Option<Task>,
}

impl EdgeModel {
    /// The edge of `workspace`, not followed until it is asked to be.
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> EdgeModel {
        let told = |scope: &Scope| {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        EdgeModel {
            projects: reads.watch(&keys::projects(), false, told(scope)),
            status: reads.watch(&keys::status(), false, told(scope)),
            machine: watch_machine(&workspace, false, told(scope)),
            models: Models::of(&workspace),
            watching: None,
            holds: Holds::new(workspace.clone()),
            actions: WorkActions::new(workspace.clone(), Merges::of(&workspace, scope), scope),
            workspace,
            scope: scope.clone(),
            followed: false,
            answered: Vec::new(),
            stood: None,
            made: RefCell::default(),
            looked: None,
            seen: None,
            saying: None,
            until: 0,
            said: None,
        }
    }

    /// It is followed, or no longer: the menu bar's sheet while it is open, the island for as long as there is one.
    pub fn follow(&mut self, on: bool) {
        if on == self.followed {
            return;
        }
        self.followed = on;
        self.projects.set_shown(on);
        self.status.set_shown(on);
        if let Some(machine) = &self.machine {
            machine.set_shown(on);
        }
        let told = self.scope.clone();
        self.watching = on.then(|| self.models.watch(move || told.changed()));
        if on {
            self.refresh();
        } else {
            self.holds.set(Vec::new());
            self.looked = None;
            self.seen = None;
            self.saying = None;
            self.said = None;
        }
    }

    /// Follows what was read and what the store holds, as either moves: what just came in is said for [`SAY_FOR`]. Whether
    /// the edge has something else to show: a move of a thread, or of a project's settled work, leaves it as it is.
    pub fn refresh(&mut self) -> bool {
        if !self.followed {
            return false;
        }
        let mut wanted = vec![CollectionKey::Projects];
        wanted.extend(
            self.listed()
                .iter()
                .map(|project| CollectionKey::open(project.id.clone())),
        );
        self.holds.set(wanted);
        let stands = self.stands();
        let moved = !(self.stood.as_ref()).is_some_and(|was| Arc::ptr_eq(was, &stands));
        self.stood = Some(stands);
        let Some(home) = self.home() else {
            return moved;
        };
        if (self.looked.as_ref()).is_some_and(|was| Rc::ptr_eq(was, &home)) {
            return moved;
        }
        self.looked = Some(home.clone());
        let came = came_in(&home, self.seen.as_ref());
        self.seen = Some(sayable(&home).into_iter().map(|(id, ..)| id).collect());
        let news = came.is_some();
        if news {
            self.saying = came;
            self.until = self.scope.now() + SAY_FOR;
            let scope = self.scope.clone();
            self.said = Some(self.scope.spawn(async move {
                scope.sleep(SAY_FOR).await;
                scope.changed();
            }));
        }
        moved || news
    }

    fn listed(&self) -> Vec<ProjectSummary> {
        self.projects
            .data()
            .map(|list| list.projects.clone())
            .unwrap_or_default()
    }

    /// The store's cards, the same while none of them moved.
    fn stands(&self) -> Arc<HomeScreen> {
        let synced = self.workspace.synced();
        let snapshot = synced.snapshot();
        synced.store().screens().home().read(&snapshot)
    }

    /// Every project with its open cards and calls, once both are here: nothing shows before then.
    pub fn home(&self) -> Option<Rc<HomeCards>> {
        let (stands, list) = (self.stands(), self.projects.data()?);
        let mut made = self.made.borrow_mut();
        if let Some((of, listed, home)) = made.as_ref()
            && Arc::ptr_eq(of, &stands)
            && Rc::ptr_eq(listed, &list)
        {
            return Some(home.clone());
        }
        let (tasks, calls) = home_board_of(&stands)?;
        let home = Rc::new(HomeCards {
            projects: list.projects.clone(),
            tasks,
            calls,
        });
        *made = Some((stands, list, home.clone()));
        Some(home)
    }

    /// What just came in, while it is said.
    pub fn saying(&self) -> Option<&Saying> {
        self.saying
            .as_ref()
            .filter(|_| self.scope.now() < self.until)
    }

    pub fn answered(&self) -> &[AnsweredCall] {
        &self.answered
    }

    /// The place of the person's chats on no project, among the projects a call is listed under.
    pub fn places(&self) -> HashMap<String, ProjectRef> {
        let machine = self.machine.as_ref().and_then(Watch::data);
        place_refs(chat_place(&self.workspace, machine.as_deref()).as_ref())
    }

    /// The models by their names, for who asks.
    pub fn names(&self) -> Rc<ModelNames> {
        ModelNames::read(self.models.known(), self.status.data())
    }

    /// An agent by its name, as the workspace's status lists it; its id before that is read.
    pub fn agent_name(&self) -> impl Fn(Option<&str>) -> String + use<> {
        let status = self.status.data();
        move |id: Option<&str>| {
            status
                .iter()
                .flat_map(|status| status.agents.iter())
                .find(|agent| Some(agent.id.as_str()) == id)
                .map(|agent| agent.name.clone())
                .unwrap_or_else(|| id.unwrap_or_default().to_owned())
        }
    }

    /// A permission answered here: its line goes quiet at once, where it was. What is sent, whether it went through: one
    /// that didn't comes back ([`EdgeModel::came_back`]).
    pub fn answer(
        &mut self,
        call: crate::data::boards::HomeAsked,
        allow: bool,
    ) -> futures_lite::future::BoxedLocal<bool> {
        self.actions.dismiss_error();
        let id = call.call.id.clone();
        self.answered.push(AnsweredCall {
            call,
            reply: Reply {
                allow,
                reason: None,
                always: None,
            },
        });
        self.actions.answer(&id, allow, None, None)
    }

    /// An answer didn't go through: its call still waits, and [`EdgeModel::error`] says why.
    pub fn came_back(&mut self, id: &str) {
        self.answered.retain(|one| one.call.call.id != id);
    }

    /// The edge closed: the answered lines go, and what went wrong with them.
    pub fn closed(&mut self) {
        self.answered.clear();
        self.actions.dismiss_error();
    }

    /// Why the last answer didn't go through.
    pub fn error(&self) -> Option<String> {
        self.actions.error()
    }
}
