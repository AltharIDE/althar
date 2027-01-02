//! Pictures an agent shows the person in its thread at any time (`show_pictures`): kept in the artifact store as a step's
//! screenshots are, so they stay once the worktree goes, in the turn that showed them.

use althar_domain::kinds;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_place::worktrees::coordinator_folder::coordinator_folder_at;
use althar_rt_store::artifacts::handed::Place;
use althar_rt_store::content;
use althar_rt_store::evidence::handing::{Refusal, keep_shown, read_shown};
use althar_rt_store::items::{At, Links, add_linked};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_tools::access::Access;
use althar_tools::catalog::Role;

use super::{Tools, not_kept, refuses};
use crate::runs::worktrees::worktrees_of;

/// The coordinator's folders in a project: each copy first, as it works in one and names a picture from there, then the
/// folder they are in.
fn copies(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<(String, Vec<String>)>, ReadError> {
    let project = "SELECT slug FROM projects WHERE id = ?1";
    let project: Option<String> = first(connection, project, [project_id], |row| row.get(0))?;
    let copies =
        "SELECT slug FROM repository_bindings WHERE project_id = ?1 AND detached_at IS NULL
        ORDER BY created_at, rowid";
    let copies = rows(connection, copies, [project_id], |row| row.get(0))?;
    Ok(project.map(|project| (project, copies)))
}

impl Tools {
    /// Where an agent's pictures are: a lead's in its worktrees, the coordinator's in its copies.
    async fn folders_of(&self, access: &Access) -> Result<Vec<String>, ActError> {
        if access.role == Role::Coordinator {
            let project_id = access.project_id.clone();
            let found = self.read(move |connection| copies(connection, &project_id));
            let Some((project, copies)) = found.await? else {
                return Ok(Vec::new());
            };
            let folder = coordinator_folder_at(&self.worktree_root.now(), &project);
            let copies = copies.iter().map(|copy| folder.join(copy));
            let folders = copies.chain([folder.clone()]);
            return Ok(folders
                .map(|folder| folder.to_string_lossy().into_owned())
                .collect());
        }
        let Some(task_id) = access.task_id.clone() else {
            return Err(refuses(
                "This tool is for a task’s lead or the coordinator.",
            ));
        };
        let device_id = self.runs.instance.device_id.clone();
        let worktrees = self.read(move |connection| worktrees_of(connection, &device_id, &task_id));
        Ok(worktrees.await?.into_iter().map(|one| one.path).collect())
    }

    /// `show_pictures`: with a step open or none.
    pub(super) async fn show_pictures(
        self,
        access: Access,
        given: Json,
    ) -> Result<String, ActError> {
        let folders = self.folders_of(&access).await?;
        let place = (access.role == Role::Coordinator).then_some("your copies of the project");
        let read = tokio::task::spawn_blocking(move || {
            let pictures = match given.get("pictures") {
                Some(Json::List(pictures)) => pictures.as_slice(),
                _ => &[],
            };
            read_shown(pictures, &folders, place)
        });
        let broke = |_| Err(Refusal("Althar couldn’t read those pictures.".to_owned()));
        let shown = read.await.unwrap_or_else(broke).map_err(not_kept)?;
        let item_id = self
            .write(|writing| Ok(writing.id::<kinds::ThreadItem>()?))
            .await?;
        let place = Place {
            project_id: access.project_id.clone(),
            item_id: item_id.clone(),
            folders: Vec::new(),
        };
        let pictures = keep_shown(&self.keeper, &place, shown).await;
        let count = pictures.len();
        let add = self.write(move |writing| {
            let session = writing.read::<_, ActError>(|connection| {
                let session = "SELECT id FROM provider_sessions WHERE id = ?1";
                Ok(first(connection, session, [&access.session_id], |row| {
                    row.get(0)
                })?)
            })?;
            let at = At {
                session_id: session,
                ..At::of(&access.project_id, &access.thread_id)
            };
            let links = Links {
                id: Some(item_id),
                ..Links::default()
            };
            let content = content!(Pictures; "pictures" => Json::List(pictures));
            add_linked(writing, &at, &content, links)?;
            Ok(())
        });
        add.await?;
        let (them, it) = match count {
            1 => ("it".to_owned(), "it"),
            count => (format!("the {count}"), "them"),
        };
        Ok(format!(
            "Althar shows {them} in the thread now, each with its caption, and keeps {it}: don't list {it} again in what you say."
        ))
    }
}
