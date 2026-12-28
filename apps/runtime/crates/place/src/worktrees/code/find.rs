//! What the names in a message name: each a file, a path that isn't there, or a name several files have.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use althar_git::Git;
use althar_kit::js::{Pattern, patterns};
use althar_wire::generated::{
    CodeFile, CodeFileChanged, CodeFileContent, CodeFileSince, CodeFileSinceNow, CodeFound,
    CodeFoundMissing, CodeFoundSeveral,
};
use althar_wire::wire::Float;
use futures_util::future::join_all;
use futures_util::stream::{self, StreamExt as _};
use tokio::sync::Mutex;

use super::names::{
    Name, hints_of, is_absolute, looks_like_path, looks_like_symbol, near_names, parse_name,
    slashed, uncalled, within_folder,
};
use super::{CodeRoot, CodeRoots, Content, read_in};
use crate::worktrees::diff_lines::lines_in;
use crate::worktrees::hunks::{follow_line, hunks_of};
use crate::worktrees::{on_disk, split};

/// The names of one message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// When the message was said, where it is one that was; none for what is said now.
    pub at: Option<String>,
    pub names: Vec<String>,
}

patterns! {
    /// A test, a story or a fixture: where a name is declared again for its own sake, not where it is defined.
    ASIDE = new(r"(^|\/)(tests?|__tests__|e2e|fixtures|stories|testing)\/|\.(test|spec|stories)\.[cm]?[jt]sx?$");
    KIND = new(r"\.[A-Za-z0-9]{1,10}$");
}

/// The most paths a name several files have is said to be of.
const SEVERAL: usize = 8;
/// How many of a message's names are looked for at once, and of how many messages.
const NAMES_AT_ONCE: usize = 8;
const MESSAGES_AT_ONCE: usize = 4;

const SCRATCH: &str = ".althar/scratch";

