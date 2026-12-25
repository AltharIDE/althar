//! `files/readers.ts`: what reads each kind of file, as the viewer asks for it, and why a file didn't open. The web's
//! readers are promises over workers; here a reader answers at once with how far the file is (`Reading`), since what
//! opens a file is the host's and the kit only shows it. A test, and a story, give their own.

use std::rc::Rc;

use serde::Deserialize;

/// A file as the viewer is given it: where it is, and what it is called.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedFile {
    /// Its name, which says what it is shown as.
    pub name: String,
    pub url: String,
    /// What tells one version of it from another, where its address doesn't: a new one is read again in its place.
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub bytes: Option<f64>,
}

impl ViewedFile {
    pub fn new(name: impl Into<String>, url: impl Into<String>) -> ViewedFile {
        ViewedFile {
            name: name.into(),
            url: url.into(),
            version: None,
            bytes: None,
        }
    }

    pub fn version(mut self, version: impl Into<String>) -> ViewedFile {
        self.version = Some(version.into());
        self
    }

    /// What tells it from another version of it (`keyOf`).
    pub fn key(&self) -> String {
        format!("{} {}", self.url, self.version.as_deref().unwrap_or(""))
    }
}

/// Why a file didn't open, as a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Gone,
    Away,
    TooLarge,
    Password,
    WrongPassword,
    Damaged,
    Changed,
    Stopped,
}

impl Trouble {
    /// A reader's error code as a trouble: anything it doesn't know is a damaged file (`troubleOf`).
    pub fn of(code: &str) -> Trouble {
        match code {
            "gone" => Trouble::Gone,
            "away" => Trouble::Away,
            "too-large" => Trouble::TooLarge,
            "password" => Trouble::Password,
            "wrong-password" => Trouble::WrongPassword,
            "changed" => Trouble::Changed,
            "stopped" => Trouble::Stopped,
            _ => Trouble::Damaged,
        }
    }
}

/// How far a slow file is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub read: f64,
    pub total: f64,
}

/// A file on its way, or open, or why it isn't (`Opened`).
#[derive(Clone, Debug)]
pub enum Reading<T> {
    Pending(Option<Progress>),
    /// On its way, and to be asked again on the next frame: a reader that answers within moments, as a lazily loaded
    /// view does on the web. `Pending` waits for the host to say.
    Coming,
    Failed(Trouble),
    Ready(T),
}

/// Where a line of a page links to.
#[derive(Clone, Debug, PartialEq)]
pub enum PageLink {
    External(String),
    Bookmark(String),
}

/// A line of a page's text, where it stands as fractions of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub left: f32,
    pub top: f32,
    /// Its size, as a fraction of the page's width.
    pub size: f32,
    pub link: Option<PageLink>,
}

impl TextSpan {
    pub fn new(text: impl Into<String>, top: f32) -> TextSpan {
        TextSpan {
            text: text.into(),
            left: 0.1,
            top,
            size: 0.02,
            link: None,
        }
    }
}

/// A page's size in its own units, and what goes with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
    /// What was said under a slide.
    pub notes: Option<String>,
    pub hidden: bool,
    pub background: Option<String>,
}

impl PageSize {
    pub fn new(width: f32, height: f32) -> PageSize {
        PageSize {
            width,
            height,
            ..PageSize::default()
        }
    }
}

/// A document's pages: each one's size, and its lines of text, which are painted as they stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pages {
    pub sizes: Vec<PageSize>,
    pub text: Vec<Vec<TextSpan>>,
}

/// A match of a search in a page: from a span and where in it, to a span and where in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub page: usize,
    pub span: usize,
    pub from: usize,
    pub to: usize,
}

