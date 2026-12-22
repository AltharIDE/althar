//! Save to repo, in an artifact's head (`SaveCanvas.tsx`, ADR-104): where it is saved, or that it is saving or failed;
//! opened, the project's place for artifacts (Althar's pick, before the first save) with the tree for somewhere else.
//! Saving shows at once, the canvas saying it is saving before the runtime has read the press; its commit follows, and
//! the canvas says how it went. The project's place, how and when are its setting, a press away in Settings.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::reads::{Again, ReadKey, Watch, keys};
use althar_client::{Failed, Workspace, command_id};
use althar_contract::{
    ArtifactsHow, ArtifactsPlace, CanvasDetail, CanvasSaved, CanvasSavedState, CanvasSummary, Lane,
    ProjectRepository, RepositoryFolders, SaveCanvasPayload, StopSavingCanvasPayload, calls,
};
use althar_words::words;
use futures_lite::future::BoxedLocal;

use super::model::canvas;
use crate::model::Scope;

/// Where the project's artifacts go: as set, or Althar's pick with why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub repository_id: String,
    pub repository: String,
    pub folder: String,
    pub how: ArtifactsHow,
    pub follow: bool,
    pub why: Option<String>,
}

/// Where someone asked an artifact to go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAt {
    pub repository_id: String,
    pub path: String,
    /// The project's artifacts go there from now on.
    pub make_home: bool,
}

/// What the open popover draws, once the place and the repositories are read.
pub struct SaveShown {
    pub home: Option<Home>,
    /// No place is set yet: the first save sets it.
    pub first: bool,
    pub repositories: Rc<Vec<ProjectRepository>>,
    /// The folders of the repository its tree shows, once they are read.
    pub folders: Option<Rc<RepositoryFolders>>,
}

/// The project's rule for its artifacts, in a few words: "A pull request of its own, a commit each version".
pub fn rule_of(how: ArtifactsHow, follow: bool) -> String {
    let text = &words().app.projects.save_canvas;
    let place = match how {
        ArtifactsHow::Pr => text.pr,
        _ => text.main,
    };
    text.rule(place, if follow { text.follow } else { text.once })
}

/// A canvas's summary as saving it makes it at once: saving to the place asked, the commit to follow.
pub fn saving_of(
    summary: &CanvasSummary,
    at: &SaveAt,
    repository: &str,
    home: &Home,
) -> CanvasSummary {
    let was = summary.saved.as_ref();
    CanvasSummary {
        saved: Some(CanvasSaved {
            repository_id: at.repository_id.clone(),
            repository: repository.to_owned(),
            path: at.path.clone(),
            how: home.how,
            follow: home.follow,
            version: was.and_then(|was| was.version),
            commit: was.and_then(|was| was.commit.clone()),
            pull_request: was.and_then(|was| was.pull_request.clone()),
            state: CanvasSavedState::Saving,
            problem: None,
            extra: Default::default(),
        }),
        ..summary.clone()
    }
}

/// Saving one of a project's canvases.
pub struct SaveModel {
    workspace: Rc<Workspace>,
    project_id: String,
    canvas_id: String,
    place: Watch<ArtifactsPlace>,
    repositories: Watch<Vec<ProjectRepository>>,
    /// The repository its tree shows, where the person picked one.
    tree: RefCell<Option<String>>,
    folders: RefCell<Option<(String, Watch<RepositoryFolders>)>>,
    open: Cell<bool>,
    scope: Scope,
}

