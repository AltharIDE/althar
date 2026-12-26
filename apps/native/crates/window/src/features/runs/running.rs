//! The Run button and where it runs, as one screen has them (the renderer's `Runs` and its `PlaceSwitcher`): the place
//! picked, kept for the project; what the remotes have, asked as the picker opens, so it's fresh, and searched there
//! where a host has more open pull requests than it listed; and each run asked for, starting at once as pressed until the
//! runtime shows its launch.
//!
//! What the screen reads (what it runs, its runs, its tasks) it tells with [`Running::tell`] as it draws; what a press
//! does there is the screen's own ([`RunsFor`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace};
use althar_contract::{
    GetRunnableRefsPayload, Launch, OfferedRefs, ProjectRepository, Runnable, calls,
};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use jiff::Timestamp;

use super::places::{
    Attempt, Attempts, BranchChoice, PlaceKind, RunPlace, Target, attempt_key, branch_of,
    choices_of, default_of, main_of, place_of_launch, repository_of, runs_at, runs_of, said_at,
    searchable, targets_of,
};
use crate::model::{Scope, State};
use crate::shared::repositories::work_toward::WorkToward;
use crate::state::Saved;

/// A start that answered and never shows a launch lets go after this long, in milliseconds.
const NEVER: u64 = 60_000;
/// How long the words typed rest before they are searched on the host, in milliseconds.
const RESTS: u64 = 250;

/// What a press does, as the screen runs it.
pub trait RunsFor {
    /// Runs one in a task's worktree, or with none a copy of the default branch: whether it went, false where the runtime
    /// refused it, which the screen says.
    fn run(&self, runnable_id: &str, task_id: Option<&str>) -> BoxedLocal<bool>;

    /// Runs one on a branch or a pull request, in a copy of its own, giving what went wrong; none where the screen can't,
    /// and only the default branch and tasks are offered.
    fn run_ref(
        &self,
        _runnable_id: &str,
        _at: &BranchChoice,
    ) -> Option<BoxedLocal<Result<(), Failed>>> {
        None
    }

    /// Whether [`RunsFor::run_ref`] runs any.
    fn runs_refs(&self) -> bool {
        false
    }

    fn stop(&self, launch_id: &str);

    /// Clears one that ended by itself.
    fn clear(&self, launch_id: &str);
}

/// What the screen has of runs, as it draws.
#[derive(Clone, Debug, Default)]
pub struct Have {
    /// The project's name.
    pub project: String,
    /// What the project runs from here, in its order.
    pub runnables: Vec<Runnable>,
    /// Its runs: the task's, or every one in the project.
    pub launches: Vec<Launch>,
    /// On the project, the tasks it may run in, by id and title; none while they are read.
    pub tasks: Option<Vec<(String, String)>>,
    pub now: String,
}

/// One of a project's several repositories, and the branch its Run copies now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRepository {
    pub name: String,
    pub default_branch: String,
    pub branch: String,
}

/// The picker beside Run, as it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Switcher {
    pub current: RunPlace,
    pub places: Vec<RunPlace>,
    /// What the remotes have; none while they are asked.
    pub remote: Option<Vec<BranchChoice>>,
    pub note: Option<String>,
    pub searching: bool,
    pub query: String,
    pub create_from: Option<String>,
    pub repositories: Option<Vec<RunRepository>>,
    pub hosts: Vec<String>,
    pub open: bool,
}

/// What the picker asked of the remotes.
#[derive(Default)]
struct Asked {
    open: bool,
    /// Which opening it is: an answer to one closed since is dropped.
    opening: u64,
    offered: Option<Result<Vec<OfferedRefs>, String>>,
    query: String,
    /// The words that rested, as they are searched, and what the host found for them.
    words: String,
    found: Option<Vec<OfferedRefs>>,
}

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    saved: Saved,
    project_id: String,
    task_id: Option<String>,
    does: Rc<dyn RunsFor>,
    toward: WorkToward,
    repositories: Watch<Vec<ProjectRepository>>,
    picked: State<RunPlace>,
    /// Changed as the screen draws too, which hears nothing of it then.
    attempts: RefCell<Attempts>,
    asked: State<Asked>,
    have: RefCell<Rc<Have>>,
    pressed: Cell<u64>,
}

