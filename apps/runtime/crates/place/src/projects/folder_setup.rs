//! A folder made ready to be a project's repository, as the project is made
//! (packages/runtime/src/workspace/projects/folderSetup.ts): one that isn't a repository gets git, on main, with what is in
//! it as its first commit; one that is, with no commit yet, gets its first. A task branches from a commit, so a project's
//! repository needs one. A folder too wide to be one project, the home folder or the disk's root, is refused, as is one
//! with more files than a repository starts with, or with repositories inside it, which git would take in as empty links,
//! or with a .git git can't read.
//!
//! What this made is taken away again where it fails or is cut short, so the folder is as it was; what was there before
//! never is, nor what came there meanwhile: the `.git` and the `.gitignore` are each made here only where nothing has the
//! name yet, in one step that says so, and only what was made so is removed. What holds secrets stays out of a first
//! commit made here.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use althar_git::files::{Making, clean_up};
use althar_git::{Git, GitFailed};
use althar_kit::errors::FolderRefusal;
use althar_kit::js::Pattern;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::PreparedFolderDid;

use super::{base_name, folder_refused, on_disk, real, refused_of};

/// As many files as a folder's first commit takes: more is a folder of folders, or of things built, not a project's code.
pub const MOST_FILES: usize = 20_000;

/// What a new repository ignores where the folder has no .gitignore of its own: the system's litter, dependencies
/// installed, and the files secrets are kept in, which must never reach a host.
const IGNORED: &str =
    ".DS_Store\nnode_modules/\n.venv/\n__pycache__/\n.env\n.env.*\n!.env.example\n";

/// What making a folder ready did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// Started git, made its first commit, or nothing, it had one.
    pub did: PreparedFolderDid,
    /// The repository's root.
    pub path: String,
    pub branch: String,
    /// The files its first commit has, where this made one.
    pub files: usize,
}

/// Whether a file holds secrets, and is kept out of a first commit Althar makes whatever the folder's own ignore rules
/// say, as a first commit may go to a host as the project is made: .env and its kin (not an example of it), keys and
/// certificates. They stay in the folder, untracked.
pub fn is_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    if let Some(kin) = name.strip_prefix(".env") {
        return match kin.strip_prefix('.') {
            None => kin.is_empty(),
            Some(kind) => !kind.is_empty() && !matches!(kind, "example" | "sample" | "template"),
        } || is_key(name);
    }
    is_key(name) || matches!(name, "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519")
}

fn is_key(name: &str) -> bool {
    let kind = name.rsplit_once('.');
    kind.is_some_and(|(named, kind)| {
        !named.is_empty() && matches!(kind, "pem" | "key" | "p12" | "pfx")
    })
}

/// Whether `path` is too wide to be a project: the disk's root, the home folder, or a folder the home folder is in.
fn too_wide(path: &str, home: &str) -> bool {
    let path = Path::new(path);
    path.parent().is_none() || (!home.is_empty() && Path::new(&real(home)).starts_with(path))
}

/// The repositories git names, inside the folder and with no commit yet, which it won't stage at all.
fn uncommitted_in(said: &str) -> Vec<String> {
    let pieces = said.split_inclusive("' does not have a commit checked out");
    let named = pieces.filter_map(|piece| {
        let piece = piece.strip_suffix("' does not have a commit checked out")?;
        let (_, name) = piece.rsplit_once('\'')?;
        let bare = name.strip_suffix('/').filter(|bare| !bare.is_empty());
        Some(bare.unwrap_or(name).to_owned())
    });
    named.filter(|name| !name.is_empty()).collect()
}

struct Staged {
    linked: bool,
    path: String,
}

/// What is staged, as git lists it.
async fn staged(git: &Git, path: &Path) -> Result<Vec<Staged>, GitFailed> {
    let listed = git.git(path, ["ls-files", "--stage", "-z"]).await?;
    let lines = listed.split('\0').filter(|line| !line.is_empty());
    Ok(lines
        .map(|line| Staged {
            linked: line.starts_with("160000"),
            path: line
                .split_once('\t')
                .map_or(line, |(_, path)| path)
                .to_owned(),
        })
        .collect())
}

