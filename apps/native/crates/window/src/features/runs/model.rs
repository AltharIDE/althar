//! What a project runs, as one screen keeps it (the renderer's `useRuns.ts`): keeping one, changing, dropping and ordering
//! them, the repository's scripts to pick from, and asking the coordinator to work out what is worth running. Each says
//! what went wrong if it did; the screens read what the project runs again as the runtime says it changed. One removed is
//! gone at once, until a read without it lands, and back, saying why, where the runtime kept it. The order they are put in
//! shows at once too.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    CoordinatorSnapshot, DropRunnablePayload, GetRepositoryScriptsPayload, KeepRunnablePayload,
    Lane, OrderRunnablesPayload, RepositoryScript, Runnable, calls,
};
use althar_words::words;
use regex::Regex;

use crate::data::gone_at_once::GoneAtOnce;
use crate::model::{Scope, State};

/// The coordinator's draft with the ask in it, to work out what the project runs: alone in an empty one; on a new line
/// after what the person had written, never over it; and once, where it is there already.
pub fn with_ask(draft: &str) -> String {
    let t = &words().app.projects.runs_ask;
    if draft.trim().is_empty() {
        t.ask.to_owned()
    } else if draft.contains(t.ask) || draft.contains(t.ask_after) {
        draft.to_owned()
    } else {
        format!("{}\n{}", draft.trim_end(), t.ask_after)
    }
}

/// Whether a script is of its repository's root package, named by itself; a workspace's is named with its package.
fn of_root(script: &RepositoryScript) -> bool {
    static WORKSPACE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"--filter|--workspace|^yarn workspace ").expect("a pattern"));
    !WORKSPACE.is_match(&script.command)
}

/// A script's name as something to run: Storybook for storybook; with its package, for a workspace's.
pub fn name_of(script: &RepositoryScript) -> String {
    static JOINS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[:_-]+").expect("a pattern"));
    let words = JOINS.replace_all(&script.name, " ");
    let mut letters = words.chars();
    let named: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters)
        .collect();
    if of_root(script) {
        return named;
    }
    let package = script
        .package
        .strip_prefix('@')
        .and_then(|rest| rest.split_once('/'))
        .map_or(script.package.as_str(), |(_, name)| name);
    format!("{named} · {package}")
}

/// A script by its place: its repository, its package and its name.
pub fn script_id(script: &RepositoryScript) -> String {
    format!("{}:{}:{}", script.repository, script.package, script.name)
}

/// The ids, the one at `from` moved to `to`.
pub fn moved(ids: &[String], from: usize, to: usize) -> Vec<String> {
    let mut ids = ids.to_vec();
    if from < ids.len() {
        let one = ids.remove(from);
        ids.insert(to.min(ids.len()), one);
    }
    ids
}

/// What to keep: a new one, or one changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keeping {
    pub id: Option<String>,
    pub name: Option<String>,
    pub command: Option<String>,
    pub repository: Option<String>,
}

/// The order the person put them in: it shows until what is read after its answer says it.
#[derive(Clone)]
struct Put {
    at: u64,
    ids: Vec<String>,
    /// Once its answer says it is kept: the read as it stood then, to wait past.
    kept_with: Option<Option<Rc<CoordinatorSnapshot>>>,
}

#[derive(Default)]
struct Inner {
    put: Option<Put>,
    scripts: Option<Rc<Vec<RepositoryScript>>>,
    busy: bool,
    error: Option<String>,
}

#[derive(Clone)]
pub struct RunsModel {
    workspace: Rc<Workspace>,
    project_id: String,
    coordinator: Rc<Watch<CoordinatorSnapshot>>,
    gone: Rc<GoneAtOnce>,
    inner: State<Inner>,
    puts: Rc<Cell<u64>>,
    /// Which keeping the dialog open waits for: one closed since, or opened anew, waits for none.
    keeps: Rc<Cell<u64>>,
    scope: Scope,
}

impl RunsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> RunsModel {
        let told = scope.clone();
        let read = keys::coordinator(project_id);
        RunsModel {
            coordinator: Rc::new(workspace.reads().watch(&read, true, move || told.changed())),
            gone: Rc::new(GoneAtOnce::new()),
            inner: State::new(Inner::default(), scope),
            puts: Rc::default(),
            keeps: Rc::default(),
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            workspace,
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.coordinator.set_shown(shown);
    }