/// Clones are the same.
#[derive(Clone)]
pub struct Running(Rc<Inner>);

fn place_key(project_id: &str) -> String {
    format!("althar.runOn.{project_id}")
}

impl Running {
    /// The task's Run, in its worktree, or with no task the project's, where the place is picked.
    pub fn new(
        workspace: Rc<Workspace>,
        saved: &Saved,
        project_id: &str,
        task_id: Option<&str>,
        does: Rc<dyn RunsFor>,
        scope: &Scope,
    ) -> Running {
        let told = scope.clone();
        let picked = task_id
            .is_none()
            .then(|| saved.get_json::<RunPlace>(&place_key(project_id)))
            .flatten()
            .unwrap_or_else(RunPlace::main);
        Running(Rc::new(Inner {
            repositories: workspace.reads().watch(
                &keys::repositories(project_id),
                true,
                move || told.changed(),
            ),
            toward: WorkToward::new(workspace.clone(), scope, project_id),
            picked: State::new(picked, scope),
            attempts: RefCell::default(),
            asked: State::new(Asked::default(), scope),
            have: RefCell::default(),
            pressed: Cell::new(0),
            scope: scope.clone(),
            saved: saved.clone(),
            project_id: project_id.to_owned(),
            task_id: task_id.map(str::to_owned),
            does,
            workspace,
        }))
    }

    /// Whose page a run opens in: the task's, or the project's.
    pub fn owner(&self) -> &str {
        self.0.task_id.as_ref().unwrap_or(&self.0.project_id)
    }

    pub fn set_shown(&self, shown: bool) {
        self.0.repositories.set_shown(shown);
    }

    /// What the screen has now. A start whose launch the runtime has shown since is that launch's to tell.
    pub fn tell(&self, have: Have) {
        self.0.attempts.borrow_mut().retain(|_, one| match one {
            Attempt::Starting {
                seen,
                runnable_id,
                place,
                ..
            } => {
                let own = have.runnables.iter().find(|one| one.id == *runnable_id);
                !have.launches.iter().any(|launch| {
                    launch.runnable_id.as_ref() == Some(runnable_id)
                        && !seen.contains(&launch.id)
                        && runs_at(launch, place, own.map(|one| one.repository.as_str()))
                })
            }
            _ => true,
        });
        *self.0.have.borrow_mut() = Rc::new(have);
    }

    fn have(&self) -> Rc<Have> {
        self.0.have.borrow().clone()
    }

    /// The project's repositories, each with its Work toward as the person just picked it, while it is on its way.
    fn repositories(&self) -> Vec<ProjectRepository> {
        let read = self.0.repositories.data();
        let kept = read.as_deref().map_or(&[][..], Vec::as_slice);
        kept.iter()
            .map(|one| ProjectRepository {
                work_toward: self.0.toward.shown(&one.id, one.work_toward.as_deref()),
                ..one.clone()
            })
            .collect()
    }

    /// The project's repositories, by name.
    pub fn repository_names(&self) -> Vec<String> {
        self.repositories()
            .into_iter()
            .map(|one| one.name)
            .collect()
    }

    /// Where Run runs: a task's worktree; on the project, the place picked, back to the default branch where its task is
    /// gone with nothing of it running, or the screen can't run one.
    pub fn place(&self) -> RunPlace {
        let have = self.have();
        if let Some(task) = &self.0.task_id {
            return RunPlace::task(task, &have.project);
        }
        // The default branch's place says the branch it runs now, whatever it was called when it was kept.
        let picked = self.0.picked.cloned();
        let gone = match picked.kind {
            PlaceKind::Main => true,
            PlaceKind::Task => {
                let tasks = have.tasks.as_ref();
                tasks.is_some_and(|tasks| {
                    !tasks
                        .iter()
                        .any(|(id, _)| picked.task_id() == Some(id.as_str()))
                }) && !have
                    .launches
                    .iter()
                    .any(|launch| runs_at(launch, &picked, None))
            }
            PlaceKind::Pull | PlaceKind::Branch => !self.0.does.runs_refs(),
        };
        if gone {
            main_of(&self.repositories(), &have.launches)
        } else {
            picked
        }
    }

