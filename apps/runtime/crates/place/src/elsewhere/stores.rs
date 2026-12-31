//! What Orca, T3 Code and Paradev say of the worktrees they made (packages/runtime/src/workspace/elsewhere/stores.ts): each
//! one's name, its pull request and whether it was archived, read from their own stores as their code writes them.
//! Conductor's store isn't documented, so its worktrees are known by their folders alone; Cursor keeps nothing of its own.
//!
//! Read only, to the byte: a database is copied, with its write-ahead log, into a folder of Althar's own and read there, so
//! not even SQLite's shared-memory index of the tool's own file is touched, and what the tool hasn't checkpointed yet is
//! still read. A store that can't be read is left out, as if the tool had nothing: the others are read all the same. All of
//! it waits on the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use althar_domain::OtherTool;
use althar_kit::js::patterns;
use althar_record::json::Json;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};

use super::places::{Places, Roots};
use super::reading::{entries_in, is_true, iso_of, list, parsed, record, text};
use crate::worktrees::local::checkout_key;

patterns! {
    PULL_NUMBER = new(r"/(\d+)/?$");
}

/// A pull request, as a tool keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: i64,
    pub url: String,
}

/// What a tool's records say of one of its worktrees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub tool: OtherTool,
    pub path: String,
    pub name: Option<String>,
    /// What the person asked for in it, where the tool keeps that.
    pub asked: Option<String>,
    pub pull_request: Option<PullRequest>,
    pub archived: bool,
    pub created_at: Option<String>,
}

/// What the tools' own stores say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stores {
    pub worktrees: Vec<Recorded>,
    pub roots: Roots,
}

/// A database larger than this isn't copied: it is a tool's whole history, not a list of worktrees.
const LARGEST: u64 = 512 * 1024 * 1024;

/// Reads a copy of the SQLite database at `path`, with its log, in a folder of its own that goes once read; none where there
/// is none, or it can't be read.
pub fn read_copy<A>(
    path: &Path,
    read: impl FnOnce(&Connection) -> rusqlite::Result<A>,
) -> Option<A> {
    let found = std::fs::metadata(path).ok()?;
    if !found.is_file() || found.len() > LARGEST {
        return None;
    }
    let folder = tempfile::Builder::new()
        .prefix("althar-elsewhere-")
        .tempdir();
    let folder = folder.ok()?;
    let copy = folder.path().join(path.file_name()?);
    std::fs::copy(path, &copy).ok()?;
    let log = |of: &Path| {
        let mut named = of.as_os_str().to_owned();
        named.push("-wal");
        PathBuf::from(named)
    };
    // What is still in the log is the tool's latest: copied too, SQLite reads it into the copy as it opens.
    let _ = std::fs::copy(log(path), log(&copy));
    let connection = Connection::open(&copy).ok()?;
    let read = read(&connection);
    drop(connection);
    read.ok()
}

/// The columns a table has, so a reader takes only those an older version of the tool had already.
pub fn columns_of(connection: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    let mut columns = connection.prepare("SELECT name FROM pragma_table_info(?1)")?;
    columns.query_map([table], |row| row.get(0))?.collect()
}

/// A column as JavaScript reads it, whatever it holds.
pub fn value(row: &Row<'_>, column: &str) -> rusqlite::Result<Json> {
    Ok(match row.get_ref(column)? {
        ValueRef::Null | ValueRef::Blob(_) => Json::Null,
        #[expect(
            clippy::cast_precision_loss,
            reason = "JavaScript's one kind of number"
        )]
        ValueRef::Integer(number) => Json::Number(number as f64),
        ValueRef::Real(number) => Json::Number(number),
        ValueRef::Text(text) => Json::Text(String::from_utf8_lossy(text).into_owned()),
    })
}