impl SaveModel {
    /// Reads the place as the canvas shows, so Save to repo opens on it at once; `open` as it was opened to be saved.
    pub fn new(
        workspace: Rc<Workspace>,
        summary: &CanvasSummary,
        open: bool,
        scope: &Scope,
    ) -> SaveModel {
        let project_id = summary.project_id.clone();
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        SaveModel {
            place: reads.watch(&keys::artifacts_place(&project_id), true, told()),
            repositories: reads.watch(&keys::repositories(&project_id), true, told()),
            project_id,
            canvas_id: summary.id.clone(),
            tree: RefCell::default(),
            folders: RefCell::default(),
            open: Cell::new(open),
            scope: scope.clone(),
            workspace,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    pub fn set_open(&self, open: bool) {
        self.open.set(open);
        self.scope.changed();
    }

    /// Shows another repository's tree.
    pub fn show_tree(&self, repository_id: &str) {
        *self.tree.borrow_mut() = Some(repository_id.to_owned());
        self.scope.changed();
    }

    fn home(&self) -> Option<Home> {
        let place = self.place.data()?;
        if let Some(home) = &place.home {
            return Some(Home {
                repository_id: home.repository_id.clone(),
                repository: home.repository.clone(),
                folder: home.folder.clone(),
                how: home.how,
                follow: home.follow,
                why: None,
            });
        }
        place.guess.as_ref().map(|guess| Home {
            repository_id: guess.repository_id.clone(),
            repository: guess.repository.clone(),
            folder: guess.folder.clone(),
            how: guess.how,
            follow: guess.follow,
            why: Some(guess.why.clone()),
        })
    }

    /// What it draws open; none until what it needs is read. The folders of the repository its tree shows are read while
    /// it is open, and no others.
    pub fn shown(&self, summary: &CanvasSummary) -> Option<SaveShown> {
        let (place, repositories) = (self.place.data()?, self.repositories.data()?);
        let home = self.home();
        let shows = (self.tree.borrow().clone())
            .or_else(|| {
                summary
                    .saved
                    .as_ref()
                    .map(|saved| saved.repository_id.clone())
            })
            .or_else(|| home.as_ref().map(|home| home.repository_id.clone()))
            .or_else(|| repositories.first().map(|one| one.id.clone()));
        let mut folders = self.folders.borrow_mut();
        match shows.filter(|_| self.open.get()) {
            Some(id) if folders.as_ref().is_none_or(|(of, _)| *of != id) => {
                let told = self.scope.clone();
                let read = keys::repository_folders(&self.project_id, &id);
                let watch = (self.workspace.reads()).watch(&read, true, move || told.changed());
                *folders = Some((id, watch));
            }
            Some(_) => {}
            None => *folders = None,
        }
        Some(SaveShown {
            first: place.home.is_none(),
            home,
            folders: folders.as_ref().and_then(|(_, watch)| watch.data()),
            repositories,
        })
    }

    /// Shows the canvas as `next` has it at once, in its panel and in the project's list; the runtime's word follows on
    /// the feed.
    fn show(&self, next: impl Fn(&CanvasSummary) -> CanvasSummary) {
        let reads = self.workspace.reads();
        reads.set(
            &canvas(&self.canvas_id).key,
            |was: Option<&CanvasDetail>| {
                was.map(|was| CanvasDetail {
                    summary: next(&was.summary),
                    ..was.clone()
                })
            },
        );
        reads.set(&self.list(), |was: Option<&Vec<CanvasSummary>>| {
            was.map(|was| {
                (was.iter())
                    .map(|one| {
                        if one.id == self.canvas_id {
                            next(one)
                        } else {
                            one.clone()
                        }
                    })
                    .collect()
            })
        });
    }

    fn list(&self) -> ReadKey {
        ReadKey::new("canvases").and(&self.project_id)
    }

    /// What failed comes back as the canvas was, read again, and its button says so.
    fn settle(&self, sending: BoxedLocal<Result<(), Failed>>) {
        let workspace = self.workspace.clone();
        let read = [canvas(&self.canvas_id).key, self.list()];
        self.scope.detach(async move {
            if sending.await.is_err() {
                for key in read {
                    (workspace.reads()).invalidate(&key, Again::Shown, Lane::Immediate);
                }
            }
        });
    }

    /// Saves it there, at once, and closes.
    pub fn save(&self, at: &SaveAt) {
        // With no place set nor guessed, as a first save has it: a pull request of its own, each version after it too.
        let home = self.home().unwrap_or(Home {
            repository_id: at.repository_id.clone(),
            repository: String::new(),
            folder: String::new(),
            how: ArtifactsHow::Pr,
            follow: true,
            why: None,
        });
        let named = self.repositories.data().and_then(|all| {
            let one = all.iter().find(|one| one.id == at.repository_id)?;
            Some(one.name.clone())
        });
        let repository = named.unwrap_or_else(|| home.repository.clone());
        self.show(|summary| saving_of(summary, at, &repository, &home));
        self.set_open(false);
        let sending = self
            .workspace
            .calls()
            .call::<calls::SaveCanvas>(SaveCanvasPayload {
                canvas_id: self.canvas_id.clone(),
                command_id: command_id(),
                repository_id: at.repository_id.clone(),
                path: at.path.clone(),
                how: home.how,
                follow: home.follow,
                make_home: at.make_home.then_some(true),
                extra: Default::default(),
            });
        self.settle(sending);
    }

    /// Stops keeping it in the repository, at once, and closes.
    pub fn stop(&self) {
        self.show(|summary| CanvasSummary {
            saved: None,
            ..summary.clone()
        });
        self.set_open(false);
        let payload = StopSavingCanvasPayload {
            canvas_id: self.canvas_id.clone(),
            command_id: command_id(),
            extra: Default::default(),
        };
        let sending = (self.workspace.calls()).call::<calls::StopSavingCanvas>(payload);
        self.settle(sending);
    }
}
