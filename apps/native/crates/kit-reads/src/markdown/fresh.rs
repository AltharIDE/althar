//! The newest words of a text still being written come in dim and brighten (`thread/Markdown/fresh.tsx`), so the text
//! flows on rather than popping in a word at a time.
//!
//! Each stretch of text that shows for the first time is kept with when it did, by where it stands in the source, for
//! as long as it takes to brighten; once it has, its words are drawn as plain text again. With reduced motion, words
//! show as they arrive.

use std::{ops::Range, time::Instant};

use althar_kit::motion::mix;
use althar_tokens as tokens;

/// A text first drawn as it streams, no longer than this many characters, is its first words: they fade in too.
const FIRST_WORDS: usize = 80;
/// What shows within this many ms of a stretch joins it, as one span.
const TOGETHER: u128 = 50;
/// How bright a word comes in (`@keyframes fresh`).
const DIM: f32 = 0.1;

/// A stretch that showed at once, in bytes of the source, and when.
#[derive(Clone, Debug, PartialEq)]
struct Reveal {
    words: Range<usize>,
    at: Instant,
}

/// What still fades of a text: each stretch, in bytes of its source, and how bright it is now.
pub type Fading = Vec<(Range<usize>, f32)>;

/// What of a text came in lately. One per text.
#[derive(Default)]
pub struct Freshness {
    /// What showed lately, oldest first, each from where the last ended.
    reveals: Vec<Reveal>,
    shown: Option<usize>,
    streamed: bool,
}

impl Freshness {
    /// It shows `text` of its source at `now`, still being written or not.
    pub fn see(&mut self, text: &str, now: Instant, streaming: bool) {
        self.reveals
            .retain(|one| now.saturating_duration_since(one.at) < tokens::STREAM_IN);
        let length = text.len();
        // What grows while it streams fades in, and what shows at once as it stops; what was there when it first drew
        // shows as it is, but for the first words of a text drawn as they start.
        let from = match self.shown {
            Some(shown) => shown,
            None if streaming && text.chars().take(FIRST_WORDS + 1).count() <= FIRST_WORDS => 0,
            None => length,
        };
        if length < from {
            self.reveals.retain(|one| one.words.end <= length);
        } else if (streaming || self.streamed) && length > from {
            match self.reveals.last_mut() {
                Some(last)
                    if last.words.end == from
                        && now.saturating_duration_since(last.at).as_millis() < TOGETHER =>
                {
                    last.words.end = length;
                }
                _ => self.reveals.push(Reveal {
                    words: from..length,
                    at: now,
                }),
            }
        }
        self.shown = Some(length);
        self.streamed = streaming;
    }

    /// What still fades, and how bright each stretch is at `now`.
    pub fn fading(&self, now: Instant) -> Fading {
        self.reveals
            .iter()
            .map(|one| {
                let share = now.saturating_duration_since(one.at).as_secs_f32()
                    / tokens::STREAM_IN.as_secs_f32();
                (
                    one.words.clone(),
                    mix(DIM, 1., tokens::EASE.sample(share.min(1.))),
                )
            })
            .collect()
    }
}

/// How much of `shown` is the source as it is: what streaming closed for now, after it, is markup.
pub fn same_until<'a>(shown: &'a str, source: &str) -> &'a str {
    let same = (shown.char_indices().zip(source.chars()))
        .find(|((_, one), two)| one != two)
        .map_or(shown.len().min(source.len()), |((at, _), _)| at);
    &shown[..same]
}

/// `text`, standing at `at` in the source, cut where what fades of it starts and ends: each piece, and how bright it
/// is where it fades.
pub fn pieces<'a>(text: &'a str, at: usize, fading: &Fading) -> Vec<(&'a str, Option<f32>)> {
    let mut pieces = Vec::new();
    let mut cut = 0;
    // A word escaped in the source is shorter than what it was read from: a cut falls on a whole character.
    let whole = |mut to: usize| {
        to = to.min(text.len());
        while !text.is_char_boundary(to) {
            to -= 1;
        }
        to
    };
    for (words, bright) in fading {
        let (from, to) = (
            whole(words.start.saturating_sub(at)).max(cut),
            whole(words.end.saturating_sub(at)),
        );
        if to <= from {
            continue;
        }
        if from > cut {
            pieces.push((&text[cut..from], None));
        }
        pieces.push((&text[from..to], Some(*bright)));
        cut = to;
    }
    if cut < text.len() {
        pieces.push((&text[cut..], None));
    }
    pieces
}

/// The web's tests (`tests/thread/Markdown/MarkdownStreaming.test.tsx`, "the newest words of a text being written").
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn stretches(fresh: &Freshness) -> Vec<(usize, usize)> {
        (fresh.reveals.iter())
            .map(|one| (one.words.start, one.words.end))
            .collect()
    }

    #[test]
    fn keeps_what_showed_lately_each_stretch_from_where_the_last_ended_for_as_long_as_it_fades() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let text = "x".repeat(60);
        let fade = tokens::STREAM_IN.as_millis() as u64;
        let mut fresh = Freshness::default();
        // Its first words, drawn as they start, fade in too.
        fresh.see(&text[..9], at(0), true);
        fresh.see(&text[..20], at(100), true);
        assert_eq!(stretches(&fresh), [(0, 9), (9, 20)]);
        fresh.see(&text[..20], at(fade + 50), true);
        assert_eq!(stretches(&fresh), [(9, 20)]);
        fresh.see(&text[..20], at(fade + 200), true);
        assert!(stretches(&fresh).is_empty());
        // What it shows at once as it stops fades in too; what grows after doesn't.
        fresh.see(&text[..40], at(2000), false);
        assert_eq!(stretches(&fresh), [(20, 40)]);
        fresh.see(&text[..60], at(2100), false);
        assert_eq!(stretches(&fresh), [(20, 40)]);
    }

    #[test]
    fn shows_as_it_is_what_was_there_when_it_first_drew() {
        let now = Instant::now();
        let text = "x".repeat(410);
        // A text opened mid-stream.
        let mut opened = Freshness::default();
        opened.see(&text[..400], now, true);
        assert!(stretches(&opened).is_empty());
        opened.see(&text, now + Duration::from_millis(10), true);
        assert_eq!(stretches(&opened), [(400, 410)]);
        // One not being written.
        let mut still = Freshness::default();
        still.see(&text[..10], now, false);
        still.see(&text[..20], now, false);
        assert!(stretches(&still).is_empty());
    }

    #[test]
    fn a_word_comes_in_dim_and_brightens() {
        let now = Instant::now();
        let mut fresh = Freshness::default();
        fresh.see("It starts", now, true);
        assert_eq!(fresh.fading(now), [(0..9, DIM)]);
        let later = fresh.fading(now + tokens::STREAM_IN / 2)[0].1;
        assert!(later > 0.5 && later < 1., "{later}");
    }

    #[test]
    fn words_are_cut_where_what_fades_of_them_starts() {
        let fading = vec![(4..9, 0.1), (9..30, 0.5)];
        // 4 is inside "á", which goes with what comes after it.
        assert_eq!(
            pieces("está bien, sí", 0, &fading),
            [("est", None), ("á bie", Some(0.1)), ("n, sí", Some(0.5))]
        );
        assert_eq!(pieces("before", 40, &fading), [("before", None)]);
        assert_eq!(same_until("A **bold**", "A **bold wo"), "A **bold");
    }
}