/// Stages everything in the folder git doesn't ignore, then its first commit, refused where what's staged is too much or
/// holds repositories: how many files it has.
async fn commit_what_is_there(git: &Git, path: &str, most: usize) -> Result<usize, ActError> {
    let at = Path::new(path);
    let inside =
        |names: Vec<String>| refused_of(FolderRefusal::RepositoriesInside, path, None, Some(names));
    // A repository inside with no commit yet git won't stage at all, and names it.
    if let Err(failed) = git.git(at, ["add", "--all"]).await {
        return Err(
            if failed.stderr.contains("does not have a commit checked out") {
                inside(uncommitted_in(&failed.stderr))
            } else {
                failed.into()
            },
        );
    }
    let all = staged(git, at).await?;
    // What holds secrets never goes in by itself: taken out of what's staged, each by its literal path.
    let (secrets, files): (Vec<_>, Vec<_>) = all.into_iter().partition(|one| is_secret(&one.path));
    if !secrets.is_empty() {
        let named = secrets.iter().map(|one| format!(":(literal){}", one.path));
        let args = ["rm", "--cached", "--quiet", "--"].map(str::to_owned);
        git.git(at, args.into_iter().chain(named)).await?;
    }
    // A folder with a .git of its own, staged as an empty link: its files would be in no commit.
    let links: Vec<String> = files
        .iter()
        .filter(|one| one.linked)
        .map(|one| one.path.clone())
        .collect();
    if !links.is_empty() {
        return Err(inside(links));
    }
    if files.len() > most {
        let count = Some(files.len());
        return Err(refused_of(FolderRefusal::TooMany, path, count, None));
    }
    git.commit_first(at).await?;
    Ok(files.len())
}

/// The root of the repository a folder is in; none where git says it is in none. Any other failure is said as it is, never
/// taken for none.
async fn root_of(git: &Git, path: &str) -> Result<Option<String>, ActError> {
    static NONE: LazyLock<Pattern> = LazyLock::new(|| Pattern::any_case("not a git repository"));
    match git.top_level(Path::new(path)).await {
        Ok(root) => Ok(Some(on_disk(move || real(&root)).await?)),
        Err(failed) if NONE.test(&failed.stderr) => Ok(None),
        Err(failed) => Err(failed.into()),
    }
}

/// What a repository with no commit yet has staged, put back where its first commit fails.
struct Index {
    path: PathBuf,
    held: Option<Vec<u8>>,
}

impl Index {
    async fn of(git: &Git, root: &Path) -> Result<Self, ActError> {
        let named = git.git(root, ["rev-parse", "--git-path", "index"]).await?;
        let path = root.join(named);
        let at = path.clone();
        let held = on_disk(move || std::fs::read(at)).await?.ok();
        Ok(Self { path, held })
    }

    /// Puts it back as git writes an index: whole, under git's own lock for it. One git is at now is left to it.
    async fn put_back(self) {
        let write = move || -> io::Result<()> {
            let Some(held) = self.held else {
                return Ok(());
            };
            let lock = self.path.with_extension("lock");
            let mut file = std::fs::File::create_new(&lock)?;
            let written = file
                .write_all(&held)
                .and_then(|()| std::fs::rename(&lock, &self.path));
            if written.is_err() {
                let _ = std::fs::remove_file(&lock);
            }
            written
        };
        if let Ok(Err(error)) = on_disk(write).await {
            let reason = error.to_string();
            tracing::warn!(reason, "What was staged could not be staged again");
        }
    }
}

/// Starts git in a folder.
const INIT: [&str; 3] = ["init", "--quiet", "--initial-branch=main"];

/// Hides a folder in Windows' Explorer, as git does the `.git` it makes itself; one it can't is only seen there.
#[cfg(windows)]
fn hide(path: &Path) {
    use std::os::windows::process::CommandExt;
    /// No console window comes up for it.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut attrib = std::process::Command::new("attrib");
    attrib.arg("+h").arg(path).creation_flags(CREATE_NO_WINDOW);
    let _ = attrib.output();
}

/// Nothing to do elsewhere: a name with a dot first is hidden.
#[cfg(not(windows))]
fn hide(_: &Path) {}

/// What starting git in a folder made there, which goes again where it fails, or is cut short.
struct Started {
    git: PathBuf,
    ignore: Option<PathBuf>,
    undo: Vec<Making>,
}