    /// What the project runs there, each with its run.
    pub fn targets(&self) -> Vec<Target> {
        let have = self.have();
        targets_of(
            &have.runnables,
            &have.launches,
            &self.place(),
            &have.now,
            &self.0.attempts.borrow(),
        )
    }

    fn pick(&self, next: RunPlace) {
        self.0.saved.set_json(&place_key(&self.0.project_id), &next);
        self.0.picked.set(next);
    }

    /// A repository by the name a branch's choice gives it, or the project's one.
    fn repository_named(&self, name: Option<&str>) -> Option<ProjectRepository> {
        let mut all = self.repositories();
        match name {
            Some(name) => all.into_iter().find(|one| one.name == name),
            None if all.len() == 1 => all.pop(),
            None => None,
        }
    }

    /// Picks a place. A branch is the project's Work toward, and Run runs its own place, a copy of it; one something runs
    /// on still opens as a place, so what runs there can be stopped.
    pub fn picks(&self, next: RunPlace) {
        let Some(BranchChoice::Branch { branch, repository }) = &next.choice else {
            return self.pick(next);
        };
        let Some(one) = self.repository_named(repository.as_deref()) else {
            return self.pick(next);
        };
        let moved = (default_of(&one) != branch).then_some(branch.as_str());
        self.0.toward.change(&one.id, moved);
        let runs_there = self
            .have()
            .launches
            .iter()
            .any(|launch| launch.ended.is_none() && runs_at(launch, &next, None));
        self.pick(if runs_there { next } else { RunPlace::main() });
    }

    /// Makes a branch the remote doesn't have, and works toward it.
    pub fn creates(&self, branch: &str, repository: Option<&str>) {
        if let Some(one) = self.repository_named(repository) {
            self.0.toward.create(&one.id, branch);
            self.pick(RunPlace::main());
        }
    }

    /// Runs one where Run runs: shown as starting at once, or as fetching where Althar fetches it first.
    pub fn runs(&self, runnable_id: &str) {
        let (have, place) = (self.have(), self.place());
        let key = attempt_key(&place, runnable_id);
        if let Some(choice) = &place.choice {
            let Some(running) = self.0.does.run_ref(runnable_id, choice) else {
                return;
            };
            self.attempt(&key, Some(Attempt::Fetching));
            let me = self.clone();
            self.0.scope.detach(async move {
                let next = running.await.err().map(|failed| Attempt::Unfetched {
                    why: failed.words(),
                    at: me.at(),
                });
                me.attempt(&key, next);
            });
            return;
        }
        if self.live(runnable_id).is_some() {
            return;
        }
        let seen = have
            .runnables
            .iter()
            .find(|one| one.id == runnable_id)
            .map(|one| runs_of(&have.launches, one, &place))
            .unwrap_or_default()
            .into_iter()
            .map(|launch| launch.id.clone())
            .collect();
        let token = self.0.pressed.get() + 1;
        self.0.pressed.set(token);
        let task = place.task_id().map(str::to_owned);
        self.attempt(
            &key,
            Some(Attempt::Starting {
                seen,
                token,
                runnable_id: runnable_id.to_owned(),
                place: Box::new(place),
            }),
        );
        // It stays until its launch shows, or its start is known to have failed; one that answered and never shows a
        // launch lets go after a long while.
        let started = self.0.does.run(runnable_id, task.as_deref());
        let me = self.clone();
        self.0.scope.detach(async move {
            if started.await {
                me.0.scope.sleep(NEVER).await;
            }
            me.lose(&key, token);
        });
    }

    fn at(&self) -> String {
        Timestamp::from_millisecond(self.0.scope.now() as i64)
            .unwrap_or_default()
            .to_string()
    }

    fn attempt(&self, key: &str, next: Option<Attempt>) {
        match next {
            Some(next) => self.0.attempts.borrow_mut().insert(key.to_owned(), next),
            None => self.0.attempts.borrow_mut().remove(key),
        };
        self.0.scope.changed();
    }

    /// Lets a start go; one pressed again since is left alone.
    fn lose(&self, key: &str, mine: u64) {
        let same = matches!(
            self.0.attempts.borrow().get(key),
            Some(Attempt::Starting { token, .. }) if *token == mine
        );
        if same {
            self.attempt(key, None);
        }
    }

