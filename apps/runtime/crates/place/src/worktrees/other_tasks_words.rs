//! Another task's change as a lead is told it (packages/runtime/src/workspace/worktrees/otherTasks.ts): the files it
//! touches in a few words, and `read_task_diff`'s answer.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

use althar_git::{Git, GitFailed};
use althar_kit::js;
use althar_wire::generated::ChangedFile;
use futures_util::{StreamExt as _, future, stream};

use super::new_files::{NewFile, READ_AT_MOST, new_file};
use super::other_tasks::{FromBranch, Nothing, ReadFrom, RepositoryChange, TaskChange, shown_path};
use super::{on_disk, split};

/// How many lines of a diff a page holds at most: a few thousand words, what an agent reads in one go.
const PAGE_LINES: usize = 600;
/// How many characters a page holds at most, where its lines are long, as `read_thread`'s.
const PAGE_CHARACTERS: usize = 30_000;
/// How much of one line is shown: a minified bundle is one line of megabytes.
const LINE_SHOWN: usize = 2_000;
/// How many files the list names before it says how many more.
const FILES_LISTED: usize = 200;
/// How many files a few words name.
pub const TOUCHED_SHOWN: usize = 6;
/// How many new files are read at once.
const READ_AT_ONCE: usize = 8;

const MEBIBYTE: u64 = 1024 * 1024;

/// The files a change touches, in a few words: the first few by name, and how many more.
pub fn touched_words(change: &TaskChange, shown: usize) -> String {
    let files = || {
        let each = change.repositories.iter();
        each.flat_map(|repository| repository.files.iter().map(move |file| (repository, file)))
    };
    let count = files().count();
    if count == 0 {
        return "no files changed yet".to_owned();
    }
    let named = files().map(|(repository, file)| shown_path(change, repository, &file.path));
    let named: Vec<String> = named.take(shown).collect();
    let more = match count - named.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let uncommitted = match files().filter(|(_, file)| file.uncommitted).count() {
        0 => String::new(),
        uncommitted => format!(" ({uncommitted} with work not committed yet)"),
    };
    format!("changes {}{more}{uncommitted}", named.join(", "))
}

/// A changed file of a repository's, and its path as the lead names it.
struct Listed<'a> {
    repository: &'a RepositoryChange,
    file: &'a ChangedFile,
    shown: String,
}

impl Listed<'_> {
    fn line(&self, change: &TaskChange) -> String {
        let file = self.file;
        let from = file.from.as_ref().map(|from| {
            let from = shown_path(change, self.repository, from);
            format!(" from {from}")
        });
        let lines = if file.binary {
            ", binary".to_owned()
        } else {
            format!(", +{} −{}", file.add.0, file.del.0)
        };
        let uncommitted = if file.uncommitted {
            ", not committed yet"
        } else {
            ""
        };
        let (shown, status) = (&self.shown, file.status.as_str());
        format!(
            "- {shown}: {status}{}{lines}{uncommitted}",
            from.unwrap_or_default()
        )
    }
}

/// Where a repository's change was read from, in words, for the head of a diff.
fn from_words(change: &RepositoryChange) -> String {
    let (place, base) = (&change.place, change.base.as_deref());
    let against = base.map_or(String::new(), |base| {
        let start = place.base_ref.as_deref().or(place.toward.as_deref());
        let start = start.unwrap_or("its default branch");
        let base = js::slice_to(base, 12);
        format!(" against {base}, where its branch started from {start}")
    });
    let (path, branch) = (place.path.display(), &place.branch);
    match change.from {
        ReadFrom::Folder { local: true } => format!(
            "the person's own checkout it works in, {path}, on {branch}, as it stands now{against}: what isn't committed included, and the person's own edits there with it"
        ),
        ReadFrom::Folder { local: false } => format!(
            "its worktree, {path}, on {branch}, as it stands now{against}: what isn't committed included"
        ),
        ReadFrom::Branch(why) => {
            let why = match why {
                FromBranch::Gone => "its folder was removed",
                FromBranch::Away => {
                    "it works Local, and the person's checkout isn't on its branch now"
                }
            };
            format!(
                "its branch {branch} as committed{against}: {why}, so nothing uncommitted is read"
            )
        }
        ReadFrom::Nothing(Nothing::Unbranched) => {
            "no branch yet: it has changed nothing in the repository".to_owned()
        }
        ReadFrom::Nothing(Nothing::Unstarted) => "it hasn’t started there yet".to_owned(),
    }
}

