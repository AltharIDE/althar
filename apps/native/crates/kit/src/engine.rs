//! How far the browser engine has come, for what waits on it: a page, an artifact, a file, a diagram. The app says it as
//! the engine downloads; what waits draws it in its own place, and nothing else does.
//!
//! What is drawn of it goes from one number told to the next at the pace they come at ([`Pace`]), one for the whole app: a
//! second page asked for meanwhile shows it where the first does. It never goes back, though the download may start again.

use std::time::{Duration, Instant};

use althar_words::words;
use gpui_kit::{App, Context, Global, SharedString, Task};

/// What the engine's coming is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coming {
    /// Being fetched: `got` of `total` bytes.
    Getting { got: u64, total: u64 },
    /// All of it here, and looked over.
    Checking,
    /// Being unpacked: `done` of the archive's `total` bytes.
    Unpacking { done: u64, total: u64 },
}

impl Coming {
    fn share(of: u64, total: u64) -> f32 {
        match total {
            0 => 0.,
            total => (of as f64 / total as f64).min(1.) as f32,
        }
    }

    /// How far it is: from 0 to 1 as it is fetched, and from there to 2 as it is unpacked.
    pub fn along(&self) -> f32 {
        match *self {
            Self::Getting { got, total } => Self::share(got, total),
            Self::Checking => 1.,
            Self::Unpacking { done, total } => 1. + Self::share(done, total),
        }
    }

    /// The percent of what it is at now, and the sentence that says it, for a small place.
    fn words(&self) -> String {
        let said = &words().app.projects.page_view.engine;
        let percent = |share: f32| f64::from((share * 100.).floor());
        match self {
            Self::Unpacking { done, total } => said.unpacking(percent(Self::share(*done, *total))),
            _ => said.downloading(percent(self.along())),
        }
    }
}

/// A number that is told in steps, drawn as one that moves: from where it was drawn to what was told, over as long as the
/// one before took to come. So it moves for as long as more comes, rests where nothing does, and never passes what is so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    from: f32,
    to: f32,
    told: Instant,
    over: Duration,
}

/// The quickest and the slowest a step is drawn. The engine's download is told in a hundred of them, each many seconds from the
/// next on a slow network.
const STEP: (Duration, Duration) = (Duration::from_millis(280), Duration::from_secs(20));
/// How long at most what is left of the way takes, once what comes is another thing: the last of a slow download doesn't hold up
/// the unpacking.
const NEXT: Duration = Duration::from_millis(900);

impl Pace {
    pub fn new(at: f32, now: Instant) -> Pace {
        Pace {
            from: at,
            to: at,
            told: now,
            over: STEP.0,
        }
    }

    /// `to` is so now. Less than was told already is not drawn: it waits there until more is.
    pub fn tell(&mut self, to: f32, now: Instant) {
        self.within(to, now, STEP.1);
    }

    /// [`Pace::tell`], drawn there within `most`.
    fn within(&mut self, to: f32, now: Instant, most: Duration) {
        if to <= self.to {
            return;
        }
        self.from = self.at(now);
        self.over = (now.saturating_duration_since(self.told)).clamp(STEP.0, most);
        self.to = to;
        self.told = now;
    }

    pub fn at(&self, now: Instant) -> f32 {
        let since = now.saturating_duration_since(self.told).as_secs_f32();
        self.from + (self.to - self.from) * (since / self.over.as_secs_f32()).min(1.)
    }

    /// How far it goes in a second, while it moves.
    pub fn speed(&self) -> f32 {
        (self.to - self.from) / self.over.as_secs_f32()
    }

    /// Whether it is where it was told to go.
    pub fn rests(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.told) >= self.over
    }
}

/// How long nothing comes before what waits says so.
pub const STALLED: Duration = Duration::from_secs(12);

/// How the engine stands, for the scene that shows it coming.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stands {
    pub coming: Coming,
    pub pace: Pace,
    /// Nothing has come for a while.
    pub stalled: bool,
    /// What came was no good, and it is fetched again.
    pub again: bool,
}

impl Stands {
    fn new(coming: Coming, now: Instant) -> Stands {
        Stands {
            coming,
            // What was there already, as of a download that carries on, comes up as the rest does.
            pace: {
                let mut pace = Pace::new(0., now);
                pace.tell(coming.along(), now);
                pace
            },
            stalled: false,
            again: false,
        }
    }

    /// All of it here and unpacked: what is left of the way is drawn from where it stands.
    pub fn done(mut self, now: Instant) -> Stands {
        self.tell(Coming::Unpacking { done: 1, total: 1 }, now);
        self
    }

    fn tell(&mut self, coming: Coming, now: Instant) {
        self.again = match coming {
            Coming::Getting { .. } => self.again || coming.along() < self.coming.along(),
            _ => false,
        };
        self.stalled = false;
        let on = std::mem::discriminant(&self.coming) == std::mem::discriminant(&coming);
        self.coming = coming;
        let most = if on { STEP.1 } else { NEXT };
        self.pace.within(coming.along(), now, most);
    }
}

/// How the engine stands; none while nothing downloads.
#[derive(Default)]
struct EngineComing {
    stands: Option<Stands>,
    /// Says that nothing comes any more, unless something does.
    _stalls: Option<Task<()>>,
}

