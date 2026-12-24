//! A recording, while someone dictates (`shared/dictation/recorder.ts`): mono, 16 kHz, what the speech model hears,
//! kept in memory until it stops, and how loud it is as it goes, for the composer's bars and for hearing pauses. What
//! has been heard so far can be read while it goes on, to write down as the person speaks.
//!
//! It hears the microphone the person chose, or the system's default where they chose none or the one they chose is
//! gone. Another can be chosen while it goes on: what was heard stays, and what follows comes from the new one. A
//! microphone pulled out mid-way hands over to the default, and goes on.

use std::any::Any;
use std::f64::consts::PI;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;

use althar_client::dictation::{Frame, RATE, Records, Refused};

use super::Hushed;

/// About 64 ms: often enough for the bars to follow a voice.
pub const FRAME: usize = 1024;

/// What a microphone gives its samples to, mono at whatever rate it has, and says it is gone to.
pub struct Hearing {
    into: Weak<Inner>,
    number: u64,
    resampler: Option<Resampler>,
}

/// A microphone being heard: dropped, it stops.
pub type Source = Box<dyn Any + Send>;
/// Opens a microphone by its id, or the system's default.
pub type Open = fn(Option<&str>, Hearing) -> Result<Source, Refused>;

struct Heard {
    samples: Vec<f32>,
    /// How many have been told of in a frame.
    told: usize,
    /// Which source is heard: each change of microphone has a number, and one overtaken by a later one is let go.
    number: u64,
    /// The numbers given out.
    changes: u64,
    /// Changes still opening their microphone: one of them takes over, so one pulled out meanwhile needs no fallback.
    opening: usize,
    /// The last microphone that went. Where it is the one heard, nothing has taken over yet.
    gone: u64,
    /// Whether the microphone heard is one the person chose.
    chosen: bool,
    ended: bool,
}

struct Inner {
    open: Open,
    heard: Mutex<Heard>,
    source: Mutex<Option<Source>>,
    /// What Althar plays, silent for as long as it goes on.
    hushed: Mutex<Option<Hushed>>,
    on_frame: Box<dyn Fn(Frame) + Send + Sync>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// What is being heard, until it is stopped or dropped.
pub struct Recording(Arc<Inner>);

impl Recording {
    pub(super) fn start(
        open: Open,
        chosen: Option<&str>,
        hushed: Hushed,
        on_frame: impl Fn(Frame) + Send + Sync + 'static,
    ) -> Result<Recording, Refused> {
        let inner = Arc::new(Inner {
            open,
            heard: Mutex::new(Heard {
                samples: Vec::new(),
                told: 0,
                number: 0,
                changes: 0,
                opening: 0,
                gone: 0,
                chosen: false,
                ended: false,
            }),
            source: Mutex::new(None),
            hushed: Mutex::new(Some(hushed)),
            on_frame: Box::new(on_frame),
        });
        inner.hear(chosen)?;
        Ok(Recording(inner))
    }
}

impl Records for Recording {
    fn peek(&self, from: usize) -> Vec<f32> {
        let heard = locked(&self.0.heard);
        heard.samples.get(from..).unwrap_or_default().to_vec()
    }

    fn stop(self: Box<Self>) -> Vec<f32> {
        self.0.end();
        std::mem::take(&mut locked(&self.0.heard).samples)
    }

