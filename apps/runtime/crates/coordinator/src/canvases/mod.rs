//! A project's canvases (ADR-104; packages/runtime/src/coordinator/canvases): what one may be ([`kinds`], [`boards`]), its
//! copies in agents' folders ([`files`]), its saves in a repository ([`saves`], [`git`]),
//! what an agent sees of one ([`look`]), and what the person says of one:
//! that they opened it at a version (`seeCanvas`, canvases.ts), that it goes (`deleteCanvas`), and the folder the project's
//! go to (`setHome`, canvasSaves.ts).

pub mod boards;
pub mod files;
mod git;
pub mod kinds;
pub mod look;
pub mod saves;

use std::io;
use std::sync::LazyLock;

use althar_domain::AggregateType;
use althar_record::rusqlite::Connection;
use althar_record::{Change, Writing, sql};
use althar_rt_place::projects::Projects;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};
use althar_wire::generated::{
    ArtifactsHome, ArtifactsHow, ArtifactsPlace, ArtifactsPlaceGuess, SetArtifactsHomePayloadHome,
};
use regex::Regex;

/// A random id, as `randomUUID()` writes one.
fn random_id() -> io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let bits = u128::from_be_bytes(bytes);
    // Its version, 4, and its variant.
    let bits = bits & !(0xF << 76) & !(0x3 << 62) | (4 << 76) | (0x2 << 62);
    let hex = format!("{bits:032x}");
    let part = |from, to| hex.get(from..to).unwrap_or_default();
    let parts = [(0, 8), (8, 12), (12, 16), (16, 20), (20, 32)];
    Ok(parts.map(|(from, to)| part(from, to)).join("-"))
}

/// Each window and device showing the project reads the canvas again.
pub(crate) fn changed(
    writing: &Writing<'_>,
    project_id: &str,
    canvas_id: &str,
) -> Result<(), ActError> {
    writing.notify(&Change {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Canvas,
        aggregate_id: canvas_id,
        revision: 1,
    })?;
    Ok(())
}

/// The person deletes a canvas for good (ADR-104: agents never do). Its versions, comments, copies' records and save go with
/// its row; its chats are the caller's to abandon first. Files committed to a repository stay in it. Deleted already, nothing
/// happens.
pub fn delete(writing: &Writing<'_>, canvas_id: &str) -> Result<(), ActError> {
    let project: Option<String> = writing.read(|connection| {
        let found = first(
            connection,
            "SELECT project_id FROM canvases WHERE id = ?1",
            [canvas_id],
            |row| row.get(0),
        );
        found.map_err(ActError::from)
    })?;
    let Some(project_id) = project else {
        return Ok(());
    };
    writing.run(sql!("DELETE FROM canvases WHERE id = ?1"), [canvas_id])?;
    changed(writing, &project_id, canvas_id)
}

/// The chats a canvas is talked to in, still open.
pub fn chats_of(connection: &Connection, canvas_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT id FROM tasks WHERE artifact_chat = 1 AND artifact_canvas_id = ?1 AND state IN ('open', 'draft')",
        [canvas_id],
        |row| row.get(0),
    )
}

/// The person opened a canvas at a version: seen up to it, never back, and never past its latest. Each window and device
/// showing the project reads it again, so the artifact is no longer new anywhere.
pub fn see(writing: &Writing<'_>, canvas_id: &str, version: f64) -> Result<(), ActError> {
    let (project_id, latest): (String, Option<i64>) = writing.read(|connection| {
        first(
            connection,
            "SELECT c.project_id, (SELECT max(v.number) FROM canvas_versions v WHERE v.canvas_id = c.id) AS latest
          FROM canvases c WHERE c.id = ?1",
            [canvas_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .ok_or_else(|| ActError::not_found("canvas", canvas_id))
    })?;
    let Some(latest) = latest else {
        return Ok(());
    };
    let seen = (version.floor() as i64).min(latest).max(1);
    writing.run(
        sql!(
            "INSERT INTO canvas_seen (canvas_id, version, seen_at) VALUES (?1, ?2, ?3)
          ON CONFLICT (canvas_id) DO UPDATE SET version = max(version, excluded.version), seen_at = excluded.seen_at"
        ),
        (canvas_id, seen, writing.timestamp()?),
    )?;
    changed(writing, &project_id, canvas_id)
}

/// A name git or a file system could read as its own, on any system the project is used on (`reserved`, canvasGit.ts).
static RESERVED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:\.\.?|\.git|git~[1-9][0-9]*|con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])(?:$|\.)",
    )
    .ok()
});

/// What no part of a path may have in it (`invalid`), its space or full stop at the end apart.
static INVALID: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"[\\:*?"<>|\p{Cc}\p{Cf}]"#).ok());

/// Whether git and every file system read a path within the repository as what it says (`safePath`).
fn safe(path: &str) -> bool {
    let (Some(reserved), Some(invalid)) = (RESERVED.as_ref(), INVALID.as_ref()) else {
        return false;
    };
    path.split('/').all(|part| {
        !part.is_empty()
            && !invalid.is_match(part)
            && !part.ends_with(['.', ' '])
            && !reserved.is_match(part)
    })
}

/// Where a project's artifacts go, as its setting says: a folder in one of its repositories, and how each is saved there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub repository_id: String,
    pub repository: String,
    pub folder: String,
    pub how: String,
    pub follow: bool,
}