    /// The run of one going where Run runs.
    pub fn live(&self, runnable_id: &str) -> Option<Launch> {
        self.run_there(runnable_id, true)
    }

    fn run_there(&self, runnable_id: &str, live: bool) -> Option<Launch> {
        let place = self.place();
        let have = self.have();
        let mut all = have.launches.iter().filter(|launch| {
            launch.runnable_id.as_deref() == Some(runnable_id)
                && runs_at(launch, &place, None)
                && launch.ended.is_none() == live
        });
        if live { all.next() } else { all.next_back() }.cloned()
    }

    pub fn stops(&self, runnable_id: &str) {
        if let Some(launch) = self.live(runnable_id) {
            self.0.does.stop(&launch.id);
        }
    }

    /// Clears what its line says of a run that ended, or couldn't be fetched.
    pub fn clears(&self, runnable_id: &str) {
        let key = attempt_key(&self.place(), runnable_id);
        if self.0.attempts.borrow().contains_key(&key) {
            self.attempt(&key, None);
        } else if let Some(launch) = self.run_there(runnable_id, false) {
            self.0.does.clear(&launch.id);
        }
    }

    /// Opens the picker, asking the remotes what they have: a branch pushed a moment ago is what the person came for.
    pub fn opens(&self, open: bool) {
        let opening = self.0.asked.update(|asked| {
            *asked = Asked {
                open,
                opening: asked.opening + 1,
                ..Default::default()
            };
            asked.opening
        });
        if !open {
            return;
        }
        let me = self.clone();
        self.0.scope.detach(async move {
            let read = me.ask(None).await.map_err(|failed| failed.words());
            me.0.asked.update_if(|asked| {
                let mine = asked.opening == opening;
                if mine {
                    asked.offered = Some(read);
                }
                mine
            });
            // What rested while the remotes were asked is searched now they said there is more.
            me.searches(opening).await;
        });
    }

    fn ask(&self, text: Option<String>) -> BoxedLocal<Result<Vec<OfferedRefs>, Failed>> {
        let calls = self.0.workspace.calls().clone();
        let payload = GetRunnableRefsPayload {
            project_id: self.0.project_id.clone(),
            text,
            ..Default::default()
        };
        Box::pin(async move { calls.call::<calls::GetRunnableRefs>(payload).await })
    }

    /// What is typed in the picker, searched on the host a moment after it rests.
    pub fn types(&self, query: &str) {
        let opening = self.0.asked.update(|asked| {
            asked.query = query.to_owned();
            asked.opening
        });
        let (me, query) = (self.clone(), query.to_owned());
        self.0.scope.detach(async move {
            me.0.scope.sleep(RESTS).await;
            let rests =
                me.0.asked
                    .read(|asked| asked.opening == opening && asked.query == query);
            let words = query.trim().to_owned();
            if !rests || me.0.asked.read(|asked| asked.words == words) {
                return;
            }
            me.0.asked.update(|asked| {
                asked.words = words;
                asked.found = None;
            });
            me.searches(opening).await;
        });
    }

    /// Searches the host for the words that rested, where it has more than it listed.
    async fn searches(&self, opening: u64) {
        let words = self.0.asked.read(|asked| {
            let searched = asked.opening == opening && asked.more() && searchable(&asked.words);
            searched.then(|| asked.words.clone())
        });
        let Some(words) = words else {
            return;
        };
        // Not found says nothing: the list is what it was.
        let found = self.ask(Some(words.clone())).await.unwrap_or_default();
        self.0.asked.update_if(|asked| {
            let mine = asked.opening == opening && asked.words == words;
            if mine {
                asked.found = Some(found);
            }
            mine
        });
    }