impl Started {
    /// Makes the `.git` git starts in: refused where one came since the folder was read, which is never touched.
    async fn at(git: &Git, path: &str) -> Result<Self, ActError> {
        let at = Path::new(path).join(".git");
        let made = at.clone();
        let making = move || {
            std::fs::create_dir(&made)?;
            let making = Making::new(&made);
            hide(&made);
            Ok(making)
        };
        let made: io::Result<Making> = on_disk(making).await?;
        match made {
            Ok(making) => Ok(Self {
                git: at,
                ignore: None,
                undo: vec![making],
            }),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(folder_refused(FolderRefusal::BrokenRepository, path))
            }
            // Git says why it can't start there, in the words it has for it; what it could after all is left as it made it.
            Err(error) => Err(match git.git(Path::new(path), INIT).await {
                Err(failed) => failed.into(),
                Ok(_) => ReadError::unreadable(path, error).into(),
            }),
        }
    }

    /// Writes what the new repository ignores, where nothing says it yet.
    async fn ignoring(&mut self, path: &str) -> Result<(), ActError> {
        let ignore = Path::new(path).join(".gitignore");
        let at = ignore.clone();
        let written = on_disk(move || {
            let mut file = std::fs::File::create_new(&at)?;
            let making = Making::new(&at);
            file.write_all(IGNORED.as_bytes()).map(|()| making)
        });
        let making = written
            .await?
            .map_err(|_: io::Error| folder_refused(FolderRefusal::Unreadable, path))?;
        self.undo.push(making);
        self.ignore = Some(ignore);
        Ok(())
    }

    fn done(self) {
        self.undo.into_iter().for_each(Making::done);
    }

    async fn undone(self) {
        const WHAT: &str = "where git couldn’t be started";
        clean_up(self.git.clone(), WHAT).await;
        if let Some(ignore) = &self.ignore {
            clean_up(ignore.clone(), WHAT).await;
        }
        self.done();
    }
}

async fn start(
    git: &Git,
    path: &str,
    ignoring: bool,
    most: usize,
    started: &mut Started,
) -> Result<usize, ActError> {
    git.git(Path::new(path), INIT).await?;
    if ignoring {
        started.ignoring(path).await?;
    }
    commit_what_is_there(git, path, most).await
}

/// Makes the folder at `opened` ready to be a project's repository: git, and a first commit, where it hasn't them. A
/// folder inside a repository is that repository's, ready or not, and is left as it is. `home` is the person's own folder.
pub async fn prepare_folder(git: &Git, opened: &str, home: &str) -> Result<Prepared, ActError> {
    prepare(git, opened, home, MOST_FILES).await
}

/// As [`prepare_folder`], with `most` files at most.
pub async fn prepare(
    git: &Git,
    opened: &str,
    home: &str,
    most: usize,
) -> Result<Prepared, ActError> {
    let opened = opened.to_owned();
    let (path, listed) = on_disk(move || {
        let path = real(&opened);
        let has = |name: &str| Path::new(&path).join(name).symlink_metadata().is_ok();
        let listed = std::fs::read_dir(&path).map(|_| (has(".git"), has(".gitignore")));
        (path, listed)
    })
    .await?;
    let (broken, ignored) = listed.map_err(|_| folder_refused(FolderRefusal::Unreadable, &path))?;
    if let Some(root) = root_of(git, &path).await? {
        let at = Path::new(&root);
        let branch = git.current_branch(at).await;
        let branch = branch.unwrap_or_else(|| "main".to_owned());
        if root != path || git.commit_of(at, "HEAD").await.is_ok() {
            return Ok(Prepared {
                did: PreparedFolderDid::Nothing,
                path: root,
                branch,
                files: 0,
            });
        }
        // A repository with no commit yet: what's in it is its first, on the branch it is on.
        let index = Index::of(git, at).await?;
        return match commit_what_is_there(git, &root, most).await {
            Ok(files) => Ok(Prepared {
                did: PreparedFolderDid::Committed,
                path: root,
                branch,
                files,
            }),
            Err(refused) => {
                let _ = git.git(at, ["reset", "--quiet"]).await;
                index.put_back().await;
                Err(refused)
            }
        };
    }
    let (at, home) = (path.clone(), home.to_owned());
    if on_disk(move || too_wide(&at, &home)).await? {
        return Err(folder_refused(FolderRefusal::TooWide, &path));
    }
    // A .git git can't read is someone's repository, damaged: refused, and never started over or taken away.
    if broken {
        return Err(folder_refused(FolderRefusal::BrokenRepository, &path));
    }
    let mut started = Started::at(git, &path).await?;
    match start(git, &path, !ignored, most, &mut started).await {
        Ok(files) => {
            started.done();
            Ok(Prepared {
                did: PreparedFolderDid::Started,
                path,
                branch: "main".to_owned(),
                files,
            })
        }
        Err(refused) => {
            started.undone().await;
            Err(refused)
        }
    }
}

