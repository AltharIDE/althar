//! What the person says of a project's artifacts (packages/runtime/src/coordinator/canvases): that they opened one at a
//! version (`seeCanvas`, canvases.ts), and the folder the project's go to (`setHome`, canvasSaves.ts).

use std::sync::LazyLock;

use althar_domain::AggregateType;
use althar_record::rusqlite::Connection;
use althar_record::{Change, Writing, sql};
use althar_rt_store::reads::{ReadError, first};
use althar_rt_store::{ActError, Instance};
use althar_wire::generated::SetArtifactsHomePayloadHome;
use regex::Regex;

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
    writing.notify(&Change {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Canvas,
        aggregate_id: canvas_id,
        revision: 1,
    })?;
    Ok(())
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

/// Says where a project's artifacts go, a folder of one of its repositories; none takes what was said away.
pub fn set_home(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
    home: Option<&SetArtifactsHomePayloadHome>,
) -> Result<(), ActError> {
    let revision: i64 = writing.read(|connection| {
        first(
            connection,
            "SELECT revision FROM projects WHERE id = ?1 AND archived_at IS NULL",
            [project_id],
            |row| row.get(0),
        )?
        .ok_or_else(|| ActError::not_found("project", project_id))
    })?;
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
                first(
                    connection,
                    "SELECT 1 FROM repository_bindings b
                  LEFT JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?1 AND l.state = 'ready'
                  WHERE b.project_id = ?2 AND b.detached_at IS NULL AND b.id = ?3",
                    (&instance.device_id, project_id, repository_id),
                    |_| Ok(()),
                )?
                .ok_or_else(|| ActError::not_found("repository", repository_id))
            })?;
            let folder = match path {
                "" => String::new(),
                path => format!("{path}/"),
            };
            writing.run(
                sql!(
                    "INSERT INTO artifacts_homes (project_id, repository_id, folder, how, follow) VALUES (?1, ?2, ?3, ?4, ?5)
              ON CONFLICT (project_id) DO UPDATE SET repository_id = excluded.repository_id, folder = excluded.folder,
                how = excluded.how, follow = excluded.follow"
                ),
                (project_id, repository_id, folder, home.how.as_str(), home.follow),
            )?;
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

#[cfg(test)]
mod tests {
    use super::safe;

    #[test]
    fn takes_only_a_path_every_system_reads_as_it_says() {
        for path in [
            "design",
            "design/drawn",
            ".github",
            "console",
            "común/é",
            "git~0",
        ] {
            assert!(safe(path), "{path}");
        }
        for path in [
            "",
            "a//b",
            "..",
            "../a",
            ".git",
            ".GIT/a",
            "git~1",
            "con",
            "CON.txt",
            "com¹",
            "lpt9.a",
            "a.",
            "a ",
            "a:b",
            "a\\b",
            "a?",
            "a\u{200b}b",
            "a\tb",
        ] {
            assert!(!safe(path), "{path:?}");
        }
    }
}
