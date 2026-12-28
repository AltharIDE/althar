//! A team's conventions for pull requests, as its repository writes them down (packages/runtime/src/policy/conventions.ts;
//! DEV-42): how branches and titles are named, in its contributing guide, its agents' instructions or its readme, and the
//! template a pull request's description is written in. Read from git each time they're needed, so a change to them holds
//! from the next task on. Patterns are only what a doc spells out plainly, an example or one with placeholders; a doc that
//! offers several, `feature/` for one kind and `fix/` for another, is a judgement Althar leaves to the person's own rule.

use std::path::Path;
use std::sync::LazyLock;

use althar_git::{Git, GitFailed};
use althar_kit::js;
use althar_kit::js::pattern::Pattern;
use futures_util::future::try_join_all;

use super::names::{NameKind, Values, branch_name_ok, fill, problem};

/// The docs a repository's naming is read from, the first that names something first.
pub const DOCS: [&str; 6] = [
    "CONTRIBUTING.md",
    ".github/CONTRIBUTING.md",
    "docs/CONTRIBUTING.md",
    "AGENTS.md",
    "CLAUDE.md",
    "README.md",
];

/// Where GitHub, GitLab (its default) and Bitbucket Cloud look for a pull request's template, in that order.
pub const TEMPLATES: [&str; 5] = [
    ".github/pull_request_template.md",
    "pull_request_template.md",
    "docs/pull_request_template.md",
    ".gitlab/merge_request_templates/Default.md",
    ".bitbucket/pull_request_template.md",
];

/// A pattern a doc spells out, and the doc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub pattern: String,
    pub from: String,
}

/// A file of a repository's, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub path: String,
    pub text: String,
}

/// What a repository says of its pull requests; nothing by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conventions {
    pub branch: Option<Found>,
    pub title: Option<Found>,
    pub template: Option<Doc>,
}

/// How much of a doc is read: a readme can be long, and what it says of branches is rarely far in.
const READ: usize = 200_000;

/// A pattern as the TypeScript writes it, made once.
macro_rules! patterns {
    ($($name:ident = $how:ident $source:expr;)*) => {
        $(static $name: LazyLock<Pattern> = LazyLock::new(|| Pattern::$how($source));)*
    };
}

patterns! {
    NAMES_KEY = any_case r"key|ticket|issue|jira|linear|\bid\b|number|\bno\b|card|story";
    NAMES_WORDS = any_case r"desc|slug|name|title|summary|subject|topic|short|feature|change|what";
    // Placeholders as a doc writes them: `<ticket>`, `{description}`, `[issue-id]`.
    PLACEHOLDER = new r"<([^<>]+)>|\{([^{}]+)\}|\[([^[\]]+)\]";
    PLACES = new r"\{(?:key|slug|title)\}";
    // An issue's key, as an example writes one: `PROJ-123`, `#123`.
    KEY = new r"^(?:[A-Z][A-Z0-9]*-\d+|#\d+)$";
    // A key where a branch or a title has one, and what may stand after it.
    BRANCH_KEY = new r"^([A-Z][A-Z0-9]*-\d+|\d+)(?:$|[/_-])";
    TITLE_KEY = new r"^([A-Z][A-Z0-9]*-\d+|#\d+)(?:$|[\])\s:|-])";
    MAKES_BRANCH = new r"\bgit\s+(?:checkout\s+-b|switch\s+-c|branch)\s+(\S+)";
    NOT_A_BRANCH = new r"\s|\.|:";
    // What a candidate leaves for a branch: the names a repository's own branches go by aren't a pattern.
    PLAIN_BRANCH = new r"^(?:origin|upstream)/";
    WORDS_LAST = new r"([/_-])([a-z][a-z0-9]*(?:-[a-z0-9]+)+)$";
    WORD_AFTER_KEY = new r"(\{key\}[/_-])([a-z][a-z0-9]*)$";
    TITLE_AFTER_KEY = new r"(\{key\}[\])]?(?:\s*[:|-]\s*|\s+))\S.*$";
    TITLE_PLACES = new r"\{(?:key|title)\}";
    A_WORD = new r"[A-Za-z0-9]";
    SPAN = new r"`([^`\n]+)`";
    GIT_LINE = new r"^\s*(?:\$\s*)?git\s";
    SAYS_BRANCH = any_case r"\bbranch";
    SAYS_TITLE = any_case r"\btitle";
    ABOUT_CHANGES = any_case r"pull request|merge request|\bPRs?\b|\bMRs?\b";
    HEADS = new r"^\s{0,3}#";
    HEADING = new r"^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$";
    BOLD_LINE = new r"^\s*\*\*([^*]+)\*\*:?\s*$";
    FENCE = new r"^\s*(?:```|~~~)";
    CHECKBOX = new r"^\s*[-*+]\s+\[[ xX]\]\s+(.*\S)\s*$";
    TICKED = by_lines r"^(\s*[-*+]\s+)\[[xX]\]";
    // Headings where a summary of the change goes, the likeliest first.
    SUMMARY = new r"\b(?:summary|description)\b";
    ABOUT = new r"\b(?:overview|changes|context|about|motivation)\b";
    WHAT = new r"^what\b";
    TYPE = new r"\btype\b";
    COMMENT_OPENS = new r"^\s*<!--";
    // A comment ends at `-->`, or at `--!>` as HTML ends one too.
    COMMENT_ENDS = new r"--!?>\s*$";
    LINES_OVER = new r"\n{3,}";
    NOT_IN_KEY = new r"[^a-z0-9-]+";
    NOT_IN_PATTERNED_KEY = new r"[^A-Za-z0-9_-]+";
}

