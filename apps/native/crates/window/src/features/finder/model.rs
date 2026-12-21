//! What the finder finds and how it ranks (`features/finder/model.ts`: its types and its pure functions; it holds no
//! hook): an entry, what choosing it does, where the person is as search opens, and the search itself, which scores
//! every entry against the words typed, best first.
//!
//! The renderer reads the clock where it ranks (`Date.now()`); here the time is given, as milliseconds since the epoch
//! (`now`), so a ranking is the same each time it is asked.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use althar_words::words;

use super::matching::{
    AROUND, Part, Ranges, fold, is_space, match_word, merge, parts_of, passage_of, words_of,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Use {
    pub at: f64,
    pub n: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Task,
    Pull,
    Issue,
    Conversation,
    Said,
    Note,
    File,
    Place,
    Action,
}

impl Kind {
    /// As the renderer names it.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Pull => "pull",
            Kind::Issue => "issue",
            Kind::Conversation => "conversation",
            Kind::Said => "said",
            Kind::Note => "note",
            Kind::File => "file",
            Kind::Place => "place",
            Kind::Action => "action",
        }
    }
}

/// What an icon means in Althar, as the entries and the settings' sections name them.
// kit: foundations/IconName once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconName {
    Work,
    Pr,
    Issues,
    Quote,
    Comment,
    Arrow,
    External,
    Copy,
    Stop,
    Play,
    Check,
    After,
    Folder,
    Plus,
    Load,
    Mic,
    List,
    Canvas,
    Automation,
    Gear,
    File,
    Session,
    Agents,
    Plug,
    Knowledge,
    Pencil,
    Branch,
    Worker,
    Bell,
    Image,
    Down,
}

/// A project as the context names it.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextProject {
    pub id: String,
    pub name: String,
}

/// Where the person is as search opens: the project whose tab has the window, and the task on screen.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Context {
    pub project: Option<String>,
    pub task: Option<String>,
    pub projects: Vec<ContextProject>,
    pub usage: HashMap<String, Use>,
}

/// What a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Stop,
    Resume,
    NewProject,
    Usage,
    Dictate,
}

/// What choosing something does.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Home,
    Task {
        slug: String,
        at: Option<String>,
    },
    Project {
        project: String,
        room: Option<String>,
        section: Option<String>,
        at: Option<String>,
        thread_id: Option<String>,
    },
    Settings {
        section: String,
    },
    Ask {
        project: String,
        text: String,
    },
    External {
        url: String,
    },
    Allow {
        attention_id: String,
    },
    Merge {
        task_id: String,
        head: String,
        url: String,
    },
    Copy {
        text: String,
    },
    File {
        thread_id: String,
        path: String,
    },
    Command {
        command: Command,
        task_id: Option<String>,
    },
}

/// A thing a chosen entry can do, beyond opening.
#[derive(Clone, Debug, PartialEq)]
pub struct Act {
    pub id: String,
    pub title: String,
    pub icon: IconName,
    pub go: Go,
    pub shortcut: Option<String>,
    pub danger: Option<bool>,
}

/// How loud where something stands is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Live,
    Signal,
    Quiet,
    Bad,
}

/// Where it stands, in a word, and how loud.
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub word: String,
    pub tone: Tone,
    /// Finished with, so it ranks below what isn't.
    pub over: Option<bool>,
}

/// Who said it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Lead,
    Coordinator,
}

/// What an action belongs to: this task, this project, or Althar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Task,
    Project,
    App,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub icon: IconName,
    /// Exact keys it is found by on their own: #845, 845, DEV-58.
    pub keys: Option<Vec<String>>,
    /// Words it is found by that it doesn't show: a branch, a slug, what it's also called.
    pub also: Option<String>,
    /// What is inside it, for passages: what was said, a note, a summary, an issue's body.
    pub body: Option<String>,
    pub project: Option<String>,
    pub project_name: Option<String>,
    pub stand: Option<Stand>,
    /// Quiet facts after its title: a number, a path, who said it.
    pub facts: Option<Vec<String>>,
    /// Minutes since it last changed.
    pub ago: Option<f64>,
    /// Where what was said was said, for grouping by place: a task's slug, or `conversation:<project>`.
    pub place: Option<String>,
    pub who: Option<Who>,
    /// An action's own key, drawn beside it.
    pub shortcut: Option<String>,
    pub scope: Option<Scope>,
    pub go: Go,
    pub acts: Option<Vec<Act>>,
    pub danger: Option<bool>,
}

impl Entry {
    /// An entry that is only what it must be.
    pub fn new(id: &str, kind: Kind, title: &str, icon: IconName, go: Go) -> Self {
        Entry {
            id: id.to_owned(),
            kind,
            title: title.to_owned(),
            icon,
            keys: None,
            also: None,
            body: None,
            project: None,
            project_name: None,
            stand: None,
            facts: None,
            ago: None,
            place: None,
            who: None,
            shortcut: None,
            scope: None,
            go,
            acts: None,
            danger: None,
        }
    }
}

