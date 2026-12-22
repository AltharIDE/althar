//! The project's own words in what was said (`vocabulary.ts`; ADR-017). The speech model writes `RefundLedger` as
//! "refund ledger" and `useEffect` as "use effect"; where the project's code has a name whose parts are those words, in
//! that order, it is written as the code writes it. A file's name follows from it: "refund ledger dot ts" becomes
//! `RefundLedger.ts` where the project has that file.
//!
//! Only names of two words or more count, and none with a small word in them ("is open", "get user", "to string"), so an
//! ordinary sentence stays one. Where two names are said alike, the one the project uses most wins.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Small words: a name with one in it is too often just a sentence.
const SMALL: &str = "a an the is are was were be been has have had do does did to of in on at by for from with and or \
    not no it its as if get set can should will would this that these those my your our all new old up down out off";

/// The words a name is said as: its parts, in lower case. `RefundLedger` → refund ledger; `MAX_RETRIES` → max retries;
/// `charges-api` → charges api.
pub fn parts_of(name: &str) -> Vec<String> {
    static HUMP: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
    static ACRONYM: LazyLock<Regex> = LazyLock::new(|| Regex::new("([A-Z]+)([A-Z][a-z])").unwrap());
    let name = HUMP.replace_all(name, "$1 $2");
    ACRONYM
        .replace_all(&name, "$1 $2")
        .split(|c: char| c.is_whitespace() || c == '_' || c == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vocabulary {
    /// Each name, by the words it is said as.
    names: HashMap<String, String>,
    /// Each file's name, by its own name in lower case.
    files: HashMap<String, String>,
    /// The most words a name is said in.
    longest: usize,
}

/// The project's names, most used first, as something to respell with.
pub fn vocabulary_of(words: &[String]) -> Vocabulary {
    let mut all = Vocabulary::default();
    for word in words {
        // What a file can end in, as said: "dot ts", or written ".ts".
        let file = word.rsplit_once('.').is_some_and(|(name, ending)| {
            !name.is_empty()
                && (1..=6).contains(&ending.len())
                && ending.bytes().all(|b| b.is_ascii_alphanumeric())
        });
        if file {
            all.files
                .entry(word.to_lowercase())
                .or_insert_with(|| word.clone());
            continue;
        }
        let parts = parts_of(word);
        let small = |part: &String| SMALL.split_whitespace().any(|small| small == part);
        if parts.len() < 2 || parts.iter().any(small) {
            continue;
        }
        let said = parts.join(" ");
        if !all.names.contains_key(&said) {
            all.names.insert(said, word.clone());
            all.longest = all.longest.max(parts.len());
        }
    }
    all
}

/// `text` with the project's names written as the project writes them.
pub fn respell(text: &str, vocabulary: &Vocabulary) -> String {
    // A word, with an apostrophe inside it as in "ledger's", and what comes between words.
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[A-Za-z0-9]+(?:'[A-Za-z]+)?").unwrap());
    static FILE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"([A-Za-z0-9_-]+)(?:\s+dot\s+|\.)([A-Za-z0-9]{1,6})(?-u:\b)").unwrap()
    });
    if vocabulary.longest == 0 && vocabulary.files.is_empty() {
        return text.to_owned();
    }
    let words: Vec<_> = WORD.find_iter(text).collect();
    let mut out = String::new();
    let (mut from, mut i) = (0, 0);
    while i < words.len() {
        let longest = vocabulary.longest.min(words.len() - i);
        let named = (2..=longest).rev().find_map(|n| {
            let span = &words[i..i + n];
            // Only words said together: a comma or a full stop between them parts them.
            let together = span.windows(2).all(|two| {
                let between = &text[two[0].end()..two[1].start()];
                !between.is_empty() && between.chars().all(char::is_whitespace)
            });
            if !together {
                return None;
            }
            let last = span[n - 1].as_str();
            let own = if last.to_ascii_lowercase().ends_with("'s") {
                last.len() - 2
            } else {
                last.len()
            };
            let said: Vec<String> = span[..n - 1]
                .iter()
                .map(|word| word.as_str())
                .chain([&last[..own]])
                .map(str::to_lowercase)
                .collect();
            let name = vocabulary.names.get(&said.join(" "))?;
            Some((n, name, &last[own..]))
        });
        let Some((n, name, tail)) = named else {
            i += 1;
            continue;
        };
        out.push_str(&text[from..words[i].start()]);
        out.push_str(name);
        out.push_str(tail);
        from = words[i + n - 1].end();
        i += n;
    }
    out.push_str(&text[from..]);
    // A file the project has, said with its ending: "RefundLedger dot ts", or written "RefundLedger.TS".
    FILE.replace_all(&out, |said: &Captures| {
        let name = format!("{}.{}", &said[1], &said[2]).to_lowercase();
        vocabulary
            .files
            .get(&name)
            .cloned()
            .unwrap_or_else(|| said[0].to_owned())
    })
    .into_owned()
}
