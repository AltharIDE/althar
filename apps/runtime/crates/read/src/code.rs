//! A task's changes and the code a thread names (packages/runtime/src/read/queries/code.ts): one file's diff, what its
//! reviews found, and the files where its agent works. What is where comes of one read; git and the disk are asked once the
//! reader is given back.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_kit::files::real_path;
use althar_rt_place::worktrees::code::{Asked, CodeRoot, CodeRoots, find_code};
use althar_rt_place::worktrees::coordinator_folder::coordinator_folder_at;
use althar_rt_place::worktrees::diffs::{base_of, changed_files, file_diff, unchanged_file_diff};
use althar_rt_place::worktrees::line_comments::{
    CommentedWorktree, CommentsRow, MadeOn, comments_now, made_on,
};
use althar_rt_place::worktrees::on_disk;
use althar_rt_place::worktrees::task_findings::{FindingsRows, FindingsWorktree, placed};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{Lane, first, rows};
use althar_wire::generated::{
    CodePlace, CodePlaceKind, CodePlaceRepository, FileDiff, FindCodePayloadMessage,
    FindCodeSuccess, FindCodeSuccessMessage, TaskFindings, TaskLineComments,
};
use futures_util::future::{join_all, try_join_all};
use rusqlite::Connection;

use crate::worktrees::{Worktree, removed_diff, worktrees_of};
use crate::{Queries, Reading};

/// Whether something is at a path.
pub(crate) async fn is_there(path: &Path) -> bool {
    let path = path.to_owned();
    on_disk(move || path.exists()).await == Some(true)
}

/// The worktrees whose folders are there.
async fn there(worktrees: Vec<Worktree>) -> Vec<Worktree> {
    let kept = on_disk(move || {
        let kept = worktrees
            .into_iter()
            .filter(|worktree| worktree.path.exists());
        kept.collect()
    });
    kept.await.unwrap_or_default()
}

/// One file a task changed, as a diff from its base to its worktree on this device; in several repositories, named under
/// its repository's. `untouched` is a file it left as it was, every line of it.
pub async fn diff_of(
    git: &Git,
    worktrees: &[Worktree],
    task_id: &str,
    path: &str,
    untouched: bool,
) -> Result<FileDiff, ReadError> {
    let (named, inside) = match worktrees {
        [only] => (Some(only), path),
        several => {
            // Named by no repository's folder, it is in none of them.
            let (slug, inside) = path.split_once('/').unwrap_or(("", path));
            let named = several.iter().find(|worktree| worktree.slug == slug);
            (named, inside)
        }
    };
    let gone = || ReadError::not_found("task’s worktree", task_id);
    let named = named.ok_or_else(gone)?;
    let started = named.base_commit.as_deref().ok_or_else(gone)?;
    let mut diff = if !is_there(&named.path).await {
        removed_diff(git, named, started, inside).await?
    } else if untouched {
        unchanged_file_diff(git, &named.path, inside).await?
    } else {
        let base = base_of(git, &named.path, named.base_ref.as_deref(), started).await;
        file_diff(git, &named.path, &base, inside, None).await?
    };
    if worktrees.len() > 1 {
        diff.file.path = format!("{}/{}", named.slug, diff.file.path);
        let from = diff.file.from.take();
        diff.file.from = from.map(|from| format!("{}/{from}", named.slug));
    }
    Ok(diff)
}

/// What a task's reviews found, placed in its worktrees here as they are now.
pub async fn findings(
    git: &Git,
    worktrees: Vec<Worktree>,
    found: FindingsRows,
) -> Result<TaskFindings, ReadError> {
    let worktrees = there(worktrees).await;
    let read = worktrees.into_iter().filter_map(|worktree| {
        let started = worktree.base_commit.clone()?;
        Some(async move {
            let base = base_of(git, &worktree.path, worktree.base_ref.as_deref(), &started).await;
            let changed = changed_files(git, &worktree.path, &base)
                .await
                .unwrap_or_default();
            FindingsWorktree {
                slug: worktree.slug,
                path: worktree.path,
                folder_id: worktree.folder_id,
                changed: changed.into_iter().map(|file| file.path).collect(),
            }
        })
    });
    let worktrees = join_all(read).await;
    placed(git, found, &worktrees).await
}

/// A repository of a project's here, as its coordinator reads it.
pub struct Bound {
    slug: String,
    name: String,
    base: Option<String>,
    within: Option<String>,
    repository: PathBuf,
}