impl Pages {
    /// Where the words are, each as often as they are (case apart) in a span: `search`'s answer.
    pub fn find(&self, words: &str) -> Vec<Match> {
        let lowered = |text: &str| {
            text.chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let words = lowered(words.trim());
        let mut found = Vec::new();
        if words.is_empty() {
            return found;
        }
        for (page, spans) in self.text.iter().enumerate() {
            for (span, line) in spans.iter().enumerate() {
                let hay = lowered(&line.text);
                // Which character of the line each byte in small letters is of: İ is one byte longer there.
                let of: Vec<(usize, usize)> = (line.text.char_indices())
                    .flat_map(|(at, one)| {
                        let long = one.to_lowercase().map(char::len_utf8).sum();
                        std::iter::repeat_n((at, at + one.len_utf8()), long)
                    })
                    .collect();
                let mut at = 0;
                let mut end = 0;
                while let Some(i) = hay[at..].find(&words) {
                    let from = at + i;
                    at = from + words.len();
                    let (from, to) = (of[from].0, of[at - 1].1);
                    // The same character found again, by the other half of its small letters.
                    if from < end {
                        continue;
                    }
                    end = to;
                    found.push(Match {
                        page,
                        span,
                        from,
                        to,
                    });
                }
            }
        }
        found
    }
}

/// A sheet of a workbook: its name, and its cells as the rows of text there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
}

/// What a notebook cell printed.
#[derive(Clone, Debug, PartialEq)]
pub enum NotebookOutput {
    Text {
        text: String,
        stderr: bool,
    },
    Picture {
        url: String,
        alt: String,
    },
    Markdown(String),
    /// A table, as its header and rows: what its saved HTML is left as.
    Table {
        head: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Error {
        name: String,
        message: String,
        trace: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotebookCell {
    Markdown(String),
    Raw(String),
    Code {
        count: Option<u32>,
        text: String,
        outputs: Vec<NotebookOutput>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notebook {
    pub language: String,
    pub cells: Vec<NotebookCell>,
}

/// A CSV or TSV: its header, and its rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenTable {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// What reads one kind: given the file and, for a PDF, the password typed so far.
pub type Reader<T> = Rc<dyn Fn(&ViewedFile, Option<&str>) -> Reading<T>>;

/// What reads each kind of file; a test gives its own. The kit has none of its own: a host gives what reads.
#[derive(Clone)]
pub struct Readers {
    pub pdf: Reader<Rc<Pages>>,
    pub word: Reader<Rc<Pages>>,
    pub slides: Reader<Rc<Pages>>,
    pub sheet: Reader<Rc<Workbook>>,
    pub notebook: Reader<Rc<Notebook>>,
    pub table: Reader<Rc<OpenTable>>,
}

impl Readers {
    /// Readers that open nothing, for this reason.
    pub fn troubled(trouble: Trouble) -> Readers {
        fn none<T: 'static>(trouble: Trouble) -> Reader<T> {
            Rc::new(move |_, password| match (trouble, password) {
                (Trouble::Password, Some(_)) => Reading::Failed(Trouble::WrongPassword),
                _ => Reading::Failed(trouble),
            })
        }
        Readers {
            pdf: none(trouble),
            word: none(trouble),
            slides: none(trouble),
            sheet: none(trouble),
            notebook: none(trouble),
            table: none(trouble),
        }
    }

    /// Readers still opening.
    pub fn slow() -> Readers {
        fn slow<T: 'static>() -> Reader<T> {
            Rc::new(|_, _| Reading::Pending(None))
        }
        Readers {
            pdf: slow(),
            word: slow(),
            slides: slow(),
            sheet: slow(),
            notebook: slow(),
            table: slow(),
        }
    }
}

impl Default for Readers {
    fn default() -> Readers {
        Readers::troubled(Trouble::Damaged)
    }
}

#[cfg(test)]
mod tests {
    use super::{Pages, TextSpan};

    #[test]
    fn words_are_found_where_they_are_past_letters_longer_in_small() {
        let text = "İİİ İstanbul, istanbul: ẞtraße";
        let pages = Pages {
            text: vec![vec![TextSpan::new(text, 0.)]],
            ..Pages::default()
        };
        let said = |words: &str| -> Vec<&str> {
            (pages.find(words).iter())
                .map(|found| &text[found.from..found.to])
                .collect()
        };
        assert_eq!(said("STANBUL"), ["stanbul", "stanbul"]);
        assert_eq!(said("ßtr"), ["ẞtr"]);
        assert_eq!(said("\u{307}"), ["İ", "İ", "İ", "İ"]);
    }
}
