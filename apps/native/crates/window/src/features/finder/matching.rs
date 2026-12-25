//! How a word typed matches a piece of text (`features/finder/match.ts`; `match` is a keyword here), forgiving as the best
//! searches are: the start of a word first ("lig" in "lightbox"), then the first letters of words in order ("scf" in
//! "small changes fast"), then letters in order with gaps ("ligbx"), then anywhere inside a word. Each says how well it
//! matched and which letters did, so a row can draw them darker.
//!
//! Positions are JavaScript's: UTF-16 units, the same as the renderer's, so a range found here is one the renderer's
//! would have found, and [`parts_of`] cuts a text by them. For text in the Basic Multilingual Plane a unit is a
//! character; an astral character (an emoji, say) takes two, and is never a letter of a word here, as a lone half of
//! it isn't to the renderer's `\p{L}` either.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use icu_normalizer::DecomposingNormalizerBorrowed;
use regex::Regex;

/// Where in the text the letters that matched are, as [from, to) pairs.
pub type Ranges = Vec<(usize, usize)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub score: f64,
    pub ranges: Ranges,
}

/// Lower case, accents and curly quotes plain, one character in for one out, so positions hold in the original.
pub fn fold(text: &str) -> String {
    let one = prepare(text);
    String::from_utf16_lossy(&one.text)
}

/// A string's length as JavaScript counts it.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `char.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '')`, of one code point, where that is one unit,
/// with the curly quotes plain; else just the code point in lower case.
fn keep_char(char: char) -> String {
    let lower: String = char.to_lowercase().collect();
    let plain: String = DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&lower)
        .chars()
        .filter(|one| !('\u{300}'..='\u{36f}').contains(one))
        .collect();
    if length(&plain) == 1 {
        plain
            .chars()
            .map(|one| match one {
                '’' | '‘' => '\'',
                '“' | '”' => '"',
                other => other,
            })
            .collect()
    } else {
        lower
    }
}

fn keep(text: &str) -> String {
    text.chars().map(keep_char).collect()
}

static LETTER_OR_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\p{L}\p{N}]$").expect("a pattern of two classes"));

/// A letter or a digit (`/[\p{L}\p{N}]/u`).
fn is_letter_or_number(char: char) -> bool {
    if char.is_ascii() {
        return char.is_ascii_alphanumeric();
    }
    LETTER_OR_NUMBER.is_match(char.encode_utf8(&mut [0; 4]))
}

/// Whether a unit is a letter or a digit; none (past the end) isn't, and half of an astral character isn't.
fn wordy(unit: Option<u16>) -> bool {
    unit.and_then(|one| char::from_u32(u32::from(one)))
        .is_some_and(is_letter_or_number)
}

/// Where each word starts: after anything that isn't a letter or digit, or at a capital inside one (camelCase, a path).
fn starts_of(text: &[u16], raw: &[u16]) -> Vec<usize> {
    let mut starts = Vec::new();
    for at in 0..text.len() {
        if !wordy(text.get(at).copied()) {
            continue;
        }
        let before = at.checked_sub(1).and_then(|one| raw.get(one)).copied();
        let upper = raw.get(at).is_some_and(|unit| Some(unit) != text.get(at))
            && before.is_some()
            && wordy(before)
            && before == at.checked_sub(1).and_then(|one| text.get(one)).copied();
        let previous = at.checked_sub(1).and_then(|one| text.get(one)).copied();
        if at == 0 || !wordy(previous) || upper {
            starts.push(at);
        }
    }
    starts
}

/// Ranges sorted, and those that touch joined (the sort is stable, as JavaScript's).
pub fn merge(mut ranges: Ranges) -> Ranges {
    ranges.sort_by_key(|range| range.0);
    let mut out: Ranges = Vec::new();
    for one in ranges {
        match out.last_mut() {
            Some(last) if one.0 <= last.1 => last.1 = last.1.max(one.1),
            _ => out.push(one),
        }
    }
    out
}

/// A text folded and its words' starts.
struct Prepared {
    text: Vec<u16>,
    starts: Vec<usize>,
}

