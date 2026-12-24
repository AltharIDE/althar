//! The computer's own spell checking, as Chromium asks it for a field's words: a Mac's `NSSpellChecker`, Windows'
//! `ISpellChecker`, and on Linux the Hunspell dictionaries installed, in the languages the person's system is in.
//!
//! A field asks as it is drawn, so nothing here waits: a word not met before is looked up off the thread that draws, and
//! counts as spelled right until the answer is in, when `more` is told.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_channel::{Receiver, Sender};
use unicode_script::{Script, UnicodeScript as _};

#[cfg(target_os = "linux")]
mod hunspell;
#[cfg(target_os = "macos")]
pub(crate) mod mac;
#[cfg(windows)]
mod windows;

/// How many words' answers are kept: past it they are asked for again, from none.
const KEPT: usize = 20_000;

/// A text with words not met before, for the checker to answer.
pub struct Ask {
    pub text: String,
    /// Where those words are in it, in UTF-8.
    pub words: Vec<Range<usize>>,
}

/// What the checker has answered: whether each word is spelled right, or none while it is being asked.
#[derive(Clone)]
pub struct Answers {
    words: Arc<Mutex<HashMap<Box<str>, Option<bool>>>>,
    more: Sender<()>,
}

impl Answers {
    fn words(&self) -> MutexGuard<'_, HashMap<Box<str>, Option<bool>>> {
        self.words.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps whether each of the words of `ask` is spelled right.
    pub fn answer(&self, ask: &Ask, right: impl Fn(&Range<usize>) -> bool) {
        let answers: Vec<_> = (ask.words.iter())
            .map(|word| (&ask.text[word.clone()], right(word)))
            .collect();
        let mut words = self.words();
        for (word, right) in &answers {
            words.insert((*word).into(), Some(*right));
        }
        drop(words);
        if answers.iter().any(|(_, right)| !right) {
            // Full, the fields are already told to ask again.
            self.more.try_send(()).ok();
        }
    }
}

/// The computer's spell checker.
pub struct Spelling {
    answers: Answers,
    ask: Box<dyn Fn(Ask)>,
}

impl Spelling {
    /// The computer's, in `languages` (`en-GB`), most preferred first; and what says it has found more words wrong.
    pub fn of_the_computer(languages: Vec<String>) -> (Spelling, Receiver<()>) {
        #[cfg(target_os = "macos")]
        {
            // A Mac's checks in the languages its settings say.
            let _ = languages;
            Spelling::asking(mac::asking)
        }
        #[cfg(windows)]
        {
            Spelling::on_a_thread(move || windows::checker(&languages))
        }
        #[cfg(target_os = "linux")]
        {
            Spelling::on_a_thread(move || {
                let places = hunspell::places(&|name| std::env::var(name).ok());
                hunspell::checker(&languages, &places)
            })
        }
    }

    /// One that asks what `asking` makes, given where its answers go.
    fn asking<A: Fn(Ask) + 'static>(asking: impl FnOnce(Answers) -> A) -> (Spelling, Receiver<()>) {
        let (more, found) = async_channel::bounded(1);
        let answers = Answers {
            words: Arc::default(),
            more,
        };
        let ask = Box::new(asking(answers.clone()));
        (Spelling { answers, ask }, found)
    }

    /// One whose checker `open` makes on a thread of its own, once there is a word to look up, and which stays there:
    /// reading a dictionary takes a moment, and Windows' checker is the thread's that made it. Without one, every word
    /// is right.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn on_a_thread<C: Fn(&str) -> bool>(
        open: impl FnOnce() -> Option<C> + Send + 'static,
    ) -> (Spelling, Receiver<()>) {
        Spelling::asking(|answers| {
            let (asks, asked) = std::sync::mpsc::channel::<Ask>();
            let looks = move || {
                let Ok(mut ask) = asked.recv() else { return };
                let Some(right) = open() else { return };
                loop {
                    answers.answer(&ask, |word| right(&ask.text[word.clone()]));
                    let Ok(next) = asked.recv() else { return };
                    ask = next;
                }
            };
            // Without a thread, as without a checker, every word is right.
            std::thread::Builder::new()
                .name("spelling".to_owned())
                .spawn(looks)
                .ok();
            move |ask| {
                asks.send(ask).ok();
            }
        })
    }

    /// Where the words of `text` that are spelled wrong are, in UTF-8, as far as is known, asking about the others.
    pub fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
        let mut wrong = Vec::new();
        let mut unmet = Vec::new();
        let mut words = self.answers.words();
        if words.len() > KEPT {
            // Those of this text stay, or a text of more words than are kept would be asked about for ever.
            let here: HashSet<&str> = (words_of(text).into_iter())
                .map(|word| &text[word])
                .collect();
            words.retain(|word, _| here.contains(&**word));
        }
        for word in words_of(text) {
            match words.get(&text[word.clone()]) {
                Some(Some(false)) => wrong.push(word),
                Some(_) => {}
                None => {
                    words.insert(text[word.clone()].into(), None);
                    unmet.push(word);
                }
            }
        }
        drop(words);
        if !unmet.is_empty() {
            (self.ask)(Ask {
                text: text.to_owned(),
                words: unmet,
            });
        }
        wrong
    }
}

