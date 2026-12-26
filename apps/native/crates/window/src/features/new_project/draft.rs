//! A project before it is made (the renderer's `features/newProject/draft.ts`): what its own tab holds, in the window's
//! tabs beside the projects', until it is made or the tab closes. Its id is made now, so its mark is drawn from it as it
//! is named. One draft a window, kept for this launch only; a read that ends after its tab closed changes nothing shown.
//!
//! Its code comes in one of three ways: repositories cloned from a code host, one or several, folders on this computer,
//! or a new repository, placed in a folder the person chose and named after the project. A folder needn't be a repository
//! yet: one with no git gets it as the project is made, and one with no commit its first. Where its code lives, a
//! repository only here can be put on a connected host as it is made; and its issues can go to a tracker, or its host's
//! own.
//!
//! Create does each part in turn, and keeps what each did as it goes: a clone becomes a folder like any other, a folder
//! made ready is ready, one put on a host has its remote. A part that fails stops it, with a line where it belongs; Create
//! again picks up from there, and nothing is cloned, made or put on a host twice.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::LazyLock;

use althar_client::elsewhere::model::WslFolder;
use althar_client::reads::keys;
use althar_client::{Failed, Workspace, command_id, new_project_id, refusal_of};
use althar_contract::{
    CloneRepositoryPayload, CloneRepositoryPayloadFrom, CloneRepositoryPayloadFromConnectionId,
    CloneRepositoryPayloadFromUrl, FolderReading, FolderReadingKind, GrantWorkspaceFolderPayload,
    Lane, MakeRepositoryPayload, OpenProjectPayload, OpenProjectPayloadRepository,
    PlaceRepositoryPayload, PrepareFolderPayload, ProjectInk, ProjectSummary, ProjectTracker,
    PublishRepositoryPayload, PublishRepositoryPayloadAt, PublishRepositoryPayloadAtGrant,
    ReadFolderPayload, RepositoryOwner, SetProjectTrackerPayload, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use icu_normalizer::DecomposingNormalizerBorrowed;
use regex::Regex;

use crate::host::{ClonePlace, FoundRepository, Hosted};
use crate::model::{Scope, State};
use crate::shared::repositories::folders::Folders;
use crate::shared::repositories::host_repositories::{CloneChoice, same_repository};
use crate::shared::repositories::projects_here::CloneFrom;
use crate::shared::repositories::remotes::remote_of;
use crate::shared::words::short_folder;

/// What git a folder has, as reading it said: ready to be a project's, none yet, or no commit yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderGit {
    Ready,
    None,
    Unborn,
}

/// Which way its code comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    Clone,
    Folder,
    New,
}

/// A project, by its id and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// A repository added, as the runtime read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftFolder {
    /// Its root on this computer, as the runtime names it: what the project is made with, and its key here.
    pub path: String,
    /// The grant of the folder it came from.
    pub grant: String,
    pub name: String,
    /// Where it is, as the person knows the place.
    pub place: String,
    /// Its first remote, without any password in it.
    pub remote: Option<String>,
    /// The project whose folder it is already, as reading it said.
    pub project: Option<Named>,
    /// A project removed from Althar whose folder it was, as reading it said: what Create brings back, chosen alone.
    pub removed: Option<Named>,
    /// The host's id for it, when it was added from what was found.
    pub found: Option<String>,
    /// What git it has; made ready as the project is made.
    pub git: FolderGit,
    /// A folder with no git: whether it has nothing in it.
    pub empty: bool,
    /// The way that brought it: chosen (`Folder`), or cloned or made new as the project was being made, kept for Create
    /// again.
    pub came: Way,
    /// Cloned: the choice it was cloned for, by its id, so Create again clones only those it hasn't yet.
    pub clone: Option<String>,
}

/// A new repository, placed but not made: in the folder the person chose, by its grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshRepository {
    pub grant: String,
    pub name: String,
    pub path: String,
    pub place: String,
}

/// A folder being read: its name and where it is, and the host's id, where they are known before it is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub key: u64,
    pub name: Option<String>,
    pub place: Option<String>,
    pub found: Option<String>,
}

/// Where a repository only on this computer goes as the project is made: a new one on a connected host, or nowhere.
#[derive(Clone, Debug, PartialEq)]
pub enum DraftHome {
    Here,
    Host {
        connection_id: String,
        /// None for the first it may make one in.
        owner: Option<RepositoryOwner>,
        /// None for the project's own name, as a folder is named.
        name: Option<String>,
        private: bool,
    },
}

/// Where its issues go: nowhere yet, its code host's own, or a tracker connected and where on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftIssues {
    None,
    Host,
    Tracker {
        connection_id: String,
        container: Option<Named>,
    },
}

/// How a part of making it is going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepState {
    #[default]
    Idle,
    Waiting,
    Doing,
    Done,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DraftSteps {
    pub source: StepState,
    pub home: StepState,
    pub issues: StepState,
}

