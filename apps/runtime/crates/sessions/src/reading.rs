//! What the window reads of what an agent handed back, past what an item keeps (packages/runtime/src/sessions/reading.ts):
//! a markdown document an agent wrote, and a CSV or TSV a page at a time, from the task's worktree as it is now, or from
//! the commit kept as its folder went. None is kept in a row; each is read when the person opens it. A command's output is
//! read where threads are (`althar-rt-read`).

use std::path::Path;

use althar_git::Git;
use althar_kit::attachments::extension_of;
use althar_kit::delimited::separator_of;
use althar_kit::errors::{DocumentRefusedWhy, ErrorCode, TableRefusedWhy};
use althar_rt_store::ActError;
use althar_rt_store::artifacts::handed::inside;
use althar_rt_store::artifacts::output::count_lines;
use althar_rt_store::system::paths;

pub mod table;

use table::{GivenUp, HeldBytes};
pub use table::{TABLE_PAGE, TableBytes, TablePlace, count_in, page_in};

/// The largest document read for the window: a long one fits; past it, the editor is the place.
pub const DOCUMENT_READ: u64 = 1024 * 1024;

/// The largest CSV or TSV read as a table: a page never reads it whole, but a count does. Past it, the editor is the place.
pub const TABLE_READ: u64 = 16 * 1024 * 1024;

/// A markdown document an agent wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// As it was asked for.
    pub path: String,
    pub body: String,
    pub bytes: u64,
    pub lines: usize,
}

/// A page of a CSV or TSV: its head, the file's first row, which names its columns; its rows, each its cells as written;
/// and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    /// As it was asked for.
    pub path: String,
    pub bytes: u64,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub next: Option<TablePlace>,
}

/// Where a task's file is, its folder removed (ADR-056): `head`, the commit kept as it went, in its repository at `root`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub root: String,
    pub head: String,
    /// Where its worktree was, which a whole path is from.
    pub worktree: String,
}

/// Why a file isn't read.
enum Unread {
    Outside,
    TooLarge,
    Gone,
}

fn document_refused(why: DocumentRefusedWhy) -> ActError {
    ErrorCode::DocumentRefused { why }.into()
}

fn table_refused(why: TableRefusedWhy, line: Option<usize>) -> ActError {
    let line = line.and_then(|line| i64::try_from(line).ok());
    ErrorCode::TableRefused { why, line }.into()
}

fn no_document(why: Unread, path: &str) -> ActError {
    match why {
        Unread::Outside => document_refused(DocumentRefusedWhy::Outside),
        Unread::TooLarge => document_refused(DocumentRefusedWhy::TooLarge),
        Unread::Gone => ActError::not_found("document", path),
    }
}

fn no_table(why: Unread, path: &str) -> ActError {
    match why {
        Unread::Outside => table_refused(TableRefusedWhy::Outside, None),
        Unread::TooLarge => table_refused(TableRefusedWhy::TooLarge, None),
        Unread::Gone => ActError::not_found("file", path),
    }
}

fn markdown(path: &str) -> Result<(), ActError> {
    let name = paths().basename(path).to_owned();
    match extension_of(&name).to_lowercase().as_str() {
        ".md" | ".markdown" | ".mdx" => Ok(()),
        _ => Err(document_refused(DocumentRefusedWhy::NotMarkdown)),
    }
}

/// A file in a task's worktrees as they are now, and its size: by its whole path, or from the first worktree's root, as the
/// window names a file. One path is one file: a file that has gone is not found, never another of the same name in another
/// repository. Only one inside the worktrees, links followed, and no larger than `most`.
fn find(path: &str, worktrees: &[String], most: u64) -> Result<(std::path::PathBuf, u64), Unread> {
    let whole = if paths().is_absolute(path) {
        path.to_owned()
    } else {
        let first = worktrees.first().ok_or(Unread::Gone)?;
        paths().join(&[first, path])
    };
    let found = std::fs::metadata(&whole).map_err(|_| Unread::Gone)?;
    let real = inside(&whole, worktrees).ok_or(Unread::Outside)?;
    if !found.is_file() {
        return Err(Unread::Gone);
    }
    if found.len() > most {
        return Err(Unread::TooLarge);
    }
    Ok((real, found.len()))
}