/// What git ignores in a task's scratch folder, where a lead keeps its notes: a few levels, a few thousand files at most.
fn scratch_of(worktree: &Path) -> Vec<String> {
    fn walk(worktree: &Path, folder: &str, depth: usize, found: &mut Vec<String>) {
        if depth > 6 || found.len() >= 2_000 {
            return;
        }
        let Ok(entries) = fs::read_dir(worktree.join(folder)) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        // As Node lists a folder.
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name == "node_modules" || kind.is_symlink() {
                continue;
            }
            let path = format!("{folder}/{}", name.to_string_lossy());
            if kind.is_dir() {
                walk(worktree, &path, depth + 1, found);
            } else if kind.is_file() {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(worktree, SCRATCH, 0, &mut found);
    found
}

/// Lines added and removed.
type Counted = (f64, f64);

/// What is known of a root before any name is looked for.
struct Known {
    /// Every file, by its path from the root.
    files: Vec<String>,
    /// Those git doesn't track yet, which a task added.
    added: HashSet<String>,
    /// What the task changed in each file git tracks, against where its change starts.
    changes: HashMap<String, Counted>,
}

/// A root's files: what git tracks and what a task added, and its scratch notes; or the tree at the default branch's commit.
async fn listed_in(git: &Git, root: &CodeRoot) -> (Vec<String>, HashSet<String>) {
    let list = async |args: &[&str]| {
        let listed = git.git(&root.path, args).await.unwrap_or_default();
        split(&listed).map(str::to_owned).collect::<Vec<_>>()
    };
    if let Some(commit) = &root.commit {
        let args = ["ls-tree", "-r", "-z", "--name-only", commit];
        return (list(&args).await, HashSet::new());
    }
    let (tracked, added) = futures_util::join!(
        list(&["ls-files", "-z", "--cached"]),
        list(&["ls-files", "-z", "--others", "--exclude-standard"]),
    );
    let folder = root.path.clone();
    let scratch = on_disk(move || scratch_of(&folder)).await;
    let others = added.iter().cloned().collect();
    let mut met = HashSet::new();
    let all = tracked
        .into_iter()
        .chain(added)
        .chain(scratch.unwrap_or_default());
    let files = all.filter(|file| met.insert(file.clone())).collect();
    (files, others)
}

async fn changes_in(git: &Git, root: &CodeRoot) -> HashMap<String, Counted> {
    let Some(base) = &root.base else {
        return HashMap::new();
    };
    let args = ["diff", "--numstat", "-z", "--no-renames", base];
    let listed = git.git(&root.path, args).await.unwrap_or_default();
    let count = |said: Option<&str>| said.and_then(|said| said.parse().ok()).unwrap_or(0.0);
    let changes = split(&listed).map(|entry| {
        let mut said = entry.splitn(3, '\t');
        let counted = (count(said.next()), count(said.next()));
        (said.next().unwrap_or_default().to_owned(), counted)
    });
    changes.collect()
}

async fn known_of(git: &Git, root: &CodeRoot) -> Known {
    let ((files, added), changes) =
        futures_util::join!(listed_in(git, root), changes_in(git, root));
    Known {
        files,
        added,
        changes,
    }
}

/// What a declaration starts with, in the languages agents name code in, past `function`.
const DECLARING: &str = "const|let|var|class|interface|type|enum|def|fn|func|struct|trait|protocol|record|object|module|namespace";

/// Where a name is declared.
#[derive(Clone, Debug)]
struct Declared {
    path: String,
    line: i64,
}

/// Where each of `names` is declared in a root, the first line of each file that declares it: by name.
async fn declared_in(
    git: &Git,
    root: &CodeRoot,
    names: &[String],
) -> HashMap<String, Vec<Declared>> {
    let mut found: HashMap<String, Vec<Declared>> = HashMap::new();
    if names.is_empty() {
        return found;
    }
    let every = names.join("|");
    let pattern = format!(
        "(^|[^[:alnum:]_$])(function[*]?|{DECLARING})[[:space:]]+({})([^[:alnum:]_$]|$)",
        every.replace('$', "[$]")
    );
    // In a worktree, the files a task added too, which git doesn't track yet. Every declaring line of a file, as a cap would
    // count all the names together and lose those declared below it; of each, only the words that declare, however long the
    // line.
    let from = root.commit.as_deref().unwrap_or("--untracked");
    let args = ["grep", "-z", "-n", "-o", "-I", "-E", "-e", &pattern, from];
    // No line matches: git says so by failing.
    let output = git.git(&root.path, args).await.unwrap_or_default();
    let declares = Pattern::new(&format!(
        r"(?:^|[^\w$])(?:function\*?|{DECLARING})\s+({})(?:[^\w$]|$)",
        every.replace('$', r"\$")
    ));
    for row in output.split('\n') {
        let mut parts = row.split('\0');
        let named = parts.next().unwrap_or_default();
        let line = parts.next().and_then(|line| line.parse().ok()).unwrap_or(0);
        let path = match &root.commit {
            None => named,
            Some(commit) => named.get(commit.len() + 1..).unwrap_or_default(),
        };
        let name = match declares.exec(parts.next().unwrap_or_default()) {
            Some([_, Some(name)]) if !path.is_empty() => name,
            _ => continue,
        };
        let places = found.entry(name.to_owned()).or_default();
        if places.iter().all(|place| place.path != path) {
            let path = path.to_owned();
            places.push(Declared { path, line });
        }
    }
    found
}

/// A file as it was found.
struct Found<'a> {
    path: &'a str,
    raw: &'a str,
    line: Option<i64>,
    end: Option<i64>,
    at: Option<&'a str>,
    symbol: Option<&'a str>,
    by_name: bool,
}

/// A place names are looked for in, with what is known of it.
struct Finder<'a> {
    git: &'a Git,
    place: &'a CodeRoots,
    known: Vec<Known>,
    declared: Vec<HashMap<String, Vec<Declared>>>,
    /// Every file as the place names it.
    all: Vec<String>,
    paths: HashSet<String>,
    /// The commit each root was at when a message was said, by its slug and that time; none where it is the one now.
    thens: Mutex<HashMap<(String, String), Option<String>>>,
}

fn several(raw: &str, named: &Name, paths: &[&String]) -> CodeFound {
    CodeFound::Several(CodeFoundSeveral {
        name: raw.to_owned(),
        line: named.line,
        end: named.end,
        paths: paths
            .iter()
            .take(SEVERAL)
            .map(|path| (*path).clone())
            .collect(),
        ..Default::default()
    })
}

