//! Writing down as someone speaks (`live.ts`; ADR-017). The speech model doesn't stream, so what has been said since the
//! last pause is written down again about once a second while they talk; at a pause, that stretch is written down once
//! more and settles, so each pass stays short however long they go on.
//!
//! What shows holds still. A word stays once two passes in a row agree on it, and later passes add to it rather than
//! rewrite it; only the words after those may change, and the full stop the model puts at the end of every pass isn't
//! shown until the stretch settles. A stretch the last pass heard to its end settles as that pass wrote it, without
//! writing it again.
//!
//! When they stop, all of it is written down in one go, which reads better than the stretches joined, unless it is long.
//! Nothing they saw is lost: if that pass comes back much shorter than what showed, the settled stretches stand and only
//! the rest is written.
//!
//! One pass at a time: a pass that is due while another runs waits for the next moment, so a slow machine shows words
//! less often, not later and later.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use althar_client::dictation::{Frame, RATE};
use futures_lite::future::BoxedLocal;

use crate::model::Scope;

const SECOND: usize = RATE as usize;
/// Less than this long and quiet (0.6 s), and it isn't a pause.
const PAUSE: usize = SECOND * 6 / 10;
/// Less than this long, and a stretch isn't worth settling on its own.
const STRETCH: usize = SECOND;
/// A stretch that has gone on this long without a pause settles anyway.
const LONG_STRETCH: usize = 25 * SECOND;
/// How often what is unsettled is written down again.
const EVERY: usize = SECOND;
/// Up to this long, the whole is written down again when they stop.
const WHOLE: usize = 90 * SECOND;
/// Kept after the last sound in a stretch, so its last word isn't cut.
const TAIL: usize = SECOND / 4;
/// How many seconds of the room are listened to for its quietest moment.
const ROOM: usize = 5;
/// Speech is louder than the room by this much; but any sound as loud as `LOUD` is speech, however loud the room has
/// been.
const ABOVE_ROOM: f32 = 3.;
const LOUD: f32 = 0.03;
const QUIET: f32 = 0.006;
/// The final pass may be this much shorter than what showed before it counts as having lost words.
const KEPT: f64 = 0.8;

/// What writes down samples at [`RATE`].
pub type Transcribe = Rc<dyn Fn(Vec<f32>) -> BoxedLocal<Result<String, String>>>;

/// Two stretches of text, as one: a stretch that didn't end a sentence goes on in lower case.
pub fn joined(first: &str, second: &str) -> String {
    if first.is_empty() {
        return second.to_owned();
    }
    if second.is_empty() {
        return first.to_owned();
    }
    let ended = first
        .trim_end_matches(['"', '”', '’', ')'])
        .ends_with(['.', '!', '?', '…']);
    let mut letters = second.chars();
    let begins = letters.next().filter(char::is_ascii_uppercase);
    match begins.filter(|_| !ended && letters.next().is_some_and(|c| c.is_ascii_lowercase())) {
        Some(begins) => format!("{first} {}{}", begins.to_ascii_lowercase(), &second[1..]),
        None => format!("{first} {second}"),
    }
}

/// A word as two passes compare it: its letters and digits, in lower case.
fn plain(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '\'')
        .collect()
}

/// How many words two passes agree on, from the start.
fn agreeing(a: &[String], b: &[String]) -> usize {
    a.iter()
        .zip(b)
        .take_while(|(a, b)| plain(a) == plain(b))
        .count()
}

fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// How a dictation ended, for the log: counts only, never what was said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LiveReport {
    pub seconds: usize,
    /// Words that showed as they stopped.
    pub shown: usize,
    /// Words the pass over the whole wrote; none when it was too long for one.
    pub whole: Option<usize>,
    /// Whether the whole pass was written, or else the settled stretches and the rest.
    pub wrote_whole: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveText {
    /// Written down and settled.
    pub settled: String,
    /// Written down so far since, and still changing at its end.
    pub unsettled: String,
}

#[derive(Default)]
struct Heard {
    settled: String,
    until: usize,
    busy: bool,
    closed: bool,
    /// Where speech was last heard in this stretch.
    voice: Option<usize>,
    wrote: usize,
    /// The room's quietest moment in each of the last few seconds.
    room: VecDeque<f32>,
    second: Option<usize>,
    /// This stretch: the words two passes agreed on, and the last pass's.
    kept: Vec<String>,
    last: Vec<String>,
    /// Where the last pass's hearing ended, and what showed of it, with its full stop: a stretch it heard to its end
    /// settles as it showed.
    heard_to: usize,
    last_text: String,
}

impl Heard {
    /// What a pass says of the unsettled, held still: agreed words stay, and later ones follow them.
    fn steady(&mut self, text: &str) -> String {
        let now = words_of(text);
        let agreed = agreeing(&self.last, &now);
        if agreed > self.kept.len() {
            self.kept = now[..agreed].to_vec();
        }
        // A pass that says the kept words otherwise keeps them, and adds only what comes after.
        let after = now.get(self.kept.len()..).unwrap_or_default();
        let shown = [&self.kept[..], after].concat().join(" ");
        self.last = now;
        self.last_text = shown;
        self.last_text
            .trim_end_matches(['.', '!', '?', '…'])
            .to_owned()
    }

    /// A stretch settles with what was written of it, and the next starts empty.
    fn settle(&mut self, text: &str, cut: usize) -> LiveText {
        self.settled = joined(&self.settled, text);
        self.until = cut;
        self.voice = None;
        self.kept.clear();
        self.last.clear();
        self.last_text.clear();
        LiveText {
            settled: self.settled.clone(),
            unsettled: String::new(),
        }
    }

