//! The git repositories on this computer where people usually keep code, for the first screen to offer before there is a
//! project, and a new project after (packages/runtime/src/workspace/projects/repositoriesFound.ts): ~/Projects,
//! ~/Developer, ~/code and the like, and a folder or two down in each. Only read: names, the branch checked out, and when
//! each was last worked on. On a Mac it never looks in Documents, Desktop or Downloads, which the system guards with a
//! prompt of its own; a folder added by hand reaches those. A worktree is not offered on its own: its repository is.
//!
//! Every read here touches the disk: call it off the window's thread.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

/// A repository found, as the shell keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundHere {
    /// Its root, under the place it was found in.
    pub path: PathBuf,
    /// Its root as the disk has it, without symbolic links: what a grant for it must still be.
    pub real: PathBuf,
    pub name: String,
    /// The branch checked out, or none.
    pub branch: Option<String>,
    /// When it was last worked on, as ms since the epoch: the latest of its HEAD, index and reflog.
    pub worked: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The places looked in that there are, as their paths.
    pub looked_in: Vec<PathBuf>,
    /// Newest work first.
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

/// Where to look on this system: the usual folders, and where Visual Studio and GitHub Desktop put repositories off a Mac.
pub fn places_for(home: &Path, mac: bool) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = PLACES.iter().map(|place| home.join(place)).collect();
    if !mac {
        places.push(home.join("source").join("repos"));
        places.push(home.join("Documents").join("GitHub"));
    }
    places
}

/// The person's home, where code is looked for: the end-to-end tests give one of their own (`ALTHAR_CODE_HOME`), so what
/// the tester keeps isn't offered.
pub fn code_home() -> PathBuf {
    ["ALTHAR_CODE_HOME", "HOME", "USERPROFILE"]
        .into_iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_default()
}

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

/// Where a path is on disk, links followed, as Node's `realpath` says it: on Windows, without the `\\\\?\\` the system's own
/// answer begins with.
pub(crate) fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    if cfg!(windows)
        && let Some(plain) = real.to_str().and_then(|real| real.strip_prefix(r"\\?\"))
        && !plain.starts_with("UNC")
    {
        return Ok(PathBuf::from(plain));
    }
    Ok(real)
}

/// The branch HEAD names, or none when it is detached or unreadable.
fn branch_of(git: &Path) -> Option<String> {
    let head = fs::read_to_string(git.join("HEAD")).ok()?;
    head.lines()
        .find_map(|line| line.strip_prefix("ref: refs/heads/"))
        .map(|branch| branch.trim().to_owned())
        .filter(|branch| !branch.is_empty())
}

/// When the repository was last worked on: the newest of what git touches as it is used.
fn worked_on(git: &Path) -> i64 {
    [
        git.join("HEAD"),
        git.join("index"),
        git.join("logs").join("HEAD"),
    ]
    .iter()
    .filter_map(|file| {
        let modified = fs::metadata(file).ok()?.modified().ok()?;
        Some(modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64)
    })
    .max()
    .unwrap_or(0)
}

/// Whether `.git` in `dir` is a folder of its own: a worktree's is a file, and is passed over.
fn has_git(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(".git")).is_ok_and(|found| found.is_dir())
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The folders in `dir` worth looking in.
fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && !name.starts_with('.')
                && !SKIPPED.contains(&name.as_ref())
        })
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders.truncate(PER_FOLDER);
    folders
}

/// The repositories at or under `dir`, `depth` folders down at most; one found isn't looked inside.
fn repositories_under(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if has_git(dir) {
        found.push(dir.to_owned());
    } else if depth > 0 {
        for folder in folders_in(dir) {
            repositories_under(&folder, depth - 1, found);
        }
    }
}

/// The repositories in the places given, newest work first, each once: a place reached twice, as `Code` and `code` are on
/// a Mac's disk, is looked in once.
pub fn find_repositories(places: &[PathBuf]) -> Found {
    let mut seen = HashSet::new();
    let mut looked_in = Vec::new();
    for place in places {
        if !place.is_dir() {
            continue;
        }
        let Ok(real) = real_path(place) else {
            continue;
        };
        // On a disk that ignores case, `Code` finds `code`: it is named as it is on disk.
        let named = name_of(&real);
        let shown = if named.to_lowercase() == name_of(place).to_lowercase() {
            place.with_file_name(named)
        } else {
            place.clone()
        };
        if seen.insert(real) {
            looked_in.push(shown);
        }
    }
    let mut roots = Vec::new();
    for place in &looked_in {
        repositories_under(place, DEPTH, &mut roots);
    }
    let mut once = HashSet::new();
    let mut repositories: Vec<FoundHere> = roots
        .into_iter()
        .filter_map(|path| {
            let real = real_path(&path).unwrap_or_else(|_| path.clone());
            once.insert(real.clone()).then(|| {
                let git = path.join(".git");
                FoundHere {
                    name: name_of(&path),
                    branch: branch_of(&git),
                    worked: worked_on(&git),
                    path,
                    real,
                }
            })
        })
        .collect();
    repositories.sort_by_key(|one| std::cmp::Reverse(one.worked));
    repositories.truncate(MOST);
    Found {
        looked_in,
        repositories,
    }
}