    /// What the project runs, as the person left it: in the order they put it, those removed gone at once. None until it
    /// is read.
    pub fn shown(&self) -> Option<Vec<Runnable>> {
        let read = self.coordinator.data();
        let kept = self
            .gone
            .shown(read.as_ref().map(|read| read.runnables.as_slice()), |one| {
                one.id.clone()
            })?;
        let put = self.inner.read(|inner| inner.put.clone());
        // Kept, it shows until what it runs is read after that answer, never by a read that only happens to match.
        let Some(put) = put.filter(|put| match (&put.kept_with, &read) {
            (Some(Some(then)), Some(now)) => Rc::ptr_eq(then, now),
            (Some(None), Some(_)) => false,
            _ => true,
        }) else {
            return Some(kept);
        };
        let mut ordered: Vec<Runnable> = put
            .ids
            .iter()
            .filter_map(|id| kept.iter().find(|one| one.id == *id).cloned())
            .collect();
        ordered.extend(kept.into_iter().filter(|one| !put.ids.contains(&one.id)));
        Some(ordered)
    }

    pub fn error(&self) -> Option<String> {
        self.inner.read(|inner| inner.error.clone())
    }

    /// Another dialog opens, or none: what went wrong in the last is done with, and what it was keeping is no longer
    /// waited for, so its answer neither closes this one nor speaks in it.
    pub fn leave(&self) {
        self.keeps.set(self.keeps.get() + 1);
        self.inner.update(|inner| {
            inner.error = None;
            inner.busy = false;
        });
    }

    /// One is being kept: the dialog waits for its answer, so a refusal lands in it.
    pub fn busy(&self) -> bool {
        self.inner.read(|inner| inner.busy)
    }

    /// The scripts the repositories have that the project doesn't run already; none until they are read.
    pub fn fresh_scripts(&self) -> Option<Vec<RepositoryScript>> {
        let scripts = self.inner.read(|inner| inner.scripts.clone())?;
        let kept = self.shown().unwrap_or_default();
        Some(
            scripts
                .iter()
                // What runs a command in a repository: the same command in another is another to run.
                .filter(|script| {
                    !kept.iter().any(|one| {
                        one.repository == script.repository && one.command == script.command
                    })
                })
                .cloned()
                .collect(),
        )
    }

    pub fn read_scripts(&self) {
        self.inner.update(|inner| inner.scripts = None);
        let (workspace, inner) = (self.workspace.clone(), self.inner.clone());
        let project_id = self.project_id.clone();
        self.scope.detach(async move {
            let read = workspace
                .calls()
                .call::<calls::GetRepositoryScripts>(GetRepositoryScriptsPayload {
                    project_id,
                    ..Default::default()
                })
                .await;
            inner.update(|inner| match read {
                Ok(scripts) => inner.scripts = Some(Rc::new(scripts)),
                Err(failure) => inner.error = Some(failure.words()),
            });
        });
    }

    fn payload(&self, keeping: Keeping) -> KeepRunnablePayload {
        KeepRunnablePayload {
            command: keeping.command,
            command_id: command_id(),
            id: keeping.id,
            name: keeping.name,
            project_id: self.project_id.clone(),
            repository: keeping.repository,
            extra: Default::default(),
        }
    }

    /// Keeps each of these in turn, busy until they are, then does `then` where all were and the dialog still waits.
    fn keep_all(&self, payloads: Vec<KeepRunnablePayload>, then: impl FnOnce() + 'static) {
        self.inner.update(|inner| {
            inner.busy = true;
            inner.error = None;
        });
        let mine = self.keeps.get() + 1;
        self.keeps.set(mine);
        let (workspace, inner) = (self.workspace.clone(), self.inner.clone());
        let (project_id, keeps) = (self.project_id.clone(), self.keeps.clone());
        self.scope.detach(async move {
            let mut failed: Option<Failed> = None;
            for payload in payloads {
                let kept = workspace.calls().call::<calls::KeepRunnable>(payload).await;
                if let Err(failure) = kept {
                    failed = Some(failure);
                    break;
                }
            }
            // The change only marks this read: the conversation reads it again, and in Settings none shows.
            RunsModel::read_again(&workspace, &project_id);
            if keeps.get() != mine {
                return;
            }
            let went = failed.is_none();
            inner.update(|inner| {
                inner.busy = false;
                inner.error = failed.map(|failure| failure.words());
            });
            if went {
                then();
            }
        });
    }

