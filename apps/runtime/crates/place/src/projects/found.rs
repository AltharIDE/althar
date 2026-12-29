//! The git repositories on this computer where people usually keep code
//! (packages/runtime/src/workspace/projects/repositoriesFound.ts, api/clients/workspaceFolders.ts), for a new project to
//! offer: ~/Projects, ~/Developer, ~/code and the like, and a folder or two down in each. Only read: names, the branch
//! checked out, and when each was last worked on. On a Mac it never looks in Documents, Desktop or Downloads, which the
//! system guards with a prompt of its own; a folder added by hand reaches those. A worktree is not offered on its own: its
//! repository is. All of it waits on the disk, so it runs off the threads that answer.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::UNIX_EPOCH;

use althar_kit::files::real_path;
use althar_kit::js::{self, Pattern};
use althar_rt_store::ReadError;
use tokio::sync::Mutex;

use super::grants::{GrantKind, Grants};
use super::{base_name, on_disk};

/// A repository found.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundHere {
    /// Its root, under the place it was found in.
    pub path: PathBuf,
    /// Its root as the disk has it, without symbolic links: what a grant for it must still be.
    pub real: PathBuf,
    pub name: String,
    /// The branch checked out, or none where none is.
    pub branch: Option<String>,
    /// When it was last worked on, as ms since the epoch: the latest of its HEAD, index and reflog.
    pub worked: f64,
}

/// What was found, newest work first, and the places looked in that there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundRepositories {
    pub looked_in: Vec<PathBuf>,
    pub repositories: Vec<FoundHere>,
}

/// The folders, under the home, where people keep code.
const PLACES: [&str; 16] = [
    "Projects",
    "projects",
    "Developer",
    "Code",
    "code",
    "dev",
    "Dev",
    "src",
    "repos",
    "Repos",
    "git",
    "GitHub",
    "Work",
    "work",
    "workspace",
    "Sites",
];

/// How far it looks: a folder or two down from each place, and no more than so many folders in any one.
const DEPTH: usize = 2;
const PER_FOLDER: usize = 400;
const MOST: usize = 40;

/// Folders never looked through: the hidden, and what a build or package manager fills.
const SKIPPED: [&str; 6] = [
    "node_modules",
    "vendor",
    "target",
    "build",
    "dist",
    "Library",
];

/// Where to look on this system: the usual folders, and where Visual Studio and GitHub Desktop put repositories off a Mac.
fn places_for(home: &Path) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = PLACES.iter().map(|place| home.join(place)).collect();
    if !cfg!(target_os = "macos") {
        places.push(home.join("source").join("repos"));
        places.push(home.join("Documents").join("GitHub"));
    }
    places
}

/// Where a new project's code goes where there is no usual place yet: made as the first one is.
fn first_place(home: &Path) -> PathBuf {
    home.join(if cfg!(target_os = "linux") {
        "projects"
    } else {
        "Projects"
    })
}

/// The branch HEAD names, or none when it is detached or unreadable.
fn branch_of(git: &Path) -> Option<String> {
    static NAMED: LazyLock<Pattern> = LazyLock::new(|| Pattern::by_lines(r"^ref: refs/heads/(.+)"));
    let head = fs::read(git.join("HEAD")).ok()?;
    let head = String::from_utf8_lossy(&head);
    let [_, branch] = NAMED.exec::<2>(&head)?;
    branch.map(|branch| js::trim(branch).to_owned())
}

/// When the repository was last worked on: the newest of what git touches as it is used.
fn worked_on(git: &Path) -> f64 {
    let touched = ["HEAD", "index", "logs/HEAD"].into_iter().map(|file| {
        let written = fs::metadata(git.join(file)).and_then(|found| found.modified());
        let since = written.ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(since.as_secs() as f64 * 1000.0 + f64::from(since.subsec_nanos()) / 1e6)
    });
    touched.flatten().fold(0.0, f64::max)
}