/// Runs what waits on the disk off the threads that answer.
async fn on_disk<T: Send + 'static>(
    kind: &'static str,
    path: &str,
    work: impl FnOnce() -> Result<T, ActError> + Send + 'static,
) -> Result<T, ActError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(error) => {
            tracing::warn!(%error, "A read of a file ended early");
            Err(ActError::not_found(kind, path))
        }
    }
}

/// A markdown document an agent wrote, from the task's worktrees as they are now, no larger than [`DOCUMENT_READ`].
pub async fn document_text(path: &str, worktrees: &[String]) -> Result<Document, ActError> {
    markdown(path)?;
    let (asked, worktrees) = (path.to_owned(), worktrees.to_vec());
    let read = move || {
        let (real, bytes) =
            find(&asked, &worktrees, DOCUMENT_READ).map_err(|why| no_document(why, &asked))?;
        let body = std::fs::read(real).map_err(|_| no_document(Unread::Gone, &asked))?;
        let body = String::from_utf8_lossy(&body).into_owned();
        Ok(Document {
            lines: count_lines(&body),
            path: asked,
            body,
            bytes,
        })
    };
    on_disk("document", path, read).await
}

/// A file of a task whose folder was removed, as the commit kept as it went holds it, by its path in the worktree that was
/// there: its object, and its size, no larger than `most`.
async fn kept_object(
    git: &Git,
    path: &str,
    kept: &Kept,
    most: u64,
) -> Result<(String, u64), Unread> {
    let paths = paths();
    let within = if paths.is_absolute(path) {
        paths.relative(&kept.worktree, path)
    } else {
        path.to_owned()
    };
    // By this system's separators, which on Windows take / as well as \.
    let normal = paths.join(&[&within]);
    let parts: Vec<&str> = normal.split(paths.separator()).collect();
    if within.is_empty() || paths.is_absolute(&within) || parts.contains(&"..") {
        return Err(Unread::Outside);
    }
    let object = format!("{}:{}", kept.head, parts.join("/"));
    let size = git
        .exactly(Path::new(&kept.root), ["cat-file", "-s", &object])
        .await;
    let size: u64 = size
        .ok()
        .and_then(|size| size.trim().parse().ok())
        .ok_or(Unread::Gone)?;
    if size > most {
        return Err(Unread::TooLarge);
    }
    Ok((object, size))
}

async fn blob(git: &Git, kept: &Kept, object: &str) -> Result<String, Unread> {
    let read = git.exactly(Path::new(&kept.root), ["cat-file", "blob", object]);
    read.await.map_err(|_| Unread::Gone)
}

/// A markdown document an agent wrote, for a task whose folder was removed: one it committed still reads; one it never
/// committed went with the folder.
pub async fn document_kept(git: &Git, path: &str, kept: &Kept) -> Result<Document, ActError> {
    markdown(path)?;
    let read = async {
        let (object, bytes) = kept_object(git, path, kept, DOCUMENT_READ).await?;
        Ok((blob(git, kept, &object).await?, bytes))
    };
    let (body, bytes) = read.await.map_err(|why| no_document(why, path))?;
    Ok(Document {
        path: path.to_owned(),
        lines: count_lines(&body),
        body,
        bytes,
    })
}

fn separator(path: &str) -> Result<u8, ActError> {
    separator_of(path).ok_or_else(|| table_refused(TableRefusedWhy::NotTable, None))
}

/// What a read of a table found, as the window is told it: a row that doesn't read as one refuses it, at its line; and a
/// file that went, or can't be read, since it was found isn't there.
fn unbroken<T>(path: &str, read: std::io::Result<Result<T, table::Broken>>) -> Result<T, ActError> {
    match read {
        Ok(Ok(read)) => Ok(read),
        Ok(Err(table::Broken(line))) => Err(table_refused(TableRefusedWhy::Broken, Some(line))),
        Err(_) => Err(no_table(Unread::Gone, path)),
    }
}