    /// Whether a moment is speech: louder than the room by a margin, or loud whatever the room.
    fn speaking(&mut self, frame: &Frame) -> bool {
        let at = frame.end / SECOND;
        if self.second != Some(at) {
            self.second = Some(at);
            self.room.push_back(frame.rms);
            if self.room.len() > ROOM {
                self.room.pop_front();
            }
        } else if let Some(now) = self.room.back_mut() {
            *now = now.min(frame.rms);
        }
        let quietest = self.room.iter().copied().fold(f32::INFINITY, f32::min);
        frame.rms > LOUD.min(QUIET.max(quietest * ABOVE_ROOM))
    }
}

struct Inner {
    heard: RefCell<Heard>,
    transcribe: Transcribe,
    on_text: Box<dyn Fn(LiveText)>,
    report: Box<dyn Fn(LiveReport)>,
    scope: Scope,
}

/// What writes one dictation down as it goes. Clones are the same.
#[derive(Clone)]
pub struct Live(Rc<Inner>);

impl Live {
    pub fn new(
        transcribe: Transcribe,
        on_text: impl Fn(LiveText) + 'static,
        report: impl Fn(LiveReport) + 'static,
        scope: &Scope,
    ) -> Live {
        Live(Rc::new(Inner {
            heard: RefCell::default(),
            transcribe,
            on_text: Box::new(on_text),
            report: Box::new(report),
            scope: scope.clone(),
        }))
    }

    /// A moment of the recording: hears whether it is speech, and writes down or settles what is due. `peek` gives what
    /// has been heard from a sample on.
    pub fn frame(&self, frame: &Frame, peek: impl FnOnce(usize) -> Vec<f32>) {
        let end = frame.end;
        let settled = {
            let mut heard = self.0.heard.borrow_mut();
            if heard.closed {
                return;
            }
            if heard.speaking(frame) {
                heard.voice = Some(end);
            }
            let Some(voice) = heard.voice.filter(|_| !heard.busy) else {
                return;
            };
            let until = heard.until;
            if end >= voice + PAUSE && voice >= until + STRETCH {
                let cut = end.min(voice + TAIL);
                // The last pass heard all of this stretch: it settles as it showed, so nothing on screen moves.
                if heard.last_text.is_empty() || heard.heard_to < cut {
                    drop(heard);
                    return self.pass(peek, Some(cut), end);
                }
                let text = std::mem::take(&mut heard.last_text);
                heard.settle(&text, cut)
            } else if end >= until + LONG_STRETCH {
                drop(heard);
                return self.pass(peek, Some(end), end);
            } else if end >= heard.wrote + EVERY {
                drop(heard);
                return self.pass(peek, None, end);
            } else {
                return;
            }
        };
        (self.0.on_text)(settled);
    }

    fn pass(&self, peek: impl FnOnce(usize) -> Vec<f32>, cut: Option<usize>, end: usize) {
        let from = {
            let mut heard = self.0.heard.borrow_mut();
            heard.busy = true;
            heard.until
        };
        let mut samples = peek(from);
        if let Some(cut) = cut {
            samples.truncate(cut - from);
        }
        let writing = (self.0.transcribe)(samples);
        let live = self.clone();
        self.0.scope.detach(async move {
            let text = writing.await;
            let shows = {
                let mut heard = live.0.heard.borrow_mut();
                heard.busy = false;
                heard.wrote = end;
                match text {
                    Ok(text) if !heard.closed && from == heard.until => Some(match cut {
                        Some(cut) => heard.settle(&text, cut),
                        None => {
                            heard.heard_to = end;
                            let unsettled = heard.steady(&text);
                            LiveText {
                                settled: heard.settled.clone(),
                                unsettled,
                            }
                        }
                    }),
                    // A pass that fails shows nothing new; stopping writes down all of it again.
                    _ => None,
                }
            };
            if let Some(shows) = shows {
                (live.0.on_text)(shows);
            }
        });
    }

    /// All of it, written down by `last` once they stop.
    pub async fn finish(&self, all: &[f32], last: &Transcribe) -> Result<String, String> {
        let (settled, until, shown) = {
            let mut heard = self.0.heard.borrow_mut();
            heard.closed = true;
            let shown = words_of(&joined(&heard.settled, &heard.last.join(" "))).len();
            (heard.settled.clone(), heard.until, shown)
        };
        let seconds = (all.len() + SECOND / 2) / SECOND;
        let rest = async || {
            let rest = all.get(until..).unwrap_or_default().to_vec();
            last(rest).await.map(|text| joined(&settled, &text))
        };
        let report = |whole, wrote_whole| {
            (self.0.report)(LiveReport {
                seconds,
                shown,
                whole,
                wrote_whole,
            })
        };
        if all.len() > WHOLE {
            report(None, false);
            return rest().await;
        }
        let whole = last(all.to_vec()).await?;
        let wrote = words_of(&whole).len();
        // Much shorter than what showed: the whole pass lost words, and what settled stands.
        let kept = wrote as f64 >= shown as f64 * KEPT;
        report(Some(wrote), kept);
        if kept { Ok(whole) } else { rest().await }
    }

    /// Stops, keeping nothing: what is still being written down is ignored.
    pub fn close(&self) {
        self.0.heard.borrow_mut().closed = true;
    }
}