impl Global for EngineComing {}

/// Says how far the engine has come, or, with none, that nothing downloads any more.
pub fn says(coming: Option<Coming>, cx: &mut App) {
    let before = stands(cx);
    if before.map(|stands| stands.coming) == coming {
        return;
    }
    let now = cx.background_executor().now();
    let stands = coming.map(|coming| match before {
        Some(mut stands) => {
            stands.tell(coming, now);
            stands
        }
        None => Stands::new(coming, now),
    });
    let fetched = matches!(coming, Some(Coming::Getting { .. }));
    let _stalls = fetched.then(|| {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(STALLED).await;
            cx.update(|cx| {
                if let Some(stands) = &mut cx.global_mut::<EngineComing>().stands {
                    stands.stalled = true;
                }
            });
        })
    });
    cx.set_global(EngineComing { stands, _stalls });
}

/// How the engine stands, for the scene that shows it coming.
pub fn stands(cx: &App) -> Option<Stands> {
    cx.try_global::<EngineComing>()?.stands
}

/// How far the engine has come, in a sentence, for a small place that waits on it.
pub fn coming(cx: &App) -> Option<SharedString> {
    stands(cx).map(|stands| stands.coming.words().into())
}

/// Has what waits on the engine drawn again as it comes, for as long as it is there.
pub fn follow<T: 'static>(cx: &mut Context<T>) {
    cx.observe_global::<EngineComing>(|_, cx| cx.notify())
        .detach();
}

/// Why the engine isn't there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    Network,
    Damaged,
    Disk,
    Start,
    Unsupported,
}

impl Away {
    pub const ALL: [Away; 5] = [
        Away::Network,
        Away::Damaged,
        Away::Disk,
        Away::Start,
        Away::Unsupported,
    ];

    /// The sentence that says it, as whoever asked for a page hears it.
    pub fn words(self) -> &'static str {
        let said = &words().app.projects.page_view.engine;
        match self {
            Self::Network => said.network,
            Self::Damaged => said.checksum,
            Self::Disk => said.disk,
            Self::Start => said.start,
            Self::Unsupported => said.unsupported,
        }
    }

    /// Which one `why` says, where a page didn't open for want of the engine.
    pub fn said(why: &str) -> Option<Away> {
        Self::ALL.into_iter().find(|away| away.words() == why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(from: Instant, ms: u64) -> Instant {
        from + Duration::from_millis(ms)
    }

    #[test]
    fn a_number_told_in_steps_moves_between_them_and_never_passes_what_is_so() {
        let t = Instant::now();
        let mut pace = Pace::new(0., t);
        pace.tell(0.1, after(t, 1000));
        assert_eq!(pace.at(after(t, 1000)), 0.);
        assert!((pace.at(after(t, 1500)) - 0.05).abs() < 1e-3);
        assert_eq!(pace.at(after(t, 9000)), 0.1);
        assert!(pace.rests(after(t, 2000)) && !pace.rests(after(t, 1900)));
        // Told more half way: on from where it is drawn.
        pace.tell(0.3, after(t, 1500));
        assert!((pace.at(after(t, 1500)) - 0.05).abs() < 1e-3);
        assert_eq!(pace.at(after(t, 9000)), 0.3);
    }

    #[test]
    fn it_never_goes_back() {
        let t = Instant::now();
        let mut stands = Stands::new(Coming::Getting { got: 0, total: 100 }, t);
        let mut last = 0.;
        let told = [
            (
                300,
                Coming::Getting {
                    got: 40,
                    total: 100,
                },
            ),
            (
                600,
                Coming::Getting {
                    got: 100,
                    total: 100,
                },
            ),
            (700, Coming::Checking),
            // Damaged: fetched again, from nothing.
            (900, Coming::Getting { got: 0, total: 100 }),
            (
                1500,
                Coming::Getting {
                    got: 80,
                    total: 100,
                },
            ),
            (
                2000,
                Coming::Unpacking {
                    done: 10,
                    total: 100,
                },
            ),
            (
                2100,
                Coming::Unpacking {
                    done: 100,
                    total: 100,
                },
            ),
        ];
        for ms in 0..5000 {
            if let Some((_, coming)) = told.iter().find(|(at, _)| *at == ms) {
                stands.tell(*coming, after(t, ms));
                assert_eq!(stands.again, (900..2000).contains(&ms), "at {ms}");
            }
            let at = stands.pace.at(after(t, ms));
            assert!(at >= last, "at {ms}: {at} after {last}");
            last = at;
        }
        assert_eq!(last, 2.);
    }

    #[test]
    fn a_download_with_no_size_yet_has_come_nowhere() {
        assert_eq!(Coming::Getting { got: 0, total: 0 }.along(), 0.);
        assert_eq!(Coming::Checking.along(), 1.);
        assert_eq!(Coming::Unpacking { done: 5, total: 10 }.along(), 1.5);
    }

    #[test]
    fn each_reason_is_known_by_its_words() {
        for away in Away::ALL {
            assert_eq!(Away::said(away.words()), Some(away));
        }
        assert_eq!(Away::said("Files on this computer don’t open here."), None);
    }
}
