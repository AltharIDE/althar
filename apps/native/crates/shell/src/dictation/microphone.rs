//! The system's microphones: whether Althar may use one, which there are, and one heard. PulseAudio's own protocol on
//! Linux, which PipeWire speaks too, and ALSA where neither answers, through the libraries a desktop has, opened as they're
//! needed, so the app starts without them; Core Audio and WASAPI through cpal on the others.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use althar_client::dictation::{RATE, Refused};

use super::recording::{FRAME, Hearing, Source};

pub use system::{ask, microphones, open, permission};

/// Ends the thread that hears a microphone, once it has what it is reading.
struct Stopping(Arc<AtomicBool>);

impl Drop for Stopping {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Hears a microphone on a thread of its own, a moment at a time, until it is stopped or `read` says it went.
#[cfg(target_os = "linux")]
fn reading(
    mut read: impl FnMut(&mut [f32]) -> bool + Send + 'static,
    mut hearing: Hearing,
) -> Result<Source, Refused> {
    let stopped = Arc::new(AtomicBool::new(false));
    let stopping = stopped.clone();
    thread::Builder::new()
        .name("althar-microphone".into())
        .spawn(move || {
            let mut samples = [0f32; FRAME];
            while !stopped.load(Ordering::Relaxed) {
                if !read(&mut samples) {
                    hearing.lost();
                    return;
                }
                hearing.heard(&samples, RATE);
            }
        })
        .map_err(|why| Refused::Broken(why.to_string()))?;
    Ok(Box::new(Stopping(stopping)))
}

/// The tests' microphone: a recording (`ALTHAR_FAKE_VOICE`, a WAV), once and then silence, or a tone, a beep a second, as
/// Chromium's fake one gives.
pub(super) fn played(_: Option<&str>, mut hearing: Hearing) -> Result<Source, Refused> {
    let voice = match std::env::var_os("ALTHAR_FAKE_VOICE") {
        Some(path) => {
            let bytes = std::fs::read(&path).map_err(|why| Refused::Broken(why.to_string()))?;
            let voice = Voice::of(&bytes);
            Some(voice.ok_or_else(|| Refused::Broken("Not a WAV of plain samples".into()))?)
        }
        None => None,
    };
    let stopped = Arc::new(AtomicBool::new(false));
    let stopping = stopped.clone();
    thread::spawn(move || {
        let rate = voice.as_ref().map_or(RATE, |voice| voice.rate);
        let step = FRAME * rate as usize / RATE as usize;
        let mut at = 0usize;
        while !stopped.load(Ordering::Relaxed) {
            let moment = at..at + step;
            let samples: Vec<f32> = match &voice {
                Some(voice) => moment
                    .map(|at| voice.samples.get(at).copied().unwrap_or(0.))
                    .collect(),
                None => moment.map(beep).collect(),
            };
            hearing.heard(&samples, rate);
            at += step;
            thread::sleep(Duration::from_secs_f64(step as f64 / f64::from(rate)));
        }
    });
    Ok(Box::new(Stopping(stopping)))
}

fn beep(at: usize) -> f32 {
    let time = at as f32 / RATE as f32;
    let sample = (time * 440. * std::f32::consts::TAU).sin() * 0.3;
    if time.fract() < 0.5 { sample } else { 0. }
}

/// A recording's samples, its channels as one.
#[derive(Debug, PartialEq)]
struct Voice {
    rate: u32,
    samples: Vec<f32>,
}

impl Voice {
    /// A WAV's, of 16-bit whole numbers or 32-bit floats; none for anything else.
    fn of(bytes: &[u8]) -> Option<Voice> {
        let (head, mut rest) = bytes.split_at_checked(12)?;
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return None;
        }
        let mut format = None;
        loop {
            let (chunk, after) = rest.split_at_checked(8)?;
            let length = u32::from_le_bytes(chunk[4..].try_into().ok()?) as usize;
            let said = &after[..length.min(after.len())];
            match &chunk[..4] {
                b"fmt " => format = Some(said.first_chunk::<16>()?),
                b"data" => {
                    let format = format?;
                    let two = |at: usize| u16::from_le_bytes([format[at], format[at + 1]]);
                    let rate = u32::from_le_bytes(format[4..8].try_into().ok()?);
                    let each: Vec<f32> = match (two(0), two(14)) {
                        (1 | 0xfffe, 16) => (said.as_chunks::<2>().0.iter())
                            .map(|one| f32::from(i16::from_le_bytes(*one)) / 32768.)
                            .collect(),
                        (3 | 0xfffe, 32) => (said.as_chunks::<4>().0.iter())
                            .map(|one| f32::from_le_bytes(*one))
                            .collect(),
                        _ => return None,
                    };
                    let channels = usize::from(two(2)).max(1);
                    let samples = each
                        .chunks_exact(channels)
                        .map(|moment| moment.iter().sum::<f32>() / channels as f32)
                        .collect();
                    return (rate > 0).then_some(Voice { rate, samples });
                }
                _ => {}
            }
            // A chunk of an odd length has a byte after it.
            rest = after.get(length + length % 2..)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_its_samples_its_channels_as_one() {
        let mut wav = b"RIFF\0\0\0\0WAVELIST\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        for two in [1u16, 2] {
            wav.extend(two.to_le_bytes());
        }
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(192_000u32.to_le_bytes());
        for two in [4u16, 16] {
            wav.extend(two.to_le_bytes());
        }
        wav.extend(b"data\x08\0\0\0");
        for sample in [16384i16, 0, -16384, -16384] {
            wav.extend(sample.to_le_bytes());
        }
        let voice = Voice {
            rate: 48_000,
            samples: vec![0.25, -0.5],
        };
        assert_eq!(Voice::of(&wav), Some(voice));
        assert_eq!(Voice::of(b"OggS"), None);
    }
}

#[cfg(target_os = "linux")]
#[path = "microphone/pulse.rs"]
mod system;

#[cfg(target_os = "linux")]
#[path = "microphone/alsa.rs"]
mod alsa;

#[cfg(not(target_os = "linux"))]
#[path = "microphone/desktop.rs"]
mod system;
