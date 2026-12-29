//! What a task changed, from its base to its worktree as it stands, read from git when it is asked for and never kept
//! (packages/runtime/src/workspace/worktrees/diffs.ts; docs/architecture/07). The list says, for each file, how it
//! changed, how much, and whether some of that isn't committed yet, so isn't in what Althar pushes. A file's diff is its
//! lines in hunks; only a file on the list can be asked for.
//!
//! The base is where the task's branch meets its default branch, so what the lead merged in from upstream isn't counted as
//! the task's, as the pull request wouldn't. Only the first few dozen new files are read to count their lines, so an output
//! folder `.gitignore` misses doesn't slow every read of the task.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use althar_git::Git;
use althar_kit::js::{self, patterns};
use althar_rt_store::reads::ReadError;
use althar_wire::generated::{ChangedFile, ChangedFileStatus, FileDiff};
use althar_wire::wire::Float;

use super::diff_lines::{LINES_SHOWN, Lines, WHOLE_LINES, lines_in, parse_diff, unchanged_lines};
use super::new_files::{NewFile, READ_AT_MOST, new_file};
use super::{on_disk, split};

/// How many new files are read to count their lines.
const NEW_FILES_COUNTED: usize = 50;

patterns! {
    /// A markdown file, which the window can open as a page.
    MARKDOWN = any_case(r"\.(md|markdown)$");
}

/// Where a task's change starts: where its branch meets the default branch it goes into, so upstream work the lead merged
/// in isn't counted as the task's; where its worktree started, when that can't be told, as offline.
pub async fn base_of(git: &Git, worktree: &Path, base_ref: Option<&str>, started: &str) -> String {
    let Some(base_ref) = base_ref else {
        return started.to_owned();
    };
    let Ok(met) = git.git(worktree, ["merge-base", base_ref, "HEAD"]).await else {
        return started.to_owned();
    };
    if met == started {
        return met;
    }
    // Where it started after they meet, as a branch for a task's next pull request does (ADR-034), from there.
    let before = ["merge-base", "--is-ancestor", &met, started];
    let on = ["merge-base", "--is-ancestor", started, "HEAD"];
    if !git.outcome(worktree, before).await.is_ok() {
        // Asked of git all the same, as the TypeScript asks both before it reads either.
        git.outcome(worktree, on).await;
        return met;
    }
    if git.outcome(worktree, on).await.is_ok() {
        return started.to_owned();
    }
    // Started on a squash-merge's commit, its head still on the history that commit replaced: from the commit there that
    // holds what it started from, as its card counts it.
    let same = git
        .same_work_on(worktree, started, "HEAD", &[base_ref])
        .await;
    same.map_or(met, |same| same.from)
}

/// Where the change a reviewer reads starts in a copy of the task's worktree (DEV-311): where its head meets the branch the
/// work goes into now (`target`), as the pull request's own diff starts. Where it started after they meet, only where the
/// target as known here is behind that start on the same line, as a branch for a task's next pull request starts from the
/// target as its host has it, newer than here (ADR-034). Where it started, with no target, or where they never meet; none
/// with neither.
pub async fn review_base_of(
    git: &Git,
    worktree: &Path,
    target: Option<&str>,
    started: Option<&str>,
) -> Option<String> {
    let kept = started.map(str::to_owned);
    let Some(target) = target else {
        return kept;
    };
    let Ok(met) = git.git(worktree, ["merge-base", target, "HEAD"]).await else {
        return kept;
    };
    let Some(started) = started.filter(|started| !started.is_empty() && *started != met) else {
        return Some(met);
    };
    for (under, over) in [(target, started), (started, "HEAD")] {
        let args = ["merge-base", "--is-ancestor", under, over];
        if git.git(worktree, args).await.is_err() {
            return Some(met);
        }
    }
    kept
}