/// A size as JavaScript's `toFixed` says its mebibytes: none after the point where it is whole, else one, a half rounded
/// up.
fn mebibytes(bytes: u64) -> String {
    if bytes.is_multiple_of(MEBIBYTE) {
        return format!("{} MiB", bytes / MEBIBYTE);
    }
    let tenths = (bytes * 20 + MEBIBYTE) / (2 * MEBIBYTE);
    format!("{}.{} MiB", tenths / 10, tenths % 10)
}

/// A new file nobody has added to git yet, as a diff that adds it.
fn new_file_diff(folder: &Path, path: &str, prefix: &str) -> String {
    let content = new_file(folder, path, true);
    // Without following a link; none, where it can't be told.
    let size = fs::symlink_metadata(folder.join(path)).map_or(0, |found| found.len());
    // Only so much of a new file is read: one longer is said to be, so its start isn't taken for all of it.
    let cut = if matches!(content, NewFile::Text(_)) && size > READ_AT_MOST {
        let (read, whole) = (mebibytes(READ_AT_MOST), mebibytes(size));
        format!("Only its first {read} are shown, of {whole}: the rest isn't read.\n")
    } else {
        String::new()
    };
    let head = format!(
        "diff --git a/{prefix}{path} b/{prefix}{path}\nnew file, not added to git yet\n{cut}"
    );
    let (text, link) = match &content {
        NewFile::Binary => return format!("{head}Binary file, not shown."),
        NewFile::Other => return format!("{head}Not a file git adds."),
        NewFile::Link(target) => (target, " (a link, to)"),
        NewFile::Text(text) => (text, ""),
    };
    let lines: Vec<String> = if text.is_empty() {
        Vec::new()
    } else {
        let text = text.strip_suffix('\n').unwrap_or(text);
        text.split('\n').map(|line| format!("+{line}")).collect()
    };
    let (count, lines) = (lines.len(), lines.join("\n"));
    format!("{head}--- /dev/null\n+++ b/{prefix}{path}\n@@ -0,0 +1,{count} @@{link}\n{lines}")
}

/// The diff of some of a repository's changed files, as git writes it: tracked files in one go, then each new file nobody
/// has added. Each path under `prefix`, its repository's slug in a task of several, as the list names it.
async fn diff_text(
    git: Git,
    (read, base): (&Path, &str),
    change: &RepositoryChange,
    files: &[&ChangedFile],
    prefix: &str,
) -> Result<String, GitFailed> {
    let stands = matches!(change.from, ReadFrom::Folder { .. });
    // Nobody has added these yet, so git has no diff of them: read as git would add them.
    let listed = if stands {
        let args = ["--literal-pathspecs", "ls-files", "--others"];
        let args = args.into_iter().chain(["--exclude-standard", "-z"]);
        git.git(read, args).await?
    } else {
        String::new()
    };
    let untracked: HashSet<&str> = split(&listed).collect();
    let tracked = files.iter().filter(|file| !untracked.contains(&*file.path));
    let paths: Vec<&str> = tracked
        .flat_map(|file| [file.from.as_deref(), Some(&*file.path)])
        .flatten()
        .collect();
    let mut parts = Vec::new();
    if !paths.is_empty() {
        let (source, target) = (
            format!("--src-prefix=a/{prefix}"),
            format!("--dst-prefix=b/{prefix}"),
        );
        let mut args = vec!["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff"];
        args.extend(["--no-textconv", "-M", "-U3", &source, &target, base]);
        args.extend(change.head.as_deref());
        args.push("--");
        args.extend(paths);
        parts.push(js::trim_end(&git.exactly(read, args).await?).to_owned());
    }
    let new = files.iter().filter(|file| untracked.contains(&*file.path));
    let new = new.map(|file| {
        let (folder, path, prefix) = (read.to_owned(), file.path.clone(), prefix.to_owned());
        on_disk(move || new_file_diff(&folder, &path, &prefix))
    });
    let new: Vec<_> = new.collect();
    let added: Vec<Option<String>> = stream::iter(new).buffered(READ_AT_ONCE).collect().await;
    parts.extend(added.into_iter().flatten());
    parts.retain(|part| !part.is_empty());
    Ok(parts.join("\n"))
}