fn has_git(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(".git")).is_ok_and(|found| found.is_dir())
}

/// The repository at `dir`, where its `.git` is a folder of its own; a worktree's `.git` is a file, and is passed over.
fn repository_at(dir: &Path) -> Option<FoundHere> {
    let git = dir.join(".git");
    has_git(dir).then(|| FoundHere {
        path: dir.to_owned(),
        real: dir.to_owned(),
        name: base_name(&dir.to_string_lossy()),
        branch: branch_of(&git),
        worked: worked_on(&git),
    })
}

/// The folders in `dir` worth looking in, by name.
fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name())
        .filter(|name| {
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIPPED.contains(&name.as_ref())
        })
        .collect();
    names.sort();
    names.truncate(PER_FOLDER);
    names.into_iter().map(|name| dir.join(name)).collect()
}

/// The repositories at or under `dir`, `depth` folders down at most; one found isn't looked inside.
fn repositories_under(dir: &Path, depth: usize, found: &mut Vec<FoundHere>) {
    if let Some(here) = repository_at(dir) {
        found.push(here);
    } else if depth > 0 {
        for folder in folders_in(dir) {
            repositories_under(&folder, depth - 1, found);
        }
    }
}

/// The repositories in the places given, newest work first, each once: a place reached twice, as `Code` and `code` are on
/// a Mac's disk, is looked in once.
pub fn find_repositories(places: &[PathBuf]) -> FoundRepositories {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut looked_in: Vec<PathBuf> = Vec::new();
    for place in places.iter().filter(|place| place.is_dir()) {
        let Ok(real) = real_path(place) else { continue };
        if !seen.insert(real.clone()) {
            continue;
        }
        // On a disk that ignores case, `Code` finds `code`: it is named as it is on disk.
        let (named, asked) = (real.file_name(), place.file_name());
        let lower =
            |name: Option<&std::ffi::OsStr>| name.map(|name| name.to_string_lossy().to_lowercase());
        looked_in.push(match named {
            Some(name) if lower(named) == lower(asked) => place.with_file_name(name),
            _ => place.clone(),
        });
    }
    let mut found = Vec::new();
    for place in &looked_in {
        repositories_under(place, DEPTH, &mut found);
    }
    let mut once: HashSet<PathBuf> = HashSet::new();
    found.retain_mut(|repository| {
        if let Ok(real) = real_path(&repository.path) {
            repository.real = real;
        }
        once.insert(repository.real.clone())
    });
    found.sort_by(|a, b| b.worked.total_cmp(&a.worked));
    found.truncate(MOST);
    FoundRepositories {
        looked_in,
        repositories: found,
    }
}