    /// Keeps one, new or changed, then does `then` where it was kept.
    pub fn keep(&self, keeping: Keeping, then: impl FnOnce() + 'static) {
        self.keep_all(vec![self.payload(keeping)], then);
    }

    /// Keeps each of these scripts, named after them.
    pub fn keep_scripts(&self, scripts: &[RepositoryScript], then: impl FnOnce() + 'static) {
        let payloads = scripts
            .iter()
            .map(|script| {
                self.payload(Keeping {
                    id: None,
                    name: Some(name_of(script)),
                    command: Some(script.command.clone()),
                    repository: Some(script.repository.clone()),
                })
            })
            .collect();
        self.keep_all(payloads, then);
    }

    /// Reads what the project runs again.
    fn read_again(workspace: &Workspace, project_id: &str) {
        workspace.reads().invalidate(
            &keys::coordinator(project_id).key,
            Again::Shown,
            Lane::Immediate,
        );
    }

    /// Removes one: gone at once, and back, saying why, where the runtime kept it.
    pub fn drop_one(&self, id: &str) {
        self.gone.hide(&[id.to_owned()]);
        self.inner.update(|inner| inner.error = None);
        let (workspace, inner, gone) = (
            self.workspace.clone(),
            self.inner.clone(),
            self.gone.clone(),
        );
        let (project_id, id) = (self.project_id.clone(), id.to_owned());
        self.scope.detach(async move {
            let dropped = workspace
                .calls()
                .call::<calls::DropRunnable>(DropRunnablePayload {
                    command_id: command_id(),
                    id: id.clone(),
                    project_id,
                    extra: Default::default(),
                })
                .await;
            if let Err(failure) = dropped {
                gone.back(&id);
                inner.update(|inner| inner.error = Some(failure.words()));
            }
        });
    }

    /// Puts them in this order, the first what Run starts: shown at once, and only the latest order's answer settles it.
    pub fn order(&self, ids: Vec<String>) {
        let at = self.puts.get() + 1;
        self.puts.set(at);
        self.inner.update(|inner| {
            inner.error = None;
            inner.put = Some(Put {
                at,
                ids: ids.clone(),
                kept_with: None,
            });
        });
        let (workspace, inner, project_id) = (
            self.workspace.clone(),
            self.inner.clone(),
            self.project_id.clone(),
        );
        let coordinator = self.coordinator.clone();
        self.scope.detach(async move {
            let kept = workspace
                .calls()
                .call::<calls::OrderRunnables>(OrderRunnablesPayload {
                    command_id: command_id(),
                    ids,
                    project_id: project_id.clone(),
                    extra: Default::default(),
                })
                .await;
            let now = coordinator.data();
            let went = kept.is_ok();
            inner.update(|inner| {
                if let Err(failure) = kept {
                    inner.error = Some(failure.words());
                }
                let mine = inner.put.as_ref().is_some_and(|put| put.at == at);
                match inner.put.as_mut() {
                    Some(put) if mine && went => put.kept_with = Some(now),
                    Some(_) if mine => inner.put = None,
                    _ => {}
                }
            });
            if went {
                RunsModel::read_again(&workspace, &project_id);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str, package: &str, command: &str) -> RepositoryScript {
        RepositoryScript {
            name: name.to_owned(),
            package: package.to_owned(),
            command: command.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn a_script_is_named_as_something_to_run() {
        assert_eq!(
            name_of(&script("storybook", "kiln", "bun run storybook")),
            "Storybook"
        );
        assert_eq!(
            name_of(&script(
                "dev:web",
                "@acme/site",
                "bun run --filter site dev:web"
            )),
            "Dev web · site"
        );
    }

    #[test]
    fn the_ask_follows_what_was_written() {
        let t = &words().app.projects.runs_ask;
        assert_eq!(with_ask("  "), t.ask);
        assert_eq!(with_ask("Hello \n"), format!("Hello\n{}", t.ask_after));
        assert_eq!(with_ask(t.ask), t.ask);
    }

    #[test]
    fn one_is_moved_among_the_rest() {
        let ids = ["a", "b", "c"].map(str::to_owned);
        assert_eq!(moved(&ids, 2, 0), ["c", "a", "b"]);
        assert_eq!(moved(&ids, 1, 0), ["b", "a", "c"]);
    }
}