/// Where a repository cloned for a new project goes, unless the person chooses (`clonePlaceFor`): the folder most of the
/// repositories found are in, as people keep their code together; else the first of the usual places there is that isn't a
/// repository itself. A usual place that is one (~/code a checkout) says nothing of where others go: its folder is the
/// home. None where there is none, and the person is asked.
pub fn clone_place_for(found: &Found, places: &[PathBuf]) -> Option<PathBuf> {
    let mut counts: Vec<(&Path, usize)> = Vec::new();
    for repository in &found.repositories {
        if found.looked_in.contains(&repository.path) {
            continue;
        }
        let Some(parent) = repository.real.parent() else {
            continue;
        };
        match counts.iter_mut().find(|(place, _)| *place == parent) {
            Some((_, count)) => *count += 1,
            None => counts.push((parent, 1)),
        }
    }
    // The first of those with as many, in the order they were found.
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    if let Some((most, _)) = counts.first() {
        return Some(most.to_path_buf());
    }
    places
        .iter()
        .find(|place| place.is_dir() && fs::symlink_metadata(place.join(".git")).is_err())
        .and_then(|place| real_path(place).ok())
}

/// The folder to grant for a repository found, if it is still the one found: at the same place on disk, links followed,
/// and still a repository. A grant goes to where it is on disk, so a link put in its place since can't send it anywhere
/// else.
pub fn still_found(repository: &FoundHere) -> Option<PathBuf> {
    let real = real_path(&repository.path).ok()?;
    (real == repository.real && has_git(&real)).then_some(real)
}

/// The ids the window knows the repositories found by: one id a repository, the same each time it is found, so a look made
/// by another window, or two at once, never takes back an id a window still offers.
#[derive(Default)]
pub struct FoundIds {
    kept: Mutex<Ids>,
}

#[derive(Default)]
struct Ids {
    by_real: HashMap<PathBuf, String>,
    by_id: HashMap<String, FoundHere>,
}

impl FoundIds {
    pub fn id_of(&self, repository: &FoundHere) -> String {
        let mut kept = self.kept.lock().unwrap_or_else(|held| held.into_inner());
        let id = kept
            .by_real
            .entry(repository.real.clone())
            .or_insert_with(|| uuid::Uuid::new_v4().to_string())
            .clone();
        kept.by_id.insert(id.clone(), repository.clone());
        id
    }

    pub fn found(&self, id: &str) -> Option<FoundHere> {
        let kept = self.kept.lock().unwrap_or_else(|held| held.into_inner());
        kept.by_id.get(id).cloned()
    }
}

/// A place as the person knows it: under their home, from ~.
pub fn shown_at(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, gone as it ends.
    struct Home(PathBuf);

    impl Home {
        fn new() -> Home {
            let path = std::env::temp_dir().join(format!("althar-found-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&path).unwrap();
            Home(real_path(&path).unwrap())
        }

        fn repository(&self, at: &str, branch: &str) -> PathBuf {
            let path = self.0.join(at);
            fs::create_dir_all(path.join(".git")).unwrap();
            fs::write(
                path.join(".git").join("HEAD"),
                format!("ref: refs/heads/{branch}\n"),
            )
            .unwrap();
            path
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_repositories_a_folder_or_two_down_and_never_inside_one() {
        let home = Home::new();
        home.repository("Projects/kestrel", "main");
        home.repository("Projects/halyard/web", "feature/checkout");
        home.repository("Projects/kestrel/inner", "main");
        home.repository("Projects/a/b/c", "main");
        home.repository("Projects/node_modules/thing", "main");
        home.repository("Projects/.hidden/thing", "main");
        // A worktree's `.git` is a file.
        fs::create_dir_all(home.0.join("Projects/tree")).unwrap();
        fs::write(home.0.join("Projects/tree/.git"), "gitdir: elsewhere").unwrap();
        let found = find_repositories(&places_for(&home.0, true));
        assert_eq!(found.looked_in, [home.0.join("Projects")]);
        let mut names: Vec<_> = found
            .repositories
            .iter()
            .map(|one| (one.name.as_str(), one.branch.as_deref()))
            .collect();
        names.sort();
        assert_eq!(
            names,
            [("kestrel", Some("main")), ("web", Some("feature/checkout"))]
        );
        assert!(found.repositories.iter().all(|one| one.worked > 0));
    }

    #[test]
    fn a_repository_keeps_its_id_and_is_granted_only_while_it_is_the_one_found() {
        let home = Home::new();
        let path = home.repository("code/kestrel", "main");
        let look = || {
            find_repositories(&places_for(&home.0, true))
                .repositories
                .remove(0)
        };
        let ids = FoundIds::default();
        let id = ids.id_of(&look());
        assert_eq!(ids.id_of(&look()), id);
        let kept = ids.found(&id).unwrap();
        assert_eq!(still_found(&kept), Some(path.clone()));
        fs::remove_dir_all(path.join(".git")).unwrap();
        assert_eq!(still_found(&kept), None);
        assert_eq!(ids.found("another"), None);
    }

    #[test]
    fn a_place_is_said_from_the_home() {
        let home = Path::new("/home/you");
        assert_eq!(shown_at(home, home), "~");
        assert_eq!(
            shown_at(&home.join("code").join("kestrel"), home),
            format!("~{MAIN_SEPARATOR}code{MAIN_SEPARATOR}kestrel")
        );
        assert_eq!(shown_at(Path::new("/srv/x"), home), "/srv/x");
    }

    #[test]
    fn a_clone_goes_where_most_of_the_code_is() {
        let home = Home::new();
        let place = |home: &Home| {
            let places = [home.0.join("Projects"), home.0.join("code")];
            clone_place_for(&find_repositories(&places), &places)
        };
        assert_eq!(
            place(&home),
            None,
            "nowhere people keep code: the person is asked"
        );
        // A usual place that is a checkout says nothing of where others go.
        home.repository("Projects", "main");
        assert_eq!(place(&home), None);
        fs::create_dir_all(home.0.join("code")).unwrap();
        assert_eq!(place(&home), Some(home.0.join("code")));
        home.repository("code/one", "main");
        home.repository("code/work/two", "main");
        home.repository("code/work/three", "main");
        assert_eq!(place(&home), Some(home.0.join("code/work")));
    }
}