/// Whether `path` holds nothing: nothing there, or an empty folder. A link is never free, even to an empty folder: what
/// went there would land wherever it points, outside the place it was asked for. It waits on the disk.
pub(super) fn free(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(found) => {
            found.is_dir()
                && std::fs::read_dir(path).is_ok_and(|mut inside| inside.next().is_none())
        }
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// Moves a whole folder to `path`, where that is free: not there, or an empty folder, which goes (only an empty one can).
/// Refused where something is in it by now, another of the same name say, which stays as it is, or where it's a link,
/// which is never followed.
fn settle_into(from: &Path, path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        // Only an empty folder may go: removing more would take what another just put there.
        Ok(found) if found.is_dir() => std::fs::remove_dir(path)?,
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    // A rename never replaces a folder with anything in it, nor a file or a link: what landed since stays, and this one is
    // refused.
    std::fs::rename(from, path)
}

/// Builds what goes at `path` in a hidden folder of its own beside it, then moves it in whole, and only where `path` is
/// still free. Nothing owns `path` until that one move: a clone and a new repository of one name at once never meet, nor
/// two of either, and the one that finds it taken takes away only its own. Where the build fails, or is stopped, its
/// folder goes.
pub(super) async fn land_whole<E: From<ActError>, F: Future<Output = Result<(), E>>>(
    path: &Path,
    doing: &'static str,
    build: impl FnOnce(PathBuf) -> F,
    taken: impl FnOnce() -> ActError,
) -> Result<(), E> {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes)
        .map_err(|error| ActError::from(ReadError::unreadable("a folder’s name", error)))?;
    let name = base_name(&path.to_string_lossy());
    let mut hidden = format!(".{name}.{doing}-");
    for byte in bytes {
        let _ = write!(hidden, "{byte:02x}");
    }
    // Hidden, as the finder passes it over, and on the same disk, so it moves into place whole.
    let staging = path.with_file_name(hidden);
    let making = Making::new(&staging);
    let landed = match build(staging.clone()).await {
        Ok(()) => {
            let (from, to) = (staging.clone(), path.to_owned());
            match on_disk(move || settle_into(&from, &to)).await {
                Ok(settled) => settled.map_err(|_| taken().into()),
                Err(stopped) => Err(ActError::from(stopped).into()),
            }
        }
        Err(refused) => Err(refused),
    };
    if landed.is_err() {
        clean_up(staging, &format!("where {doing} {name} didn’t finish")).await;
    }
    making.done();
    landed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_holds_secrets_is_known_by_its_name() {
        for path in [
            ".env",
            "app/.env.local",
            ".env.example.local",
            "certs/server.pem",
            "a.key",
            ".env.pem",
            "id_rsa",
            "keys/id_ed25519",
        ] {
            assert!(is_secret(path), "{path}");
        }
        for path in [
            ".env.example",
            ".env.sample",
            ".env.",
            ".environment",
            "env",
            ".pem",
            "id_rsa.pub",
            "app/key",
            ".env/readme",
        ] {
            assert!(!is_secret(path), "{path}");
        }
    }

    #[test]
    fn reads_which_repositories_have_no_commit_yet() {
        let said = "error: 'one/' does not have a commit checked out\nerror: 'b/two' does not have a commit checked out\nfatal: adding files failed";
        assert_eq!(uncommitted_in(said), ["one", "b/two"]);
        assert!(uncommitted_in("fatal: something else").is_empty());
    }
}
