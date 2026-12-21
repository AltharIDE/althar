//! The parts of an agent driving a page beside its conversation that need no browser: keys as the page's input
//! pipeline takes them (`keys`), the log of what the page said and what failed (`logs`), what the in-page driver may
//! answer, read as untrusted as anything from a page is (`read`), and every answer in words for the agent (`words`).
//! This module holds what they share: the constants, how the person's own input is told from the lead's, and a PNG's
//! size. Ports `apps/desktop/src/main/browser/drive.ts`. Nothing here reaches a page; Electron's `pages.ts` hangs
//! these on one, and the host that drives CEF does the same.

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

pub mod keys;
pub mod logs;
pub mod read;
pub mod words;

/// The isolated world an agent's script runs in: neither the page's (0), the overlay and driver's (7301), nor
/// Electron's for a preload (999).
pub const WORLD_EVAL: u32 = 7_302;

/// How long things take, in milliseconds; a test sets its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// After an action, how long to wait for what it sets going (a navigation, a refusal) to show.
    pub settle: u64,
    /// The longest a page is waited for to load.
    pub load: u64,
    /// How long the page keeps saying the lead is at work after its last action.
    pub fade: u64,
    /// How often a wait looks again.
    pub poll: u64,
    /// The longest a script an agent runs is waited for.
    pub script: u64,
}

pub const PACE: Pace = Pace {
    settle: 150,
    load: 15_000,
    fade: 2_500,
    poll: 150,
    script: 30_000,
};

/// The most elements one snapshot reads.
pub const SNAPSHOT_LIMIT: usize = 1_500;

/// The tallest a whole page is taken, in CSS pixels: a longer one is cut there.
pub const TALLEST: u32 = 16_000;

/// The longest a script's answer is kept, in characters.
pub const LONGEST_ANSWER: usize = 20_000;

// ─── The person's input wins ───────────────────────────────────────────

/// Where the lead stands against the page's count of presses, keys and wheel turns from a real device: what it
/// injected and expected to be counted, and where the count began. More than that is the person.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hand {
    pub baseline: f64,
    pub injected: f64,
}

/// Whether the person used the page since the hand began, given the count now; a count that went down is a new
/// document, and starts over.
pub fn person_used(hand: &mut Hand, now: Option<f64>) -> bool {
    let Some(now) = now else { return false };
    if now < hand.baseline {
        hand.baseline = now;
        hand.injected = 0.0;
        return false;
    }
    now > hand.baseline + hand.injected
}

// ─── Pictures ──────────────────────────────────────────────────────────

/// A PNG's width and height from its header, or `None` for anything that isn't one.
pub fn png_size(base64: &str) -> Option<(u32, u32)> {
    // Node's decoder skips what isn't base64, takes either alphabet and needs no padding.
    let mut head: String = base64
        .chars()
        .take(48)
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '-' | '_'))
        .collect();
    if head.len() % 4 == 1 {
        head.pop();
    }
    let engine = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let head = engine
        .decode(head.replace('-', "+").replace('_', "/"))
        .ok()?;
    let be = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    if head.len() < 24 || be(0) != 0x8950_4e47 || be(12) != 0x4948_4452 {
        return None;
    }
    Some((be(16), be(20)))
}