fn missing(raw: &str, path: &str, near: Vec<String>) -> CodeFound {
    CodeFound::Missing(CodeFoundMissing {
        name: raw.to_owned(),
        path: path.to_owned(),
        near,
        ..Default::default()
    })
}

/// The one a name means of the places it could: the only one, or the only one in a folder its message names. Those kept
/// aside, as a test is, only where there are no others.
fn chosen<T>(places: Vec<T>, path: impl Fn(&T) -> &str, hints: &[String]) -> Result<T, Vec<T>> {
    let (aside, kept): (Vec<T>, Vec<T>) =
        (places.into_iter()).partition(|place| ASIDE.test(path(place)));
    let mut chosen = if kept.is_empty() { aside } else { kept };
    let hinted = |place: &T| {
        let path = path(place);
        hints.iter().any(|hint| {
            path.starts_with(&format!("{hint}/")) || path.contains(&format!("/{hint}/"))
        })
    };
    let among: Vec<usize> = (chosen.iter().enumerate())
        .filter(|(_, place)| hinted(place))
        .map(|(at, _)| at)
        .collect();
    match (chosen.len(), among.as_slice()) {
        (1, _) => Ok(chosen.remove(0)),
        (_, [only]) => Ok(chosen.remove(*only)),
        _ => Err(chosen),
    }
}

