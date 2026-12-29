//! Folders of this computer, of the `projects` area (packages/runtime/src/api/projects.ts): what the person chose, by its
//! grant, never a path elsewhere; what one is, one got ready for a project, and a repository made in one.

use althar_rt_place::projects::folder_setup::prepare_folder;
use althar_rt_place::projects::found::Place;
use althar_rt_place::projects::grants::GrantKind;
use althar_rt_place::projects::new_repository::{make_repository, place_repository};
use althar_rt_place::projects::opening::Opening;
use althar_rt_place::projects::reading::Found;
use althar_wire::generated::{
    FolderReading, FolderReadingProject, FolderReadingRemoved, FoundRepository,
    GrantWorkspaceFolderPayload, GrantedFolder, MadeRepository, MakeRepositoryPayload,
    PlaceRepositoryPayload, PlacedRepository, PrepareFolderPayload, PreparedFolder,
    ReadFolderPayload, WorkspaceFolders, WorkspaceFoldersPlace, WorkspaceRepository,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::{act_failed, read_failed};

fn found(one: Found) -> FoundRepository {
    FoundRepository {
        path: one.path,
        folder: one.folder,
        name: one.name,
        branch: one.branch,
        remote: one.remote,
        commits: Some(one.commits),
        extra: Default::default(),
    }
}

fn reading(opening: Opening) -> FolderReading {
    let Opening {
        reading,
        project,
        removed,
    } = opening;
    FolderReading {
        kind: reading.kind,
        name: reading.name,
        repositories: reading.repositories.into_iter().map(found).collect(),
        empty: reading.empty,
        path: reading.path,
        project: project.map(|known| FolderReadingProject {
            id: known.id,
            name: known.name,
            extra: Default::default(),
        }),
        removed: removed.map(|known| FolderReadingRemoved {
            id: known.id,
            name: known.name,
            extra: Default::default(),
        }),
        extra: Default::default(),
    }
}

/// `ReadFolder`.
pub async fn read_folder(
    (services, _, payload): Asked<ReadFolderPayload>,
) -> Answered<FolderReading> {
    let path = services.folders.grants.path(&payload.grant).await;
    let path = path.map_err(read_failed("ReadFolder"))?;
    let opening = services.projects.opening(&path).await;
    opening.map(reading).map_err(act_failed("ReadFolder"))
}

/// `FindWorkspaceFolders`.
pub async fn find_workspace_folders(
    (services, ..): Asked<NoPayload>,
) -> Answered<WorkspaceFolders> {
    let found = services.folders.home.found().await;
    let found = found.map_err(read_failed("FindWorkspaceFolders"))?;
    let repositories = found.repositories.into_iter();
    Ok(WorkspaceFolders {
        looked_in: found.looked_in,
        repositories: repositories
            .map(|one| WorkspaceRepository {
                grant: one.grant,
                name: one.name,
                r#where: one.shown,
                branch: one.branch,
                worked: one.worked.into(),
                extra: Default::default(),
            })
            .collect(),
        place: WorkspaceFoldersPlace {
            grant: found.place.grant,
            r#where: found.place.shown,
            extra: Default::default(),
        },
        extra: Default::default(),
    })
}

/// `GrantWorkspaceFolder`.
pub async fn grant_workspace_folder(
    (services, _, payload): Asked<GrantWorkspaceFolderPayload>,
) -> Answered<GrantedFolder> {
    let granted = services.folders.home.granted(&payload.path).await;
    let Place { grant, shown } = granted.map_err(read_failed("GrantWorkspaceFolder"))?;
    Ok(GrantedFolder {
        grant,
        r#where: shown,
        extra: Default::default(),
    })
}

/// `PlaceRepository`.
pub async fn place(
    (services, _, payload): Asked<PlaceRepositoryPayload>,
) -> Answered<PlacedRepository> {
    let parent = services.folders.grants.place(&payload.grant).await;
    let parent = parent.map_err(read_failed("PlaceRepository"))?;
    let placed = place_repository(&parent, &payload.name).await;
    let placed = placed.map_err(act_failed("PlaceRepository"))?;
    Ok(PlacedRepository {
        name: placed.name,
        path: placed.path,
        extra: Default::default(),
    })
}

/// `MakeRepository`.
pub async fn make(
    (services, _, payload): Asked<MakeRepositoryPayload>,
) -> Answered<MadeRepository> {
    const CALL: &str = "MakeRepository";
    let grants = &services.folders.grants;
    let parent = grants.place(&payload.grant).await;
    let parent = parent.map_err(read_failed(CALL))?;
    let made = make_repository(&services.queries.git, &parent, &payload.name).await;
    let path = made.map_err(act_failed(CALL))?.path;
    let grant = grants.allow(&path, GrantKind::Repository).await;
    Ok(MadeRepository {
        grant: grant.map_err(read_failed(CALL))?,
        path,
        extra: Default::default(),
    })
}

/// `PrepareFolder`.
pub async fn prepare(asked: Commanded<PrepareFolderPayload>) -> Answered<PreparedFolder> {
    let (services, given) = (&asked.services, &asked.payload);
    let folders = &services.folders;
    let root = folders.grants.inside(&given.grant, given.path.as_deref());
    let root = root.await.map_err(read_failed("PrepareFolder"))?;
    let person = folders.person_home.to_string_lossy();
    let prepared = prepare_folder(&services.queries.git, &root, &person).await;
    let prepared = prepared.map_err(act_failed("PrepareFolder"))?;
    Ok(PreparedFolder {
        did: prepared.did,
        path: prepared.path,
        branch: prepared.branch,
        files: (prepared.files as f64).into(),
        extra: Default::default(),
    })
}
