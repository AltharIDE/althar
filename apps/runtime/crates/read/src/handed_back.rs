//! Where a document or a table a thread's agent handed back is read from (`placeOf`,
//! packages/runtime/src/read/queries/items.ts), and it read there: its task's worktrees as they are here, or, its folder
//! removed once it finished, the commit kept as it went (ADR-056), where one it committed still reads.

use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path};

use althar_git::Git;
use althar_rt_sessions::reading::{
    Document, Kept, TablePage, TablePlace, document_kept, document_text, table_page,
    table_page_kept, table_rows, table_rows_kept,
};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use crate::Queries;
use crate::code::is_there;
use crate::worktrees::{Worktree, removed, worktrees_of};

/// Where a file is read from.
enum Place {
    Here(Vec<String>),
    Kept(Kept),
}

/// Whose a file is: the worktree an absolute path is in, else the first.
fn owner<'a>(worktrees: &'a [Worktree], path: &str) -> Option<&'a Worktree> {
    if !Path::new(path).is_absolute() {
        return worktrees.first();
    }
    // Windows takes `/` for `\`, and the window names a file with `/` there, as git does.
    let path = if cfg!(windows) {
        path.replace('/', MAIN_SEPARATOR_STR)
    } else {
        path.to_owned()
    };
    worktrees.iter().find(|one| {
        let root = one.path.to_string_lossy();
        let rest = path.strip_prefix(&*root);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(MAIN_SEPARATOR))
    })
}

async fn place_of(
    queries: &Queries,
    lane: Lane,
    (thread_id, path): (String, &str),
    kind: &'static str,
) -> Result<Place, ActError> {
    let gone = || ReadError::not_found(kind, path);
    let found = queries.read(lane, move |connection, reading| {
        let task = first(
            connection,
            "SELECT task_id FROM threads WHERE id = ?1",
            [&thread_id],
            |row| row.get::<_, Option<String>>(0),
        )?;
        let worktrees = |task: String| worktrees_of(connection, &reading.instance, &task);
        task.flatten().map(worktrees).transpose()
    });
    // The coordinator hands back none.
    let worktrees = found.await?.ok_or_else(gone)?;
    if let Some(owner) = owner(&worktrees, path)
        && owner.state == "cleaned"
        && owner.root.is_some()
        && !is_there(&owner.path).await
    {
        let left = removed(&queries.git, owner).await.ok_or_else(gone)?;
        return Ok(Place::Kept(Kept {
            root: left.root.to_string_lossy().into_owned(),
            head: left.head,
            worktree: owner.path.to_string_lossy().into_owned(),
        }));
    }
    let here = worktrees.iter().map(|one| &one.path);
    Ok(Place::Here(
        here.map(|path| path.to_string_lossy().into_owned())
            .collect(),
    ))
}

fn git(queries: &Queries) -> &Git {
    &queries.git
}

/// A markdown document an agent in a thread wrote.
pub async fn document(
    queries: &Queries,
    lane: Lane,
    thread_id: String,
    path: &str,
) -> Result<Document, ActError> {
    match place_of(queries, lane, (thread_id, path), "document").await? {
        Place::Here(worktrees) => document_text(path, &worktrees).await,
        Place::Kept(kept) => document_kept(git(queries), path, &kept).await,
    }
}

/// A page of a CSV or TSV an agent in a thread handed back: from its start, or from where the last said the next is.
pub async fn table(
    queries: &Queries,
    lane: Lane,
    thread_id: String,
    path: &str,
    after: Option<TablePlace>,
) -> Result<TablePage, ActError> {
    match place_of(queries, lane, (thread_id, path), "file").await? {
        Place::Here(worktrees) => table_page(path, &worktrees, after).await,
        Place::Kept(kept) => table_page_kept(git(queries), path, &kept, after).await,
    }
}

/// How many rows that table has past its head.
pub async fn rows(
    queries: &Queries,
    lane: Lane,
    thread_id: String,
    path: &str,
) -> Result<usize, ActError> {
    match place_of(queries, lane, (thread_id, path), "file").await? {
        Place::Here(worktrees) => table_rows(path, &worktrees).await,
        Place::Kept(kept) => table_rows_kept(git(queries), path, &kept).await,
    }
}
