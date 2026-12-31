//! A repository that isn't there yet, for a project that starts from nothing
//! (packages/runtime/src/workspace/projects/newRepository.ts): a folder named after the project, in a folder the person
//! chose, made a git repository with a first commit. It is placed first, read without changing anything, so the page can
//! say where it will be; it is made only as the project is. An empty folder of its name is used; one with anything in it is
//! refused, as it may be someone's work, as is a link, which would put it wherever that points.

use std::path::Path;

use althar_git::Git;
use althar_kit::errors::{ErrorCode, RepositoryRefusedWhy};
use althar_rt_store::{ActError, ReadError};

use super::folder_setup::{free, land_whole};
use super::names::slugify;
use super::{base_name, on_disk, real};

/// Where a new repository would go: its folder's name and its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub name: String,
    pub path: String,
}

fn taken(name: &str, parent: &str) -> ActError {
    ErrorCode::RepositoryRefused {
        why: RepositoryRefusedWhy::Taken,
        name: Some(name.to_owned()),
        r#in: Some(base_name(parent)),
    }
    .into()
}

/// Where a repository named after `name` would go in `parent`, read without making anything; refused where it can't.
pub async fn place_repository(parent: &str, name: &str) -> Result<Placed, ActError> {
    let folder = slugify(name, "");
    if folder.is_empty() {
        return Err(ErrorCode::RepositoryRefused {
            why: RepositoryRefusedWhy::NoName,
            name: None,
            r#in: None,
        }
        .into());
    }
    let (within, named) = (parent.to_owned(), folder.clone());
    let placed = on_disk(move || {
        let path = Path::new(&real(&within)).join(named);
        free(&path).then(|| path.to_string_lossy().into_owned())
    });
    match placed.await? {
        Some(path) => Ok(Placed { name: folder, path }),
        None => Err(taken(&folder, parent)),
    }
}

/// Makes it: the repository and its first commit, in a folder of its own beside where it goes, moved in once it's whole
/// and only where that is still free. Where git fails, or something of the name landed there first, only its own folder
/// goes, so trying again finds the place as it was.
pub async fn make_repository(git: &Git, parent: &str, name: &str) -> Result<Placed, ActError> {
    let placed = place_repository(parent, name).await?;
    let path = Path::new(&placed.path);
    // The place itself is made where it isn't there yet, as a workspace's first place for projects is.
    if let Some(above) = path.parent().map(Path::to_owned) {
        make_folder(move || std::fs::create_dir_all(above), parent).await?;
    }
    let build = |staging: std::path::PathBuf| async move {
        let folder = staging.clone();
        make_folder(move || std::fs::create_dir(folder), parent).await?;
        git.start_repository(&staging).await?;
        Ok::<_, ActError>(())
    };
    land_whole(path, "making", build, || taken(&placed.name, parent)).await?;
    let Placed { name, path } = placed;
    let path = on_disk(move || real(&path)).await?;
    Ok(Placed { name, path })
}

async fn make_folder(
    make: impl FnOnce() -> std::io::Result<()> + Send + 'static,
    named: &str,
) -> Result<(), ReadError> {
    on_disk(make)
        .await?
        .map_err(|error| ReadError::unreadable(named, error))
}