thread_local! {
    /// Each text folded and its words' starts, worked out once: a search reads the same texts on every key.
    static PREPARED: RefCell<PreparedTexts> = RefCell::default();
}

/// The texts read since what is searched last changed, and those read before that and not since.
#[derive(Default)]
struct PreparedTexts {
    read: HashMap<String, Rc<Prepared>>,
    before: HashMap<String, Rc<Prepared>>,
}

/// What is searched changed: the texts not read again by the next time it does are forgotten, or every text there ever was
/// would stay. Most are in it still: one message found among ten thousand entries has none of the others prepared again,
/// a tenth of a second's work.
pub fn searched_changed() {
    PREPARED.with(|held| {
        let mut held = held.borrow_mut();
        held.before = std::mem::take(&mut held.read);
    });
}

fn prepare(raw: &str) -> Rc<Prepared> {
    let known = PREPARED.with(|held| {
        let mut held = held.borrow_mut();
        if let Some((raw, one)) = held.before.remove_entry(raw) {
            held.read.insert(raw, one);
        }
        held.read.get(raw).cloned()
    });
    if let Some(one) = known {
        return one;
    }
    let text: Vec<u16> = keep(raw).encode_utf16().collect();
    let raw_units: Vec<u16> = raw.encode_utf16().collect();
    let starts = starts_of(&text, &raw_units);
    let one = Rc::new(Prepared { text, starts });
    PREPARED.with(|held| {
        held.borrow_mut()
            .read
            .insert(raw.to_owned(), Rc::clone(&one))
    });
    one
}

/// `text.startsWith(word, at)`.
fn starts_with(text: &[u16], word: &[u16], at: usize) -> bool {
    text.get(at..).is_some_and(|rest| rest.starts_with(word))
}

/// `text.indexOf(word, from)`.
fn index_of(text: &[u16], word: &[u16], from: usize) -> Option<usize> {
    if word.is_empty() {
        return (from <= text.len()).then_some(from);
    }
    let rest = text.get(from..)?;
    rest.windows(word.len())
        .position(|window| window == word)
        .map(|found| found + from)
}

/// `text.lastIndexOf(unit, from)`: the last one at or before `from`.
fn last_index_of(text: &[u16], unit: u16, from: usize) -> Option<usize> {
    let end = from.min(text.len().checked_sub(1)?);
    text[..=end].iter().rposition(|one| *one == unit)
}

/// `text.slice(from, to)`, in units.
fn slice(text: &[u16], from: usize, to: usize) -> String {
    let to = to.min(text.len());
    if from >= to {
        return String::new();
    }
    String::from_utf16_lossy(&text[from..to])
}

/// `word.replace(/(es|s|ed|ing)$/, '')`: a plural or a tense off the end.
fn stem_of(word: &str) -> &str {
    for suffix in ["ing", "es", "ed", "s"] {
        if let Some(stem) = word.strip_suffix(suffix) {
            return stem;
        }
    }
    word
}