/// Reads a table in the task's worktrees off the threads that answer, and no further once the read is given up, as a panel
/// closed while it counts.
async fn in_worktrees<T: Send + 'static>(
    path: &str,
    worktrees: &[String],
    reading: impl FnOnce(&mut dyn TableBytes, u8) -> std::io::Result<Result<T, table::Broken>>
    + Send
    + 'static,
) -> Result<(u64, T), ActError> {
    let separator = separator(path)?;
    let (asked, worktrees) = (path.to_owned(), worktrees.to_vec());
    let given_up = GivenUp::default();
    let watched = given_up.watch();
    let read = move || {
        let (real, bytes) =
            find(&asked, &worktrees, TABLE_READ).map_err(|why| no_table(why, &asked))?;
        let read = watched
            .open(&real, bytes)
            .and_then(|mut file| reading(&mut file, separator));
        Ok((bytes, unbroken(&asked, read)?))
    };
    let done = on_disk("file", path, read).await;
    drop(given_up);
    done
}

/// Reads a table as the commit kept as a task's folder went holds it: whole, as git gives it, no larger than
/// [`TABLE_READ`].
async fn in_commit<T: Send + 'static>(
    git: &Git,
    path: &str,
    kept: &Kept,
    reading: impl FnOnce(&mut dyn TableBytes, u8) -> std::io::Result<Result<T, table::Broken>>
    + Send
    + 'static,
) -> Result<(u64, T), ActError> {
    let separator = separator(path)?;
    let read = async {
        let (object, bytes) = kept_object(git, path, kept, TABLE_READ).await?;
        Ok((blob(git, kept, &object).await?, bytes))
    };
    let (held, bytes) = read.await.map_err(|why| no_table(why, path))?;
    let given_up = GivenUp::default();
    let watched = given_up.watch();
    let asked = path.to_owned();
    let read = move || {
        let mut held = HeldBytes::new(held.into_bytes(), watched);
        unbroken(&asked, reading(&mut held, separator))
    };
    let done = on_disk("file", path, read).await;
    drop(given_up);
    Ok((bytes, done?))
}

fn page_of(path: &str, (bytes, page): (u64, table::Page)) -> TablePage {
    TablePage {
        path: path.to_owned(),
        bytes,
        head: page.head,
        rows: page.rows,
        next: page.next,
    }
}

/// A page of a CSV or TSV an agent handed back, from the task's worktrees as they are now: from its start, or from `after`,
/// where the last page said the next starts. It reads as far as its page, never the rest.
pub async fn table_page(
    path: &str,
    worktrees: &[String],
    after: Option<TablePlace>,
) -> Result<TablePage, ActError> {
    let page = move |bytes: &mut dyn TableBytes, separator| page_in(bytes, separator, after);
    Ok(page_of(path, in_worktrees(path, worktrees, page).await?))
}

/// How many rows a CSV or TSV in the task's worktrees has past its head, read to its end a piece at a time.
pub async fn table_rows(path: &str, worktrees: &[String]) -> Result<usize, ActError> {
    Ok(in_worktrees(path, worktrees, count_in).await?.1)
}

/// A page of a table, for a task whose folder was removed: from the commit kept as it went.
pub async fn table_page_kept(
    git: &Git,
    path: &str,
    kept: &Kept,
    after: Option<TablePlace>,
) -> Result<TablePage, ActError> {
    let page = move |bytes: &mut dyn TableBytes, separator| page_in(bytes, separator, after);
    Ok(page_of(path, in_commit(git, path, kept, page).await?))
}

/// How many rows a table has past its head, for a task whose folder was removed, from the commit kept as it went.
pub async fn table_rows_kept(git: &Git, path: &str, kept: &Kept) -> Result<usize, ActError> {
    Ok(in_commit(git, path, kept, count_in).await?.1)
}