/// What of another task's change is asked for.
#[derive(Clone, Debug, Default)]
pub struct DiffAsked {
    /// Only these files, as the list names them; all of them where there are none.
    pub paths: Vec<String>,
    /// Which page of a long diff, from 1.
    pub page: Option<f64>,
}

/// A line of a diff as a page shows it, and how long it is so: one longer than is shown is cut, never through a character,
/// and says how much is left out.
fn shown_line(line: &str) -> (Cow<'_, str>, usize) {
    let mut end = (0, 0);
    let mut units = 0;
    for (at, character) in line.char_indices() {
        if units <= LINE_SHOWN {
            end = (at, units);
        }
        units += character.len_utf16();
    }
    if units <= LINE_SHOWN {
        return (Cow::Borrowed(line), units);
    }
    let (at, shown) = end;
    let left = units - shown;
    let cut = format!(
        "{}… (this line is cut: {left} more characters)",
        &line[..at]
    );
    let length = js::length(&cut);
    (Cow::Owned(cut), length)
}

/// A diff's lines by page, each as full as its lines and its characters let it be, and no line left out between two.
fn pages_of(diff: &str) -> Vec<Vec<Cow<'_, str>>> {
    let mut pages = Vec::new();
    let mut page = Vec::new();
    let mut characters = 0;
    for whole in diff.split('\n') {
        let (line, length) = shown_line(whole);
        // Its line break with it.
        let taken = length + 1;
        if page.len() == PAGE_LINES || characters + taken > PAGE_CHARACTERS {
            pages.push(std::mem::take(&mut page));
            characters = 0;
        }
        page.push(line);
        characters += taken;
    }
    pages.push(page);
    pages
}

/// The page asked for, among so many.
fn page_of(asked: Option<f64>, pages: usize) -> usize {
    // A page past any there can be is the last.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "held within what a page may be"
    )]
    let page = asked.unwrap_or(1.0).trunc().clamp(1.0, f64::from(u32::MAX)) as u32;
    usize::try_from(page).unwrap_or(pages).min(pages)
}