impl Finder<'_> {
    fn prefix_of(&self, root: &CodeRoot) -> String {
        match self.place.roots.len() {
            1 => String::new(),
            _ => format!("{}/", root.slug),
        }
    }

    /// A root and its path inside it, for a path as the place names it.
    fn root_of<'p>(&self, path: &'p str) -> Option<(&CodeRoot, &Known, &'p str)> {
        let mut roots = self.place.roots.iter().zip(&self.known);
        roots.find_map(|(root, known)| {
            let inside = path.strip_prefix(&self.prefix_of(root))?;
            Some((root, known, inside))
        })
    }

    /// The commit a root was at when a message was said, where it isn't the one it is at now.
    async fn then_of(&self, root: &CodeRoot, now: &str, at: &str) -> Option<String> {
        let key = (root.slug.clone(), at.to_owned());
        // Held as git is asked, so it is asked once.
        let mut thens = self.thens.lock().await;
        if let Some(kept) = thens.get(&key) {
            return kept.clone();
        }
        let before = format!("--before={at}");
        let args = ["rev-list", "-1", "--first-parent", &before, now];
        let then = self.git.git(&root.path, args).await.ok();
        let then = then.filter(|then| !then.is_empty() && then != now);
        thens.insert(key, then.clone());
        then
    }

    async fn since_of(
        &self,
        root: &CodeRoot,
        path: &str,
        named: &Found<'_>,
    ) -> Option<CodeFileSince> {
        let (at, now) = (named.at?, root.commit.as_deref()?);
        let then = self.then_of(root, now, at).await?;
        let was = format!("{then}:{path}");
        let was = self.git.git(&root.path, ["cat-file", "-e", &was]).await;
        was.ok()?;
        let args = [
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            &then,
            now,
            "--",
            path,
        ];
        let diff = self.git.exactly(&root.path, args).await.ok()?;
        if althar_kit::js::trim(&diff).is_empty() {
            return None;
        }
        let hunks = hunks_of(&diff);
        let now = named.line.map(|line| {
            let line = follow_line(&hunks, line)?;
            let end = match named.end {
                None => None,
                Some(end) => Some(follow_line(&hunks, end)?),
            };
            Some(CodeFileSinceNow {
                line,
                end,
                ..Default::default()
            })
        });
        Some(CodeFileSince {
            commit: then,
            said: at.to_owned(),
            now,
            ..Default::default()
        })
    }

    async fn file_at(&self, named: Found<'_>) -> Option<CodeFound> {
        let (root, known, inside) = self.root_of(named.path)?;
        let read = read_in(self.git, root, inside, root.commit.as_deref()).await;
        let Some(read) = read else {
            return Some(missing(named.raw, named.path, Vec::new()));
        };
        let (content, lines) = match &read.content {
            Content::Text(text) => (CodeFileContent::Text, lines_in(text)),
            Content::Binary => (CodeFileContent::Binary, 0),
            Content::Large => (CodeFileContent::Large, 0),
        };
        let lines = lines as f64;
        let scratch = inside.starts_with(&format!("{SCRATCH}/"));
        let changed = match &root.base {
            Some(_) if !scratch => (known.changes.get(inside).copied())
                .or_else(|| known.added.contains(inside).then_some((lines, 0.0))),
            _ => None,
        };
        let since = match content {
            CodeFileContent::Text => self.since_of(root, inside, &named).await,
            _ => None,
        };
        Some(CodeFound::CodeFile(CodeFile {
            name: named.raw.to_owned(),
            path: named.path.to_owned(),
            line: named.line,
            end: named.end,
            symbol: named.symbol.map(str::to_owned),
            by_name: named.by_name,
            bytes: Float(read.bytes as f64),
            lines: Float(lines),
            content,
            changed: changed.map(|(add, del)| CodeFileChanged {
                add: Float(add),
                del: Float(del),
                ..Default::default()
            }),
            since,
            kind: Default::default(),
            extra: Default::default(),
        }))
    }

    /// Paths as the place names them that a path an agent wrote may be: as written, under each repository, and under the
    /// folder a project is about.
    fn candidates_of(&self, path: &str) -> Vec<String> {
        let windows = cfg!(windows);
        let roots = self.place.roots.iter();
        if is_absolute(path, windows) {
            let mut within = roots.flat_map(|root| {
                std::iter::once(&root.path)
                    .chain(&root.seen)
                    .filter_map(move |folder| {
                        let inside = within_folder(&folder.to_string_lossy(), path, windows)?;
                        Some(format!("{}{inside}", self.prefix_of(root)))
                    })
            });
            return within.next().into_iter().collect();
        }
        let under = roots.flat_map(|root| {
            let prefix = self.prefix_of(root);
            let about = root.within.as_ref();
            let about = about.map(|within| format!("{prefix}{within}/{path}"));
            std::iter::once(format!("{prefix}{path}")).chain(about)
        });
        let mut met = HashSet::new();
        std::iter::once(path.to_owned())
            .chain(under)
            .filter(|path| met.insert(path.clone()))
            .collect()
    }

    /// Whether a task's worktree has a file at a path that git doesn't list, such as one it ignores.
    async fn on_disk(&self, path: &str) -> bool {
        match self.root_of(path) {
            Some((root, _, inside)) if root.commit.is_none() => {
                read_in(self.git, root, inside, None).await.is_some()
            }
            _ => false,
        }
    }

    async fn symbol(&self, raw: &str, name: &str, hints: &[String]) -> Option<CodeFound> {
        if !looks_like_symbol(name) {
            return None;
        }
        let bare = uncalled(name);
        let roots = self.place.roots.iter().zip(&self.declared);
        let places = roots.flat_map(|(root, declared)| {
            let places = declared.get(bare).into_iter().flatten();
            let prefix = self.prefix_of(root);
            places.map(move |place| Declared {
                path: format!("{prefix}{}", place.path),
                line: place.line,
            })
        });
        let place = chosen(places.collect(), |place: &Declared| &place.path, hints).ok()?;
        let found = Found {
            path: &place.path,
            raw,
            line: Some(place.line),
            end: None,
            at: None,
            symbol: Some(bare),
            by_name: false,
        };
        self.file_at(found).await
    }

    async fn one(
        &self,
        raw: &str,
        named: &Name,
        at: Option<&str>,
        hints: &[String],
    ) -> Option<CodeFound> {
        let name = slashed(&named.name, cfg!(windows));
        let name = name.strip_prefix("./").unwrap_or(&name);
        if !looks_like_path(name) {
            return self.symbol(raw, name, hints).await;
        }
        let file = |path, by_name| {
            self.file_at(Found {
                path,
                raw,
                line: named.line,
                end: named.end,
                at,
                symbol: None,
                by_name,
            })
        };
        let tail = name.strip_suffix('/').unwrap_or(name);
        let candidates = self.candidates_of(tail);
        let first = candidates.first()?;
        let exact: Vec<&String> = (candidates.iter())
            .filter(|path| self.paths.contains(*path))
            .collect();
        match exact.as_slice() {
            [] => {}
            [only] => return file(only, false).await,
            exact => return Some(several(raw, named, exact)),
        }
        // In a task's worktree, what is there by that path, git's or not: what a build wrote, what git ignores.
        for candidate in &candidates {
            if self.on_disk(candidate).await {
                return file(candidate, false).await;
            }
        }
        let near = |path| near_names(self.all.iter().map(String::as_str), path);
        if is_absolute(name, cfg!(windows)) {
            return Some(missing(raw, first, near(name)));
        }
        // Part of a path, or a file's name alone: the files whose path ends with it.
        let ends = format!("/{tail}");
        let ending: Vec<&String> = (self.all.iter())
            .filter(|file| file.ends_with(&ends))
            .collect();
        match chosen(ending, |file| file.as_str(), hints) {
            Ok(path) => return file(path, !tail.contains('/')).await,
            Err(paths) if !paths.is_empty() => return Some(several(raw, named, &paths)),
            Err(_) => {}
        }
        // A folder isn't a file to show; a word with a slash in it, like and/or, isn't a path that went missing.
        let (starts, within) = (format!("{tail}/"), format!("/{tail}/"));
        let is_folder = |file: &String| file.starts_with(&starts) || file.contains(&within);
        let is_path = KIND.test(tail) || tail.split('/').count() > 2;
        if self.all.iter().any(is_folder) || !tail.contains('/') || !is_path {
            return None;
        }
        Some(missing(raw, tail, near(tail)))
    }

    async fn message(&self, asked: &Asked) -> Vec<CodeFound> {
        let names: Vec<(&str, Name)> = (asked.names.iter())
            .filter_map(|raw| Some((raw.as_str(), parse_name(raw)?)))
            .collect();
        let named: Vec<Name> = names.iter().map(|(_, name)| name.clone()).collect();
        let hints = hints_of(&named);
        let looked = names
            .iter()
            .map(|(raw, name)| self.one(raw, name, asked.at.as_deref(), &hints));
        let looked: Vec<_> = looked.collect();
        let found: Vec<Option<CodeFound>> =
            stream::iter(looked).buffered(NAMES_AT_ONCE).collect().await;
        found.into_iter().flatten().collect()
    }
}