/// The ref of the branch a worktree's work goes into now, its remote's copy where there is one: the branch it goes toward,
/// or, going toward none, its repository's default. Never the base it was made from, which still names the branch below it
/// for a stacked change retargeted onto the default once that one merged.
pub async fn target_ref_of(
    git: &Git,
    worktree: &Path,
    toward: Option<&str>,
    default_branch: &str,
) -> String {
    let name = toward.unwrap_or(default_branch);
    let theirs = format!("refs/remotes/origin/{name}");
    let args = ["rev-parse", "--verify", "--quiet", &theirs];
    match git.git(worktree, args).await {
        Ok(_) => format!("origin/{name}"),
        Err(_) => name.to_owned(),
    }
}

/// A file git's diff names, before its size is read.
struct Named<'a> {
    code: &'a str,
    path: &'a str,
    from: Option<&'a str>,
}

struct Size {
    add: f64,
    del: f64,
    binary: bool,
}

/// The files one diff names, and the size of each by the path it has now.
fn named_in(diff: &str) -> (Vec<Named<'_>>, HashMap<&str, Size>) {
    let mut parts = split(diff).peekable();
    let mut named = Vec::new();
    while let Some(about) = parts.next_if(|part| part.starts_with(':')) {
        let code = about.rsplit(' ').next().unwrap_or_default();
        let first = parts.next().unwrap_or_default();
        let from = code.starts_with(['R', 'C']).then_some(first);
        let path = match from {
            Some(_) => parts.next().unwrap_or_default(),
            None => first,
        };
        named.push(Named { code, path, from });
    }
    // Sizes, by the path a file has now: `add del path`, or for a move `add del` then its old and new paths.
    let mut sizes = HashMap::new();
    while let Some(said) = parts.next() {
        let mut said = said.split('\t');
        let (add, del) = (said.next(), said.next());
        let path = match said.next().unwrap_or_default() {
            "" => parts.nth(1).unwrap_or_default(),
            path => path,
        };
        let count = |said: Option<&str>| said.and_then(|said| said.parse().ok()).unwrap_or(0.0);
        let size = Size {
            add: count(add),
            del: count(del),
            binary: add == Some("-"),
        };
        sizes.insert(path, size);
    }
    (named, sizes)
}

/// The files git tracks that a task changed since `base`, committed or not: without reading any of them. Names and sizes
/// come from one diff. With `head`, a commit, what changed between the two in a repository rather than a worktree, as for
/// a task whose folder was removed (ADR-056): nothing is uncommitted there, and the working tree, the person's own, isn't
/// read.
async fn tracked_files(
    git: &Git,
    worktree: &Path,
    base: &str,
    head: Option<&str>,
) -> Result<Vec<ChangedFile>, ReadError> {
    let args = ["diff", "--raw", "--numstat", "-z", "-M", base];
    let tracked = git.exactly(worktree, args.into_iter().chain(head));
    let uncommitted = async {
        match head {
            Some(_) => Ok(String::new()),
            None => {
                let args = ["diff", "--name-only", "-z", "HEAD"];
                git.git(worktree, args).await
            }
        }
    };
    let (tracked, uncommitted) = futures_util::try_join!(tracked, uncommitted)?;
    let dirty: HashSet<&str> = split(&uncommitted).collect();
    let (named, sizes) = named_in(&tracked);
    let files = named.into_iter().map(|Named { code, path, from }| {
        // Both lists come from the same diff, so every file has its size.
        let size = sizes
            .get(path)
            .ok_or_else(|| ReadError::unreadable("git's diff", format!("no size for {path}")))?;
        let status = match code.as_bytes().first() {
            Some(b'A' | b'C') => ChangedFileStatus::Added,
            Some(b'D') => ChangedFileStatus::Deleted,
            Some(b'R') => ChangedFileStatus::Renamed,
            _ => ChangedFileStatus::Modified,
        };
        Ok(ChangedFile {
            path: path.to_owned(),
            from: from.filter(|_| code.starts_with('R')).map(str::to_owned),
            status,
            add: Float(size.add),
            del: Float(size.del),
            binary: size.binary,
            uncommitted: dirty.contains(path) || from.is_some_and(|from| dirty.contains(from)),
            extra: Default::default(),
        })
    });
    files.collect()
}

