//! Finding an artifact as you type (`screens/Artifacts/fuzzy.ts`). What was typed, as it is, anywhere in its title, its
//! name or who made it, always counts ("rdinator" finds the Coordinator's). Past that, fuzzily: the letters typed, in
//! order, in its title, those that start a word or run on from the one before counting most ("lpop" finds Load popover),
//! where they're close enough to count. Each word typed must be found. What was typed and what it is found in are folded
//! alike, a character at a time, and the places found are mapped back to the title's own characters.

use std::collections::BTreeSet;

/// How well it matched, higher being better, and where in the title the letters typed are, as places of its characters.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub score: f64,
    pub hits: Vec<usize>,
}

/// A character folded for matching: lowered on its own, into the one or more it lowers to, a final sigma as any sigma.
fn fold(letter: char) -> impl Iterator<Item = char> {
    letter
        .to_lowercase()
        .map(|one| if one == 'ς' { 'σ' } else { one })
}

/// The words of what was typed, each folded.
fn tokens_of(words: &str) -> Vec<Vec<char>> {
    words
        .split_whitespace()
        .map(|token| token.chars().flat_map(fold).collect())
        .collect()
}

/// A text folded as what was typed is, with the character of the text each folded one came from.
struct Folded {
    letters: Vec<char>,
    from: Vec<usize>,
}

impl Folded {
    fn of(text: &str) -> Folded {
        let (mut letters, mut from) = (Vec::new(), Vec::new());
        for (at, letter) in text.chars().enumerate() {
            for one in fold(letter) {
                letters.push(one);
                from.push(at);
            }
        }
        Folded { letters, from }
    }

    /// Places in the folded text as the text's own characters.
    fn places(&self, hits: &[usize]) -> impl Iterator<Item = usize> {
        hits.iter()
            .map(|hit| self.from.get(*hit).copied().unwrap_or(*hit))
    }
}

fn starts_word(letters: &[char], at: usize) -> bool {
    at == 0
        || (letters.get(at - 1))
            .is_some_and(|before| before.is_whitespace() || "-:/’'(".contains(*before))
}

fn index_of(letters: &[char], letter: char, from: usize) -> Option<usize> {
    (from..letters.len()).find(|at| letters[*at] == letter)
}

/// How well letters at these places match: word starts and runs count most, gaps count against.
fn score_of(letters: &[char], hits: &[usize]) -> f64 {
    let mut score = if hits.first() == Some(&0) { 4. } else { 0. };
    for (i, hit) in hits.iter().enumerate() {
        score += if starts_word(letters, *hit) { 10. } else { 1. };
        let Some(before) = i.checked_sub(1).map(|before| hits[before]) else {
            continue;
        };
        if *hit == before + 1 {
            score += 6.;
        }
        score -= (*hit as f64 - before as f64 - 1.).min(6.) * 0.5;
    }
    score
}

/// The better of the two, the first where they are as good.
fn better(best: Option<Found>, next: Found) -> Option<Found> {
    match best {
        Some(best) if best.score >= next.score => Some(best),
        _ => Some(next),
    }
}

/// The best place for the token as it is, a run of its letters together: a word's start before the middle of one.
fn literal_in(token: &[char], letters: &[char]) -> Option<Found> {
    if token.is_empty() {
        return None;
    }
    (letters.windows(token.len()).enumerate())
        .filter(|(_, run)| *run == token)
        .fold(None, |best, (from, _)| {
            let hits: Vec<usize> = (from..from + token.len()).collect();
            let score = score_of(letters, &hits);
            better(best, Found { score, hits })
        })
}

/// The best place for the token's letters in order, trying each place its first letter is.
fn place_in(token: &[char], letters: &[char], reach: bool) -> Option<Found> {
    let (first, rest) = token.split_first()?;
    let mut best = None;
    for from in (0..letters.len()).filter(|at| letters[*at] == *first) {
        let mut hits = vec![from];
        let mut at = from;
        for letter in rest {
            let Some(next) = index_of(letters, *letter, at + 1) else {
                break;
            };
            // A letter that starts a word soon after is worth reaching for, past one that doesn't.
            let mut pick = next;
            if reach && next != at + 1 {
                let soon = (next..(next + 12).min(letters.len()))
                    .find(|k| letters[*k] == *letter && starts_word(letters, *k));
                pick = soon.unwrap_or(next);
            }
            hits.push(pick);
            at = pick;
        }
        if hits.len() == token.len() {
            let score = score_of(letters, &hits);
            best = better(best, Found { score, hits });
        }
    }
    best
}

