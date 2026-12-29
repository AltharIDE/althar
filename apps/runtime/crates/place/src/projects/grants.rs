//! Folders the person chose, by grant (packages/runtime/src/workspace/projects/folders.ts; docs/architecture/07: the
//! window gets no API that takes an arbitrary path). The app's main process, which showed the folder picker or received the
//! drop, allows the folder here and hands the window the grant; the window opens the project by it. Grants last for the
//! launch.
//!
//! A workspace grants folders too, to a window on another computer that can't show its picker there: the repositories it
//! finds and makes, and where new code goes. Those grants open no more than that, whoever holds them.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io;
use std::path::{MAIN_SEPARATOR, Path};
use std::sync::{Arc, Mutex, PoisonError};

use althar_kit::files::real_path;
use althar_rt_store::ReadError;

use super::{on_disk, real};

/// What a grant opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GrantKind {
    /// A folder the person chose, and anything in it.
    Chosen,
    /// A repository the workspace found, cloned or made: its root and nothing in it by another path, and only while it is
    /// still that repository where it was, links followed.
    Repository,
    /// Where new code goes: a clone or a new repository is made in it, and nothing in it is read or opened.
    Place,
}

#[derive(Clone, Debug)]
struct Granted {
    path: String,
    kind: GrantKind,
}

impl Granted {
    /// Whether it is still what was granted.
    fn stands(&self) -> bool {
        match self.kind {
            GrantKind::Chosen => true,
            GrantKind::Repository => still_repository(&self.path),
            GrantKind::Place => still_place(&self.path),
        }
    }
}

/// Whether the repository granted at `root` is still there: the same folder, links followed, with git's own folder in it.
fn still_repository(root: &str) -> bool {
    let root = Path::new(root);
    real_path(root).is_ok_and(|real| real == root)
        && std::fs::symlink_metadata(root.join(".git")).is_ok_and(|git| git.is_dir())
}