/// Every row of a query, each read by `read`.
pub fn all<A>(
    connection: &Connection,
    query: &str,
    params: impl rusqlite::Params,
    mut read: impl FnMut(&Row<'_>) -> rusqlite::Result<A>,
) -> rusqlite::Result<Vec<A>> {
    let mut query = connection.prepare(query)?;
    query.query_map(params, |row| read(row))?.collect()
}

fn read_json(path: &Path) -> Option<Json> {
    Json::parse(&std::fs::read_to_string(path).ok()?).ok()
}

fn pull_request_of(value: Option<&Json>) -> Option<PullRequest> {
    let found = record(value)?;
    let url = text(found.get("url"))?;
    let number = match found.get("number") {
        Some(Json::Number(number)) if number.fract() == 0.0 =>
        {
            #[expect(clippy::cast_possible_truncation, reason = "a pull request's number")]
            Some(*number as i64)
        }
        Some(Json::Number(_)) => None,
        _ => {
            let [_, number] = PULL_NUMBER.exec::<2>(&url)?;
            number?.parse().ok()
        }
    };
    Some(PullRequest {
        number: number?,
        url,
    })
}

/// Orca's documents, by their domains: its `profile-state.db` keeps the old `orca-data.json`'s top-level keys, the big ones
/// split into a row an entry (`profile_state_document_parts`, authoritative only while its meta's `legacy_revision` is the
/// document's revision).
fn orca_domains(connection: &Connection) -> rusqlite::Result<Vec<(&'static str, Json)>> {
    let tables: HashSet<String> = all(
        connection,
        "SELECT name FROM sqlite_master WHERE type = 'table'",
        [],
        |row| row.get(0),
    )?
    .into_iter()
    .collect();
    let mut found = Vec::new();
    for domain in ["repos", "settings", "worktreeMeta"] {
        let document = all(
            connection,
            "SELECT payload, revision FROM profile_state_documents WHERE domain = ?1",
            [domain],
            |row| Ok((value(row, "payload")?, value(row, "revision")?)),
        )?;
        let Some((payload, revision)) = document.into_iter().next() else {
            continue;
        };
        let split = if tables.contains("profile_state_document_parts_meta") {
            let split = all(
                connection,
                "SELECT legacy_revision FROM profile_state_document_parts_meta WHERE domain = ?1",
                [domain],
                |row| value(row, "legacy_revision"),
            )?;
            split.first() == Some(&revision)
        } else {
            false
        };
        if !split {
            found.push((domain, parsed(Some(&payload)).unwrap_or(Json::Null)));
            continue;
        }
        let parts = all(
            connection,
            "SELECT part_key, payload FROM profile_state_document_parts WHERE domain = ?1 ORDER BY ordinal",
            [domain],
            |row| Ok((value(row, "part_key")?, value(row, "payload")?)),
        )?;
        let mut entries = Json::Fields(Vec::new());
        for (key, payload) in parts {
            if let Some(Json::List(key)) = parsed(Some(&key))
                && let [Json::Text(key)] = key.as_slice()
            {
                entries.set_before(key, parsed(Some(&payload)).unwrap_or(Json::Null), &[]);
            }
        }
        found.push((domain, entries));
    }
    Ok(found)
}

/// Orca: its profiles (`orca-profile-index.json`), each with its documents. `worktreeMeta` is keyed `<repoId>::<worktree
/// path>`.
fn orca(places: &Places, stores: &mut Stores) {
    // Its folder's two names are one folder on a disk that ignores case, as a Mac's: read once.
    let mut read = HashSet::new();
    for data in &places.orca {
        if !read.insert(checkout_key(data)) {
            continue;
        }
        let index = read_json(&data.join("orca-profile-index.json"));
        let mut ids = vec!["local-default".to_owned()];
        for profile in list(index.as_ref().and_then(|index| index.get("profiles"))) {
            if let Some(id) = text(profile.get("id"))
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        for id in ids {
            let folder = data.join("profiles").join(id);
            let kept = read_copy(&folder.join("profile-state.db"), orca_domains);
            let kept = kept.filter(|kept| !kept.is_empty());
            let old = match &kept {
                None => read_json(&folder.join("orca-data.json")),
                Some(_) => None,
            };
            let domain = |name: &str| match &kept {
                Some(kept) => {
                    (kept.iter()).find_map(|(domain, value)| (*domain == name).then_some(value))
                }
                None => old.as_ref()?.get(name),
            };
            orca_profile(domain, stores);
        }
    }
}

fn orca_profile<'a>(domain: impl Fn(&str) -> Option<&'a Json>, stores: &mut Stores) {
    let settings = domain("settings");
    stores.roots.orca.extend(text(
        settings.and_then(|settings| settings.get("workspaceDir")),
    ));
    for repository in list(domain("repos")) {
        let Some(base) = text(repository.get("worktreeBasePath")) else {
            continue;
        };
        stores.roots.orca.push(match text(repository.get("path")) {
            None => base,
            Some(path) => {
                let at = althar_git::resolve(Path::new(&path), &base);
                at.to_string_lossy().into_owned()
            }
        });
    }
    let kept = domain("worktreeMeta").and_then(Json::fields);
    for (key, meta) in kept.unwrap_or_default() {
        let path = key.split_once("::").map_or("", |(_, path)| path);
        if path.is_empty() || record(Some(meta)).is_none() {
            continue;
        }
        let created = [meta.get("orcaCreatedAt"), meta.get("createdAt")];
        let created = created.into_iter().flatten().find(|at| **at != Json::Null);
        stores.worktrees.push(Recorded {
            tool: OtherTool::Orca,
            path: path.to_owned(),
            name: text(meta.get("displayName")),
            asked: text(meta.get("comment")),
            pull_request: pull_request_of(meta.get("linkedPR")),
            archived: is_true(meta.get("isArchived")),
            created_at: iso_of(created),
        });
    }
}

/// T3 Code: `userdata/statev2.sqlite`, event-sourced; its threads' projection (`orchestration_v2_projection_threads`, or the
/// older `projection_threads`) names each thread's worktree and branch, its title and its pull request. Its settings may
/// move the worktrees' folder, and keep the old ones.
fn t3(places: &Places, stores: &mut Stores) {
    let kept = places.t3.join("userdata");
    let settings = read_json(&kept.join("settings.json"));
    let setting = |name: &str| settings.as_ref().and_then(|settings| settings.get(name));
    let roots = &mut stores.roots.t3;
    roots.extend(text(setting("worktreesDirectory")));
    let before = list(setting("previousWorktreesDirectories")).iter();
    roots.extend(before.filter_map(|one| text(Some(one))));
    let threads = read_copy(&kept.join("statev2.sqlite"), t3_threads);
    stores.worktrees.extend(threads.unwrap_or_default());
}

fn t3_threads(connection: &Connection) -> rusqlite::Result<Vec<Recorded>> {
    let recorded = |path: Option<String>, title: Json, created: Json| {
        path.map(|path| Recorded {
            tool: OtherTool::TThreeCode,
            path,
            name: text(Some(&title)),
            asked: None,
            pull_request: None,
            archived: false,
            created_at: iso_of(Some(&created)),
        })
    };
    let columns = columns_of(connection, "orchestration_v2_projection_threads")?;
    let found = if columns.contains("payload_json") {
        all(
            connection,
            "SELECT title, created_at, archived_at, deleted_at, payload_json FROM orchestration_v2_projection_threads WHERE deleted_at IS NULL",
            [],
            |row| {
                let payload = parsed(Some(&value(row, "payload_json")?));
                let payload = record(payload.as_ref());
                let path = text(payload.and_then(|payload| payload.get("worktreePath")));
                let one = recorded(path, value(row, "title")?, value(row, "created_at")?);
                let archived = value(row, "archived_at")? != Json::Null;
                let pull = payload.and_then(|payload| payload.get("linkedPullRequest"));
                Ok(one.map(|one| Recorded {
                    pull_request: pull_request_of(pull),
                    archived,
                    ..one
                }))
            },
        )?
    } else if columns_of(connection, "projection_threads")?.contains("worktree_path") {
        all(
            connection,
            "SELECT title, worktree_path, created_at FROM projection_threads WHERE deleted_at IS NULL AND worktree_path IS NOT NULL",
            [],
            |row| {
                let path = text(Some(&value(row, "worktree_path")?));
                Ok(recorded(
                    path,
                    value(row, "title")?,
                    value(row, "created_at")?,
                ))
            },
        )?
    } else {
        Vec::new()
    };
    Ok(found.into_iter().flatten().collect())
}

/// Paradev (Superset renamed): one `host.db` an organisation in `host/`, its `workspaces` naming each worktree, its branch
/// and its pull request; an older install's `local.db` beside it. A project may move its worktrees' folder
/// (`projects.worktree_base_dir`).
fn paradev(places: &Places, stores: &mut Stores) {
    let mut seen = HashSet::new();
    for home in &places.paradev {
        let hosts = entries_in(&home.join("host")).into_iter();
        let mut files: Vec<PathBuf> = hosts.map(|host| host.path().join("host.db")).collect();
        files.push(home.join("local.db"));
        for file in files {
            let Some((worktrees, bases)) = read_copy(&file, paradev_workspaces) else {
                continue;
            };
            let new = worktrees
                .into_iter()
                .filter(|one| seen.insert(one.path.clone()));
            stores.worktrees.extend(new);
            stores.roots.paradev.extend(bases);
        }
    }
}

fn paradev_workspaces(connection: &Connection) -> rusqlite::Result<(Vec<Recorded>, Vec<String>)> {
    let columns = columns_of(connection, "workspaces")?;
    if !columns.contains("worktree_path") {
        return Ok(Default::default());
    }
    let pulls = columns.contains("pull_request_id")
        && columns_of(connection, "pull_requests")?.contains("url");
    let pick = |column: &str| {
        let has = columns.contains(column);
        let from = if has {
            format!("w.{column}")
        } else {
            "NULL".to_owned()
        };
        format!("{from} AS {column}")
    };
    let (urls, join) = if pulls {
        (
            "p.url, p.pr_number",
            "LEFT JOIN pull_requests p ON p.id = w.pull_request_id",
        )
    } else {
        ("NULL AS url, NULL AS pr_number", "")
    };
    let query = format!(
        "SELECT w.worktree_path, {}, {}, {}, {urls} FROM workspaces w {join}",
        pick("name"),
        pick("archived_at"),
        pick("created_at")
    );
    let kept = all(connection, &query, [], |row| {
        let Some(path) = text(Some(&value(row, "worktree_path")?)) else {
            return Ok(None);
        };
        let pull = Json::Fields(vec![
            ("url".to_owned(), value(row, "url")?),
            ("number".to_owned(), value(row, "pr_number")?),
        ]);
        Ok(Some(Recorded {
            tool: OtherTool::Paradev,
            path,
            name: text(Some(&value(row, "name")?)),
            asked: None,
            pull_request: pull_request_of(Some(&pull)),
            archived: value(row, "archived_at")? != Json::Null,
            created_at: iso_of(Some(&value(row, "created_at")?)),
        }))
    })?;
    let bases = if columns_of(connection, "projects")?.contains("worktree_base_dir") {
        all(
            connection,
            "SELECT worktree_base_dir FROM projects WHERE worktree_base_dir IS NOT NULL",
            [],
            |row| Ok(text(Some(&value(row, "worktree_base_dir")?))),
        )?
    } else {
        Vec::new()
    };
    Ok((
        kept.into_iter().flatten().collect(),
        bases.into_iter().flatten().collect(),
    ))
}

/// What every tool's own store says, each read on its own: one that fails says nothing, and the rest are read.
pub fn read_stores(places: &Places) -> Stores {
    let mut stores = Stores::default();
    orca(places, &mut stores);
    t3(places, &mut stores);
    paradev(places, &mut stores);
    stores
}