/// What each message's names name in a place: for each message, in the order asked, each name that names a file, a path that
/// isn't there, or a name several files have. A name that names none of these isn't code, and isn't answered. Each root's
/// files are listed once for all the messages.
pub async fn find_code(git: &Git, place: &CodeRoots, messages: &[Asked]) -> Vec<Vec<CodeFound>> {
    // Asked only where the place is, nothing is listed.
    if messages.is_empty() {
        return Vec::new();
    }
    let known = join_all(place.roots.iter().map(|root| known_of(git, root))).await;
    // Every message's names in code, looked for at once in each root.
    let mut met = HashSet::new();
    let names = messages.iter().flat_map(|message| &message.names);
    let symbols: Vec<String> = names
        .filter_map(|raw| parse_name(raw))
        .filter(|named| !looks_like_path(&named.name) && looks_like_symbol(&named.name))
        .map(|named| uncalled(&named.name).to_owned())
        .filter(|name| met.insert(name.clone()))
        .collect();
    let looked = place
        .roots
        .iter()
        .map(|root| declared_in(git, root, &symbols));
    let declared = join_all(looked).await;
    let mut finder = Finder {
        git,
        place,
        known,
        declared,
        all: Vec::new(),
        paths: HashSet::new(),
        thens: Mutex::default(),
    };
    for (root, known) in place.roots.iter().zip(&finder.known) {
        let prefix = finder.prefix_of(root);
        let named = known.files.iter().map(|file| format!("{prefix}{file}"));
        finder.all.extend(named.collect::<Vec<_>>());
    }
    finder.paths = finder.all.iter().cloned().collect();
    let looked: Vec<_> = messages.iter().map(|asked| finder.message(asked)).collect();
    stream::iter(looked)
        .buffered(MESSAGES_AT_ONCE)
        .collect()
        .await
}