/// What puts right what stopped it: Althar let in to a folder; a folder that is a project already, opened; a host's
/// single sign-on, signed in to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftFix {
    Access,
    Open(Named),
    Sso(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftError {
    pub said: String,
    pub fix: Option<DraftFix>,
}

impl DraftError {
    fn said(said: impl Into<String>) -> DraftError {
        DraftError {
            said: said.into(),
            fix: None,
        }
    }
}

/// A folder chosen on this PC that is in a WSL distro: offered as a project in that distro, where its tasks, git and
/// terminals run beside it, rather than read here through Windows' share. By what the app says of it, and its grant here,
/// which keeping it on this PC reads it by.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftWsl {
    pub folder: WslFolder,
    pub grant: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// The project's id, made now.
    pub id: String,
    pub name: String,
    /// The ink the person chose; none for the runtime's pick, shown as it would be.
    pub ink: Option<ProjectInk>,
    /// Which way its code comes in; none for the one the page starts on.
    pub way: Option<Way>,
    pub folders: Vec<DraftFolder>,
    /// A folder chosen in a WSL distro, offered as a project there: one at a time, the last chosen.
    pub wsl: Option<DraftWsl>,
    /// A new repository it starts with, made as it is; one at most, as it is named after the project.
    pub fresh: Option<FreshRepository>,
    pub reading: Vec<Reading>,
    /// The repositories chosen to clone, in the order chosen: each cloned as the project is made, into one place.
    pub clones: Vec<CloneChoice>,
    /// What finds a repository to clone, as typed.
    pub query: String,
    /// Where a clone goes, chosen by the person; none for the usual place.
    pub clone_into: Option<ClonePlace>,
    /// None for the first code host connected, else here.
    pub home: Option<DraftHome>,
    /// None for what fits what is chosen.
    pub issues: Option<DraftIssues>,
    pub creating: bool,
    pub steps: DraftSteps,
    /// Made: its tab is the project's now, and stays only until the window has gone there.
    pub made: bool,
    /// Its tab closed: what still runs shows nothing, and opens nothing.
    pub closed: bool,
    /// What went wrong last: reading a folder, or making the project.
    pub error: Option<DraftError>,
    /// What is wrong with the new repository's name or owner on its host, said there.
    pub home_error: Option<String>,
    /// How many folders were read, which tells each being read apart.
    reads: u64,
}

impl Draft {
    /// A new draft, made now.
    pub fn new() -> Draft {
        Draft::with_id(new_project_id())
    }

    pub fn with_id(id: impl Into<String>) -> Draft {
        Draft {
            id: id.into(),
            name: String::new(),
            ink: None,
            way: None,
            folders: Vec::new(),
            wsl: None,
            fresh: None,
            reading: Vec::new(),
            clones: Vec::new(),
            query: String::new(),
            clone_into: None,
            home: None,
            issues: None,
            creating: false,
            steps: DraftSteps::default(),
            made: false,
            closed: false,
            error: None,
            home_error: None,
            reads: 0,
        }
    }

    /// The folders one way brought.
    pub fn brought(&self, way: Way) -> impl Iterator<Item = &DraftFolder> {
        self.folders.iter().filter(move |folder| folder.came == way)
    }

    /// Where a repository chosen was cloned to, once it is.
    pub fn cloned(&self, id: &str) -> Option<&DraftFolder> {
        self.brought(Way::Clone)
            .find(|folder| folder.clone.as_deref() == Some(id))
    }
}

impl Default for Draft {
    fn default() -> Draft {
        Draft::new()
    }
}

/// The repository put on a host as the project is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Publish {
    pub connection_id: String,
    /// None while where it can go is read: Create reads it, and waits.
    pub owner: Option<RepositoryOwner>,
    pub name: String,
    pub private: bool,
}

/// What making it will do, worked out from the draft and what is connected: the repository put on a host, none where it
/// stays here, and where its issues go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftPlan {
    pub publish: Option<Publish>,
    pub tracker: Option<ProjectTracker>,
}