/// Swaps a candidate's placeholders for Althar's (`words`, `slug` or `title`, for the task's); none where it names one
/// Althar can't fill, such as `<type>`, or one twice, `users/<name>/<topic>`, which it can't fill twice over.
fn with_places(candidate: &str, words: &str) -> Option<String> {
    let mut unknown = false;
    let swapped = PLACEHOLDER.replace_each(candidate, |[whole, a, b, c]: [Option<&str>; 4]| {
        let name = a.or(b).or(c).unwrap_or_default();
        if name == "key" || name == words {
            return format!("{{{name}}}");
        }
        // An example key in brackets, `[PROJ-123]`, is the key in its brackets.
        if c.is_some_and(|key| KEY.test(key)) {
            return "[{key}]".to_owned();
        }
        if NAMES_KEY.test(name) {
            return "{key}".to_owned();
        }
        if NAMES_WORDS.test(name) {
            return format!("{{{words}}}");
        }
        unknown = true;
        whole.unwrap_or_default().to_owned()
    });
    let places = PLACES.all(&swapped);
    let twice = (1..places.len()).any(|at| places[..at].contains(&places[at]));
    (!unknown && !twice).then_some(swapped)
}

/// A pattern with the first example of a key in it as Althar's place for one: where it starts the text or stands after one
/// of `before`, and ends as `key` has it.
fn with_key(pattern: String, before: fn(char) -> bool, key: &Pattern) -> String {
    if pattern.contains("{key}") {
        return pattern;
    }
    let mut last = None;
    for (at, c) in pattern.char_indices() {
        if last.is_none_or(before)
            && let Some([_, Some(example)]) = key.exec::<2>(&pattern[at..])
        {
            let rest = &pattern[at + example.len()..];
            return format!("{}{{key}}{rest}", &pattern[..at]);
        }
        last = Some(c);
    }
    pattern
}

/// A doc's example or pattern of a branch name, as Althar's pattern.
pub fn branch_pattern_of(candidate: &str) -> Option<String> {
    let command = MAKES_BRANCH.exec::<2>(candidate).and_then(|found| found[1]);
    let token = js::trim(command.unwrap_or(candidate));
    if NOT_A_BRANCH.test(token) || PLAIN_BRANCH.test(token) {
        return None;
    }
    let pattern = with_places(token, "slug")?;
    let mut pattern = with_key(pattern, |c| "/_-".contains(c), &BRANCH_KEY);
    // An example's description: words joined by hyphens after the last separator. A single word is a branch's name, `main`.
    if !pattern.contains("{slug}") {
        let tail = [&WORDS_LAST, &WORD_AFTER_KEY]
            .into_iter()
            .find(|tail| tail.test(&pattern))?;
        let (at, _) = tail.find(&pattern)?;
        let [_, held, _] = tail.exec::<3>(&pattern)?;
        pattern = format!("{}{}{{slug}}", &pattern[..at], held.unwrap_or_default());
    }
    (pattern != "{slug}" && problem(NameKind::Branch, &pattern).is_none()).then_some(pattern)
}