/// Where a thread's agent works, as the record says it.
pub enum Works {
    /// In its task's worktrees.
    Task(Vec<Worktree>),
    /// The coordinator: over the project's repositories, its copies of them in this folder.
    Project(PathBuf, Vec<Bound>),
}

/// Where a thread's agent works.
pub fn works(
    connection: &Connection,
    reading: &Reading,
    thread_id: &str,
) -> Result<Works, ReadError> {
    let Reading {
        instance, config, ..
    } = reading;
    let found = first(
        connection,
        "SELECT t.task_id, t.project_id, p.slug AS project FROM threads t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
        [thread_id],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        },
    )?;
    let Some((task_id, project_id, project)) = found else {
        return Err(ReadError::not_found("thread", thread_id));
    };
    if let Some(task_id) = task_id {
        return Ok(Works::Task(worktrees_of(connection, instance, &task_id)?));
    }
    let bound = rows(
        connection,
        "SELECT b.slug, b.display_name AS name, b.default_base_ref AS base, b.folder AS within, l.path AS repository
        FROM repository_bindings b
        JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
        WHERE b.project_id = ?1 AND b.detached_at IS NULL
        ORDER BY b.created_at, b.rowid",
        [&project_id, &instance.device_id],
        |row| {
            Ok(Bound {
                slug: row.get(0)?,
                name: row.get(1)?,
                base: row.get(2)?,
                within: row.get(3)?,
                repository: row.get::<_, String>(4)?.into(),
            })
        },
    )?;
    let copies = coordinator_folder_at(&config.worktree_root.now(), &project);
    Ok(Works::Project(copies, bound))
}

/// Where a folder really is, as an agent may write it, its links followed; none where that is where it is.
async fn real_or_not(path: &Path) -> Option<PathBuf> {
    let at = path.to_owned();
    let real = on_disk(move || real_path(&at).ok()).await.flatten();
    real.filter(|real| real != path)
}

/// Where a thread's agent works, for the code it names: its task's worktrees on this device, as they are; or for the
/// coordinator, each of the project's repositories here at its default branch, as this device last fetched it (the
/// coordinator's own copy is made from it), or as the branch is here when it never was.
pub async fn code_roots(git: &Git, works: Works) -> CodeRoots {
    let mut roots = Vec::new();
    match works {
        Works::Task(worktrees) => {
            for worktree in there(worktrees).await {
                let base = match &worktree.base_commit {
                    None => None,
                    Some(started) => {
                        let base_ref = worktree.base_ref.as_deref();
                        Some(base_of(git, &worktree.path, base_ref, started).await)
                    }
                };
                let real = real_or_not(&worktree.path).await;
                roots.push(CodeRoot {
                    slug: worktree.slug,
                    name: worktree.name,
                    branch: worktree.branch,
                    commit: None,
                    base,
                    within: None,
                    seen: real.into_iter().collect(),
                    editor: worktree.path.clone(),
                    path: worktree.path,
                });
            }
            CodeRoots {
                in_task: true,
                roots,
            }
        }
        Works::Project(copies, bound) => {
            for one in bound {
                let branch = one.base.unwrap_or_else(|| "main".to_owned());
                let theirs = git
                    .commit_of(&one.repository, &format!("origin/{branch}"))
                    .await;
                let commit = match theirs {
                    Ok(commit) => commit,
                    Err(_) => match git.commit_of(&one.repository, &branch).await {
                        Ok(commit) => commit,
                        Err(_) => continue,
                    },
                };
                let copy = copies.join(&one.slug);
                let mut seen = vec![copy.clone()];
                seen.extend(real_or_not(&copy).await);
                seen.extend(real_or_not(&one.repository).await);
                roots.push(CodeRoot {
                    slug: one.slug,
                    name: one.name,
                    branch,
                    commit: Some(commit),
                    base: None,
                    within: one.within,
                    seen,
                    editor: one.repository.clone(),
                    path: one.repository,
                });
            }
            CodeRoots {
                in_task: false,
                roots,
            }
        }
    }
}

/// When each message of the thread's asked about was said, where its agent works on the default branch: the lines it names
/// are the ones there were then.
pub fn said_at(
    connection: &Connection,
    works: &Works,
    thread_id: &str,
    messages: &[FindCodePayloadMessage],
) -> Result<HashMap<String, String>, ReadError> {
    let mut said = HashMap::new();
    if matches!(works, Works::Task(_)) {
        return Ok(said);
    }
    for id in messages
        .iter()
        .filter_map(|message| message.item_id.as_ref())
    {
        let at = first(
            connection,
            "SELECT created_at FROM thread_items WHERE thread_id = ?1 AND id = ?2",
            [thread_id, id],
            |row| row.get(0),
        )?;
        if let Some(at) = at {
            said.insert(id.clone(), at);
        }
    }
    Ok(said)
}