/// A question's words that say nothing of what it asks about.
static FILLER: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    "what why how where when who which did do does is are was were can could should would we i you it the a an to of in on about for and or our my me us there that this with any from been be have has had"
        .split(' ')
        .collect()
});

pub fn question_words(query: &str) -> Vec<String> {
    words_of(query)
        .into_iter()
        .filter(|word| !FILLER.contains(word.as_str()))
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found<'a> {
    pub entry: &'a Entry,
    pub score: f64,
    /// The letters of its title that matched.
    pub ranges: Ranges,
    /// Where it matched inside, a few words either side, where it did.
    pub passage: Option<Vec<Part>>,
    /// A key typed exactly: it is the one meant.
    pub exact: bool,
}

fn kind_weight(kind: Kind) -> f64 {
    match kind {
        Kind::Task => 1.0,
        Kind::Place | Kind::Action => 0.95,
        Kind::Pull | Kind::Issue => 0.9,
        Kind::Conversation => 0.85,
        Kind::Note => 0.8,
        Kind::Said => 0.7,
        Kind::File => 0.6,
    }
}

/// The habit: opened often and lately counts most, fading over a few days.
fn habit_of(used: Option<&Use>, now: f64) -> f64 {
    let Some(used) = used else { return 0.0 };
    let days = (now - used.at) / 86_400_000.0;
    (2.0 * (1.0 + used.n / (1.0 + days.max(0.0))).log2()).min(8.0)
}

fn stand_weight(entry: &Entry) -> f64 {
    match entry.stand.as_ref().map(|stand| stand.tone) {
        Some(Tone::Signal) => 3.0,
        Some(Tone::Live | Tone::Bad) => 2.0,
        _ if entry.stand.as_ref().and_then(|stand| stand.over) == Some(true) => -1.0,
        _ => 0.0,
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Ask {
    /// The kinds to look at.
    pub kinds: Option<Vec<Kind>>,
    /// Only this project's.
    pub project: Option<String>,
    /// Whether what is inside things (what was said, a note's body) counts, and how much.
    pub inside: Option<f64>,
    /// Whether letters in order with gaps count.
    pub fuzzy: Option<bool>,
    /// Any of the words will do, the more the better, and a question's filler words don't count: for words asked as a
    /// question.
    pub any: Option<bool>,
}

fn key_of(word: &str) -> String {
    let folded = fold(word);
    folded.strip_prefix('#').unwrap_or(&folded).to_owned()
}

/// A string's length as JavaScript counts it.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Scores every entry against the words, best first.
///
/// Ties go by id, in code point order: the renderer compares them with `localeCompare`, which for lower case ASCII ids
/// is the same, and would put punctuation and capitals elsewhere. A score that isn't a number (an entry whose time
/// isn't one) is ordered by `total_cmp` where the renderer's comparator would give none.
pub fn search<'a>(
    entries: &'a [Entry],
    query: &str,
    context: &Context,
    ask: &Ask,
    now: f64,
) -> Vec<Found<'a>> {
    let any = ask.any == Some(true);
    let words = if any {
        question_words(query)
    } else {
        words_of(query)
    };
    let inside = ask.inside.unwrap_or(0.35);
    let mut out: Vec<Found<'a>> = Vec::new();
    for entry in entries {
        if let Some(kinds) = &ask.kinds
            && !kinds.contains(&entry.kind)
        {
            continue;
        }
        if let (Some(only), Some(project)) = (&ask.project, &entry.project)
            && project != only
        {
            continue;
        }
        let mut score = 0.0;
        let mut exact = false;
        let mut ranges: Ranges = Vec::new();
        let mut ok = true;
        let mut matched = 0usize;
        for word in &words {
            let wanted = key_of(word);
            let key = entry.keys.iter().flatten().any(|one| key_of(one) == wanted);
            if key {
                exact = true;
                matched += 1;
                score += 40.0;
                continue;
            }
            // The start of a number or a key: #84 finds #840 to #849.
            if word.chars().any(|char| char.is_ascii_digit())
                && entry
                    .keys
                    .iter()
                    .flatten()
                    .any(|one| key_of(one).starts_with(&wanted))
            {
                matched += 1;
                score += 14.0;
                continue;
            }
            let loose = ask.fuzzy.unwrap_or(true)
                && entry.kind != Kind::Said
                && entry.kind != Kind::Note
                && length(&entry.title) <= 80;
            let title = match_word(&entry.title, word, loose);
            let also = entry
                .also
                .as_deref()
                .and_then(|also| match_word(also, word, false));
            let body = match entry.body.as_deref() {
                Some(body) if inside > 0.0 => match_word(body, word, false),
                _ => None,
            };
            let best = title
                .as_ref()
                .map_or(0.0, |hit| hit.score)
                .max(also.as_ref().map_or(0.0, |hit| hit.score) * 0.6)
                .max(body.as_ref().map_or(0.0, |hit| hit.score) * inside);
            if best == 0.0 {
                if any {
                    continue;
                }
                ok = false;
                break;
            }
            matched += 1;
            if let Some(title) = title
                && title.score >= best
            {
                ranges.extend(title.ranges);
            }
            score += best;
        }
        if !ok || (any && matched == 0 && !words.is_empty()) {
            continue;
        }
        // Of words asked, each one more that matched counts, and all of them most.
        if any {
            score += matched as f64 * 3.0 + if matched == words.len() { 4.0 } else { 0.0 };
        }
        if words.is_empty() {
            score = 0.0;
        }
        // A phrase typed whole, in order, counts for more than its words apart.
        if words.len() > 1 && fold(&entry.title).contains(&words.join(" ")) {
            score += 6.0;
        }
        score *= kind_weight(entry.kind);
        score += habit_of(context.usage.get(&entry.id), now) + stand_weight(entry);
        if context.project.is_some() && entry.project == context.project {
            score += 2.0;
        }
        if entry.scope == Some(Scope::Task) {
            score += 5.0;
        }
        if entry.place.is_some() && entry.place == context.task {
            score += 3.0;
        }
        if let Some(ago) = entry.ago {
            score += 1.5 / (1.0 + ago / 1440.0);
        }
        // What was said and a note are long: they show the words around where they matched, wherever that is.
        out.push(Found {
            entry,
            score,
            ranges: merge(ranges),
            passage: None,
            exact,
        });
    }
    out.sort_by(|a, b| {
        b.exact
            .cmp(&a.exact)
            .then_with(|| b.score.total_cmp(&a.score))
            .then_with(|| a.entry.id.cmp(&b.entry.id))
    });
    out.truncate(150);
    for one in &mut out {
        one.passage = match one.entry.kind {
            Kind::Said | Kind::Note => passage_of(&one.entry.title, &words, 60),
            _ => one
                .entry
                .body
                .as_deref()
                .and_then(|body| passage_of(body, &words, AROUND)),
        };
    }
    out
}