/// How one word typed matches `raw`, or none where it doesn't.
pub fn match_word(raw: &str, word: &str, fuzzy: bool) -> Option<Hit> {
    if word.is_empty() {
        return None;
    }
    let one = prepare(raw);
    let (text, starts) = (&one.text, &one.starts);
    let units: Vec<u16> = word.encode_utf16().collect();
    let size = units.len();
    // The start of a word: the strongest, more so at the very start and where it is the whole word.
    for &at in starts {
        if !starts_with(text, &units, at) {
            continue;
        }
        let whole = !wordy(text.get(at + size).copied());
        return Some(Hit {
            score: 10.0
                + if at == 0 { 3.0 } else { 0.0 }
                + if whole { 2.0 } else { 0.0 }
                + size.min(6) as f64 / 3.0,
            ranges: vec![(at, at + size)],
        });
    }
    // A plural or a tense typed finds the word it comes from: "refunds" finds "refund", "merged" "merge".
    let stem = stem_of(word);
    let stem_units: Vec<u16> = stem.encode_utf16().collect();
    if stem != word && stem_units.len() >= 3 {
        for &at in starts {
            if starts_with(text, &stem_units, at) {
                return Some(Hit {
                    score: 9.5,
                    ranges: vec![(at, at + stem_units.len())],
                });
            }
        }
    }
    // Punctuation typed, as in a path or a key (src/fin, dev-5): anywhere it starts.
    if word.chars().any(|char| !is_letter_or_number(char))
        && let Some(at) = index_of(text, &units, 0)
    {
        return Some(Hit {
            score: 9.0,
            ranges: vec![(at, at + size)],
        });
    }
    if !fuzzy || size < 2 {
        return None;
    }
    // The first letters of words, in order: "scf" for small changes fast, "lll" for let leads listen.
    if (2..=6).contains(&size) {
        let mut ranges: Ranges = Vec::new();
        let mut from = 0;
        for char in word.chars() {
            // A character is compared with one unit of the text: an astral one is never found.
            let unit = (char.len_utf16() == 1).then_some(char as u16);
            let found = starts.iter().find(|&&start| {
                start >= from && unit.is_some() && text.get(start).copied() == unit
            });
            let Some(&at) = found else { break };
            ranges.push((at, at + 1));
            from = at + 1;
        }
        if ranges.len() == size {
            return Some(Hit {
                score: 8.0 + size as f64 / 2.0,
                ranges,
            });
        }
    }
    // Inside a word.
    let inside = index_of(text, &units, 0);
    if let Some(at) = inside
        && size >= 3
    {
        return Some(Hit {
            score: 5.0,
            ranges: vec![(at, at + size)],
        });
    }
    // Letters in order, with gaps, starting at a word: the fewer and shorter the gaps, the better.
    if size >= 3 {
        for &start in starts {
            if text.get(start) != units.first() {
                continue;
            }
            let mut ranges: Ranges = vec![(start, start + 1)];
            let mut at = start + 1;
            let mut gaps = 0;
            let mut ok = true;
            let rest = String::from_utf16_lossy(&units[1..]);
            for char in rest.chars() {
                let needle: Vec<u16> = char.to_string().encode_utf16().collect();
                let next = index_of(text, &needle, at);
                // Within the same few words: a match spread over a whole message is noise.
                let Some(next) = next.filter(|next| next - at <= 12) else {
                    ok = false;
                    break;
                };
                if next > at {
                    gaps += 1;
                }
                ranges.push((next, next + 1));
                at = next + 1;
            }
            // Close together: letters strewn over a whole line are noise.
            if ok && at - start <= size * 4 {
                return Some(Hit {
                    score: (6.0 - f64::from(gaps)).max(1.0),
                    ranges: merge(ranges),
                });
            }
        }
    }
    None
}