/// What the names in a thread's messages name, where its agent works; a coordinator's message, from its default branch as
/// it was when said.
pub async fn code_found(
    git: &Git,
    works: Works,
    said: &HashMap<String, String>,
    messages: Vec<FindCodePayloadMessage>,
) -> FindCodeSuccess {
    let place = code_roots(git, works).await;
    let asked = messages.into_iter().map(|message| Asked {
        at: message.item_id.and_then(|id| said.get(&id).cloned()),
        names: message.names,
    });
    let found = find_code(git, &place, &asked.collect::<Vec<_>>()).await;
    let repositories = place.roots.into_iter().map(|root| CodePlaceRepository {
        slug: root.slug,
        name: root.name,
        branch: root.branch,
        extra: Default::default(),
    });
    FindCodeSuccess {
        place: CodePlace {
            kind: if place.in_task {
                CodePlaceKind::Task
            } else {
                CodePlaceKind::Default
            },
            repositories: repositories.collect(),
            extra: Default::default(),
        },
        messages: found
            .into_iter()
            .map(|found| FindCodeSuccessMessage {
                found,
                extra: Default::default(),
            })
            .collect(),
        extra: Default::default(),
    }
}

/// The files under one of the places a thread's agent works, each under its repository's name where there are several.
async fn files_of(git: &Git, root: &CodeRoot, several: bool) -> Result<Vec<String>, ReadError> {
    let said = match &root.commit {
        None => {
            let args = [
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
            ];
            git.exactly(&root.path, args).await?
        }
        Some(commit) => {
            let args = ["ls-tree", "-r", "--name-only", "-z", commit];
            git.exactly(&root.path, args).await?
        }
    };
    let within = root.within.as_ref().map(|within| format!("{within}/"));
    let here = said.split('\0').filter(|path| {
        let inside = within
            .as_deref()
            .is_none_or(|within| path.starts_with(within));
        !path.is_empty() && inside
    });
    let named = here.map(|path| match several {
        true => format!("{}/{path}", root.slug),
        false => path.to_owned(),
    });
    Ok(named.collect())
}

/// The files a thread's agent could name (`searchFiles`, packages/runtime/src/read/finder/searchFiles.ts), from the same
/// places as the code it names: what its worktrees hold now, but for what git ignores, or what the default branch does.
pub async fn files_in(git: &Git, place: &CodeRoots) -> Result<Vec<String>, ReadError> {
    let several = place.roots.len() > 1;
    let mut files = Vec::new();
    for pair in place.roots.chunks(2) {
        let read = pair.iter().map(|root| files_of(git, root, several));
        files.extend(try_join_all(read).await?.into_iter().flatten());
    }
    // Each once, where it first is: a file in conflict is listed once a side.
    let mut met = HashSet::with_capacity(files.len());
    files.retain(|file: &String| met.insert(file.clone()));
    Ok(files)
}

/// Every comment the person sent on a task's diff, each where its lines are in its worktrees here now.
pub async fn line_comments(
    git: &Git,
    worktrees: Vec<Worktree>,
    sent: Vec<CommentsRow>,
) -> TaskLineComments {
    comments_now(git, sent, &commented(worktrees).await).await
}

/// The worktrees whose folders are there, as comments on a diff name their files.
async fn commented(worktrees: Vec<Worktree>) -> Vec<CommentedWorktree> {
    let worktrees = there(worktrees).await.into_iter();
    let named = worktrees.map(|worktree| CommentedWorktree {
        slug: worktree.slug,
        path: worktree.path,
    });
    named.collect()
}

/// What the files that comments on a task's diff about to be sent in a thread are on were, as they are now: nothing of any,
/// in a thread with no task.
pub async fn comments_made_on(
    queries: &Queries,
    thread_id: &str,
    paths: &[&str],
) -> Result<Vec<MadeOn>, ReadError> {
    let thread = thread_id.to_owned();
    let read = queries.read(Lane::Interactive, move |connection, reading| {
        let of = "SELECT task_id FROM threads WHERE id = ?1";
        let task = first(connection, of, [&thread], |row| {
            row.get::<_, Option<String>>(0)
        })?;
        task.flatten().map_or(Ok(Vec::new()), |task| {
            worktrees_of(connection, &reading.instance, &task)
        })
    });
    let worktrees = commented(read.await?).await;
    Ok(made_on(&queries.git, &worktrees, paths).await)
}
