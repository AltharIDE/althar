//! Where a project's artifacts go in git (the renderer's `ArtifactsGroup.tsx`): the folder Save to repo puts one in
//! unless someone picks somewhere else, how they go in, and whether each new version is committed. The first save sets
//! it; here it changes, as any setting does, at once.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Workspace, command_id};
use althar_contract::{
    ArtifactsHome, ArtifactsHow, ArtifactsPlace, Lane, ProjectRepository, RepositoryFolders,
    SetArtifactsHomePayload, SetArtifactsHomePayloadHome, calls,
};

use crate::data::in_turn::InTurn;
use crate::model::Scope;

/// A folder an artifact could go in, as the list of places names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceOption {
    pub value: String,
    pub label: String,
}

/// A repository, and the folders in it as they are read.
#[derive(Clone, Copy, Debug)]
pub struct FoldersOf<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub folders: &'a [String],
}

fn value_of(repository_id: &str, folder: &str) -> String {
    format!("{repository_id}:{folder}")
}

/// The folders an artifact could go in: each repository's root and its folders two deep, as `kiln/design/`.
pub fn places_of(repositories: &[FoldersOf<'_>]) -> Vec<PlaceOption> {
    let deep = |folder: &str| folder.split('/').filter(|part| !part.is_empty()).count();
    let place = |one: &FoldersOf<'_>, folder: &str| PlaceOption {
        value: value_of(one.id, folder),
        label: format!("{}/{folder}", one.name),
    };
    let mut places = Vec::new();
    for one in repositories {
        places.push(place(one, ""));
        places.extend(
            one.folders
                .iter()
                .filter(|folder| deep(folder) <= 2)
                .map(|folder| place(one, folder)),
        );
    }
    places
}

/// What changes of the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The folder, as the list names it.
    Place(String),
    How(ArtifactsHow),
    Follow(bool),
}

/// What the rows draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactsShown {
    pub places: Vec<PlaceOption>,
    pub value: Option<String>,
    pub how: ArtifactsHow,
    pub follow: bool,
    /// Whether there is a place to say how for: one set, or one guessed.
    pub known: bool,
}

pub struct ArtifactsModel {
    workspace: Rc<Workspace>,
    project_id: String,
    place: Watch<ArtifactsPlace>,
    folders: RefCell<Vec<(String, Watch<RepositoryFolders>)>>,
    queue: InTurn,
    scope: Scope,
}

impl ArtifactsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> Rc<ArtifactsModel> {
        let told = scope.clone();
        let read = keys::artifacts_place(project_id);
        Rc::new(ArtifactsModel {
            place: workspace.reads().watch(&read, true, move || told.changed()),
            folders: RefCell::default(),
            queue: InTurn::new(scope),
            scope: scope.clone(),
            project_id: project_id.to_owned(),
            workspace,
        })
    }

    /// Watches the folders of the repositories it has, and of no others.
    fn read_folders(&self, repositories: &[ProjectRepository]) {
        let mut kept = self.folders.borrow_mut();
        kept.retain(|(id, _)| repositories.iter().any(|one| one.id == *id));
        for one in repositories {
            if kept.iter().any(|(id, _)| *id == one.id) {
                continue;
            }
            let told = self.scope.clone();
            let read = keys::repository_folders(&self.project_id, &one.id);
            let watch = self
                .workspace
                .reads()
                .watch(&read, true, move || told.changed());
            kept.push((one.id.clone(), watch));
        }
    }

    /// Where they go: as set, else as guessed.
    fn home(&self) -> (Option<ArtifactsHome>, bool) {
        let Some(place) = self.place.data() else {
            return (None, false);
        };
        if let Some(home) = &place.home {
            return (Some(home.clone()), true);
        }
        let guess = place.guess.as_ref().map(|guess| ArtifactsHome {
            folder: guess.folder.clone(),
            follow: guess.follow,
            how: guess.how,
            repository: guess.repository.clone(),
            repository_id: guess.repository_id.clone(),
            extra: Default::default(),
        });
        (guess, false)
    }

    pub fn shown(&self, repositories: &[ProjectRepository]) -> ArtifactsShown {
        self.read_folders(repositories);
        let folders: Vec<_> = {
            let kept = self.folders.borrow();
            repositories
                .iter()
                .map(|one| {
                    kept.iter()
                        .find(|(id, _)| *id == one.id)
                        .and_then(|(_, watch)| watch.data())
                })
                .collect()
        };
        let named: Vec<FoldersOf<'_>> = repositories
            .iter()
            .zip(&folders)
            .map(|(one, folders)| FoldersOf {
                id: &one.id,
                name: &one.name,
                folders: folders.as_ref().map_or(&[], |read| read.folders.as_slice()),
            })
            .collect();
        let (home, set) = self.home();
        ArtifactsShown {
            places: places_of(&named),
            value: home
                .as_ref()
                .filter(|_| set)
                .map(|home| value_of(&home.repository_id, &home.folder)),
            how: home.as_ref().map_or(ArtifactsHow::Pr, |home| home.how),
            follow: home.as_ref().is_none_or(|home| home.follow),
            known: home.is_some(),
        }
    }

    /// Sets the place at once; the runtime's word follows, and what fails is read again.
    pub fn set(&self, change: &Change, repositories: &[ProjectRepository]) {
        let mut next = match (self.home().0, change) {
            (Some(home), _) => home,
            (None, Change::Place(_)) => ArtifactsHome {
                folder: String::new(),
                follow: true,
                how: ArtifactsHow::Pr,
                repository: String::new(),
                repository_id: String::new(),
                extra: Default::default(),
            },
            (None, _) => return,
        };
        match change {
            Change::Place(value) => {
                let Some((repository, folder)) = value.split_once(':') else {
                    return;
                };
                (next.repository_id, next.folder) = (repository.to_owned(), folder.to_owned());
            }
            Change::How(how) => next.how = *how,
            Change::Follow(follow) => next.follow = *follow,
        }
        if let Some(one) = repositories.iter().find(|one| one.id == next.repository_id) {
            next.repository.clone_from(&one.name);
        }
        let read = keys::artifacts_place(&self.project_id);
        let shown = next.clone();
        self.workspace
            .reads()
            .set(&read.key, move |was: Option<&ArtifactsPlace>| {
                Some(ArtifactsPlace {
                    home: Some(shown),
                    guess: was.and_then(|was| was.guess.clone()),
                    ..Default::default()
                })
            });
        let (workspace, project_id) = (self.workspace.clone(), self.project_id.clone());
        self.queue.then(move || async move {
            let kept = workspace
                .calls()
                .call::<calls::SetArtifactsHome>(SetArtifactsHomePayload {
                    command_id: command_id(),
                    project_id,
                    home: Some(SetArtifactsHomePayloadHome {
                        folder: next.folder,
                        follow: next.follow,
                        how: next.how,
                        repository_id: next.repository_id,
                        extra: Default::default(),
                    }),
                    extra: Default::default(),
                })
                .await;
            if kept.is_err() {
                workspace
                    .reads()
                    .invalidate(&read.key, Again::Shown, Lane::Immediate);
            }
        });
    }
}
