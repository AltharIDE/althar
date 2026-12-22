//! The system's microphones: whether Althar may use one, which there are, and one heard. PulseAudio's own protocol on
//! Linux, which PipeWire speaks too, through the libraries every desktop has, opened as they're needed, so the app starts
//! without them; Core Audio and WASAPI through cpal on the others.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::recording::{FRAME, Hearing, RATE, Refused, Source};

/// Whether the system lets Althar use the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    /// It would ask (macOS, the first time).
    Ask,
    Denied,
}

/// A microphone, by its id and the name the system gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Microphone {
    pub id: String,
    pub label: String,
}

pub use system::{ask, microphones, open, permission};

/// Ends the thread that hears a microphone, once it has what it is reading.
struct Stopping(Arc<AtomicBool>);

impl Drop for Stopping {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The tests' microphone: a tone, a beep a second, as Chromium's fake one gives.
pub(super) fn tone(_: Option<&str>, mut hearing: Hearing) -> Result<Source, Refused> {
    let stopped = Arc::new(AtomicBool::new(false));
    let stopping = stopped.clone();
    thread::spawn(move || {
        let mut at = 0usize;
        while !stopped.load(Ordering::Relaxed) {
            let samples: Vec<f32> = (at..at + FRAME)
                .map(|at| {
                    let time = at as f32 / RATE as f32;
                    let beeping = time.fract() < 0.5;
                    let sample = (time * 440. * std::f32::consts::TAU).sin() * 0.3;
                    if beeping { sample } else { 0. }
                })
                .collect();
            hearing.heard(&samples, RATE);
            at += FRAME;
            thread::sleep(Duration::from_secs_f64(FRAME as f64 / f64::from(RATE)));
        }
    });
    Ok(Box::new(Stopping(stopping)))
}

#[cfg(target_os = "linux")]
#[path = "microphone/pulse.rs"]
mod system;

#[cfg(not(target_os = "linux"))]
#[path = "microphone/desktop.rs"]
mod system;