/// Whether the place granted at `path` is still where it was, links followed; one not made yet is made where it was named.
fn still_place(path: &str) -> bool {
    let path = Path::new(path);
    match real_path(path) {
        Ok(real) => {
            real == path && std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
        }
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

fn missing(id: &str) -> ReadError {
    ReadError::not_found("folder", id)
}

/// The grants of one launch. Cloning it shares them.
#[derive(Clone, Debug, Default)]
pub struct Grants(Arc<Mutex<HashMap<String, Granted>>>);

impl Grants {
    /// Allows a folder; the grant that names it.
    pub async fn allow(&self, path: &str, kind: GrantKind) -> Result<String, ReadError> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|error| ReadError::unreadable("a grant", error))?;
        let grant = bytes.iter().fold("grant_".to_owned(), |mut grant, byte| {
            let _ = write!(grant, "{byte:02x}");
            grant
        });
        // A workspace's own grants are kept as the disk has them, so a link put in their place later doesn't move them.
        let path = match kind {
            GrantKind::Chosen => path.to_owned(),
            GrantKind::Repository | GrantKind::Place => {
                let path = path.to_owned();
                on_disk(move || real(&path)).await?
            }
        };
        let mut grants = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        grants.insert(grant.clone(), Granted { path, kind });
        Ok(grant)
    }

    /// What the grant is of, where it may be used as `uses` says.
    fn known(&self, grant: &str, uses: &[GrantKind]) -> Option<Granted> {
        let grants = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = grants.get(grant).cloned();
        known.filter(|one| uses.contains(&one.kind))
    }

    /// The grant's folder, where it may be used as `uses` says and is still what was granted.
    async fn granted(&self, grant: &str, uses: &[GrantKind]) -> Result<Granted, ReadError> {
        let one = self.known(grant, uses).ok_or_else(|| missing(grant))?;
        let stands = on_disk(move || one.stands().then_some(one)).await?;
        stands.ok_or_else(|| missing(grant))
    }

    /// The folder a grant names, to read or open: never a place's.
    pub async fn path(&self, grant: &str) -> Result<String, ReadError> {
        let uses = [GrantKind::Chosen, GrantKind::Repository];
        Ok(self.granted(grant, &uses).await?.path)
    }

    /// As [`Self::path`], for what is on a thread that waits on the disk already; none where it isn't there to read.
    pub fn path_blocking(&self, grant: &str) -> Option<String> {
        let one = self.known(grant, &[GrantKind::Chosen, GrantKind::Repository])?;
        one.stands().then_some(one.path)
    }

    /// The folder at `path` in a grant's, as the disk has it, or the grant's own without one: anywhere in a folder the
    /// person chose; only its root for a repository's; never in a place.
    pub async fn inside(&self, grant: &str, path: Option<&str>) -> Result<String, ReadError> {
        let uses = [GrantKind::Chosen, GrantKind::Repository];
        let one = self.granted(grant, &uses).await?;
        let asked = path.map(str::to_owned);
        let named = asked.clone();
        let found = on_disk(move || {
            let chosen = real(&one.path);
            let Some(path) = named else {
                return Some(chosen);
            };
            let at = real(&path);
            let within = at == chosen
                || (one.kind == GrantKind::Chosen
                    && at.starts_with(&format!("{chosen}{MAIN_SEPARATOR}")));
            within.then_some(at)
        });
        found
            .await?
            .ok_or_else(|| missing(asked.as_deref().unwrap_or(grant)))
    }

    /// Where a clone or a new repository goes, by a grant: a place's, or a folder the person chose; never a repository's.
    pub async fn place(&self, grant: &str) -> Result<String, ReadError> {
        let uses = [GrantKind::Chosen, GrantKind::Place];
        Ok(self.granted(grant, &uses).await?.path)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[tokio::test]
    async fn each_kind_of_grant_opens_only_what_it_is_for() {
        let held = tempfile::tempdir().unwrap();
        let home = held.path().canonicalize().unwrap();
        let repository = home.join("app");
        fs::create_dir_all(repository.join(".git")).unwrap();
        fs::create_dir_all(repository.join("src")).unwrap();
        symlink("/", home.join("out")).unwrap();
        let grants = Grants::default();

        let chosen = grants.allow(&text(&home), GrantKind::Chosen).await.unwrap();
        assert_eq!(grants.path(&chosen).await.unwrap(), text(&home));
        assert_eq!(grants.place(&chosen).await.unwrap(), text(&home));
        let src = text(&repository.join("src"));
        assert_eq!(grants.inside(&chosen, Some(&src)).await.unwrap(), src);
        // By a link out of it, or by a folder beside it with a longer name.
        let out = text(&home.join("out/tmp"));
        assert!(grants.inside(&chosen, Some(&out)).await.is_err());
        let beside = format!("{}-other", text(&home));
        fs::create_dir(&beside).unwrap();
        assert!(grants.inside(&chosen, Some(&beside)).await.is_err());
        fs::remove_dir(&beside).unwrap();

        let root = text(&repository);
        let found = grants.allow(&root, GrantKind::Repository).await.unwrap();
        assert_eq!(grants.inside(&found, Some(&root)).await.unwrap(), root);
        assert!(grants.inside(&found, Some(&src)).await.is_err());
        assert!(grants.place(&found).await.is_err());
        // Moved away, and a link left in its place: no longer the repository that was granted.
        fs::rename(&repository, home.join("moved")).unwrap();
        symlink(home.join("moved"), &repository).unwrap();
        assert!(grants.path(&found).await.is_err());

        let later = text(&home.join("projects"));
        let place = grants.allow(&later, GrantKind::Place).await.unwrap();
        assert_eq!(grants.place(&place).await.unwrap(), later);
        assert!(grants.path(&place).await.is_err());
        symlink("/", &later).unwrap();
        assert!(grants.place(&place).await.is_err());
        assert!(grants.path("grant_none").await.is_err());
    }
}
