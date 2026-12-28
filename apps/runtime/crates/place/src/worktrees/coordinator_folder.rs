//! The coordinator's working folder (packages/runtime/src/workspace/worktrees/coordinatorFolder.ts;
//! docs/architecture/04): an Althar-owned folder with a copy of each of the project's repositories, detached at its
//! default branch. Each is brought up to date with the remote before the coordinator's turn, and anything written there is
//! thrown away when it is: nothing the coordinator writes survives or reaches a task. A project with no repositories gets
//! an empty folder. How a copy is made is `copies`'.

use std::collections::HashSet;
use std::fs;
use std::hash::Hash;
use std::path::{Path, PathBuf};

use althar_agents::processes::remove_fully;
use althar_domain::ChangeTarget;
use althar_git::GitFailed;
use althar_git::files::{node_says, quoted};
use althar_kit::files::real_path;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_rules::sandbox_secrets;
use rusqlite::Connection;

use super::copies::{Copies, CopyFetched, CopyOf, Kind, SignIns, kind_of, objects_of};
use super::on_disk;
use crate::starts_from::start_of;

/// Where programs a command runs on are kept in the home folder, which a sandboxed command may read: bun, Node's version
/// managers, Deno, Rust's, Python's, and git's config file. Never a folder that holds a key: only `~/.cargo/bin` of
/// `~/.cargo`, whose credentials are beside it.
pub const TOOLCHAINS: [&str; 13] = [
    ".bun",
    ".nvm",
    ".volta",
    ".fnm",
    ".local/share/fnm",
    ".local/share/mise",
    ".asdf",
    ".deno",
    ".cargo/bin",
    ".rustup",
    ".pyenv",
    ".local/bin",
    ".gitconfig",
];

/// Git's files in its config folder a command may read, named one by one: never the folder, where git's credential store
/// keeps passwords in plain text (`credentials`).
pub const GIT_CONFIG_FILES: [&str; 3] = ["config", "ignore", "attributes"];

/// A repository's copy in the coordinator's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryCopy {
    pub name: String,
    /// Where the project is in it: its root, or the folder inside it the project is about.
    pub path: PathBuf,
    /// The copy's root.
    pub root: PathBuf,
    /// The folder inside it the project is about.
    pub within: Option<String>,
    pub base: String,
    pub fetched: CopyFetched,
}

/// What the coordinator's sandbox and read tools let through, and the secret paths they deny. Ordinary files are readable
/// anywhere (ADR-097); writes remain held to the coordinator's own folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reads {
    pub allowed: Vec<PathBuf>,
    pub denied: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoordinatorFolder {
    pub folder: PathBuf,
    pub repositories: Vec<RepositoryCopy>,
    pub reads: Reads,
}

/// What the coordinator's reads are worked out from.
#[derive(Clone, Copy, Debug)]
pub struct ReadsFrom<'a> {
    pub home: &'a Path,
    /// `XDG_CONFIG_HOME`, as git reads it.
    pub xdg_config: Option<&'a str>,
    pub folder: &'a Path,
    pub mirrors: &'a Path,
    pub objects: &'a [PathBuf],
}

/// A path as the filesystem has it, links followed, as far as it is there.
fn real(path: &Path) -> PathBuf {
    if let Ok(found) = real_path(path) {
        return found;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real(parent).join(name),
        _ => path.to_owned(),
    }
}

/// Each once, in the order they come.
fn once<T: Eq + Hash + Clone>(all: impl Iterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    all.filter(|one| seen.insert(one.clone())).collect()
}

/// Secret paths denied to the coordinator's commands and read tools: git's credential store where XDG really has it as
/// well as the shared list, but not the code-host tools' own folders: its `gh` and `glab` start with the person's sign-in,
/// as the coordinator's brief says.
pub fn reads_of(place: ReadsFrom<'_>) -> Reads {
    let git_config = match place.xdg_config {
        Some(config) if !config.is_empty() => PathBuf::from(config),
        _ => place.home.join(".config"),
    }
    .join("git");
    let toolchains = TOOLCHAINS
        .iter()
        .map(|toolchain| place.home.join(toolchain));
    // Whether or not they are there: git reading one held from it fails rather than going without.
    let configs = GIT_CONFIG_FILES.iter().map(|file| git_config.join(file));
    let own = [place.folder, place.mirrors].map(Path::to_owned);
    let allowed = own
        .into_iter()
        .chain(place.objects.iter().cloned())
        .chain(toolchains.filter(|toolchain| toolchain.exists()))
        .chain(configs);
    let secrets = sandbox_secrets().map(|secret| place.home.join(secret));
    let denied = secrets.chain([git_config.join("credentials")]);
    Reads {
        allowed: once(allowed.map(|path| real(&path))),
        denied: once(denied.map(|path| real(&path))),
    }
}

/// Where a project's coordinator folder is, by the project's slug: its copies are in it, each by its repository's.
pub fn coordinator_folder_at(worktree_root: &Path, slug: &str) -> PathBuf {
    worktree_root.join(slug).join(".coordinator")
}

