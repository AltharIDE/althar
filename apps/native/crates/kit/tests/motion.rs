//! The kit's motion, held to the web kit's numbers: `scripts/motion.ts` writes each timing the web's script motion
//! runs, frame by frame as the browser eases it, the springs as `spring.ts` computes them, text paced as its `Pacer`
//! paces it, and where `wordEnd` lets a cut fall (tests/motion/golden.json). Each curve is held within 1% of its range
//! at every frame, the springs to 1e-7 (the same formula) and the pacing exactly.

use std::{collections::HashMap, time::Duration};

use althar_kit::motion::{
    ENTER, EXIT, MOVE, SLIDE, Timing,
    pace::{Pacer, word_end},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Golden {
    frame: f64,
    timings: HashMap<String, Curve>,
    springs: HashMap<String, Spring>,
    text: String,
    paced: Vec<Stream>,
    words: Vec<Words>,
}

#[derive(Deserialize)]
struct Curve {
    duration: u64,
    easing: String,
    frames: Vec<(f64, f32)>,
}

#[derive(Deserialize)]
struct Spring {
    response: f64,
    damping: f64,
    frames: Vec<(f64, f64)>,
}

#[derive(Deserialize)]
struct Stream {
    name: String,
    start: usize,
    arrivals: Vec<(f64, usize)>,
    frames: usize,
    shown: Vec<usize>,
}

#[derive(Deserialize)]
struct Words {
    text: String,
    ends: Vec<usize>,
}

fn golden() -> Golden {
    serde_json::from_str(include_str!("motion/golden.json")).expect("the golden reads")
}

fn at(ms: f64) -> Duration {
    Duration::from_secs_f64(ms / 1000.)
}

#[test]
fn eases_every_timing_as_the_browser_does_frame_by_frame() {
    let golden = golden();
    let timings: [(&str, Timing); 4] = [
        ("enter", ENTER),
        ("exit", EXIT),
        ("move", MOVE),
        ("slide", SLIDE),
    ];
    for (name, timing) in timings {
        let web = &golden.timings[name];
        assert_eq!(
            timing.duration,
            Duration::from_millis(web.duration),
            "{name}'s duration"
        );
        let mut furthest = 0f32;
        for (ms, progress) in &web.frames {
            let native = timing.progress(at(*ms));
            let off = (native - progress).abs();
            furthest = furthest.max(off);
            assert!(
                off <= 0.01,
                "{name} ({}) at {ms} ms: {native}, the web's {progress}",
                web.easing
            );
        }
        println!(
            "{name}: {} frames, at most {furthest:.6} from the web's",
            web.frames.len()
        );
    }
}

#[test]
fn springs_as_the_web_computes_them() {
    let golden = golden();
    for (name, spring) in &golden.springs {
        for (ms, value) in &spring.frames {
            let native = althar_tokens::motion::spring(*ms, spring.response, spring.damping);
            // The same formula; `exp`, `sin` and `cos` differ in their last bits between Rust's and JavaScript's.
            assert!(
                (native - value).abs() < 1e-7,
                "{name} at {ms} ms: {native}, the web's {value}"
            );
        }
    }
}

#[test]
fn paces_text_as_the_web_does() {
    let golden = golden();
    let text: Vec<u16> = golden.text.encode_utf16().collect();
    for stream in &golden.paced {
        let mut pacer = Pacer::new(stream.start);
        let (mut length, mut next) = (stream.start, 0);
        let mut shown = Vec::new();
        for frame in 1..=stream.frames {
            let now = frame as f64 * golden.frame;
            while let Some((when, to)) = stream.arrivals.get(next).filter(|(when, _)| *when <= now)
            {
                length = *to;
                pacer.arrive(length, *when);
                next += 1;
            }
            shown.push(pacer.advance(&text[..length], now, golden.frame));
        }
        assert_eq!(shown, stream.shown, "{}", stream.name);
    }
}

#[test]
fn cuts_text_where_the_web_does() {
    for words in golden().words {
        let units: Vec<u16> = words.text.encode_utf16().collect();
        let ends: Vec<usize> = (0..words.ends.len())
            .map(|at| word_end(&units, at))
            .collect();
        assert_eq!(ends, words.ends, "{}", words.text);
    }
}