/// Another task's change as `read_task_diff` says it: where it was read from, the files it changed, and their diff, of all
/// of them or of the paths asked for, a page at a time where it is long. A path not in its change is said, never read.
pub async fn diff_words(
    git: &Git,
    (slug, title): (&str, &str),
    change: &TaskChange,
    asked: &DiffAsked,
) -> Result<String, GitFailed> {
    let mut lines = vec![format!(
        "{slug}: {title}. Read-only: nothing here changes it, or the folder it works in."
    )];
    if change.repositories.is_empty() {
        lines.push("It has no folder on this computer yet: nothing to read.".to_owned());
        return Ok(lines.join("\n\n"));
    }
    let mut all = Vec::new();
    for repository in &change.repositories {
        let named = if change.several {
            format!("{}: ", repository.place.name)
        } else {
            "Read from ".to_owned()
        };
        lines.push(format!("{named}{}.", from_words(repository)));
        all.extend(repository.files.iter().map(|file| Listed {
            repository,
            file,
            shown: shown_path(change, repository, &file.path),
        }));
    }
    if all.is_empty() {
        lines.push("It has changed no files yet.".to_owned());
        return Ok(lines.join("\n\n"));
    }

    let mut wanted: Vec<&str> = Vec::new();
    for path in &asked.paths {
        let path = path.strip_prefix("./").unwrap_or(path);
        if !wanted.contains(&path) {
            wanted.push(path);
        }
    }
    let there: HashSet<&str> = all.iter().map(|entry| &*entry.shown).collect();
    let missing = wanted.iter().filter(|path| !there.contains(*path));
    let missing: Vec<&str> = missing.copied().collect();
    let is_picked = |entry: &Listed<'_>| asked.paths.is_empty() || wanted.contains(&&*entry.shown);
    let added: f64 = all.iter().map(|entry| entry.file.add.0).sum();
    let removed: f64 = all.iter().map(|entry| entry.file.del.0).sum();
    let mut list = vec![format!(
        "Files it changed ({}, +{added} −{removed}):",
        all.len()
    )];
    list.extend(
        all.iter()
            .take(FILES_LISTED)
            .map(|entry| entry.line(change)),
    );
    if all.len() > FILES_LISTED {
        list.push(format!("… and {} more.", all.len() - FILES_LISTED));
    }
    lines.push(list.join("\n"));
    if !missing.is_empty() {
        let missing = missing.join(", ");
        lines.push(format!("Not in its change, so not read: {missing}."));
    }
    if !all.iter().any(&is_picked) {
        return Ok(lines.join("\n\n"));
    }

    let texts = change.repositories.iter().map(|repository| {
        let own = |entry: &&Listed<'_>| std::ptr::eq(entry.repository, repository);
        let files = all.iter().filter(own).filter(|entry| is_picked(entry));
        let files: Vec<&ChangedFile> = files.map(|entry| entry.file).collect();
        let prefix = if change.several {
            format!("{}/", repository.place.slug)
        } else {
            String::new()
        };
        async move {
            let (Some(base), Some(read)) = (&repository.base, &repository.read_in) else {
                return Ok(String::new());
            };
            if files.is_empty() {
                return Ok(String::new());
            }
            let work = |git| diff_text(git, (read, base), repository, &files, &prefix);
            git.untouched(read, work).await?
        }
    });
    let texts: Vec<_> = texts.collect();
    let mut texts = future::try_join_all(texts).await?;
    texts.retain(|text| !text.is_empty());
    let diff = texts.join("\n");
    let pages = pages_of(&diff);
    let page = page_of(asked.page, pages.len());
    let (before, on) = pages.split_at(page - 1);
    let shown = on.first().map_or(&[][..], Vec::as_slice);
    lines.push(shown.join("\n"));
    if pages.len() > 1 {
        let from = before.iter().map(Vec::len).sum::<usize>();
        let all = pages.iter().map(Vec::len).sum::<usize>();
        let on = if page < pages.len() {
            format!(" read_task_diff with page {} reads on;", page + 1)
        } else {
            String::new()
        };
        lines.push(format!(
            "(Page {page} of {}: lines {}–{} of {all}.{on} pass paths to read only some files.)",
            pages.len(),
            from + 1,
            from + shown.len(),
        ));
    }
    Ok(lines.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::{MEBIBYTE, mebibytes, page_of, pages_of};

    #[test]
    fn a_size_is_said_as_to_fixed_says_it() {
        let said = |quarters: u64| mebibytes(quarters * MEBIBYTE / 4);
        assert_eq!(said(8), "2 MiB");
        assert_eq!(said(9), "2.3 MiB");
        assert_eq!(said(11), "2.8 MiB");
        assert_eq!(mebibytes(3 * MEBIBYTE - 1), "3.0 MiB");
    }

    #[test]
    fn a_page_is_as_full_as_its_lines_and_its_characters_let_it_be() {
        let pages = |lines: &[String]| -> Vec<usize> {
            let diff = lines.join("\n");
            pages_of(&diff).iter().map(Vec::len).collect()
        };
        assert_eq!(pages(&[String::new()]), [1]);
        assert_eq!(pages(&vec!["x".to_owned(); 600]), [600]);
        assert_eq!(pages(&vec!["x".to_owned(); 1201]), [600, 600, 1]);
        // Exactly 30,000 characters, their line breaks with them, is a page.
        assert_eq!(pages(&vec!["ü".repeat(999); 31]), [30, 1]);
        assert_eq!(pages(&vec!["x".repeat(1_000); 30]), [29, 1]);
        // A line of megabytes takes what is shown of it.
        assert_eq!(pages(&vec!["x".repeat(3_000_000); 2]), [2]);
    }

    #[test]
    fn a_page_is_among_those_there_are() {
        for (asked, page) in [
            (0.0, 1),
            (-4.0, 1),
            (1.9, 1),
            (2.0, 2),
            (9.0, 3),
            (1e300, 3),
        ] {
            assert_eq!(page_of(Some(asked), 3), page, "{asked}");
        }
        assert_eq!(page_of(None, 3), 1);
    }
}