    /// The picker as it stands; none in a task, which runs in its worktree.
    pub fn switcher(&self) -> Option<Switcher> {
        if self.0.task_id.is_some() {
            return None;
        }
        let repositories = self.repositories();
        let several = repositories.len() > 1;
        let asked = self.0.asked.get();
        let offered = asked.offered.as_ref();
        let refs = offered
            .and_then(|read| read.as_ref().ok())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let query = asked.query.trim();
        let more = asked.more();
        let remote = offered.map(|_| {
            let mut listed = choices_of(refs);
            if more && searchable(&asked.words) {
                for one in choices_of(asked.found.as_deref().unwrap_or_default()) {
                    if !listed.iter().any(|known| known.key() == one.key()) {
                        listed.push(one);
                    }
                }
            }
            listed
        });
        let note = match offered {
            Some(Err(why)) => Some(why.clone()),
            _ => refs.iter().find_map(|one| one.note.clone()),
        };
        // Hosts Althar has no connection to, named once whatever the number of repositories on each.
        let mut hosts: Vec<String> = Vec::new();
        for host in refs.iter().filter_map(|one| one.unconnected.as_ref()) {
            if !hosts.contains(host) {
                hosts.push(host.clone());
            }
        }
        // Where the new branch starts: the default branch, where the repositories share one.
        let first = repositories.first().map(default_of);
        let shared = repositories
            .iter()
            .all(|one| Some(default_of(one)) == first);
        Some(Switcher {
            current: self.place(),
            places: self.places(several),
            remote,
            note: note.or_else(|| self.about(&repositories)),
            searching: more && searchable(query) && (query != asked.words || asked.found.is_none()),
            query: asked.query.clone(),
            create_from: first.filter(|_| shared).map(str::to_owned),
            repositories: several.then(|| {
                repositories
                    .iter()
                    .map(|one| RunRepository {
                        name: one.name.clone(),
                        default_branch: default_of(one).to_owned(),
                        branch: branch_of(one).to_owned(),
                    })
                    .collect()
            }),
            hosts,
            open: asked.open,
        })
    }

    /// The default branch, the tasks, the place picked, and every pull request or branch something runs or failed on.
    fn places(&self, several: bool) -> Vec<RunPlace> {
        let have = self.have();
        let mut all = vec![main_of(&self.repositories(), &have.launches)];
        for (id, title) in have.tasks.iter().flatten() {
            all.push(RunPlace::task(id, title));
        }
        let mut add = |one: RunPlace| {
            if !all.iter().any(|known| known.same(&one)) {
                all.push(one);
            }
        };
        let place = self.place();
        if place.kind != PlaceKind::Main {
            add(place);
        }
        for launch in &have.launches {
            let own = several
                .then(|| repository_of(&have.runnables, launch))
                .flatten();
            add(place_of_launch(launch, own));
        }
        let attempts = self.0.attempts.borrow();
        all.iter()
            .map(|one| said_at(one, &have.runnables, &have.launches, &attempts, several))
            .collect()
    }

    /// What the list's foot says: why a branch picked didn't hold, or that a run goes on where it is until it stops.
    fn about(&self, repositories: &[ProjectRepository]) -> Option<String> {
        if let Some(failed) = self.0.toward.failed() {
            return Some(failed.message);
        }
        let have = self.have();
        let staying: Vec<(&Launch, &str, &str)> = have
            .launches
            .iter()
            .filter(|one| one.task_id.is_none() && one.branch.is_none() && one.ended.is_none())
            .filter_map(|launch| {
                let id = launch.runnable_id.as_ref();
                let one = have.runnables.iter().find(|one| Some(&one.id) == id);
                // The branch its own repository's next run takes; with one repository, the project's.
                let toward = repositories
                    .iter()
                    .find(|each| one.is_some_and(|one| one.repository == each.name))
                    .or(repositories.first().filter(|_| repositories.len() == 1))?;
                let name = one.map_or("", |one| one.name.as_deref().unwrap_or(&one.command));
                (branch_of(toward) != launch.r#where).then(|| (launch, name, branch_of(toward)))
            })
            .collect();
        let (first, _, next) = staying.first()?;
        let names: Vec<&str> = staying
            .iter()
            .filter(|(launch, ..)| launch.r#where == first.r#where)
            .map(|(_, name, _)| *name)
            .collect();
        Some(
            words()
                .app
                .projects
                .runs
                .runs_on(&names, &first.r#where, next),
        )
    }
}

impl Asked {
    /// A host has more open pull requests than it listed.
    fn more(&self) -> bool {
        matches!(&self.offered, Some(Ok(all)) if all.iter().any(|one| one.more))
    }
}