/// The folder a new repository named after the project gets, as the runtime names it (`slugify`, the kit's
/// `repositoryFolder`): northwind-ops, for Northwind Ops.
pub fn repository_folder(name: &str) -> String {
    static MARKS: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\p{M}").ok());
    let apart = DecomposingNormalizerBorrowed::new_nfkd().normalize(name);
    let plain = match MARKS.as_ref() {
        Some(marks) => marks.replace_all(&apart, "").into_owned(),
        None => apart.into_owned(),
    };
    let mut slug = String::new();
    for letter in plain.to_lowercase().chars() {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() {
            slug.push(letter);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(48);
    slug.trim_end_matches('-').to_owned()
}

/// A repository's own name, as a clone of it is named: api for org/api.git.
fn name_of(remote: &str) -> &str {
    let last = remote.rsplit('/').next().unwrap_or(remote);
    last.strip_suffix(".git").unwrap_or(last)
}

/// A path's last folder, on either system.
fn last_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The folder each repository chosen is cloned into, by its id, no two the same: one cloned already keeps the folder it
/// has; the rest, in the order chosen, take their own name where it is free, else their owner's and their own (org-b-api
/// beside api), else that with a number, the first free.
pub fn clone_folders(clones: &[CloneChoice], kept: &[DraftFolder]) -> Vec<(String, String)> {
    let mut folders: Vec<(String, String)> = kept
        .iter()
        .filter(|folder| folder.came == Way::Clone)
        .filter_map(|folder| Some((folder.clone.clone()?, last_of(&folder.path).to_owned())))
        .filter(|(id, _)| clones.iter().any(|clone| clone.id == *id))
        .collect();
    let mut taken: HashSet<String> = folders
        .iter()
        .map(|(_, name)| name.to_lowercase())
        .collect();
    for clone in clones {
        if folders.iter().any(|(id, _)| *id == clone.id) {
            continue;
        }
        let name = name_of(&clone.remote).to_owned();
        let owner = clone
            .remote
            .rsplit_once('/')
            .map(|(owner, _)| owner.replace('/', "-"))
            .unwrap_or_default();
        let prefixed = if owner.is_empty() {
            name.clone()
        } else {
            format!("{owner}-{name}")
        };
        let folder = [name, prefixed.clone()]
            .into_iter()
            .chain((2..).map(|at| format!("{prefixed}-{at}")))
            .find(|one| !taken.contains(&one.to_lowercase()))
            .unwrap_or(prefixed);
        taken.insert(folder.to_lowercase());
        folders.push((clone.id.clone(), folder));
    }
    folders
}

/// The project removed from Althar that Create brings back rather than make a new one: where the folders chosen are that
/// project's and nothing else, as reading them said. None where Create makes a new project.
pub fn back_of(draft: &Draft) -> Option<Named> {
    if draft.way.unwrap_or(Way::Folder) != Way::Folder || !draft.reading.is_empty() {
        return None;
    }
    let first = draft.brought(Way::Folder).next()?;
    let removed = first.removed.clone()?;
    draft
        .brought(Way::Folder)
        .all(|folder| {
            folder.grant == first.grant
                && folder
                    .removed
                    .as_ref()
                    .is_some_and(|one| one.id == removed.id)
        })
        .then_some(removed)
}

/// What a refusal says, and what puts it right, where something does.
pub fn error_of(failure: &Failed) -> DraftError {
    let refusal = refusal_of(failure.error());
    let refused = |name: &str, why: &str| {
        refusal
            .as_ref()
            .is_some_and(|one| one.name == name && one.why.as_deref() == Some(why))
    };
    DraftError {
        said: failure.words(),
        fix: if refused("FolderRefused", "unreadable") {
            Some(DraftFix::Access)
        } else if refused("CloneRefused", "sso") {
            Some(DraftFix::Sso(failure.error().detail.clone()))
        } else {
            None
        },
    }
}

/// The folders a reading adds, with what git each has; or what is wrong with it, in words.
pub fn folders_of(
    reading: FolderReading,
    grant: &str,
    shown: &Reading,
) -> Result<Vec<DraftFolder>, String> {
    // A folder inside a repository isn't one of a project's folders: the repository itself is what's added.
    if reading.kind == FolderReadingKind::Inside
        && let Some(inside) = reading.repositories.first()
    {
        return Err(words().app.projects.draft.inside_repository(&inside.name));
    }
    let project = reading.project.map(|one| Named {
        id: one.id,
        name: one.name,
    });
    // A project removed from Althar there comes back whole, however many repositories it is read as.
    let removed = reading.removed.map(|one| Named {
        id: one.id,
        name: one.name,
    });
    // A folder with no repository in it gets git as the project is made.
    if reading.kind == FolderReadingKind::Folder && reading.repositories.is_empty() {
        let place = match &reading.path {
            Some(path) => short_folder(path),
            None => shown.place.clone().unwrap_or_else(|| reading.name.clone()),
        };
        return Ok(vec![DraftFolder {
            path: reading.path.unwrap_or_else(|| grant.to_owned()),
            grant: grant.to_owned(),
            name: reading.name,
            place,
            remote: None,
            project,
            removed,
            found: shown.found.clone(),
            git: FolderGit::None,
            empty: reading.empty == Some(true),
            came: Way::Folder,
            clone: None,
        }]);
    }
    let alone = reading.kind == FolderReadingKind::Repository;
    Ok(reading
        .repositories
        .into_iter()
        .map(|found| DraftFolder {
            // One that was found is where the host said it is, as the person knows the place.
            place: shown
                .place
                .clone()
                .filter(|_| alone)
                .unwrap_or_else(|| short_folder(&found.path)),
            path: found.path,
            grant: grant.to_owned(),
            name: found.name,
            remote: found.remote,
            project: project.clone().filter(|_| alone),
            removed: removed.clone(),
            found: shown.found.clone().filter(|_| alone),
            git: if found.commits == Some(false) {
                FolderGit::Unborn
            } else {
                FolderGit::Ready
            },
            empty: false,
            came: Way::Folder,
            clone: None,
        })
        .collect())
}

/// What is done to the draft that needs the runtime or the host: its folders added and read, and the project made. A
/// folder still being granted or read is shown as being read at once, so Create waits for it.
#[derive(Clone)]
pub struct Drafting {
    workspace: Rc<Workspace>,
    folders: Folders,
    host: Hosted,
    scope: Scope,
    pub draft: State<Draft>,
}

impl Drafting {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, draft: Draft, scope: &Scope) -> Drafting {
        Drafting {
            folders: Folders::of(&workspace, host.clone()),
            host,
            workspace,
            scope: scope.clone(),
            draft: State::new(draft, scope),
        }
    }

    /// Shows a folder as being read, before it is granted; what it is shown as.
    fn begin(&self, shown: Reading) -> Reading {
        self.draft.update(|draft| {
            draft.reads += 1;
            let reading = Reading {
                key: draft.reads,
                ..shown
            };
            draft.error = None;
            draft.reading.push(reading.clone());
            reading
        })
    }

    /// It is read, or couldn't be: no longer shown as being read, and what came of it.
    fn finish(&self, reading: &Reading, next: impl FnOnce(&mut Draft)) {
        self.draft.update(|draft| {
            draft.reading.retain(|one| one.key != reading.key);
            next(draft);
        });
    }

    fn read_folder(&self, grant: &str) -> BoxedLocal<Result<FolderReading, Failed>> {
        self.workspace
            .calls()
            .call::<calls::ReadFolder>(ReadFolderPayload {
                grant: grant.to_owned(),
                ..Default::default()
            })
    }

    /// Reads a granted folder into the draft: its repository, each one directly inside it, or the folder, to get git.
    async fn read(&self, reading: Reading, grant: String) {
        let read = match self.read_folder(&grant).await {
            Ok(read) => folders_of(read, &grant, &reading).map_err(DraftError::said),
            Err(failure) => Err(error_of(&failure)),
        };
        self.finish(&reading, |draft| match read {
            Ok(folders) => {
                for one in folders {
                    if !draft.folders.iter().any(|kept| kept.path == one.path) {
                        draft.folders.push(one);
                    }
                }
            }
            Err(error) => draft.error = Some(error),
        });
    }

    /// Takes a folder granted: one in a WSL distro is offered as a project there, in place of the last offered; any other
    /// is read. The app says which, on Windows alone; a window on another workspace has none of this PC's folders.
    async fn take(&self, reading: Reading, grant: String) {
        let Some(folder) = self.host.wsl_folder(&grant) else {
            return self.read(reading, grant).await;
        };
        self.finish(&reading, |draft| {
            draft.way = Some(Way::Folder);
            draft.wsl = Some(DraftWsl { folder, grant });
        });
    }

    /// Takes each folder granted, all read at once.
    fn take_each(&self, grants: Vec<String>) {
        for grant in grants {
            let (this, reading) = (self.clone(), self.begin(Reading::default()));
            self.scope
                .detach(async move { this.take(reading, grant).await });
        }
    }

    /// Grants a folder, then takes it, shown as being read from the start.
    fn add(&self, grant: BoxedLocal<Option<String>>, shown: Reading, refused: String) {
        let (this, reading) = (self.clone(), self.begin(shown));
        self.scope.detach(async move {
            match grant.await {
                Some(grant) => this.take(reading, grant).await,
                None => this.finish(&reading, |draft| {
                    draft.error = Some(DraftError::said(refused));
                }),
            }
        });
    }

    /// Asks for folders, several at once, and adds what is in each. The system's picker is what the press shows.
    pub fn choose(&self) {
        let (this, picked) = (self.clone(), self.folders.pick());
        self.scope
            .detach(async move { this.take_each(picked.await) });
    }

    /// Asks for another folder in place of one; it stays where the person cancels.
    pub fn replace(&self, path: &str) {
        let (this, picked, path) = (self.clone(), self.folders.pick(), path.to_owned());
        self.scope.detach(async move {
            let grants = picked.await;
            if grants.is_empty() {
                return;
            }
            this.draft
                .update(|draft| draft.folders.retain(|folder| folder.path != path));
            this.take_each(grants);
        });
    }

    /// The folder in WSL offered, kept on this PC after all: read here, through Windows' share, as any folder is, shown
    /// as being read at once, in the offer's place.
    pub fn keep_here(&self) {
        let Some(offered) = self.draft.read(|draft| draft.wsl.clone()) else {
            return;
        };
        let (this, reading) = (
            self.clone(),
            self.begin(Reading {
                name: Some(offered.folder.name),
                ..Reading::default()
            }),
        );
        self.draft.update(|draft| draft.wsl = None);
        self.scope
            .detach(async move { this.read(reading, offered.grant).await });
    }

    /// The folder in WSL offered, let go, and another asked for in its place; it stays where the person cancels.
    pub fn choose_again(&self) {
        let (this, picked) = (self.clone(), self.folders.pick());
        self.scope.detach(async move {
            let grants = picked.await;
            if grants.is_empty() {
                return;
            }
            this.draft.update(|draft| draft.wsl = None);
            this.take_each(grants);
        });
    }

    /// Adds a folder of the workspace's computer by its path, as a window opened on New project with one is handed it.
    pub fn add_path(&self, path: &str) {
        let name = (path.split('/').rfind(|part| !part.is_empty())).unwrap_or(path);
        let shown = |name: &str, place: Option<String>| Reading {
            name: Some(name.to_owned()),
            place,
            ..Reading::default()
        };
        let (this, reading) = (self.clone(), self.begin(shown(name, None)));
        let key = reading.key;
        self.draft.update(|draft| draft.way = Some(Way::Folder));
        let (path, name) = (path.to_owned(), name.to_owned());
        self.scope.detach(async move {
            let calls = this.workspace.calls();
            if calls.can_call("GrantWorkspaceFolder") {
                let granted = calls
                    .call::<calls::GrantWorkspaceFolder>(GrantWorkspaceFolderPayload {
                        path,
                        ..Default::default()
                    })
                    .await;
                return match granted {
                    Ok(granted) => {
                        let at = Reading {
                            key,
                            ..shown(&name, Some(granted.r#where))
                        };
                        this.read(at, granted.grant).await;
                    }
                    Err(failure) => {
                        this.finish(&reading, |draft| draft.error = Some(error_of(&failure)));
                    }
                };
            }
            // An older workspace: the folder is added where it's one of the repositories it finds; else it's said, to choose
            // there. It says where each is as the person knows the place (~/code/api), not its path.
            let found = this.folders.find().await.unwrap_or_default().repositories;
            let is_it = |one: &FoundRepository| {
                let under = one.place.strip_prefix('~');
                one.name == name
                    && (one.place == path
                        || under.is_some_and(|at| at.starts_with('/') && path.ends_with(at)))
            };
            match found.into_iter().find(is_it) {
                Some(found) => {
                    let at = Reading {
                        key,
                        ..shown(&found.name, Some(found.place))
                    };
                    this.read(at, found.id).await;
                }
                None => this.finish(&reading, |draft| {
                    let said = words().app.projects.draft.couldnt_open(&name);
                    draft.error = Some(DraftError::said(said));
                }),
            }
        });
    }

    /// Asks where a new repository named after the project goes, and places it there.
    pub fn start_fresh(&self) {
        let name = {
            let draft = self.draft.get();
            if draft.fresh.is_some() {
                return;
            }
            draft.name.trim().to_owned()
        };
        if name.is_empty() {
            return;
        }
        let picked = self.folders.pick_place(&name);
        let (this, reading) = (self.clone(), self.begin(Reading::default()));
        self.scope.detach(async move {
            let grant = match picked.await {
                Ok(Some(grant)) => grant,
                // Cancelled: nothing to say.
                Ok(None) => return this.finish(&reading, |_| {}),
                // Another computer's workspace couldn't say: it's said, and Create isn't held by it.
                Err(failure) => {
                    return this.finish(&reading, |draft| draft.error = Some(error_of(&failure)));
                }
            };
            let placed = this
                .workspace
                .calls()
                .call::<calls::PlaceRepository>(PlaceRepositoryPayload {
                    grant: grant.clone(),
                    name,
                    ..Default::default()
                })
                .await;
            this.finish(&reading, |draft| match placed {
                Ok(placed) => {
                    draft.fresh = Some(FreshRepository {
                        grant,
                        name: placed.name,
                        place: short_folder(&placed.path),
                        path: placed.path,
                    });
                }
                Err(failure) => draft.error = Some(error_of(&failure)),
            });
        });
    }

    /// Adds folders dropped on the window.
    pub fn drop_in(&self, paths: &[PathBuf]) {
        for path in paths {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let refused = words().app.projects.draft.not_a_folder(&name);
            self.add(
                self.folders.grant_dropped(path.clone()),
                Reading {
                    name: Some(name),
                    ..Reading::default()
                },
                refused,
            );
        }
    }

    /// Adds a repository found, by its id, with its name and place to show while it is read.
    pub fn add_found(&self, id: &str, name: &str, place: &str) {
        self.add(
            self.folders.grant_found(id),
            Reading {
                name: Some(name.to_owned()),
                place: Some(place.to_owned()),
                found: Some(id.to_owned()),
                ..Reading::default()
            },
            words().app.projects.draft.couldnt_open(name),
        );
    }

    /// Asks where a clone goes, for this draft.
    pub fn choose_clone_into(&self) {
        let (draft, picked) = (self.draft.clone(), self.folders.pick_clone_place());
        self.scope.detach(async move {
            if let Some(place) = picked.await {
                draft.update(|draft| draft.clone_into = Some(place));
            }
        });
    }

    /// Where a clone goes: the place chosen, else the usual one, else the person is asked; none where they cancel.
    async fn place_for(&self, chosen: Option<ClonePlace>) -> Option<ClonePlace> {
        if chosen.is_some() {
            return chosen;
        }
        match self.folders.clone_place().await {
            Some(usual) => Some(usual),
            None => self.folders.pick_clone_place().await,
        }
    }

    /// The repository found here that may be the one chosen to clone, read: added in its place where its remote is the
    /// one chosen.
    async fn found_clone(&self, clone: &CloneChoice) -> Option<DraftFolder> {
        let here = clone.here.as_ref()?;
        let grant = self.folders.grant_found(&here.found).await?;
        let reading = self.read_folder(&grant).await.ok()?;
        if reading.kind != FolderReadingKind::Repository {
            return None;
        }
        let shown = Reading {
            place: Some(here.r#where.clone()),
            found: Some(here.found.clone()),
            ..Reading::default()
        };
        let folder = folders_of(reading, &grant, &shown)
            .ok()?
            .into_iter()
            .next()?;
        // The same repository, on the same host: one of its name on another host is another repository.
        let on = remote_of(folder.remote.as_deref()?)?;
        same_repository((&on.host, &on.path), (&clone.host, &clone.remote)).then_some(DraftFolder {
            removed: None,
            ..folder
        })
    }

    /// Stops making it, saying why where there is something to say.
    fn stop(&self, stopped: Stopped) {
        self.draft.update(|draft| {
            draft.creating = false;
            draft.steps = DraftSteps::default();
            match stopped {
                Stopped::Cancelled => {}
                Stopped::Page(error) => draft.error = Some(error),
                Stopped::AtHome(said) => draft.home_error = Some(said),
            }
        });
    }

    /// Makes the project, in the ink shown, doing what the plan says; the project, or none when it couldn't, or its tab
    /// closed meanwhile. The page says it is being made before this returns.
    pub fn create(&self, ink: ProjectInk, plan: DraftPlan) -> BoxedLocal<Option<ProjectSummary>> {
        let nothing = || async { None }.boxed_local();
        let at = self.draft.cloned();
        let name = at.name.trim().to_owned();
        if at.creating || at.made || !at.reading.is_empty() || name.is_empty() {
            return nothing();
        }
        let way = at.way.unwrap_or(Way::Clone);
        let cloning = way == Way::Clone && !at.clones.is_empty();
        let has_folders = at.brought(way).next().is_some();
        let making = way == Way::New && at.fresh.is_some() && !has_folders;
        if !cloning && !making && !has_folders {
            return nothing();
        }
        // A folder that is a project already opens that project; it isn't made into a second one here.
        if way == Way::Folder
            && let Some((folder, project)) = at
                .folders
                .iter()
                .find_map(|folder| Some((folder, folder.project.clone()?)))
        {
            let said = words()
                .app
                .projects
                .draft
                .already_project(&folder.name, &project.name);
            self.draft.update(|draft| {
                draft.error = Some(DraftError {
                    said,
                    fix: Some(DraftFix::Open(project)),
                });
            });
            return nothing();
        }
        // A project removed from Althar comes back as it was: nothing is put on a host, and its tracker is its own.
        let back = (way == Way::Folder).then(|| back_of(&at)).flatten();
        let plan = if back.is_some() {
            DraftPlan::default()
        } else {
            plan
        };
        // A repository to put on a host needs its name there.
        if plan
            .publish
            .as_ref()
            .is_some_and(|publish| publish.name.is_empty())
        {
            self.draft.update(|draft| {
                draft.home_error = Some(words().app.projects.draft.name_it.to_owned());
            });
            return nothing();
        }
        self.draft.update(|draft| {
            draft.creating = true;
            draft.error = None;
            draft.home_error = None;
        });
        let (this, making) = (
            self.clone(),
            Making {
                at,
                way,
                name,
                ink,
                brings_back: back.is_some(),
                plan,
            },
        );
        async move {
            match this.make(making).await {
                Ok(made) => made,
                Err(stopped) => {
                    this.stop(stopped);
                    None
                }
            }
        }
        .boxed_local()
    }

    /// Does each part in turn, keeping what each did.
    async fn make(&self, making: Making) -> Result<Option<ProjectSummary>, Stopped> {
        let Making {
            at,
            way,
            name,
            ink,
            brings_back,
            plan,
        } = making;
        let calls = self.workspace.calls();
        // Where it goes on its host: read now where it wasn't yet, before anything is done.
        let mut publish = plan.publish;
        if let Some(asked) = publish.as_mut().filter(|one| one.owner.is_none()) {
            let read = keys::repository_owners(&asked.connection_id);
            let owners = self.workspace.reads().ensure(&read).await;
            let t = &words().app.projects.draft;
            let first = owners
                .map_err(|_| Stopped::AtHome(t.owners_unread.to_owned()))?
                .first()
                .cloned();
            asked.owner = Some(first.ok_or_else(|| Stopped::AtHome(t.nowhere.to_owned()))?);
        }
        let tracker = plan.tracker;
        let waits = |there: bool| {
            if there {
                StepState::Waiting
            } else {
                StepState::Idle
            }
        };
        self.draft.update(|draft| {
            // The way it is made from is kept, so what it brings stays under it whatever else is there.
            draft.way = Some(way);
            draft.steps = DraftSteps {
                source: StepState::Doing,
                home: waits(publish.is_some()),
                issues: waits(tracker.is_some()),
            };
        });
        let step = |change: fn(&mut DraftSteps, StepState), state: StepState| {
            self.draft.update(|draft| change(&mut draft.steps, state));
        };

        // Where its code comes from: cloned, made, or made ready, each kept as it is done.
        let mut kept = match way {
            Way::Clone if !at.clones.is_empty() => self.clone_each(&at).await?,
            Way::New if at.brought(Way::New).next().is_none() => {
                vec![self.make_fresh(&at).await?]
            }
            way => at.brought(way).cloned().collect(),
        };
        for folder in kept.iter_mut().filter(|one| one.git != FolderGit::Ready) {
            let prepared = calls
                .call::<calls::PrepareFolder>(PrepareFolderPayload {
                    command_id: command_id(),
                    grant: folder.grant.clone(),
                    // A folder not read for its path (an older runtime's reading) is the grant's own.
                    path: (!folder.path.starts_with("grant_")).then(|| folder.path.clone()),
                    ..Default::default()
                })
                .await
                .map_err(Stopped::by)?;
            let was = std::mem::replace(&mut folder.path, prepared.path);
            folder.git = FolderGit::Ready;
            self.keep(&was, folder);
        }
        step(|steps, state| steps.source = state, StepState::Done);

        // Where its code lives: the one repository only here, put on its host before the project is made, so it opens
        // there.
        if let (
            Some(Publish {
                connection_id,
                owner: Some(owner),
                name,
                private,
            }),
            [alone],
        ) = (publish, kept.as_mut_slice())
            && alone.remote.is_none()
        {
            step(|steps, state| steps.home = state, StepState::Doing);
            let published = calls
                .call::<calls::PublishRepository>(PublishRepositoryPayload {
                    at: PublishRepositoryPayloadAt::Grant(PublishRepositoryPayloadAtGrant {
                        grant: alone.grant.clone(),
                        path: Some(alone.path.clone()),
                        ..Default::default()
                    }),
                    command_id: command_id(),
                    connection_id,
                    name,
                    owner,
                    private,
                    extra: Default::default(),
                })
                .await
                .map_err(|failure| {
                    // A name the host has already is said at the name.
                    let taken = refusal_of(failure.error()).is_some_and(|refusal| {
                        refusal.name == "PublishRefused" && refusal.why.as_deref() == Some("taken")
                    });
                    if taken {
                        Stopped::AtHome(failure.words())
                    } else {
                        Stopped::by(failure)
                    }
                })?;
            alone.remote = Some(published.web_url);
            self.keep(&alone.path.clone(), alone);
            step(|steps, state| steps.home = state, StepState::Done);
        }

        let Some(first) = kept.first() else {
            return Err(Stopped::Cancelled);
        };
        let made = calls
            .call::<calls::OpenProject>(OpenProjectPayload {
                command_id: command_id(),
                grant: first.grant.clone(),
                name: Some(name),
                project_id: Some(at.id.clone()),
                // The project removed from Althar the page said comes back does, under its own id: the draft is made into
                // it. Only then, so a folder chosen beside its own makes the new project the page said.
                bring_back: brings_back.then_some(true),
                ink: Some(ink),
                repositories: Some(
                    kept.iter()
                        .map(|one| OpenProjectPayloadRepository {
                            grant: one.grant.clone(),
                            path: one.path.clone(),
                            ..Default::default()
                        })
                        .collect(),
                ),
                ..Default::default()
            })
            .await
            .map_err(Stopped::by)?;

        // Where its issues go: the project is made, so a tracker that can't be set is said in its settings, not here.
        if let Some(tracker) = tracker.filter(|_| made.id == at.id) {
            step(|steps, state| steps.issues = state, StepState::Doing);
            let _ = calls
                .call::<calls::SetProjectTracker>(SetProjectTrackerPayload {
                    command_id: command_id(),
                    project_id: made.id.clone(),
                    tracker: Some(tracker),
                    ..Default::default()
                })
                .await;
            step(|steps, state| steps.issues = state, StepState::Done);
        }
        // The projects read again, so the project is in them as its tab opens.
        let read = keys::projects();
        let _ = self
            .workspace
            .reads()
            .fetch_since(&read, Lane::Immediate)
            .await;
        // Made after its tab closed, it is a project like any other: nothing opens on it.
        Ok(self.draft.update(|draft| {
            draft.made = true;
            (!draft.closed).then_some(made)
        }))
    }

    /// A folder as it is now, in the place of the one at `path`.
    fn keep(&self, path: &str, folder: &DraftFolder) {
        self.draft.update(|draft| {
            if let Some(one) = draft.folders.iter_mut().find(|one| one.path == path) {
                *one = folder.clone();
            }
        });
    }

    /// Each repository chosen in turn, those cloned already kept: into one place, asked for once, where one isn't here
    /// already.
    async fn clone_each(&self, at: &Draft) -> Result<Vec<DraftFolder>, Stopped> {
        let mut place: Option<ClonePlace> = None;
        let mut cloned = Vec::new();
        let named = clone_folders(&at.clones, &at.folders);
        for clone in &at.clones {
            if let Some(done) = at.cloned(&clone.id) {
                cloned.push(done.clone());
                continue;
            }
            let folder = match self.found_clone(clone).await {
                Some(folder) => folder,
                None => {
                    if place.is_none() {
                        place = self.place_for(at.clone_into.clone()).await;
                    }
                    let Some(place) = &place else {
                        return Err(Stopped::Cancelled);
                    };
                    self.clone_into(clone, place, &named).await?
                }
            };
            let made = DraftFolder {
                came: Way::Clone,
                clone: Some(clone.id.clone()),
                ..folder
            };
            cloned.push(made.clone());
            self.draft.update(|draft| {
                draft
                    .folders
                    .retain(|one| one.clone.as_deref() != Some(clone.id.as_str()));
                draft.folders.push(made);
            });
        }
        Ok(cloned)
    }

    /// Clones one, into a folder of its own name, or its owner's and its own where another chosen has that name.
    async fn clone_into(
        &self,
        clone: &CloneChoice,
        place: &ClonePlace,
        named: &[(String, String)],
    ) -> Result<DraftFolder, Stopped> {
        let folder = named
            .iter()
            .find(|(id, _)| *id == clone.id)
            .map(|(_, folder)| folder.clone())
            .filter(|folder| folder != name_of(&clone.remote));
        let made = self
            .workspace
            .calls()
            .call::<calls::CloneRepository>(CloneRepositoryPayload {
                command_id: command_id(),
                folder,
                from: match &clone.from {
                    CloneFrom::Connection {
                        connection_id,
                        path,
                    } => CloneRepositoryPayloadFrom::ConnectionId(
                        CloneRepositoryPayloadFromConnectionId {
                            connection_id: connection_id.clone(),
                            path: path.clone(),
                            ..Default::default()
                        },
                    ),
                    CloneFrom::Url(url) => {
                        CloneRepositoryPayloadFrom::Url(CloneRepositoryPayloadFromUrl {
                            url: url.clone(),
                            ..Default::default()
                        })
                    }
                },
                grant: place.grant.clone(),
                extra: Default::default(),
            })
            .await
            .map_err(Stopped::by)?;
        // Kept as it lands, before it is made ready: Create again makes it ready, never clones it again. An empty
        // repository clones too, with no commit to branch from: it gets its first, as a folder with no commit does.
        Ok(DraftFolder {
            name: last_of(&made.path).to_owned(),
            place: short_folder(&made.path),
            path: made.path,
            grant: made.grant,
            remote: Some(clone.remote.clone()),
            project: None,
            removed: None,
            found: None,
            git: FolderGit::Unborn,
            empty: false,
            came: Way::Clone,
            clone: Some(clone.id.clone()),
        })
    }

    /// Makes the new repository where it was placed.
    async fn make_fresh(&self, at: &Draft) -> Result<DraftFolder, Stopped> {
        let Some(fresh) = &at.fresh else {
            return Err(Stopped::Cancelled);
        };
        let made = self
            .workspace
            .calls()
            .call::<calls::MakeRepository>(MakeRepositoryPayload {
                grant: fresh.grant.clone(),
                name: fresh.name.clone(),
                ..Default::default()
            })
            .await
            .map_err(Stopped::by)?;
        let folder = DraftFolder {
            path: made.path,
            grant: made.grant,
            name: fresh.name.clone(),
            place: fresh.place.clone(),
            remote: None,
            project: None,
            removed: None,
            found: None,
            git: FolderGit::Ready,
            empty: false,
            came: Way::New,
            clone: None,
        };
        self.draft.update(|draft| {
            draft.fresh = None;
            draft.folders.push(folder.clone());
        });
        Ok(folder)
    }
}

/// What Create makes, as it stood as it was pressed.
struct Making {
    at: Draft,
    way: Way,
    name: String,
    ink: ProjectInk,
    brings_back: bool,
    plan: DraftPlan,
}

/// Why making it stopped.
enum Stopped {
    /// The person cancelled where it asked: nothing to say.
    Cancelled,
    /// Said in the page's foot.
    Page(DraftError),
    /// Said at the new repository's name on its host.
    AtHome(String),
}

impl Stopped {
    fn by(failure: Failed) -> Stopped {
        Stopped::Page(error_of(&failure))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: &str, remote: &str) -> CloneChoice {
        CloneChoice {
            id: id.into(),
            remote: remote.into(),
            from: CloneFrom::Url(format!("https://git.example.com/{remote}")),
            product: None,
            host_name: "git.example.com".into(),
            host: "git.example.com".into(),
            here: None,
        }
    }

    #[test]
    fn a_new_repository_is_named_after_the_project() {
        assert_eq!(repository_folder("Northwind Ops"), "northwind-ops");
        assert_eq!(repository_folder("  Café & Crème! "), "cafe-creme");
        assert_eq!(repository_folder("東京"), "");
        let long = "a".repeat(47) + " b";
        assert_eq!(repository_folder(&long), "a".repeat(47));
    }

    #[test]
    fn no_two_clones_share_a_folder() {
        let clones = [
            choice("1", "org-a/api"),
            choice("2", "org-b/api.git"),
            choice("3", "org-b/API"),
            choice("4", "org-b/web"),
        ];
        let names: Vec<String> = clone_folders(&clones, &[])
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(names, ["api", "org-b-api", "org-b-API-2", "web"]);
    }
}