    fn use_microphone(&self, chosen: Option<String>) {
        let inner = self.0.clone();
        // A system can take a moment to open one.
        thread::spawn(move || inner.switch(chosen.as_deref()));
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Heard {
    /// Whether the microphone the person chose went, and the default is to take over.
    fn falls_back(&self) -> bool {
        self.chosen && self.gone == self.number && self.opening == 0 && !self.ended
    }
}

impl Inner {
    fn end(&self) {
        locked(&self.heard).ended = true;
        let source = locked(&self.source).take();
        drop(source);
        // Once nothing is heard any more.
        let hushed = locked(&self.hushed).take();
        drop(hushed);
    }

    /// Opens the microphone chosen, or the default where none is chosen or it is gone, and hears it from now on.
    fn hear(self: &Arc<Self>, chosen: Option<&str>) -> Result<(), Refused> {
        let number = {
            let mut heard = locked(&self.heard);
            heard.changes += 1;
            heard.opening += 1;
            heard.changes
        };
        let hearing = || Hearing {
            into: Arc::downgrade(self),
            number,
            resampler: None,
        };
        let opened = match chosen.map(|id| (self.open)(Some(id), hearing())) {
            Some(Err(Refused::Missing)) | None => {
                (self.open)(None, hearing()).map(|source| (source, false))
            }
            Some(opened) => opened.map(|source| (source, true)),
        };
        let went = {
            let mut heard = locked(&self.heard);
            heard.opening -= 1;
            let (source, chosen) = opened?;
            if heard.ended || heard.changes != number {
                drop(heard);
                drop(source);
                return Ok(());
            }
            heard.number = number;
            heard.chosen = chosen;
            let went = heard.falls_back();
            drop(heard);
            let was = locked(&self.source).replace(source);
            drop(was);
            went
        };
        // Stopped as it took over: nothing else would let this one go.
        if locked(&self.heard).ended {
            let source = locked(&self.source).take();
            drop(source);
        } else if went {
            // Pulled out just as it took over.
            return self.hear(None);
        }
        Ok(())
    }

    fn switch(self: &Arc<Self>, chosen: Option<&str>) {
        if self.hear(chosen).is_err() && locked(&self.heard).falls_back() {
            // The one asked for is refused, and the one heard is gone: the default takes over, once.
            let _ = self.hear(None);
        }
    }
}

impl Hearing {
    /// What a microphone heard, at `rate` samples a second.
    pub fn heard(&mut self, samples: &[f32], rate: u32) {
        let Some(inner) = self.into.upgrade() else {
            return;
        };
        let resampled;
        let samples = if rate == RATE {
            samples
        } else {
            if self.resampler.as_ref().is_none_or(|by| by.rate != rate) {
                self.resampler = Some(Resampler::new(rate));
            }
            let Some(resampler) = &mut self.resampler else {
                return;
            };
            resampled = resampler.pass(samples);
            &resampled
        };
        let mut frames = Vec::new();
        {
            let mut heard = locked(&inner.heard);
            // The first microphone's first moments come before it has taken over; another's do while the one before it is
            // still heard.
            if heard.ended || (heard.number != 0 && heard.number != self.number) {
                return;
            }
            heard.samples.extend_from_slice(samples);
            while heard.samples.len() - heard.told >= FRAME {
                let end = heard.told + FRAME;
                let frame = &heard.samples[heard.told..end];
                let sum: f32 = frame.iter().map(|sample| sample * sample).sum();
                let rms = (sum / FRAME as f32).sqrt();
                // The square root of the RMS reads closer to how loud it sounds than the RMS does.
                let level = (rms.sqrt() * 1.6).min(1.);
                frames.push(Frame { level, rms, end });
                heard.told = end;
            }
        }
        for frame in frames {
            (inner.on_frame)(frame);
        }
    }

    /// The microphone went: one the person chose hands over to the default, unless another is about to take over.
    pub fn lost(&self) {
        let Some(inner) = self.into.upgrade() else {
            return;
        };
        {
            let mut heard = locked(&inner.heard);
            if heard.gone >= self.number {
                return;
            }
            heard.gone = self.number;
            if heard.number != self.number || !heard.falls_back() {
                return;
            }
        }
        // Not on the audio's thread, which the system may be stopping.
        thread::spawn(move || {
            let _ = inner.hear(None);
        });
    }
}

/// Brings sound from a microphone's own rate to the model's, as it comes: a windowed sinc, which keeps what is too high
/// for the slower rate from folding back into the voice.
struct Resampler {
    rate: u32,
    /// Input samples an output sample moves on by.
    step: f64,
    /// Where the next output sample is, in input samples from the start of `held`.
    at: f64,
    held: Vec<f32>,
    /// How far the filter reaches each way, in input samples.
    reach: usize,
    /// The part of the input's band that is kept.
    kept: f64,
    /// The filter's one side, `STEPS` to a zero crossing.
    filter: Vec<f32>,
}

const CROSSINGS: usize = 16;
const STEPS: usize = 256;

impl Resampler {
    fn new(rate: u32) -> Resampler {
        let step = f64::from(rate.max(1)) / f64::from(RATE);
        let kept = 0.94 * (1. / step).min(1.);
        let reach = (CROSSINGS as f64 / kept).ceil() as usize;
        let filter = (0..=CROSSINGS * STEPS + 1)
            .map(|at| {
                let x = at as f64 / STEPS as f64;
                if x == 0. {
                    return 1.;
                }
                if x >= CROSSINGS as f64 {
                    return 0.;
                }
                let window = 0.5 + 0.5 * (PI * x / CROSSINGS as f64).cos();
                ((PI * x).sin() / (PI * x) * window) as f32
            })
            .collect();
        Resampler {
            rate,
            step,
            at: reach as f64,
            // Silence before the first sample, for the filter to reach into.
            held: vec![0.; reach],
            reach,
            kept,
            filter,
        }
    }

    fn pass(&mut self, samples: &[f32]) -> Vec<f32> {
        self.held.extend_from_slice(samples);
        let mut out = Vec::with_capacity((samples.len() as f64 / self.step) as usize + 1);
        while self.at as usize + self.reach + 1 < self.held.len() {
            let middle = self.at as usize;
            let mut sum = 0.;
            for index in (middle + 1).saturating_sub(self.reach)..=middle + self.reach {
                let x = (index as f64 - self.at).abs() * self.kept * STEPS as f64;
                let step = x as usize;
                if step + 1 < self.filter.len() {
                    let part = (x - step as f64) as f32;
                    let weight =
                        self.filter[step] + (self.filter[step + 1] - self.filter[step]) * part;
                    sum += self.held[index] * weight;
                }
            }
            out.push(sum * self.kept as f32);
            self.at += self.step;
        }
        let gone = (self.at as usize)
            .saturating_sub(self.reach)
            .min(self.held.len());
        self.held.drain(..gone);
        self.at -= gone as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn tone(rate: u32, hertz: f64, count: usize) -> Vec<f32> {
        (0..count)
            .map(|at| (2. * PI * hertz * at as f64 / f64::from(rate)).sin() as f32)
            .collect()
    }

    fn loud(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn brings_a_voice_to_the_models_rate_and_leaves_out_what_would_fold_into_it() {
        for rate in [8_000, 44_100, 48_000, 96_000] {
            let second = rate as usize;
            let mut resampler = Resampler::new(rate);
            let mut out = Vec::new();
            // In the pieces a system hands over, which don't show.
            for piece in tone(rate, 440., second).chunks(441) {
                out.extend(resampler.pass(piece));
            }
            let short = (16_000 - out.len() as i64).abs();
            assert!(short < 100, "{rate}: {} samples", out.len());
            let expected = tone(RATE, 440., out.len());
            for (at, (is, should)) in out.iter().zip(&expected).enumerate().skip(200) {
                assert!((is - should).abs() < 0.01, "{rate} at {at}: {is} {should}");
            }
        }
        let high = Resampler::new(48_000).pass(&tone(48_000, 10_000., 48_000));
        assert!(loud(&high[200..]) < 0.01, "{}", loud(&high[200..]));
    }

    type Opened = (Option<String>, Hearing);

    thread_local! {
        static OPENED: RefCell<Option<mpsc::Sender<Opened>>> = const { RefCell::new(None) };
    }

    /// Microphones that open by hand: "gone" isn't there, "refused" won't open.
    fn by_hand(id: Option<&str>, hearing: Hearing) -> Result<Source, Refused> {
        match id {
            Some("gone") => Err(Refused::Missing),
            Some("refused") => Err(Refused::Denied),
            _ => {
                OPENED.with_borrow(|opened| {
                    if let Some(opened) = opened {
                        let _ = opened.send((id.map(str::to_owned), hearing));
                    }
                });
                Ok(Box::new(()))
            }
        }
    }

    fn opened() -> mpsc::Receiver<Opened> {
        let (tell, opened) = mpsc::channel();
        OPENED.set(Some(tell));
        opened
    }

    #[test]
    fn keeps_what_it_hears_and_says_how_loud_each_moment_is() {
        let opened = opened();
        let (tell, frames) = mpsc::channel();
        let recording = Recording::start(by_hand, None, Box::new(()), move |frame| {
            let _ = tell.send(frame);
        })
        .map(Box::new)
        .unwrap();
        let (id, mut hearing) = opened.recv().unwrap();
        assert_eq!(id, None);
        hearing.heard(&[0.25; 1000], RATE);
        assert!(frames.try_recv().is_err(), "less than a moment");
        hearing.heard(&[0.25; 1100], RATE);
        let told: Vec<Frame> = frames.try_iter().collect();
        assert_eq!(
            told.iter().map(|frame| frame.end).collect::<Vec<_>>(),
            [1024, 2048]
        );
        assert!((told[0].rms - 0.25).abs() < 1e-4 && (told[0].level - 0.8).abs() < 1e-3);
        assert_eq!(recording.peek(2000).len(), 100);
        assert_eq!(recording.peek(5000), [0f32; 0]);
        assert_eq!(recording.stop().len(), 2100);
        hearing.heard(&[1.; 2048], RATE);
        assert!(frames.try_recv().is_err(), "nothing once stopped");
    }

    /// What Althar plays, by how many hold it silent.
    fn plays() -> (Arc<AtomicUsize>, impl Fn() -> Hushed) {
        struct Holds(Arc<AtomicUsize>);
        impl Drop for Holds {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let holding = Arc::new(AtomicUsize::new(0));
        let held = holding.clone();
        let hush = move || {
            held.fetch_add(1, Ordering::SeqCst);
            Box::new(Holds(held.clone())) as Hushed
        };
        (holding, hush)
    }

    #[test]
    fn what_althar_plays_is_silent_while_it_goes_on_and_sounds_however_it_ends() {
        let opened = opened();
        let (holding, hush) = plays();
        let holds = || holding.load(Ordering::SeqCst);
        let start = || {
            let recording = Recording::start(by_hand, Some("one"), hush(), |_| {})
                .map(Box::new)
                .unwrap();
            assert_eq!(holds(), 1, "silent while it goes on");
            (recording, opened.recv().unwrap().1)
        };
        // Stopped.
        let (recording, _) = start();
        recording.stop();
        assert_eq!(holds(), 0, "stopped");
        // Called off, or let go with the window it was in, though the microphone still holds its end of it.
        let (recording, hearing) = start();
        drop(recording);
        assert_eq!(holds(), 0, "called off");
        drop(hearing);
        // Going on from another microphone, or failing to, it stays silent.
        let (recording, _) = start();
        recording.0.switch(Some("two"));
        recording.0.switch(Some("refused"));
        assert_eq!(holds(), 1, "another microphone");
        drop(recording);
        assert_eq!(holds(), 0);
        // Refused as it starts.
        assert!(Recording::start(by_hand, Some("refused"), hush(), |_| {}).is_err());
        assert_eq!(holds(), 0, "refused");
        // Gone with what it was in as that panicked.
        let (recording, _) = start();
        let broken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _recording = recording;
            panic!("broken as it goes on");
        }));
        assert!(broken.is_err() && holds() == 0, "broken");
    }

    #[test]
    fn goes_on_from_another_microphone_and_keeps_what_was_heard() {
        let opened = opened();
        let recording = Recording::start(by_hand, Some("one"), Box::new(()), |_| {})
            .map(Box::new)
            .unwrap();
        let (_, mut one) = opened.recv().unwrap();
        one.heard(&[0.1; 10], RATE);
        recording.0.switch(Some("two"));
        let (id, mut two) = opened.recv().unwrap();
        assert_eq!(id.as_deref(), Some("two"));
        one.heard(&[0.9; 10], RATE);
        two.heard(&[0.2; 10], RATE);
        // One that won't open leaves it as it was.
        recording.0.switch(Some("refused"));
        assert!(opened.try_recv().is_err());
        two.heard(&[0.3; 10], RATE);
        let heard = recording.stop();
        assert_eq!(heard, [[0.1; 10], [0.2; 10], [0.3; 10]].concat());
    }

    #[test]
    fn hears_the_default_where_the_one_chosen_is_gone_and_refuses_as_the_system_does() {
        let opened = opened();
        let recording = Recording::start(by_hand, Some("gone"), Box::new(()), |_| {})
            .map(Box::new)
            .unwrap();
        assert_eq!(opened.recv().unwrap().0, None);
        drop(recording);
        assert_eq!(
            Recording::start(by_hand, Some("refused"), Box::new(()), |_| {}).err(),
            Some(Refused::Denied)
        );
    }

    /// The default opens on a thread of the recording's own, which hears it in a test through this.
    static TAKEN_OVER: Mutex<Option<mpsc::Sender<Opened>>> = Mutex::new(None);

    fn anywhere(id: Option<&str>, hearing: Hearing) -> Result<Source, Refused> {
        if let Some(opened) = &*locked(&TAKEN_OVER) {
            let _ = opened.send((id.map(str::to_owned), hearing));
        }
        Ok(Box::new(()))
    }

    #[test]
    fn hands_over_to_the_default_where_the_one_heard_is_pulled_out() {
        let (tell, opened) = mpsc::channel();
        *locked(&TAKEN_OVER) = Some(tell);
        let recording = Recording::start(anywhere, Some("one"), Box::new(()), |_| {})
            .map(Box::new)
            .unwrap();
        let (_, mut one) = opened.recv().unwrap();
        one.heard(&[0.1; 4], RATE);
        one.lost();
        one.lost();
        let (id, mut default) = opened.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(id, None);
        while recording.peek(4).is_empty() {
            // It takes over once it has opened.
            default.heard(&[0.2; 4], RATE);
            thread::sleep(Duration::from_millis(1));
        }
        // The default itself lost has nothing to hand over to: what was heard stays.
        default.lost();
        assert!(opened.recv_timeout(Duration::from_millis(100)).is_err());
        assert_eq!(recording.stop(), [[0.1; 4], [0.2; 4]].concat());
    }
}