/// It, where one was said whose repository is still the project's.
pub fn home(connection: &Connection, project_id: &str) -> Result<Option<Home>, ReadError> {
    first(
        connection,
        "SELECT h.repository_id, b.display_name, h.folder, h.how, h.follow FROM artifacts_homes h
        JOIN repository_bindings b ON b.id = h.repository_id AND b.detached_at IS NULL WHERE h.project_id = ?1",
        [project_id],
        |row| {
            Ok(Home {
                repository_id: row.get(0)?,
                repository: row.get(1)?,
                folder: row.get(2)?,
                how: row.get(3)?,
                follow: row.get(4)?,
            })
        },
    )
}

/// A repository of a project's: its name, and where it is on this device, where it is there and ready.
fn repository_of(
    connection: &Connection,
    instance: &Instance,
    project_id: &str,
    repository_id: &str,
) -> Result<(String, Option<String>), ReadError> {
    let found = first(
        connection,
        "SELECT b.display_name, l.path FROM repository_bindings b
                  LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1 AND l.state = 'ready'
                  WHERE b.project_id = ?2 AND b.detached_at IS NULL AND b.id = ?3",
        [&instance.device_id, project_id, repository_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    found.ok_or_else(|| ReadError::not_found("repository", repository_id))
}

fn revision_of(connection: &Connection, project_id: &str) -> Result<i64, ReadError> {
    let found = first(
        connection,
        "SELECT revision FROM projects WHERE id = ?1 AND archived_at IS NULL",
        [project_id],
        |row| row.get(0),
    )?;
    found.ok_or_else(|| ReadError::not_found("project", project_id))
}

/// Says where a project's artifacts go, a folder of one of its repositories; none takes what was said away.
pub fn set_home(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
    home: Option<&SetArtifactsHomePayloadHome>,
) -> Result<(), ActError> {
    let home = home.map(|home| Home {
        repository_id: home.repository_id.clone(),
        repository: String::new(),
        folder: home.folder.clone(),
        how: home.how.as_str().to_owned(),
        follow: home.follow,
    });
    put_home(writing, instance, project_id, home.as_ref(), true)
}

/// The same, taking the place of one said before only where `replaces` it, or where its repository is no longer the
/// project's.
fn put_home(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
    home: Option<&Home>,
    replaces: bool,
) -> Result<(), ActError> {
    let revision =
        writing.read(|connection| revision_of(connection, project_id).map_err(ActError::from))?;
    match home {
        None => {
            writing.run(
                sql!("DELETE FROM artifacts_homes WHERE project_id = ?1"),
                [project_id],
            )?;
        }
        Some(home) => {
            let path = home.folder.strip_suffix('/').unwrap_or(&home.folder);
            if !home.folder.is_empty() && !safe(path) {
                return Err(ReadError::Refused {
                    by: "ToolRefused",
                    words: "Pick a folder inside the repository.".to_owned(),
                }
                .into());
            }
            let repository_id = home.repository_id.as_str();
            writing.read(|connection| {
                let there = repository_of(connection, instance, project_id, repository_id);
                there.map_err(ActError::from)
            })?;
            let folder = match path {
                "" => String::new(),
                path => format!("{path}/"),
            };
            let said = writing.run(
                sql!(
                    "INSERT INTO artifacts_homes (project_id, repository_id, folder, how, follow) VALUES (?1, ?2, ?3, ?4, ?5)
              ON CONFLICT (project_id) DO UPDATE SET repository_id = excluded.repository_id, folder = excluded.folder,
                how = excluded.how, follow = excluded.follow WHERE ?6 OR NOT EXISTS (
              SELECT 1 FROM repository_bindings WHERE id = artifacts_homes.repository_id AND detached_at IS NULL
            )"
                ),
                (project_id, repository_id, folder, &home.how, home.follow, replaces),
            )?;
            if said == 0 {
                return Ok(());
            }
        }
    }
    writing.notify(&Change {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Project,
        aggregate_id: project_id,
        revision,
    })?;
    Ok(())
}

/// Where a project's artifacts go (`place`): the folder it says, else Althar's pick for the first save, with why.
pub async fn place(
    reads: &Reads,
    projects: &Projects,
    lane: Lane,
    project_id: &str,
) -> Result<ArtifactsPlace, ReadError> {
    let project = project_id.to_owned();
    let read = reads.run(lane, move |connection| {
        revision_of(connection, &project)?;
        if let Some(home) = home(connection, &project)? {
            return Ok((Some(home), None));
        }
        let first_of = first(
            connection,
            "SELECT id, display_name FROM repository_bindings WHERE project_id = ?1 AND detached_at IS NULL
              ORDER BY created_at, rowid",
            [&project],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        Ok((None, first_of))
    });
    let (home, repository) = read.await?;
    let home = home.map(|home| ArtifactsHome {
        how: how_of(&home.how),
        folder: home.folder,
        follow: home.follow,
        repository: home.repository,
        repository_id: home.repository_id,
        extra: Default::default(),
    });
    let guess = match repository {
        None => None,
        Some((repository_id, repository)) => {
            let existing = projects.design_folder(project_id, &repository_id).await;
            Some(ArtifactsPlaceGuess {
                folder: format!("{}/", existing.unwrap_or("design")),
                why: match existing {
                    None => format!("A new design folder in {repository}"),
                    Some(_) => format!("Where {repository} keeps its designs"),
                },
                follow: true,
                how: ArtifactsHow::Pr,
                repository,
                repository_id,
                extra: Default::default(),
            })
        }
    };
    Ok(ArtifactsPlace {
        guess,
        home,
        extra: Default::default(),
    })
}

/// How a saved artifact goes into its repository, as its row says it.
fn how_of(kept: &str) -> ArtifactsHow {
    match kept {
        "main" => ArtifactsHow::Main,
        _ => ArtifactsHow::Pr,
    }
}

#[cfg(test)]
mod tests;