/// A repository of the project's that is on this computer.
struct Bound {
    slug: String,
    name: String,
    base: Option<String>,
    change_target: Option<ChangeTarget>,
    work_toward: Option<String>,
    within: Option<String>,
    repository: PathBuf,
}

/// What the record has of a project's coordinator folder: read first, and git and the disk asked after.
pub struct CoordinatorPlace {
    slug: String,
    repositories: Vec<Bound>,
}

/// The project and its repositories on this computer, as its coordinator's folder holds them.
pub fn coordinator_place(
    connection: &Connection,
    device_id: &str,
    project_id: &str,
) -> Result<CoordinatorPlace, ReadError> {
    let project = "SELECT slug FROM projects WHERE id = ?1";
    let slug = first(connection, project, [project_id], |row| row.get(0))?;
    let slug = slug.ok_or_else(|| ReadError::not_found("project", project_id))?;
    let repositories = rows(
        connection,
        "SELECT b.slug, b.display_name, b.default_base_ref, b.change_target, b.work_toward, b.folder, l.path
      FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
      WHERE b.project_id = ?1 AND b.detached_at IS NULL
      ORDER BY b.created_at, b.rowid",
        [project_id, device_id],
        |row| {
            let target: Option<String> = row.get(3)?;
            Ok(Bound {
                slug: row.get(0)?,
                name: row.get(1)?,
                base: row.get(2)?,
                change_target: target.and_then(|target| target.parse().ok()),
                work_toward: row.get(4)?,
                within: row.get(5)?,
                repository: row.get::<_, String>(6)?.into(),
            })
        },
    )?;
    Ok(CoordinatorPlace { slug, repositories })
}

/// The two folders Althar keeps of the project's coordinator. A link or a file in the coordinator's own place goes, never
/// what it points at: what is made in it, and thrown away there, is only ever in a folder of Althar's.
async fn folders_made(folder: &Path, mirrors: &Path) -> Result<(), GitFailed> {
    let (own, beside) = (folder.to_owned(), mirrors.to_owned());
    let done = on_disk(move || {
        if matches!(kind_of(&own), Kind::File | Kind::Other) {
            remove_fully(&own).map_err(|failed| failed.reason)?;
        }
        for folder in [&own, &beside] {
            fs::create_dir_all(folder)
                .map_err(|error| node_says(&error, "mkdir", &quoted(folder)))?;
        }
        Ok(())
    });
    done.await
        .unwrap_or(Ok(()))
        .map_err(|said: String| GitFailed::telling(&["init"], folder, said))
}

/// The project's coordinator folder, made if it isn't there, and each repository fresh from its default branch: from its
/// host with Althar's own sign-in where the person's git can't reach it.
pub async fn coordinator_folder(
    copies: &Copies,
    worktree_root: &Path,
    place: &CoordinatorPlace,
    signed_in: Option<&dyn SignIns>,
) -> Result<CoordinatorFolder, GitFailed> {
    let git = copies.git();
    let folder = coordinator_folder_at(worktree_root, &place.slug);
    // Beside the coordinator's folder, never in it: what its commands may write is only that folder.
    let mirrors = worktree_root.join(&place.slug).join(".coordinator-mirrors");
    folders_made(&folder, &mirrors).await?;
    let mut repositories = Vec::new();
    for bound in &place.repositories {
        let (repository, target) = (&*bound.repository, bound.change_target);
        // Where its tasks start (ADR-093): the branch the project works toward, on a fork's upstream where its work goes
        // there.
        let toward = bound.work_toward.as_deref();
        let start = start_of(git, repository, bound.base.as_deref(), target, toward).await;
        let root = folder.join(&bound.slug);
        let copy = CopyOf {
            repository,
            path: &root,
            from: &mirrors.join(format!("{}.git", bound.slug)),
            remote: &start.remote,
        };
        let fetched = copies.fresh(copy, &start.base, signed_in).await?;
        repositories.push(RepositoryCopy {
            name: bound.name.clone(),
            path: bound
                .within
                .as_ref()
                .map_or(root.clone(), |within| root.join(within)),
            root,
            within: bound.within.clone(),
            base: start.base,
            fetched,
        });
    }
    let mut objects = Vec::new();
    for bound in &place.repositories {
        objects.push(objects_of(git, &bound.repository).await?);
    }
    let home = git.environment().home();
    let xdg = git.environment().get("XDG_CONFIG_HOME").map(str::to_owned);
    let (own, beside) = (folder.clone(), mirrors);
    let reads = move || {
        reads_of(ReadsFrom {
            home: &home,
            xdg_config: xdg.as_deref(),
            folder: &own,
            mirrors: &beside,
            objects: &objects,
        })
    };
    let reads = on_disk(reads).await;
    let reads =
        reads.ok_or_else(|| GitFailed::telling(&["init"], &folder, "Error: it was stopped"))?;
    Ok(CoordinatorFolder {
        folder,
        repositories,
        reads,
    })
}