/// The new files nobody has added yet, by path.
async fn untracked_paths(
    git: &Git,
    worktree: &Path,
    path: Option<&str>,
) -> Result<Vec<String>, ReadError> {
    let args = [
        "--literal-pathspecs",
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
    ];
    let of = path.map(|path| ["--", path]);
    let listed = git
        .git(worktree, args.into_iter().chain(of.into_iter().flatten()))
        .await?;
    Ok(split(&listed).map(str::to_owned).collect())
}

/// A new file as the list shows it; nothing for what git wouldn't add. A link counts as its one line, its target.
fn new_entry(path: &str, content: &NewFile) -> Option<ChangedFile> {
    let lines = match content {
        NewFile::Other => return None,
        NewFile::Text(text) => lines_in(text),
        NewFile::Link(_) => 1,
        NewFile::Binary => 0,
    };
    Some(ChangedFile {
        path: path.to_owned(),
        from: None,
        status: ChangedFileStatus::Added,
        add: Float(lines as f64),
        del: Float(0.0),
        binary: *content == NewFile::Binary,
        uncommitted: true,
        extra: Default::default(),
    })
}

/// The files a task changed between two commits in a repository, in path order: a task's whose folder was removed
/// (ADR-056).
pub async fn changed_between(
    git: &Git,
    repository: &Path,
    base: &str,
    head: &str,
) -> Result<Vec<ChangedFile>, ReadError> {
    let mut files = tracked_files(git, repository, base, Some(head)).await?;
    files.sort_by(|a, b| js::compare_plain(&a.path, &b.path));
    Ok(files)
}

/// The files a task changed since `base`, committed or not, in path order.
pub async fn changed_files(
    git: &Git,
    worktree: &Path,
    base: &str,
) -> Result<Vec<ChangedFile>, ReadError> {
    let tracked = tracked_files(git, worktree, base, None);
    let untracked = untracked_paths(git, worktree, None);
    let (mut files, untracked) = futures_util::try_join!(tracked, untracked)?;
    let folder = worktree.to_owned();
    let added = on_disk(move || {
        let entries = untracked.iter().enumerate().filter_map(|(at, path)| {
            // Past the first few dozen, a new file is listed without its lines counted.
            new_entry(path, &new_file(&folder, path, at < NEW_FILES_COUNTED))
        });
        entries.collect::<Vec<_>>()
    });
    files.extend(added.await.unwrap_or_default());
    files.sort_by(|a, b| js::compare_plain(&a.path, &b.path));
    Ok(files)
}

/// A path inside the worktree, never one that climbs out of it or starts at the root.
fn is_within(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && path.split('/').all(|part| part != "..")
}

/// Reads a new file off the threads that answer.
async fn content_of(worktree: &Path, path: &str) -> NewFile {
    let (folder, path) = (worktree.to_owned(), path.to_owned());
    let read = on_disk(move || new_file(&folder, &path, true));
    read.await.unwrap_or(NewFile::Other)
}

/// Whether so long a text was read to its end.
fn is_whole(text: &str) -> bool {
    (text.len() as u64) < READ_AT_MOST
}

fn shown(file: ChangedFile, Lines { lines, truncated }: Lines, whole: bool) -> FileDiff {
    FileDiff {
        file,
        lines,
        truncated,
        whole: Some(whole),
        extra: Default::default(),
    }
}

/// A file with no lines to show: binary, or nothing git diffs.
fn unshown(file: ChangedFile) -> FileDiff {
    let none = Lines {
        lines: Vec::new(),
        truncated: false,
    };
    shown(file, none, false)
}

/// A new file nobody has added yet, read as git would add it, or nothing the task changed.
async fn new_file_diff(git: &Git, worktree: &Path, path: &str) -> Result<FileDiff, ReadError> {
    let untracked = untracked_paths(git, worktree, Some(path)).await?;
    let content = if untracked.iter().any(|listed| listed == path) {
        content_of(worktree, path).await
    } else {
        NewFile::Other
    };
    let file =
        new_entry(path, &content).ok_or_else(|| ReadError::not_found("changed file", path))?;
    let (text, is_text) = match &content {
        NewFile::Text(text) => (text, true),
        NewFile::Link(target) => (target, false),
        NewFile::Binary | NewFile::Other => return Ok(unshown(file)),
    };
    let all: Vec<&str> = text
        .strip_suffix('\n')
        .unwrap_or(text)
        .split('\n')
        .collect();
    let added: Vec<String> = all.iter().map(|line| format!("+{line}")).collect();
    let hunk = format!("@@ -0,0 +1,{} @@\n{}", all.len(), added.join("\n"));
    let read = parse_diff(&hunk, LINES_SHOWN);
    // Read whole, unless it was cut short, or too large to have been read to its end.
    let whole = !read.truncated && is_text && is_whole(text);
    Ok(shown(file, read, whole))
}