/// What JavaScript's `\s` is: white space, the byte order mark, and the line and paragraph separators.
pub fn is_space(char: char) -> bool {
    matches!(
        char,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// The words typed, folded; quotes and the scope's own prefix are the caller's.
pub fn words_of(query: &str) -> Vec<String> {
    fold(query)
        .split(is_space)
        // `word.replace(/^["']+|["'?.,!]+$/g, '')`
        .map(|word| {
            word.trim_start_matches(['"', '\''])
                .trim_end_matches(['"', '\'', '?', '.', ',', '!'])
        })
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A stretch of text, the parts that matched marked, as a row draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    pub hit: bool,
}

fn part(text: String, hit: bool) -> Part {
    Part { text, hit }
}

/// Text cut into parts at the ranges that matched.
pub fn parts_of(text: &str, ranges: &[(usize, usize)]) -> Vec<Part> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut parts = Vec::new();
    let mut at = 0;
    for &(from, to) in ranges {
        if from > at {
            parts.push(part(slice(&units, at, from), false));
        }
        parts.push(part(slice(&units, from, to), true));
        at = to;
    }
    if at < units.len() {
        parts.push(part(slice(&units, at, units.len()), false));
    }
    parts
}

/// Every place a word typed starts a word in the text, its stem too: "rebasing" marks "rebase" and "rebasing".
fn every_hit(raw: &str, word: &str) -> Vec<(usize, usize)> {
    let one = prepare(raw);
    let (text, starts) = (&one.text, &one.starts);
    let stem = stem_of(word);
    let want = if stem != word && length(stem) >= 3 {
        stem
    } else {
        word
    };
    let want_units: Vec<u16> = want.encode_utf16().collect();
    let word_units: Vec<u16> = word.encode_utf16().collect();
    let mut out = Vec::new();
    for &at in starts {
        if !starts_with(text, &want_units, at) {
            continue;
        }
        // The whole word, as far as it goes.
        let mut end = at + want_units.len();
        while end < text.len() && wordy(text.get(end).copied()) {
            end += 1;
        }
        out.push((
            at,
            if starts_with(text, &word_units, at) {
                at + word_units.len()
            } else {
                end
            },
        ));
    }
    out
}

/// What `around` is where a passage is asked for no other.
pub const AROUND: usize = 70;

/// A passage of a longer text around where the words matched: `around` characters either side, cut at words, with
/// ellipses where it was cut, and every word typed marked in it.
pub fn passage_of<S: AsRef<str>>(text: &str, words: &[S], around: usize) -> Option<Vec<Part>> {
    let hits: Vec<(usize, usize)> = words
        .iter()
        .flat_map(|word| every_hit(text, word.as_ref()))
        .collect();
    let first = hits.iter().map(|&(from, _)| from).min()?;
    let units: Vec<u16> = text.encode_utf16().collect();
    let space = u16::from(b' ');
    let mut from = first.saturating_sub(around);
    if from > 0 {
        // `indexOf` is -1 where there is no space, and 0 once one is added.
        from = index_of(&units, &[space], from).map_or(0, |found| found + 1);
    }
    let mut to = units.len().min(first + around * 2);
    if to < units.len()
        && let Some(found) = last_index_of(&units, space, to)
        && found > first
    {
        to = found;
    }
    let inside = merge(
        hits.iter()
            .filter(|&&(a, b)| a >= from && b <= to)
            .map(|&(a, b)| (a - from, b - from))
            .collect(),
    );
    let parts = parts_of(&slice(&units, from, to), &inside);
    let ellipsis = || part("…".to_owned(), false);
    let mut out = Vec::new();
    if from > 0 {
        out.push(ellipsis());
    }
    out.extend(parts);
    if to < units.len() {
        out.push(ellipsis());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_still_searched_is_prepared_once() {
        let first = prepare("Tidy the settings");
        let gone = prepare("A task that goes");
        searched_changed();
        assert!(Rc::ptr_eq(&first, &prepare("Tidy the settings")));
        searched_changed();
        assert!(Rc::ptr_eq(&first, &prepare("Tidy the settings")));
        // Not read since the change before, it was forgotten.
        assert!(!Rc::ptr_eq(&gone, &prepare("A task that goes")));
    }

    #[test]
    fn folds_case_accents_and_curly_quotes_one_unit_for_one() {
        assert_eq!(fold("Café “Ünï” it’s İ"), "cafe \"uni\" it's i");
        assert_eq!(length(&fold("Café 😀")), length("Café 😀"));
    }

    #[test]
    fn starts_words_after_punctuation_and_at_capitals() {
        let one = prepare("lightboxFilter src/fin");
        assert_eq!(one.starts, [0, 8, 15, 19]);
    }

    #[test]
    fn scores_the_start_of_a_word_over_letters_in_order() {
        let start = match_word("Small changes fast", "sma", true).expect("a start");
        assert_eq!(start.ranges, [(0, 3)]);
        let first_letters = match_word("Small changes fast", "scf", true).expect("initials");
        assert_eq!(first_letters.ranges, [(0, 1), (6, 7), (14, 15)]);
        assert!(start.score > first_letters.score);
        assert_eq!(match_word("Small changes fast", "scf", false), None);
    }

    #[test]
    fn cuts_text_into_parts_by_utf16_ranges() {
        let parts = parts_of("a😀bc", &[(3, 4)]);
        assert_eq!(
            parts,
            [
                part("a😀".to_owned(), false),
                part("b".to_owned(), true),
                part("c".to_owned(), false)
            ]
        );
    }
}