/// A doc's example or pattern of a pull request's title, as Althar's pattern. Only the issue's key and the title: no other
/// words.
pub fn title_pattern_of(candidate: &str) -> Option<String> {
    let pattern = with_places(js::trim(candidate), "title")?;
    let before = |c: char| js::is_space(c) || "[(".contains(c);
    let mut pattern = with_key(pattern, before, &TITLE_KEY);
    if !pattern.contains("{title}")
        && let (Some((at, to)), Some([_, held])) = (
            TITLE_AFTER_KEY.find(&pattern),
            TITLE_AFTER_KEY.exec::<2>(&pattern),
        )
    {
        let (before, held) = (&pattern[..at], held.unwrap_or_default());
        pattern = format!("{before}{held}{{title}}{}", &pattern[to..]);
    }
    let fills = pattern.contains("{key}") && problem(NameKind::Title, &pattern).is_none();
    (fills && !A_WORD.test(&TITLE_PLACES.replace_all(&pattern, ""))).then_some(pattern)
}

/// Code a doc quotes near what it says: inline spans, and the lines of a fenced block.
fn quoted_in(lines: &[&str]) -> Vec<String> {
    let of = |line: &&str| {
        let mut spans = Vec::new();
        SPAN.replace_each(line, |[_, span]: [Option<&str>; 2]| {
            spans.push(span.unwrap_or_default().to_owned());
            String::new()
        });
        if spans.is_empty() && GIT_LINE.test(line) {
            spans.push((*line).to_owned());
        }
        spans
    };
    lines.iter().flat_map(of).collect()
}

/// The line at `at` and the few after it, which show what it speaks of.
fn near<'a, 'b>(lines: &'a [&'b str], at: usize) -> &'a [&'b str] {
    &lines[at..lines.len().min(at + 4)]
}

/// What a doc's candidates say, each once.
fn distinct(patterns: impl Iterator<Item = Option<String>>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for pattern in patterns.flatten() {
        if !all.contains(&pattern) {
            all.push(pattern);
        }
    }
    all
}

/// The patterns a doc offers for branch names: the code quoted on a line that speaks of branches, or the few after it.
fn branch_in(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let speaks = (0..lines.len()).filter(|at| SAYS_BRANCH.test(lines[*at]));
    let candidates = speaks.flat_map(|at| quoted_in(near(&lines, at)));
    distinct(candidates.map(|candidate| branch_pattern_of(&candidate)))
}

/// The patterns a doc offers for pull requests' titles: the code quoted where a line speaks of a title, under a pull
/// request heading or beside one.
fn title_in(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut heading = "";
    let mut candidates = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if HEADS.test(line) {
            heading = line;
        }
        if SAYS_TITLE.test(line) && (ABOUT_CHANGES.test(line) || ABOUT_CHANGES.test(heading)) {
            candidates.extend(quoted_in(near(&lines, at)));
        }
    }
    distinct(
        candidates
            .iter()
            .map(|candidate| title_pattern_of(candidate)),
    )
}

/// What the first doc that offers a pattern says. One that offers several leaves it to the person, rather than to an older
/// doc further down.
fn first_in(docs: &[Doc], read: fn(&str) -> Vec<String>) -> Option<Found> {
    let mut offered = docs.iter().map(|doc| (doc, read(&doc.text)));
    let (doc, mut patterns) = offered.find(|(_, patterns)| !patterns.is_empty())?;
    let only = (patterns.len() == 1).then(|| patterns.remove(0))?;
    Some(Found {
        pattern: only,
        from: doc.path.clone(),
    })
}

