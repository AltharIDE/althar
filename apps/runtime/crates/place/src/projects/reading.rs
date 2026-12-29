//! What a folder is, read before anything is made of it (`readFolder`, packages/runtime/src/workspace/projects/projects.ts).

use std::path::Path;

use althar_git::Git;
use althar_kit::errors::{ErrorCode, FolderRefusal};
use althar_kit::js;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::FolderReadingKind;

use super::{base_name, folder_refused, on_disk, real};

/// A repository found where a folder was opened: its root, the folder inside it the project is about, if any, and what it
/// is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub folder: Option<String>,
    pub name: String,
    pub branch: Option<String>,
    pub remote: Option<String>,
    /// Whether it has a commit yet.
    pub commits: bool,
}

/// What opening a folder would make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub kind: FolderReadingKind,
    pub name: String,
    pub repositories: Vec<Found>,
    /// A folder that isn't a repository: whether it has nothing in it but what is hidden.
    pub empty: Option<bool>,
    /// A folder that isn't a repository: where it is.
    pub path: Option<String>,
}

/// A repository's root, as read: its name, the branch checked out, and its first remote, without a password.
pub(super) async fn describe(git: &Git, root: &str, folder: Option<String>) -> Found {
    let at = Path::new(root);
    let remotes = git.remote_urls(at).await.unwrap_or_default();
    Found {
        path: root.to_owned(),
        folder,
        name: base_name(root),
        branch: git.current_branch(at).await,
        remote: remotes.into_iter().next(),
        commits: git.commit_of(at, "HEAD").await.is_ok(),
    }
}

/// The repository `path` is the root of, or none.
pub(super) async fn root_at(git: &Git, path: &str) -> Result<Option<String>, ReadError> {
    let Ok(root) = git.top_level(Path::new(path)).await else {
        return Ok(None);
    };
    let path = path.to_owned();
    on_disk(move || {
        let root = real(&root);
        (root == real(&path)).then_some(root)
    })
    .await
}

/// The folder at `path` from `root`, a folder it is in, with `/` as git writes it, on Windows too, where neither's case
/// tells them apart.
fn inside(root: &str, path: &str) -> String {
    let same = |start: &str| start == root || cfg!(windows) && start.eq_ignore_ascii_case(root);
    let within = path.split_at_checked(root.len());
    let within = within.map_or(path, |(start, rest)| if same(start) { rest } else { path });
    within
        .replace(std::path::MAIN_SEPARATOR, "/")
        .trim_start_matches('/')
        .to_owned()
}

/// What stands in a folder but for what is hidden: its folders by name, links left out, and whether there is anything.
struct Shown {
    folders: Vec<String>,
    empty: bool,
}

fn shown(path: &str) -> std::io::Result<Shown> {
    let mut found = Shown {
        folders: Vec::new(),
        empty: true,
    };
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        found.empty = false;
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            found.folders.push(name);
        }
    }
    found.folders.sort_by(|a, b| js::by_units(a, b));
    Ok(found)
}

/// What a folder is, read without changing it: a repository, a folder inside one, or a folder whose git repositories are
/// directly inside it, one level down and no further. Hidden folders aren't looked in.
pub async fn read_folder(git: &Git, opened: &str) -> Result<Reading, ActError> {
    let opened = opened.to_owned();
    let path = on_disk(move || real(&opened)).await?;
    if let Ok(root) = git.top_level(Path::new(&path)).await {
        let root = on_disk(move || real(&root)).await?;
        let (kind, folder) = if root == path {
            (FolderReadingKind::Repository, None)
        } else {
            (FolderReadingKind::Inside, Some(inside(&root, &path)))
        };
        return Ok(Reading {
            kind,
            name: base_name(&path),
            repositories: vec![describe(git, &root, folder).await],
            empty: None,
            path: None,
        });
    }
    // A folder that can't be read is said to be, not taken for one with nothing in it.
    let at = path.clone();
    let listed = on_disk(move || shown(&at)).await?;
    let Shown { folders, empty } =
        listed.map_err(|_| folder_refused(FolderRefusal::Unreadable, &path))?;
    let mut repositories = Vec::new();
    for folder in folders {
        let at = Path::new(&path).join(folder).to_string_lossy().into_owned();
        if let Some(found) = root_at(git, &at).await? {
            repositories.push(describe(git, &found, None).await);
        }
    }
    Ok(Reading {
        kind: FolderReadingKind::Folder,
        name: base_name(&path),
        repositories,
        empty: Some(empty),
        path: Some(path),
    })
}

/// Nothing there is a repository, said as the person chose it.
pub(super) fn not_a_repository(path: &str) -> ActError {
    ErrorCode::NotARepository {
        path: path.to_owned(),
    }
    .into()
}
