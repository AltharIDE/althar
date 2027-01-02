//! The first screen's project, before there is one (the renderer's `features/start/useFirstProject.ts`): the repositories
//! found where people keep code, any the person adds or drops on the window, which of them are ticked, and the name. A
//! repository found is granted only when the project is made, and only the ones ticked; the window never names a path. A
//! folder added is read at once, and a folder of several repositories adds each of them, ticked. A folder inside a
//! repository makes a project on its own only (ADR-025): with others, the repository itself is added.

use std::path::PathBuf;
use std::rc::Rc;

use althar_client::reads::keys;
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    FolderReading, FolderReadingKind, Lane, OpenProjectPayload, OpenProjectPayloadRepository,
    PrepareFolderPayload, ProjectSummary, ReadFolderPayload, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use jiff::Timestamp;

use crate::host::{FoundRepositories, Hosted, PickFor};
use crate::model::{Scope, State};
use crate::shared::repositories::found::facts_of;
use crate::shared::words::short_folder;

/// What git a folder lacks, made as the project is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacks {
    /// Git itself, for a folder that isn't a repository yet.
    Git,
    /// A first commit.
    Commit,
}

/// The grant of the folder a repository was added by, and its root as the runtime read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub grant: String,
    pub path: String,
    pub alone: bool,
    /// The repository's name, when it was added as a folder inside it, one package of a monorepo.
    pub inside_of: Option<String>,
    pub lacks: Option<Lacks>,
}

/// A repository that could be in the first project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Its id on the screen, and the host's to grant it by for one found; its root for one added.
    pub id: String,
    pub name: String,
    /// Where it is, as the person knows the place.
    pub place: String,
    /// Its branch and when it was last worked on, or that it was just added.
    pub facts: String,
    /// None for one found.
    pub added: Option<Added>,
}

/// The look for repositories: under way, done, or failed, which offers none but still a folder of the person's.
#[derive(Clone)]
enum Look {
    Looking,
    Found(Rc<FoundRepositories>),
    Failed,
}

struct Inner {
    look: Look,
    added: Vec<Candidate>,
    picked: Vec<String>,
    named: Option<String>,
    making: bool,
    /// Made: a second Make before the screen goes makes nothing more.
    made: bool,
    error: Option<String>,
}

pub struct FirstProject {
    workspace: Rc<Workspace>,
    host: Hosted,
    inner: State<Inner>,
}

fn listed(inner: &Inner, now: Timestamp) -> Option<Vec<Candidate>> {
    let found = match &inner.look {
        Look::Looking => return None,
        Look::Failed => return Some(inner.added.clone()),
        Look::Found(found) => found,
    };
    // A repository found and added too is listed once, as added: it has its grant already.
    let mut candidates = inner.added.clone();
    candidates.extend(
        found
            .repositories
            .iter()
            .filter(|one| !inner.added.iter().any(|added| added.place == one.place))
            .map(|one| Candidate {
                id: one.id.clone(),
                name: one.name.clone(),
                place: one.place.clone(),
                facts: facts_of(one.branch.as_deref(), one.worked, now),
                added: None,
            }),
    );
    Some(candidates)
}

/// The ticked, in the order they were.
fn chosen(inner: &Inner) -> Vec<Candidate> {
    let candidates = listed(inner, althar_words::clock::now()).unwrap_or_default();
    inner
        .picked
        .iter()
        .filter_map(|id| candidates.iter().find(|one| one.id == *id).cloned())
        .collect()
}

fn read_folder(workspace: &Workspace, grant: &str) -> BoxedLocal<Result<FolderReading, Failed>> {
    workspace
        .calls()
        .call::<calls::ReadFolder>(ReadFolderPayload {
            grant: grant.to_owned(),
            ..Default::default()
        })
}