/// A token's place in a title: as it is, wherever it is; else its letters in order, reaching for word starts or not, where
/// they're close enough to count (letters strewn far apart aren't a match).
fn in_title_of(token: &[char], letters: &[char]) -> Option<Found> {
    let literal = literal_in(token, letters);
    let reaching = place_in(token, letters, true);
    let plain = place_in(token, letters, false);
    let fuzzily = match (reaching, plain) {
        (Some(reaching), Some(plain)) if plain.score > reaching.score => Some(plain),
        (Some(reaching), _) => Some(reaching),
        (None, plain) => plain,
    };
    let close = fuzzily.filter(|found| found.score >= token.len() as f64 * 2.5);
    match (literal, close) {
        (Some(literal), Some(close)) if close.score > literal.score => Some(close),
        (Some(literal), _) => Some(literal),
        (None, close) => close,
    }
}

/// How a row matches what was typed, or none where it doesn't. Nothing typed matches everything, at no score.
pub fn fuzzy(words: &str, title: &str, name: &str, by: &str) -> Option<Found> {
    let title = Folded::of(title);
    let elsewhere = Folded::of(&format!("{name} {by}")).letters;
    let mut score = 0.;
    let mut hits = BTreeSet::new();
    for token in tokens_of(words) {
        if let Some(found) = in_title_of(&token, &title.letters) {
            score += found.score;
            hits.extend(title.places(&found.hits));
            continue;
        }
        // In its name or who made it, as it is: a word's start counts more than the middle of one.
        let found = literal_in(&token, &elsewhere)?;
        let start = found.hits.first().copied().unwrap_or(0);
        score += if starts_word(&elsewhere, start) {
            3.
        } else {
            2.
        };
    }
    Some(Found {
        score,
        hits: hits.into_iter().collect(),
    })
}

/// Where in a title the letters typed are, to mark them, as places of its characters.
pub fn hits_in(words: &str, title: &str) -> BTreeSet<usize> {
    let folded = Folded::of(title);
    tokens_of(words)
        .iter()
        .filter_map(|token| in_title_of(token, &folded.letters))
        .flat_map(|found| folded.places(&found.hits).collect::<Vec<_>>())
        .collect()
}

/// `fuzzy.test.ts`.
#[cfg(test)]
mod tests {
    use super::{Found, fuzzy, hits_in};

    fn hits(words: &str, title: &str) -> Vec<usize> {
        hits_in(words, title).into_iter().collect()
    }

    fn titled(words: &str, title: &str) -> Option<Found> {
        fuzzy(words, title, "", "")
    }

    #[test]
    fn finds_the_letters_typed_in_order_at_word_starts() {
        assert_eq!(hits("lpop", "Load popover"), [0, 5, 6, 7]);
        assert_eq!(titled("lpop", "Usage lobby"), None);
    }

    #[test]
    fn reaches_past_a_word_start_where_that_would_leave_a_letter_unfound() {
        assert!(titled("rft", "How the runtime fits together").is_some());
    }

    #[test]
    fn ranks_word_starts_and_runs_over_letters_strewn_about() {
        let score = |title| titled("lo", title).map_or(0., |found| found.score);
        assert!(score("Load popover") > score("Small photo"));
    }

    #[test]
    fn leaves_out_letters_strewn_too_far_apart_to_mean_it() {
        assert_eq!(titled("rft", "Empty states, before and after"), None);
    }

    #[test]
    fn finds_by_a_word_of_who_made_it_or_of_its_name() {
        assert!(fuzzy("plan", "Usage lobby", "", "Lead of Plan usage").is_some());
        assert!(fuzzy("lobby", "Something else", "usage-lobby", "").is_some());
        assert_eq!(fuzzy("plan", "Usage lobby", "", "Coordinator"), None);
    }

    #[test]
    fn needs_every_word_typed_found_and_nothing_typed_matches_everything() {
        assert!(titled("load pop", "Load popover").is_some());
        assert_eq!(titled("load zebra", "Load popover"), None);
        let nothing = Found {
            score: 0.,
            hits: Vec::new(),
        };
        assert_eq!(titled("  ", "Load popover"), Some(nothing));
    }

    #[test]
    fn always_finds_what_was_typed_as_it_is_inside_a_word_too() {
        assert_eq!(hits("p", "Mockup"), [5]);
        assert!(titled("p", "Mockup").is_some());
        assert!(fuzzy("rdinator", "Sign-in page", "", "Lead of the Coordinator").is_some());
        assert!(fuzzy("sandb", "Sign-in page", "lab-sandbox", "").is_some());
    }

    #[test]
    fn counts_places_in_characters_so_a_title_with_an_emoji_is_marked_where_it_matched() {
        assert!(titled("a🚀", "A🚀 launch").is_some());
        assert_eq!(hits("launch", "🚀 launch"), [2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn folds_what_was_typed_and_the_title_alike() {
        assert!(titled("ΟΣ", "ΟΣ").is_some());
        assert!(titled("ος", "ΟΣ").is_some());
        assert!(titled("İstanbul", "İstanbul notes").is_some());
        assert_eq!(hits("İs", "İstanbul notes"), [0, 1]);
    }
}
