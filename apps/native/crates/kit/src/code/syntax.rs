//! A file's colours as the window shows them (`lib/code/syntax.tsx`). They are worked out off the thread that answers
//! the person, on GPUI's background executor where the web uses a worker ([`super::shiki`] says how), each text once
//! however many places show it, and the last few are kept: a peek and the panel show the same file, a diff its two
//! sides. A file's lines show plain until their colours come, and take them as they come, its first lines first: the
//! first turn's slices at once, then what's coloured every so often, then the rest once it's done.
//!
//! A place asks with [`tokens`] as it draws, by an id of its own; once it stops drawing, its hold on the text goes, and
//! a text no place holds stops being coloured, as the web's drops it.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, ElementId, Global, SharedString, Window};

use super::{Run, shiki};

/// The languages a file's name says, by what follows its last dot, or its whole name. `None` for one that isn't
/// coloured.
pub fn language_of(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let named = match name.as_str() {
        "dockerfile" => Some("dockerfile"),
        "makefile" => Some("make"),
        ".gitignore" | ".env" => Some("ini"),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let dot = name.rfind('.').filter(|dot| *dot > 0)?;
    Some(match &name[dot + 1..] {
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "json" => "json",
        "jsonc" | "json5" => "jsonc",
        "css" => "css",
        "scss" => "scss",
        "html" | "htm" => "html",
        "md" | "mdx" | "markdown" => "markdown",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "shellscript",
        "py" => "python",
        "yml" | "yaml" => "yaml",
        "toml" => "toml",
        "rs" => "rust",
        "go" => "go",
        "swift" => "swift",
        "kt" | "kts" => "kotlin",
        "java" => "java",
        "rb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        "cs" => "csharp",
        "php" => "php",
        "diff" | "patch" => "diff",
        "xml" | "svg" | "plist" => "xml",
        "graphql" | "gql" => "graphql",
        "ini" => "ini",
        "vue" => "vue",
        "svelte" => "svelte",
        _ => return None,
    })
}

/// Prose, which wraps at the width it is read in rather than scrolling sideways: markdown, plain text, a file without
/// a kind but a dotfile.
pub fn is_prose(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let written = [".md", ".mdx", ".markdown", ".txt", ".text"]
        .iter()
        .any(|kind| lower.ends_with(kind));
    // `.\.[^.]+$`: a kind after a dot that isn't the first character.
    let kind = name
        .rfind('.')
        .is_some_and(|dot| dot > 0 && dot + 1 < name.len());
    written || (!name.starts_with('.') && !kind)
}

/// Past this many lines, or UTF-16 units, a file shows plain: colouring it would hold the window up for little.
pub const MOST_COLOURED_LINES: usize = 20_000;
pub const MOST_COLOURED_UNITS: usize = 1024 * 1024;

/// How many texts' colours are kept once done.
const KEPT: usize = 12;

/// How long a text is coloured before its first lines are told, and then how often what's been coloured since is.
const TURN: Duration = Duration::from_millis(16);
const TOLD: Duration = Duration::from_millis(120);

/// A text's lines coloured so far, each as its runs; cheap to clone, and grown by what comes next without copying what
/// came before.
#[derive(Clone, Default)]
pub struct TokenLines {
    parts: Arc<Vec<Arc<Vec<Vec<Run>>>>>,
    len: usize,
}

impl TokenLines {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The runs of line `at`, where it has been coloured.
    pub fn get(&self, mut at: usize) -> Option<&[Run]> {
        for part in self.parts.iter() {
            if at < part.len() {
                return Some(&part[at]);
            }
            at -= part.len();
        }
        None
    }

    pub fn iter(&self) -> impl Iterator<Item = &[Run]> {
        self.parts
            .iter()
            .flat_map(|part| part.iter().map(Vec::as_slice))
    }

    fn and(&self, more: Vec<Vec<Run>>) -> TokenLines {
        if more.is_empty() {
            return self.clone();
        }
        let len = self.len + more.len();
        let mut parts = Vec::clone(&self.parts);
        parts.push(Arc::new(more));
        TokenLines {
            parts: Arc::new(parts),
            len,
        }
    }
}

/// A text, by its language and its words, with its hash worked out once.
#[derive(Clone)]
struct Key {
    lang: &'static str,
    text: SharedString,
    hash: u64,
}

impl Key {
    fn new(lang: &'static str, text: SharedString) -> Key {
        let mut hasher = DefaultHasher::new();
        lang.hash(&mut hasher);
        text.hash(&mut hasher);
        Key {
            lang,
            hash: hasher.finish(),
            text,
        }
    }

    /// Whether it is `text` in `lang`: at once where it is the same string, else by its words.
    fn is(&self, lang: &str, text: &SharedString) -> bool {
        self.lang == lang
            && (std::ptr::eq(self.text.as_ptr(), text.as_ptr()) && self.text.len() == text.len()
                || self.text == *text)
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.hash == other.hash && self.is(other.lang, &other.text)
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

/// What a place showing a text holds while it draws: once none hold it, it stops being coloured.
struct Held;

/// A text being coloured: its lines so far, the windows showing it, and whether any place holds it still.
struct Job {
    lines: TokenLines,
    windows: Vec<AnyWindowHandle>,
    held: Weak<Held>,
}

/// The texts coloured last, and those being coloured.
#[derive(Default)]
struct Syntax {
    /// Done, in the order they were done, at most [`KEPT`].
    coloured: Vec<(Key, TokenLines)>,
    colouring: HashMap<Key, Job>,
}

impl Global for Syntax {}

impl Syntax {
    fn kept(&self, key: &Key) -> Option<&TokenLines> {
        self.coloured
            .iter()
            .find(|(one, _)| one == key)
            .map(|(_, lines)| lines)
    }

    fn keep(&mut self, key: Key, lines: TokenLines) {
        match self.coloured.iter_mut().find(|(one, _)| *one == key) {
            Some((_, kept)) => *kept = lines,
            None => {
                self.coloured.push((key, lines));
                if self.coloured.len() > KEPT {
                    self.coloured.remove(0);
                }
            }
        }
    }
}

/// What a place showing a text keeps between frames: which text it is, and its hold on its colouring.
#[derive(Default)]
struct Showing {
    key: Option<Key>,
    held: Option<Arc<Held>>,
}

/// A file's lines as their runs, those coloured so far, for the place `id` showing `text` as the file at `path`: `None`
/// while none are, and for a language not coloured or a file too long to colour, which shows plain. Call it as the place
/// draws; the window draws again as more lines come.
pub fn tokens(
    id: impl Into<ElementId>,
    text: Option<&SharedString>,
    path: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<TokenLines> {
    let showing = window.use_keyed_state(id.into(), cx, |_, _| Showing::default());
    let (Some(text), Some(lang)) = (text, language_of(path)) else {
        showing.update(cx, |showing, _| *showing = Showing::default());
        return None;
    };
    let key = match &showing.read(cx).key {
        Some(key) if key.is(lang, text) => key.clone(),
        _ => {
            let key = Key::new(lang, text.clone());
            showing.update(cx, |showing, _| {
                showing.key = Some(key.clone());
                showing.held = None;
            });
            key
        }
    };
    if too_long(text) {
        return None;
    }
    let syntax = cx.default_global::<Syntax>();
    if let Some(kept) = syntax.kept(&key) {
        let kept = kept.clone();
        showing.update(cx, |showing, _| showing.held = None);
        return (!kept.is_empty()).then_some(kept);
    }
    let started = !syntax.colouring.contains_key(&key);
    let job = syntax.colouring.entry(key.clone()).or_insert_with(|| Job {
        lines: TokenLines::default(),
        windows: Vec::new(),
        held: Weak::new(),
    });
    let handle = window.window_handle();
    if !job
        .windows
        .iter()
        .any(|one| one.window_id() == handle.window_id())
    {
        job.windows.push(handle);
    }
    let held = job.held.upgrade().unwrap_or_else(|| {
        let held = Arc::new(Held);
        job.held = Arc::downgrade(&held);
        held
    });
    let lines = job.lines.clone();
    showing.update(cx, |showing, _| showing.held = Some(held));
    if started {
        colour(key, cx);
    }
    (!lines.is_empty()).then_some(lines)
}

/// Whether a text is too long to colour: more than [`MOST_COLOURED_UNITS`] or [`MOST_COLOURED_LINES`].
fn too_long(text: &str) -> bool {
    (text.len() > MOST_COLOURED_UNITS && text.encode_utf16().count() > MOST_COLOURED_UNITS)
        || text.split('\n').nth(MOST_COLOURED_LINES).is_some()
}

/// Colours a text on the background executor, telling the job its lines as they come, until it's done or no place
/// holds it.
fn colour(key: Key, cx: &mut App) {
    let executor = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        let (text, lang) = (key.text.clone(), key.lang);
        let made = executor
            .spawn(async move { shiki::slices(text, lang) })
            .await;
        let Ok(mut slices) = made else {
            // A grammar that wouldn't load leaves it plain.
            cx.update(|cx| cx.default_global::<Syntax>().colouring.remove(&key));
            return;
        };
        let mut turn = TURN;
        loop {
            let held = cx.update(|cx| {
                let syntax = cx.default_global::<Syntax>();
                let held = syntax
                    .colouring
                    .get(&key)
                    .is_some_and(|job| job.held.strong_count() > 0);
                if !held {
                    syntax.colouring.remove(&key);
                }
                held
            });
            if !held {
                return;
            }
            let (back, lines) = executor
                .spawn(async move {
                    let since = Instant::now();
                    let mut lines = Vec::new();
                    while let Some(slice) = slices.next() {
                        lines.extend(slice);
                        if since.elapsed() >= turn {
                            break;
                        }
                    }
                    (slices, lines)
                })
                .await;
            slices = back;
            turn = TOLD;
            let done = slices.done();
            cx.update(|cx| {
                let syntax = cx.default_global::<Syntax>();
                let Some(job) = syntax.colouring.get_mut(&key) else {
                    return;
                };
                job.lines = job.lines.and(lines);
                let windows = job.windows.clone();
                if done {
                    let lines = job.lines.clone();
                    syntax.colouring.remove(&key);
                    syntax.keep(key.clone(), lines);
                }
                for window in windows {
                    window.update(cx, |_, window, _| window.refresh()).ok();
                }
            });
            if done {
                return;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{
        Context, IntoElement, Render, TestAppContext, TestDispatcher, VisualTestContext, div,
    };

    use super::*;

    #[test]
    fn says_a_files_language_by_its_name() {
        assert_eq!(language_of("src/a.TS"), Some("typescript"));
        assert_eq!(language_of("Dockerfile"), Some("dockerfile"));
        assert_eq!(language_of("dir/Makefile"), Some("make"));
        assert_eq!(language_of(".env"), Some("ini"));
        assert_eq!(language_of(".bashrc"), None);
        assert_eq!(language_of("a.constructor"), None);
        assert_eq!(language_of("README"), None);
        assert_eq!(language_of("pic.svg"), Some("xml"));
    }

    #[test]
    fn says_which_files_are_prose() {
        assert!(is_prose("docs/README.md"));
        assert!(is_prose("notes.TXT"));
        assert!(is_prose("LICENSE"));
        assert!(is_prose("trailing."));
        assert!(!is_prose(".gitignore"));
        assert!(!is_prose("src/main.rs"));
    }

    #[test]
    fn a_text_too_long_shows_plain() {
        assert!(!too_long("a\nb"));
        assert!(too_long(&"\n".repeat(MOST_COLOURED_LINES)));
        assert!(!too_long(&"\n".repeat(MOST_COLOURED_LINES - 1)));
    }

    /// A place showing a file, and what it was given as it last drew.
    struct Shows {
        text: Option<SharedString>,
        path: &'static str,
        twice: bool,
        seen: Rc<RefCell<Vec<Option<usize>>>>,
    }

    impl Render for Shows {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let lines = tokens("file", self.text.as_ref(), self.path, window, cx);
            if self.twice {
                // A second place showing the same text: it is coloured once.
                tokens("peek", self.text.as_ref(), self.path, window, cx);
            }
            self.seen.borrow_mut().push(lines.map(|lines| lines.len()));
            div()
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    #[test]
    fn colours_a_text_off_the_thread_and_draws_again_as_lines_come() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let text: SharedString = (0..80)
            .map(|n| format!("const a{n} = {n}"))
            .collect::<Vec<_>>()
            .join("\n")
            .into();
        let (_, cx) = app.add_window_view(|_, _| Shows {
            text: Some(text.clone()),
            path: "a.ts",
            twice: true,
            seen: seen.clone(),
        });
        frame(cx);
        // Plain until its colours come.
        assert_eq!(seen.borrow().first(), Some(&None));
        cx.run_until_parked();
        frame(cx);
        assert_eq!(seen.borrow().last(), Some(&Some(80)));
        // Coloured once for both places, and kept once done.
        cx.update(|_, cx| {
            let syntax = cx.default_global::<Syntax>();
            assert!(syntax.colouring.is_empty());
            assert_eq!(syntax.coloured.len(), 1);
        });
    }

    #[test]
    fn shows_a_language_not_coloured_plain() {
        let mut app = TestAppContext::build(TestDispatcher::new(0), None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = app.add_window_view(|_, _| Shows {
            text: Some("plain".into()),
            path: "notes.txt",
            twice: false,
            seen: seen.clone(),
        });
        frame(cx);
        cx.run_until_parked();
        frame(cx);
        assert!(seen.borrow().iter().all(Option::is_none));
    }

    #[test]
    fn stops_colouring_a_text_no_place_shows() {
        let app = TestAppContext::build(TestDispatcher::new(0), None);
        // A text whose places have all stopped showing it before its colouring took its turn: its hold has gone.
        let key = Key::new("javascript", "let a = 1\n".repeat(400).into());
        app.update(|cx| {
            cx.default_global::<Syntax>().colouring.insert(
                key.clone(),
                Job {
                    lines: TokenLines::default(),
                    windows: Vec::new(),
                    held: Weak::new(),
                },
            );
            colour(key.clone(), cx);
        });
        app.run_until_parked();
        app.update(|cx| {
            let syntax = cx.default_global::<Syntax>();
            assert!(syntax.colouring.is_empty());
            assert!(syntax.coloured.is_empty());
        });
    }
}