/// What a folder read adds: each repository in it, or itself with no git yet; or why it adds nothing.
fn added_of(grant: &str, reading: FolderReading) -> Result<Vec<Candidate>, String> {
    let t = &words().app.projects.first_project;
    // A repository, or a folder inside one, is opened as itself when it is the only one; a folder of several adds each.
    let alone = reading.kind != FolderReadingKind::Folder;
    let more: Vec<Candidate> = reading
        .repositories
        .iter()
        .map(|one| {
            let unborn = one.commits == Some(false);
            Candidate {
                id: one.path.clone(),
                name: if alone { &reading.name } else { &one.name }.clone(),
                place: short_folder(&match &one.folder {
                    None => one.path.clone(),
                    Some(folder) => format!("{}/{folder}", one.path),
                }),
                facts: if unborn { t.no_commits } else { t.added }.to_owned(),
                added: Some(Added {
                    grant: grant.to_owned(),
                    path: one.path.clone(),
                    alone,
                    inside_of: (alone && one.folder.is_some()).then(|| one.name.clone()),
                    lacks: unborn.then_some(Lacks::Commit),
                }),
            }
        })
        .collect();
    if !more.is_empty() {
        return Ok(more);
    }
    // A folder that isn't a repository yet is one: git starts in it as the project is made.
    match reading.path {
        Some(path) if !alone => Ok(vec![Candidate {
            id: path.clone(),
            name: reading.name,
            place: short_folder(&path),
            facts: if reading.empty == Some(true) {
                t.empty_folder
            } else {
                t.no_git
            }
            .to_owned(),
            added: Some(Added {
                grant: grant.to_owned(),
                path,
                alone: true,
                inside_of: None,
                lacks: Some(Lacks::Git),
            }),
        }]),
        _ => Err(t.no_repository(&reading.name)),
    }
}

impl FirstProject {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, scope: &Scope) -> Rc<FirstProject> {
        let inner = State::new(
            Inner {
                look: Look::Looking,
                added: Vec::new(),
                picked: Vec::new(),
                named: None,
                making: false,
                made: false,
                error: None,
            },
            scope,
        );
        let (looking, found) = (inner.downgrade(), host.find_repositories());
        scope.detach(async move {
            let found = found.await;
            if let Some(inner) = looking.upgrade() {
                inner.update(|inner| {
                    inner.look = found.map_or(Look::Failed, |found| Look::Found(Rc::new(found)));
                });
            }
        });
        Rc::new(FirstProject {
            workspace,
            host,
            inner,
        })
    }

    /// Those added, newest first, then those found; none while they are looked for.
    pub fn candidates(&self) -> Option<Vec<Candidate>> {
        self.candidates_at(althar_words::clock::now())
    }

    pub fn candidates_at(&self, now: Timestamp) -> Option<Vec<Candidate>> {
        self.inner.read(|inner| listed(inner, now))
    }

    /// The ticked, by id, in the order they were.
    pub fn picked(&self) -> Vec<String> {
        self.inner.read(|inner| {
            let candidates = listed(inner, althar_words::clock::now());
            inner
                .picked
                .iter()
                .filter(|id| {
                    candidates
                        .as_ref()
                        .is_none_or(|all| all.iter().any(|one| one.id == **id))
                })
                .cloned()
                .collect()
        })
    }

    pub fn toggle(&self, id: &str) {
        self.inner.update(|inner| {
            if inner.picked.iter().any(|one| one == id) {
                inner.picked.retain(|one| one != id);
            } else {
                inner.picked.push(id.to_owned());
            }
        });
    }

    /// The project's name: the person's, or the first ticked one's.
    pub fn name(&self) -> String {
        self.inner.read(|inner| match &inner.named {
            Some(named) => named.clone(),
            None => chosen(inner)
                .into_iter()
                .next()
                .map(|one| one.name)
                .unwrap_or_default(),
        })
    }

    pub fn rename(&self, name: &str) {
        self.inner
            .update(|inner| inner.named = Some(name.to_owned()));
    }

    pub fn making(&self) -> bool {
        self.inner.get().making
    }

    pub fn error(&self) -> Option<String> {
        self.inner.get().error.clone()
    }

    /// Asks for a folder and adds what is in it, ticked. The system's folder picker is what the press shows, at once.
    pub fn add(&self) {
        let picked = self.host.pick_folder(PickFor::Project);
        let adding = self.adding();
        self.inner.scope().detach(async move {
            if let Some(grant) = picked.await {
                adding(grant).await;
            }
        });
    }

    /// Adds folders dropped on the window, ticked.
    pub fn add_dropped(&self, paths: &[PathBuf]) {
        let granting: Vec<_> = paths
            .iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (name, self.host.grant_dropped(path.clone()))
            })
            .collect();
        let (adding, inner) = (self.adding(), self.inner.clone());
        self.inner.scope().detach(async move {
            for (name, granted) in granting {
                match granted.await {
                    Some(grant) => adding(grant).await,
                    None => inner.update(|inner| {
                        let t = &words().app.projects.first_project;
                        inner.error = Some(t.not_a_folder(&name));
                    }),
                }
            }
        });
    }

    /// Reads a folder by its grant and adds the repositories in it, ticked.
    fn adding(&self) -> impl Fn(String) -> BoxedLocal<()> + 'static {
        let (workspace, inner) = (self.workspace.clone(), self.inner.clone());
        move |grant| {
            inner.update_if(|inner| inner.error.take().is_some());
            let (reading, inner) = (read_folder(&workspace, &grant), inner.clone());
            async move {
                let added = match reading.await {
                    Ok(reading) => added_of(&grant, reading),
                    Err(failed) => Err(failed.words()),
                };
                inner.update(|inner| match added {
                    Ok(more) => {
                        inner
                            .added
                            .retain(|one| !more.iter().any(|new| new.id == one.id));
                        for one in &more {
                            if !inner.picked.contains(&one.id) {
                                inner.picked.push(one.id.clone());
                            }
                        }
                        inner.added.splice(0..0, more);
                    }
                    Err(why) => inner.error = Some(why),
                });
            }
            .boxed_local()
        }
    }

    /// Makes the project of what is ticked; none when it couldn't, and the screen says why. The screen says it is making it
    /// before this returns.
    pub fn make(&self) -> BoxedLocal<Option<ProjectSummary>> {
        let t = &words().app.projects.first_project;
        let refuse = |why: String| {
            self.inner.update(|inner| inner.error = Some(why));
            async { None }.boxed_local()
        };
        let (busy, chosen) = self
            .inner
            .read(|inner| (inner.making || inner.made, chosen(inner)));
        if busy {
            return async { None }.boxed_local();
        }
        if chosen.is_empty() {
            return refuse(t.nothing_ticked.to_owned());
        }
        if chosen.len() > 1
            && let Some((name, of)) = chosen
                .iter()
                .find_map(|one| Some((&one.name, one.added.as_ref()?.inside_of.as_ref()?)))
        {
            return refuse(t.inside(name, of));
        }
        let name = Some(self.name().trim().to_owned()).filter(|name| !name.is_empty());
        self.inner.update(|inner| {
            inner.error = None;
            inner.making = true;
        });
        let making = make(self.workspace.clone(), self.host.clone(), chosen, name);
        let (inner, workspace) = (self.inner.clone(), self.workspace.clone());
        async move {
            let made = making.await;
            if made.is_ok() {
                let read = keys::projects();
                let _ = workspace.reads().fetch_since(&read, Lane::Immediate).await;
            }
            inner.update(|inner| {
                inner.making = false;
                match made {
                    Ok(made) => {
                        inner.made = true;
                        Some(made)
                    }
                    Err(why) => {
                        inner.error = Some(why);
                        None
                    }
                }
            })
        }
        .boxed_local()
    }
}