/// What a repository's docs, in `DOCS`'s order, say of naming.
pub fn naming_in(docs: &[Doc]) -> Conventions {
    Conventions {
        branch: first_in(docs, branch_in),
        title: first_in(docs, title_in),
        template: None,
    }
}

/// Where the docs and templates can be, in one listing: the root, and the folders hosts look in.
const LISTED: [&str; 5] = [
    ".",
    ".github/",
    "docs/",
    ".gitlab/merge_request_templates/",
    ".bitbucket/",
];

/// Reads them in two goes, a listing and then the files at once, since a task waits on it; fails where git has no such
/// commit.
async fn read_at(git: &Git, repository: &Path, at: &str) -> Result<Conventions, GitFailed> {
    let asked = ["ls-tree", "--name-only", at, "--"]
        .into_iter()
        .chain(LISTED);
    let listed = git.git(repository, asked).await?;
    let paths: Vec<&str> = listed.split('\n').filter(|path| !path.is_empty()).collect();
    // A path among the tree's, by how it's spelt here: hosts and filesystems often don't mind case.
    let named = |wanted: &&str| {
        let wanted = wanted.to_lowercase();
        paths
            .iter()
            .copied()
            .find(|path| path.to_lowercase() == wanted)
    };
    let show = async |path: &str| {
        let shown = git
            .exactly(repository, ["show", &format!("{at}:{path}")])
            .await?;
        Ok::<Doc, GitFailed>(Doc {
            path: path.to_owned(),
            text: js::slice_to(&shown, READ),
        })
    };
    let docs = try_join_all(DOCS.iter().filter_map(named).map(show));
    let template = async {
        match TEMPLATES.iter().find_map(named) {
            Some(path) => show(path).await.map(Some),
            None => Ok(None),
        }
    };
    let (docs, template) = futures_util::try_join!(docs, template)?;
    Ok(Conventions {
        template: template.filter(|template| !js::trim(&template.text).is_empty()),
        ..naming_in(&docs)
    })
}

/// What a repository says of its pull requests, at a commit: the default branch as a task starts from it, or a task's
/// worktree as it ends. Nothing, where git can't read it.
pub async fn conventions_at(git: &Git, repository: &Path, at: &str) -> Conventions {
    read_at(git, repository, at).await.unwrap_or_default()
}

/// What a repository says as a task starts from it: its default branch as its remote has it, else as it is here.
pub async fn conventions_on_base(
    git: &Git,
    repository: &Path,
    base: &str,
    remote: &str,
) -> Conventions {
    for at in [&format!("{remote}/{base}"), base, "HEAD"] {
        if let Ok(read) = read_at(git, repository, at).await {
            return read;
        }
    }
    Conventions::default()
}

/// A line outside fenced code that is a heading: `## Summary`, or a line all in bold.
fn heading_of(line: &str) -> Option<String> {
    let found = HEADING
        .exec::<2>(line)
        .or_else(|| BOLD_LINE.exec::<2>(line))?;
    found[1].map(|words| js::trim(words).to_lowercase())
}

/// What's outside fenced code, line by line.
fn outside_fences(markdown: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    markdown.split('\n').filter(move |line| {
        if FENCE.test(line) {
            fenced = !fenced;
            return false;
        }
        !fenced
    })
}

fn checklist_of(markdown: &str) -> Vec<String> {
    let item = |line: &str| Some(CHECKBOX.exec::<2>(line)?[1]?.to_lowercase());
    outside_fences(markdown).filter_map(item).collect()
}

/// Every box unticked: what Althar can't vouch for, a person does.
pub fn untick(markdown: &str) -> String {
    TICKED.replace_each(markdown, |[_, mark]: [Option<&str>; 2]| {
        format!("{}[ ]", mark.unwrap_or_default())
    })
}

/// Whether a description keeps its template: every heading, in order, and every item of its checklists.
pub fn keeps_template(template: &str, written: &str) -> bool {
    let mut theirs = outside_fences(written).filter_map(heading_of);
    let mut headings = outside_fences(template).filter_map(heading_of);
    if !headings.all(|heading| theirs.any(|their| their == heading)) {
        return false;
    }
    // Each item as often as the template has it: two sections may each end in `- [ ] Done`.
    let mut items = checklist_of(written);
    checklist_of(template).iter().all(|item| {
        let at = items.iter().position(|its| its == item);
        at.map(|at| items.remove(at)).is_some()
    })
}

