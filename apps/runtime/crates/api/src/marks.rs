//! What the person marks and changes of what is there already, each only its own rows, of the `projects`, `tasks` and
//! `workspace` areas (packages/runtime/src/api): a project's name, ink, tracker and repositories, its notes, a task's
//! pin, and their leaving Home.

use althar_record::{fields, sql};
use althar_rt_place::projects::By;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, notes};
use althar_wire::generated::{
    DropProjectNotePayload, EditProjectNotePayload, LeaveOutRepositoryPayload, LeftHomePayload,
    PinTaskPayload, RenameProjectPayload, SetProjectInkPayload, SetProjectTrackerPayload,
};
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};

fn by<P>(asked: &Commanded<P>) -> By<'_> {
    By {
        instance: asked.instance(),
        command_id: Some(&asked.command_id),
    }
}

/// `RenameProject`.
pub async fn rename_project(asked: Commanded<RenameProjectPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).rename(writing, &given.project_id, &given.name)
    })
    .await
}

/// `SetProjectInk`.
pub async fn set_project_ink(asked: Commanded<SetProjectInkPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).set_ink(writing, &given.project_id, given.ink)
    })
    .await
}

/// `SetProjectTracker`.
pub async fn set_project_tracker(asked: Commanded<SetProjectTrackerPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).set_tracker(writing, &given.project_id, given.tracker.as_ref())
    })
    .await
}

/// `LeaveOutRepository`.
pub async fn leave_out_repository(asked: Commanded<LeaveOutRepositoryPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).leave_out(writing, &given.project_id, &given.repository_id)
    })
    .await
}

/// `EditProjectNote`.
pub async fn edit_project_note(asked: Commanded<EditProjectNotePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let payload = fields! {
            "projectId" => given.project_id.as_str(),
            "noteId" => given.note_id.as_str(),
            "body" => given.body.as_str(),
        };
        let envelope = asked.envelope("project.note.edit", payload);
        notes::edit(
            writing,
            &envelope,
            &given.project_id,
            &given.note_id,
            &given.body,
        )
    })
    .await
}

/// `DropProjectNote`.
pub async fn drop_project_note(asked: Commanded<DropProjectNotePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let payload = fields! {
            "projectId" => given.project_id.as_str(),
            "noteId" => given.note_id.as_str(),
        };
        let envelope = asked.envelope("project.note.drop", payload);
        notes::drop(writing, &envelope, &given.project_id, &given.note_id)
    })
    .await
}

/// `PinTask`: the person's own mark, theirs alone. Pinned twice it stays as first pinned, and unpinned it is gone.
pub async fn pin_task(asked: Commanded<PinTaskPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let task_id = asked.payload.task_id.as_str();
        let actor_id = asked.caller.identity.actor_id.as_str();
        let project_id: String = writing.read(|connection| {
            let sql = "SELECT project_id FROM tasks WHERE id = ?1";
            first(connection, sql, [task_id], |row| row.get(0))?
                .ok_or_else(|| ActError::not_found("task", task_id))
        })?;
        if !asked.payload.pinned {
            writing.run(
                sql!("DELETE FROM pins WHERE actor_id = ?1 AND task_id = ?2"),
                (actor_id, task_id),
            )?;
            return Ok(());
        }
        writing.run(
            sql!(
                "INSERT INTO pins (actor_id, task_id, project_id, pinned_at) VALUES (?1, ?2, ?3, ?4)
              ON CONFLICT (actor_id, task_id) DO NOTHING"
            ),
            (actor_id, task_id, project_id, writing.timestamp()?),
        )?;
        Ok(())
    })
    .await
}

/// `LeftHome`: when this device last looked at it.
pub async fn left_home(asked: Commanded<LeftHomePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        writing.run(
            sql!("UPDATE devices SET home_looked_at = ?1 WHERE id = ?2"),
            (writing.timestamp()?, &asked.caller.identity.device_id),
        )?;
        Ok(())
    })
    .await
}