/// Grants and reads what was found, makes ready what isn't, and opens the project; or why it couldn't, in words.
async fn make(
    workspace: Rc<Workspace>,
    host: Hosted,
    chosen: Vec<Candidate>,
    name: Option<String>,
) -> Result<ProjectSummary, String> {
    let t = &words().app.projects.first_project;
    let said = |failed: Failed| failed.words();
    // Each found one is granted now, and read for its root, as the runtime names it.
    let mut repositories = Vec::new();
    for candidate in chosen {
        repositories.push(match candidate.added {
            Some(added) => added,
            None => {
                let grant = host
                    .grant_found(&candidate.id)
                    .await
                    .ok_or_else(|| t.unopened(&candidate.name))?;
                let reading = read_folder(&workspace, &grant).await.map_err(said)?;
                let root = (reading.kind == FolderReadingKind::Repository)
                    .then(|| reading.repositories.into_iter().next())
                    .flatten()
                    .ok_or_else(|| t.not_a_repository(&candidate.name))?;
                Added {
                    grant,
                    path: root.path,
                    alone: true,
                    inside_of: None,
                    lacks: (root.commits == Some(false)).then_some(Lacks::Commit),
                }
            }
        });
    }
    // What isn't ready to be a project's repository is made so: git, or a first commit, each where it is.
    for repository in repositories.iter_mut().filter(|one| one.lacks.is_some()) {
        repository.path = workspace
            .calls()
            .call::<calls::PrepareFolder>(PrepareFolderPayload {
                command_id: command_id(),
                grant: repository.grant.clone(),
                path: Some(repository.path.clone()),
                ..Default::default()
            })
            .await
            .map_err(said)?
            .path;
    }
    // One repository added as itself opens as the folder it was, a package of a monorepo included.
    let several = !(repositories.len() == 1 && repositories[0].alone);
    workspace
        .calls()
        .call::<calls::OpenProject>(OpenProjectPayload {
            command_id: command_id(),
            grant: repositories[0].grant.clone(),
            name,
            repositories: several.then(|| {
                repositories
                    .iter()
                    .map(|one| OpenProjectPayloadRepository {
                        grant: one.grant.clone(),
                        path: one.path.clone(),
                        ..Default::default()
                    })
                    .collect()
            }),
            ..Default::default()
        })
        .await
        .map_err(said)
}
