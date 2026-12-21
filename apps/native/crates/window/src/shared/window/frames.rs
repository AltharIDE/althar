//! What made the page slow, for main's log (`shared/window/frames.ts`; docs/decisions/foundations.md, The UI is
//! instant): a frame that took 100 ms or more to draw, and a press whose next frame came that late, much as INP counts
//! it. Each says how long, and what it was on by its test id or its role and its kind of element, and a frame its longest
//! script by its file's name and function: never what the page shows, or anything a person wrote. They go a few at a
//! time, every few seconds at most, and stay in the logs on this computer.
//!
//! Not ported: what only served Chromium: `PerformanceObserver` (`observeHere`, and its choice of long animation frames
//! over long tasks), and finding a DOM element's test id (`targetOf`): an entry here says what a press was on itself
//! (`Entry::target`), and the window's frame timings feed [`Frames::took`].

use std::collections::HashMap;

/// A frame or a press that took long, as main's log keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlowKind {
    Frame,
    Task,
    Press,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlowFrame {
    pub kind: SlowKind,
    /// How long it took, in milliseconds: a frame's or a task's own, a press's until its next frame.
    pub ms: u64,
    /// How much of a frame held input back, where it says.
    pub blocking_ms: Option<u64>,
    /// A press's event: click, keydown, pointerdown.
    pub event: Option<String>,
    /// What a press was on: its test id, or its role and its kind of element.
    pub on: Option<String>,
    /// A frame's longest script: what started it, and its file's name and function.
    pub script: Option<String>,
}

/// What goes to main at once: a few of them, and how many more there were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlowFrames {
    pub frames: Vec<SlowFrame>,
    pub more: u64,
}

/// How long a frame or a press may take before it is said.
pub const SLOW_MS: f64 = 100.0;

/// How often what was seen goes to main, at most, in milliseconds.
pub const SENT_EVERY: u64 = 5_000;

/// The most that go at once; the rest are counted.
pub const MOST: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryType {
    LongAnimationFrame,
    LongTask,
    Event,
    /// Any other (paint, …): never slow.
    Other,
}

/// A script of a frame.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub duration: f64,
    pub invoker: Option<String>,
    pub source_url: Option<String>,
    pub source_function_name: Option<String>,
}

/// An entry as the frame timing gives it.
#[derive(Clone, Debug)]
pub struct Entry {
    pub entry_type: EntryType,
    pub name: String,
    pub duration: f64,
    pub blocking_duration: Option<f64>,
    pub interaction_id: Option<u32>,
    /// What a press was on, as the window names it (`targetOf`).
    pub target: Option<String>,
    pub scripts: Vec<Script>,
}

impl Entry {
    pub fn new(entry_type: EntryType, name: &str, duration: f64) -> Entry {
        Entry {
            entry_type,
            name: name.to_string(),
            duration,
            blocking_duration: None,
            interaction_id: None,
            target: None,
            scripts: Vec::new(),
        }
    }
}

/// Kept to letters, digits and a few marks, and cut short: nothing else can reach the log.
fn plain(text: &str, most: usize) -> String {
    text.chars()
        .filter(|one| {
            one.is_ascii_alphanumeric()
                || matches!(one, '_' | '.' | ':' | '#' | '$' | '<' | '>' | '-')
        })
        .take(most)
        .collect()
}

/// `Math.round` of a non-negative number.
fn round(ms: f64) -> u64 {
    (ms + 0.5).floor().max(0.0) as u64
}

/// A frame's longest script: what started it, and its file's name and function, never the path it is at.
fn script_of(scripts: &[Script]) -> Option<String> {
    let mut longest: Option<&Script> = None;
    for script in scripts {
        if longest.is_none_or(|one| script.duration > one.duration) {
            longest = Some(script);
        }
    }
    let longest = longest?;
    let url = longest.source_url.as_deref().unwrap_or("");
    let file = url
        .rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.split(['?', '#']).next())
        .unwrap_or("");
    let joined: Vec<&str> = [
        longest.invoker.as_deref().unwrap_or(""),
        file,
        longest.source_function_name.as_deref().unwrap_or(""),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect();
    let said = plain(&joined.join(":"), 120);
    (!said.is_empty()).then_some(said)
}

/// What one entry says, where it took long enough to, with its interaction where it is a press; nothing for one that
/// didn't, or a press that was no interaction.
pub fn slow_of(entry: &Entry) -> Option<(SlowFrame, Option<u32>)> {
    let ms = round(entry.duration);
    if (ms as f64) < SLOW_MS {
        return None;
    }
    let frame = |kind| SlowFrame {
        kind,
        ms,
        blocking_ms: None,
        event: None,
        on: None,
        script: None,
    };
    match entry.entry_type {
        EntryType::LongAnimationFrame => Some((
            SlowFrame {
                blocking_ms: entry.blocking_duration.map(round),
                script: script_of(&entry.scripts),
                ..frame(SlowKind::Frame)
            },
            None,
        )),
        EntryType::LongTask => Some((frame(SlowKind::Task), None)),
        EntryType::Event if entry.interaction_id.unwrap_or(0) > 0 => Some((
            SlowFrame {
                event: Some(plain(&entry.name, 30)),
                on: entry.target.clone(),
                ..frame(SlowKind::Press)
            },
            entry.interaction_id,
        )),
        _ => None,
    }
}

/// Watches the window's frames and presses, collecting what took long for main's log. The timer is the caller's: where
/// [`Frames::took`] says to arm one, it calls [`Frames::out`] after that many milliseconds.
pub struct Frames<S: FnMut(SlowFrames)> {
    send: S,
    seen: Vec<SlowFrame>,
    more: u64,
    /// Where each press of those seen is, by its interaction: its pointerdown, pointerup and click are one press, said
    /// once, at its longest.
    presses: HashMap<u32, usize>,
    waiting: bool,
}

impl<S: FnMut(SlowFrames)> Frames<S> {
    pub fn new(send: S) -> Frames<S> {
        Frames {
            send,
            seen: Vec::new(),
            more: 0,
            presses: HashMap::new(),
            waiting: false,
        }
    }

    fn flush(&mut self) {
        self.waiting = false;
        if self.seen.is_empty() {
            return;
        }
        (self.send)(SlowFrames {
            frames: std::mem::take(&mut self.seen),
            more: std::mem::take(&mut self.more),
        });
        self.presses.clear();
    }

    /// What was seen goes to main: the timer it asked for ran.
    pub fn out(&mut self) {
        self.flush();
    }

    /// Takes entries; returns the milliseconds to arm the timer for, where something long is waiting and none is armed.
    pub fn took(&mut self, entries: &[Entry]) -> Option<u64> {
        for entry in entries {
            let Some((slow, interaction)) = slow_of(entry) else {
                continue;
            };
            if let Some(at) = interaction.and_then(|id| self.presses.get(&id).copied()) {
                if slow.ms >= self.seen[at].ms {
                    self.seen[at] = slow;
                }
                continue;
            }
            if self.seen.len() >= MOST {
                self.more += 1;
                continue;
            }
            if let Some(id) = interaction {
                self.presses.insert(id, self.seen.len());
            }
            self.seen.push(slow);
        }
        if !self.seen.is_empty() && !self.waiting {
            self.waiting = true;
            return Some(SENT_EVERY);
        }
        None
    }

    /// Stops watching: what is left goes as it stops, and the timer is no longer wanted.
    pub fn stop(&mut self) {
        self.flush();
    }
}