/// A place as the person knows it: under their home, from ~.
fn shown_at(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// Where a repository made for a new project goes, unless the person chooses: the folder most of the repositories found
/// are in, as people keep their code together; else the first of the usual places there is that isn't a repository itself.
/// A usual place that is one (~/code a checkout) says nothing of where others go: its folder is the home. None where there
/// is none.
fn place_for(found: &FoundRepositories, places: &[PathBuf]) -> Option<PathBuf> {
    let mut counts: Vec<(&Path, usize)> = Vec::new();
    for repository in &found.repositories {
        if found.looked_in.contains(&repository.path) {
            continue;
        }
        let Some(parent) = repository.real.parent() else {
            continue;
        };
        match counts.iter_mut().find(|(folder, _)| *folder == parent) {
            Some((_, count)) => *count += 1,
            None => counts.push((parent, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    if let Some((most, _)) = counts.first() {
        return Some((*most).to_owned());
    }
    let mut usual = places
        .iter()
        .filter(|place| place.is_dir() && place.join(".git").symlink_metadata().is_err());
    usual.next().and_then(|place| real_path(place).ok())
}

/// A repository found, by the grant that opens it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub grant: String,
    pub name: String,
    pub shown: String,
    pub branch: Option<String>,
    pub worked: f64,
}

/// A folder, by its grant, and where it is as the person knows the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub grant: String,
    pub shown: String,
}

/// What a workspace finds on its computer for a window that isn't on it.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceHas {
    pub looked_in: Vec<String>,
    pub repositories: Vec<Offered>,
    pub place: Place,
}

/// The folders of this computer a window may be granted. A folder is granted once a launch, however often it's found.
/// Cloning it shares it.
#[derive(Clone, Debug)]
pub struct HomeFolders {
    grants: Grants,
    home: PathBuf,
    granted: Arc<Mutex<HashMap<(GrantKind, PathBuf), String>>>,
}

impl HomeFolders {
    /// Those of the person whose own folder is `home`.
    pub fn new(grants: Grants, home: PathBuf) -> Self {
        Self {
            grants,
            home,
            granted: Arc::default(),
        }
    }

    async fn grant_of(&self, path: &Path, kind: GrantKind) -> Result<String, ReadError> {
        let mut granted = self.granted.lock().await;
        let key = (kind, path.to_owned());
        if let Some(known) = granted.get(&key) {
            return Ok(known.clone());
        }
        let grant = self.grants.allow(&path.to_string_lossy(), kind).await?;
        granted.insert(key, grant.clone());
        Ok(grant)
    }

    /// The repositories found where people keep code, and the place a clone or a new repository goes, each by a grant: a
    /// repository's opens it alone, and the place's only takes new code.
    pub async fn found(&self) -> Result<WorkspaceHas, ReadError> {
        let given = self.home.clone();
        let (home, found, place) = on_disk(move || {
            // As the disk has it, so where things are is said from it however the workspace is reached (/home a link, say).
            let home = real_path(&given).unwrap_or(given);
            let places = places_for(&home);
            let found = find_repositories(&places);
            // Where there's no usual place for code yet, the first is made as it's used: ~/projects, or the first not
            // taken.
            let place = place_for(&found, &places).unwrap_or_else(|| {
                let first = first_place(&home);
                let mut asked = std::iter::once(&first).chain(&places);
                asked.find(|one| !one.exists()).unwrap_or(&first).clone()
            });
            (home, found, place)
        })
        .await?;
        let mut repositories = Vec::with_capacity(found.repositories.len());
        for repository in found.repositories {
            repositories.push(Offered {
                grant: self
                    .grant_of(&repository.real, GrantKind::Repository)
                    .await?,
                shown: shown_at(&repository.path, &home),
                name: repository.name,
                branch: repository.branch,
                worked: repository.worked,
            });
        }
        Ok(WorkspaceHas {
            looked_in: found
                .looked_in
                .iter()
                .map(|one| shown_at(one, &home))
                .collect(),
            repositories,
            place: Place {
                grant: self.grant_of(&place, GrantKind::Place).await?,
                shown: shown_at(&place, &home),
            },
        })
    }

    /// A folder the person chose on another computer that reaches this one's disk, by its path here: a WSL distro's,
    /// picked through Windows. Granted as a folder chosen is, as the disk has it, where it is a folder; refused as not
    /// found otherwise, so a path says nothing of what else is there.
    pub async fn granted(&self, path: &str) -> Result<Place, ReadError> {
        let (asked, given) = (PathBuf::from(path), self.home.clone());
        let there = on_disk(move || {
            let at = asked
                .is_absolute()
                .then(|| real_path(&asked).ok())
                .flatten();
            let at = at.filter(|at| at.is_dir())?;
            Some((at, real_path(&given).unwrap_or(given)))
        });
        let (at, home) = there
            .await?
            .ok_or_else(|| ReadError::not_found("folder", path))?;
        Ok(Place {
            grant: self
                .grants
                .allow(&at.to_string_lossy(), GrantKind::Chosen)
                .await?,
            shown: shown_at(&at, &home),
        })
    }
}
