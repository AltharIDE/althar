//! A project's own words, for dictation (ADR-017; packages/runtime/src/workspace/projects/vocabulary.ts): the names its
//! code uses that a speech model would write as ordinary words, such as `RefundLedger`, `useEffect`, `idempotency_key` or
//! `charges-api.ts`, so the window can write them as the project does. Read from git when asked, never kept: the files a
//! repository tracks, and the names in those it changed most recently. Only names with parts count (two words or more, by
//! their case, `_` or `-`); a single word the model writes well enough.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use althar_git::{Git, GitFailed};
use althar_kit::js::{self, Pattern};

use super::names::has_parts;
use super::on_disk;

/// How many of the most recently changed files are read for their names, how much of each, and how many words are said at
/// most.
const FILES_READ: usize = 300;
const READ_AT_MOST: u64 = 256 * 1024;
const WORDS_AT_MOST: usize = 3_000;

/// Files whose text holds names worth reading: source, not data or lockfiles.
const SOURCE: [&str; 29] = [
    "ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "py", "go", "rs", "rb", "java", "kt",
    "swift", "cs", "c", "h", "cc", "cpp", "hpp", "php", "scala", "ex", "exs", "vue", "svelte",
    "dart", "lua",
];
const SOURCE_TOO: [&str; 2] = ["sql", "sh"];

/// Names with parts, in code: camelCase, PascalCase with two humps or more, snake_case and SCREAMING_SNAKE. Not
/// kebab-case, which in code is as often a subtraction.
static NAMES: LazyLock<Pattern> = LazyLock::new(|| {
    Pattern::new(
        r"\b(?:[a-z][a-z0-9]*(?:[A-Z][a-z0-9]*)+|[A-Z][a-z0-9]+(?:[A-Z][a-z0-9]*)+|[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+)\b",
    )
});

/// A repository whose words are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub name: String,
    pub path: String,
    /// The folder in it the project is about, if any.
    pub within: Option<String>,
}

/// Words and how often each is said, in the order they were first met.
#[derive(Default)]
struct Counts {
    at: HashMap<String, usize>,
    words: Vec<(String, u64)>,
}

impl Counts {
    fn count(&mut self, word: &str, by: u64) {
        if let Some(&at) = self.at.get(word) {
            self.words[at].1 += by;
        } else {
            self.at.insert(word.to_owned(), self.words.len());
            self.words.push((word.to_owned(), by));
        }
    }
}

fn is_source(path: &str) -> bool {
    let kind = Path::new(path).extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| SOURCE.contains(&kind) || SOURCE_TOO.contains(&kind))
}

/// The start of a file's text, without following a link; nothing for a binary or what isn't a file.
fn text_of(path: &Path) -> Option<String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // A pipe or a device put in a file's place is never waited on.
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        options.custom_flags(flags.bits().cast_signed());
    }
    #[cfg(windows)]
    if std::fs::symlink_metadata(path).ok()?.is_symlink() {
        return None;
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(READ_AT_MOST).read_to_end(&mut bytes).ok()?;
    let binary = bytes.iter().take(8_000).any(|byte| *byte == 0);
    (!binary).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// One repository's words, counted: its file names with parts, and the names in its most recently changed source files.
async fn repository_words(git: &Git, read: &Read, counts: &mut Counts) -> Result<(), GitFailed> {
    let root = Path::new(&read.path);
    let scope = |args: &[&str]| -> Vec<String> {
        let within = read.within.as_deref();
        let scope = within.map(|within| ["--", within]).into_iter().flatten();
        let plain = ["-c", "core.quotePath=false"];
        plain
            .into_iter()
            .chain(args.iter().copied())
            .chain(scope)
            .map(str::to_owned)
            .collect()
    };
    let tracked = git.git(root, scope(&["ls-files", "-z"])).await?;
    let tracked: Vec<&str> = tracked.split('\0').filter(|one| !one.is_empty()).collect();
    let log = [
        "log",
        "--name-only",
        "--format=",
        "--no-renames",
        "-n",
        "300",
    ];
    let recent = git.git(root, scope(&log)).await?;
    let known: HashSet<&str> = tracked.iter().copied().collect();
    let mut seen: HashSet<&str> = HashSet::new();
    // The most recently changed first, then the rest as git lists them.
    let files: Vec<PathBuf> = recent
        .split('\n')
        .chain(tracked.iter().copied())
        .filter(|path| seen.insert(path) && known.contains(path) && is_source(path))
        .take(FILES_READ)
        .map(|path| root.join(path))
        .collect();
    for path in tracked {
        let name = path.rsplit('/').next().unwrap_or(path);
        let kind = Path::new(name).extension().and_then(|kind| kind.to_str());
        let bare = kind.map_or(name, |kind| &name[..name.len() - kind.len() - 1]);
        // A file with parts, with and without what it ends in.
        if has_parts(bare) {
            counts.count(name, 2);
            counts.count(bare, 2);
        }
    }
    let texts = move || -> Vec<String> { files.iter().filter_map(|file| text_of(file)).collect() };
    for text in on_disk(texts).await.unwrap_or_default() {
        for name in NAMES.all(&text) {
            counts.count(name, 1);
        }
    }
    Ok(())
}

/// The project's words: its name and its repositories' names where they have parts, then the names its code uses most, at
/// most a few thousand.
pub async fn vocabulary(git: &Git, project: &str, repositories: &[Read]) -> Vec<String> {
    let mut counts = Counts::default();
    for repository in repositories {
        // One git can't read says nothing, and the rest are still read.
        let mut own = Counts::default();
        if repository_words(git, repository, &mut own).await.is_ok() {
            for (word, times) in own.words {
                counts.count(&word, times);
            }
        }
    }
    let mut used = counts.words;
    used.retain(|(word, _)| js::length(word) > 3);
    used.sort_by(|(a, x), (b, y)| y.cmp(x).then_with(|| js::by_language(a, b)));
    let names = repositories.iter().map(|repository| &repository.name);
    let named = std::iter::once(project).chain(names.map(String::as_str));
    let named = named.filter(|name| has_parts(name)).map(str::to_owned);
    let mut seen = HashSet::new();
    named
        .chain(used.into_iter().map(|(word, _)| word))
        .filter(|word| seen.insert(word.clone()))
        .take(WORDS_AT_MOST)
        .collect()
}