/// The title of what was found, the letters that matched marked.
pub fn title_parts(found: &Found) -> Vec<Part> {
    parts_of(&found.entry.title, &found.ranges)
}

/// Whether the words read as a question: a question mark, or a question's first word.
pub fn asks_something(query: &str) -> bool {
    const FIRST: [&str; 16] = [
        "what", "why", "how", "where", "when", "who", "which", "did", "do", "does", "is", "are",
        "can", "should", "could", "would",
    ];
    if query.trim_end_matches(is_space).ends_with('?') {
        return true;
    }
    let lower = query.trim_matches(is_space).to_ascii_lowercase();
    // `\b`: the next character is none of a word's, which are ASCII's here.
    let word_end = |at: usize| {
        lower
            .as_bytes()
            .get(at)
            .is_none_or(|byte| !(byte.is_ascii_alphanumeric() || *byte == b'_'))
    };
    FIRST
        .iter()
        .any(|first| lower.starts_with(first) && word_end(first.len()))
}

pub fn needs_you<'a>(entries: &'a [Entry], context: &Context) -> Vec<&'a Entry> {
    entries
        .iter()
        .filter(|one| {
            one.kind == Kind::Task
                && one.stand.as_ref().map(|stand| stand.tone) == Some(Tone::Signal)
                && (context.project.is_none() || one.project == context.project)
        })
        .collect()
}

/// What the finder lists under Recent where it is asked for no other number.
pub const RECENT: usize = 6;

/// What was opened from search lately, most-used first; then the tasks changed last, each by its latest word.
pub fn recent<'a>(
    entries: &'a [Entry],
    context: &Context,
    most: usize,
    now: f64,
) -> Vec<&'a Entry> {
    let uses = &context.usage;
    let mut kept: Vec<&Entry> = entries
        .iter()
        .filter(|entry| {
            (uses.contains_key(&entry.id) || entry.kind == Kind::Task)
                && (context.project.is_none()
                    || entry.project.is_none()
                    || entry.project == context.project)
        })
        .collect();
    kept.sort_by(|a, b| {
        habit_of(uses.get(&b.id), now)
            .total_cmp(&habit_of(uses.get(&a.id), now))
            .then_with(|| {
                a.ago
                    .unwrap_or(f64::INFINITY)
                    .total_cmp(&b.ago.unwrap_or(f64::INFINITY))
            })
    });
    kept.truncate(most);
    kept
}

/// The actions of where the person is: this task's, then this project's.
pub fn actions_here<'a>(entries: &'a [Entry], _context: &Context) -> Vec<&'a Entry> {
    let task: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.scope == Some(Scope::Task))
        .collect();
    if !task.is_empty() {
        return task;
    }
    entries
        .iter()
        .filter(|entry| {
            entry.kind == Kind::Action && matches!(entry.scope, Some(Scope::Project | Scope::App))
        })
        .collect()
}

/// What a kind is called, as a group is headed.
pub fn kind_named(kind: Kind) -> &'static str {
    let named = &words().app.projects.finder_kinds;
    match kind {
        Kind::Task => named.task,
        Kind::Pull => named.pull,
        Kind::Issue => named.issue,
        Kind::Conversation => named.conversation,
        Kind::Said => named.said,
        Kind::Note => named.note,
        Kind::File => named.file,
        Kind::Place => named.place,
        Kind::Action => named.action,
    }
}