/// The words of a text to check, as Chromium finds them, wherever they are: a path, a link and code are words too. One
/// is letters of one script with the digits among them, and what is joined to it by one mark (`don't`, `e.g`,
/// `main.rs`); `_`, `-` and the rest end it. Numbers aren't words.
fn words_of(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    // The word so far, the script its letters are of, and the mark after it, if one is.
    let mut open: Option<(Range<usize>, Option<Script>, bool)> = None;
    let mut close = |word: Option<(Range<usize>, Option<Script>, bool)>| {
        words.extend(
            word.filter(|(_, script, _)| script.is_some())
                .map(|(range, ..)| range),
        );
    };
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        let script = c.script();
        // An accent of its own belongs to the letter before it.
        let of_a_word = c.is_alphanumeric() || script == Script::Inherited && !joins(c);
        match &mut open {
            Some((range, of, joined)) if of_a_word => {
                let own = (c.is_alphabetic() && script != Script::Inherited).then_some(script);
                if own.is_none() || of.is_none() || *of == own {
                    *of = of.or(own);
                    (range.end, *joined) = (end, false);
                } else {
                    close(open.replace((at..end, own, false)));
                }
            }
            Some((_, _, joined)) if joins(c) && !*joined => *joined = true,
            None if c.is_alphanumeric() => {
                open = Some((at..end, c.is_alphabetic().then_some(script), false));
            }
            _ => close(open.take()),
        }
    }
    close(open);
    words
}

/// The marks that join a word's parts where one stands between them.
fn joins(c: char) -> bool {
    matches!(c, '.' | ':' | '\'' | '\u{2019}' | '\u{b7}')
}

/// Whether a word is right by what tells one part's: as a whole, or, joined of others, each of them. A number is.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn is_right(word: &str, right: impl Fn(&str) -> bool) -> bool {
    let word = word.replace('\u{2019}', "'");
    let number = |part: &str| part.chars().all(char::is_numeric);
    right(&word)
        || word.contains(joins) && word.split(joins).all(|part| number(part) || right(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(found: &Receiver<()>) {
        futures_lite::future::block_on(found.recv()).unwrap();
    }

    #[test]
    fn a_word_is_right_until_the_checker_says_it_isnt() {
        let (go, may) = std::sync::mpsc::channel::<()>();
        let (spelling, found) = Spelling::on_a_thread(move || {
            may.recv().ok()?;
            Some(|word: &str| word != "wrod")
        });
        let text = "A wrod, and “wrod” again";
        assert_eq!(spelling.misspelled(text), Vec::<Range<usize>>::new());
        go.send(()).unwrap();
        told(&found);
        let wrong = spelling.misspelled(text);
        let words: Vec<_> = wrong.into_iter().map(|word| &text[word]).collect();
        assert_eq!(words, ["wrod", "wrod"]);
        // Met before, it is known at once in another text.
        assert_eq!(spelling.misspelled("wrod"), vec![0..4]);
    }

    #[test]
    fn without_a_checker_every_word_is_right() {
        let (spelling, found) = Spelling::on_a_thread(|| None::<fn(&str) -> bool>);
        assert!(spelling.misspelled("wrod").is_empty());
        // Its thread has gone, and with it what would have told.
        drop(spelling);
        assert!(futures_lite::future::block_on(found.recv()).is_err());
    }

    /// Each as Electron was seen to mark it, a wrong word standing at each place.
    #[test]
    fn the_words_are_those_chromium_checks() {
        let words = |text: &str| -> Vec<String> {
            let found = words_of(text).into_iter();
            found.map(|word| text[word].to_owned()).collect()
        };
        for (text, are) in [
            (
                "don't “zzq” zzq’s 'zzq' zzq..zzq zzq.",
                "don't zzq zzq’s zzq zzq zzq zzq",
            ),
            (
                "snake_casse me@zzq.com zzq-zzq",
                "snake casse me zzq.com zzq zzq",
            ),
            (
                "src/main.rs https://zzq.com zzq:the zzq,zzq",
                "src main.rs https zzq.com zzq:the zzq zzq",
            ),
            (
                "zzq1 1zzq x86 1.zzq 1,000zzq 10:30 v1.2",
                "zzq1 1zzq x86 1.zzq 000zzq v1.2",
            ),
            (
                "zzqслово the日本 zzq·zzq zzq…zzq",
                "zzq слово the 日本 zzq·zzq zzq zzq",
            ),
            ("naïve nai\u{308}ve 😀zzq", "naïve nai\u{308}ve zzq"),
            ("", ""),
        ] {
            assert_eq!(words(text).join(" "), are, "{text}");
        }
    }

    #[test]
    fn a_joined_word_is_right_where_each_of_its_parts_is() {
        let right =
            |word: &str| is_right(word, |part| ["the", "don't", "e.g", "v"].contains(&part));
        for word in ["the", "don’t", "the.the", "e.g", "the:don", "v1.2"] {
            assert_eq!(right(word), !matches!(word, "the:don" | "v1.2"), "{word}");
        }
        assert!(right("v.1.2") && !right("the.zzq") && !right("zzq"));
    }

    #[test]
    fn a_text_of_more_words_than_are_kept_is_asked_about_once() {
        let (spelling, found) = Spelling::on_a_thread(|| Some(|word: &str| word != "wrod"));
        let letters = |mut at: usize| {
            let mut word = String::new();
            for _ in 0..4 {
                word.push(char::from(b'a' + (at % 26) as u8));
                at /= 26;
            }
            word
        };
        let mut text: String = (0..=KEPT).map(|at| letters(at) + " ").collect();
        text.push_str("wrod");
        assert!(spelling.misspelled(&text).is_empty());
        told(&found);
        assert_eq!(spelling.misspelled(&text).len(), 1);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(found.try_recv().is_err(), "nothing more was asked");
    }
}