/// One file's diff, from the task's base to its worktree, or with `head` to that commit in a repository: only a file the
/// task changed.
pub async fn file_diff(
    git: &Git,
    worktree: &Path,
    base: &str,
    path: &str,
    head: Option<&str>,
) -> Result<FileDiff, ReadError> {
    if !is_within(path) {
        return Err(ReadError::not_found("changed file", path));
    }
    let tracked = tracked_files(git, worktree, base, head).await?;
    let Some(known) = tracked.into_iter().find(|file| file.path == path) else {
        // Between two commits, in a repository, only what git tracks changed.
        return match head {
            Some(_) => Err(ReadError::not_found("changed file", path)),
            None => new_file_diff(git, worktree, path).await,
        };
    };
    if known.binary {
        return Ok(unshown(known));
    }
    let diff = |context: &'static str| {
        let args = [
            "--literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            context,
            "-M",
            base,
        ];
        let paths = known.from.as_deref().into_iter().chain([path]);
        git.exactly(
            worktree,
            args.into_iter().chain(head).chain(["--"]).chain(paths),
        )
    };
    // The whole file, unchanged lines and all: the window folds them, and opens them without asking again.
    let whole = diff("-U1000000").await.ok();
    let whole = whole.map(|text| parse_diff(&text, WHOLE_LINES));
    let Some(whole) = whole.filter(|whole| !whole.truncated) else {
        // Too long to read whole: its hunks, as git gives them, so every change is there.
        let read = parse_diff(&diff("-U3").await?, LINES_SHOWN);
        return Ok(shown(known, read, false));
    };
    // A markdown file moved with nothing else changed has no lines in a diff; as a page it is read as it is, every line
    // unchanged.
    if whole.lines.is_empty() && known.from.is_some() && MARKDOWN.test(path) {
        let text = match head {
            None => match content_of(worktree, path).await {
                NewFile::Text(text) => Some(text),
                _ => None,
            },
            Some(head) => {
                let object = format!("{head}:{path}");
                git.exactly(worktree, ["show", &object]).await.ok()
            }
        };
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            return Ok(shown(known, unchanged_lines(&text), is_whole(&text)));
        }
    }
    Ok(shown(known, whole, true))
}

/// A file the task left as it was, every line of it unchanged, as a review's finding may name one (a caller the change
/// missed, a test it didn't update): only one git tracks, read from the worktree without following a link, and never one
/// that climbs out of it.
pub async fn unchanged_file_diff(
    git: &Git,
    worktree: &Path,
    path: &str,
) -> Result<FileDiff, ReadError> {
    if !is_within(path) {
        return Err(ReadError::not_found("file", path));
    }
    let args = ["--literal-pathspecs", "ls-files", "-z", "--", path];
    let tracked = git.git(worktree, args).await?;
    if !split(&tracked).any(|tracked| tracked == path) {
        return Err(ReadError::not_found("file", path));
    }
    let content = content_of(worktree, path).await;
    let file = ChangedFile {
        path: path.to_owned(),
        from: None,
        status: ChangedFileStatus::Modified,
        add: Float(0.0),
        del: Float(0.0),
        binary: content == NewFile::Binary,
        uncommitted: false,
        extra: Default::default(),
    };
    let (text, is_text) = match &content {
        NewFile::Text(text) => (text, true),
        NewFile::Link(target) => (target, false),
        NewFile::Binary | NewFile::Other => return Ok(unshown(file)),
    };
    let read = unchanged_lines(text);
    let whole = !read.truncated && is_text && is_whole(text);
    Ok(shown(file, read, whole))
}