/// A template with a summary in its own place for one: under its first heading that asks what changed, after what it says
/// there to whoever fills it in, a comment most often. None where it has no such place.
pub fn place_summary(template: &str, summary: &str) -> Option<String> {
    let lines: Vec<&str> = template.split('\n').collect();
    let headings: Vec<Option<String>> = lines.iter().map(|line| heading_of(line)).collect();
    // `What type of change` is a checklist, not a summary's place.
    let wanted: [fn(&str) -> bool; 3] = [
        |heading| SUMMARY.test(heading),
        |heading| ABOUT.test(heading),
        |heading| WHAT.test(heading) && !TYPE.test(heading),
    ];
    let at = wanted.iter().find_map(|asks| {
        let asks = |heading: &Option<String>| heading.as_deref().is_some_and(asks);
        headings.iter().position(asks)
    })?;
    let mut after = at + 1;
    let mut comment = false;
    while let Some(line) = lines.get(after) {
        if comment || COMMENT_OPENS.test(line) {
            comment = !COMMENT_ENDS.test(line);
        } else if !js::trim(line).is_empty() {
            break;
        }
        after += 1;
    }
    let (above, below) = lines.split_at(after.min(lines.len()));
    let all = [above, &["", summary, ""], below].concat().join("\n");
    let tidied = LINES_OVER.replace_all(&all, "\n\n");
    Some(tidied.trim_end_matches(js::is_space).to_owned())
}

/// The person's own pattern, where it's one Althar can follow; one it can't is as good as none.
pub fn rule_of(kind: NameKind, pattern: Option<&str>) -> Option<&str> {
    pattern.filter(|pattern| problem(kind, pattern).is_none())
}

/// A key as Althar's own branch has it: MER-231 is mer-231, GitHub's #12 is issue-12.
pub fn branch_key(key: &str) -> String {
    match key.strip_prefix('#') {
        Some(number) => format!("issue-{number}"),
        None => NOT_IN_KEY.replace_all(&key.to_lowercase(), "-"),
    }
}

/// A task's branch: by the pattern the project's rule or the repository's docs give, else Althar's own, `althar/` and the
/// issue's key, lowercased as trackers' Git integrations read it, before the task's name.
pub fn branch_for(pattern: Option<&str>, key: Option<&str>, slug: &str) -> String {
    let own = || match key {
        None => format!("althar/{slug}"),
        Some(key) => format!("althar/{}-{slug}", branch_key(key)),
    };
    let Some(pattern) = pattern else {
        return own();
    };
    // The key as the tracker writes it, `PROJ-123`, with GitHub's `#` gone and nothing git refuses.
    let key = key.map(|key| {
        let key = key.strip_prefix('#').unwrap_or(key);
        NOT_IN_PATTERNED_KEY.replace_all(key, "-")
    });
    let values = Values {
        key: key.as_deref(),
        called: slug,
    };
    let name = fill(NameKind::Branch, pattern, values);
    // A name git would refuse all the same leaves the task on Althar's own, rather than without a worktree.
    if branch_name_ok(&name) { name } else { own() }
}

/// The issue a task came from, as its pull request's title names it.
#[derive(Clone, Copy, Debug)]
pub struct TitleIssue<'a> {
    pub key: &'a str,
    /// Whether it lives where the pull request does, which links it on its own.
    pub same_host: bool,
}

/// A pull request's title: by the pattern the project's rule or the repository's docs give, else the task's own, with the
/// issue's key in front where the issue lives somewhere else and the host wouldn't link it.
pub fn title_for(pattern: Option<&str>, title: &str, issue: Option<TitleIssue<'_>>) -> String {
    match (pattern, issue) {
        (Some(pattern), issue) => {
            let key = issue.map(|issue| issue.key);
            fill(NameKind::Title, pattern, Values { key, called: title })
        }
        (None, Some(issue)) if !issue.same_host => format!("{}: {title}", issue.key),
        (None, _) => title.to_owned(),
    }
}
