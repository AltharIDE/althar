//! A place that waits for the browser engine the first time: what stands there from when the engine is asked for until the
//! page it is for first draws, as one scene ([`EngineScene`]): the engine coming, the page made, its window opened out into
//! the place; or why it didn't come.

use std::time::Instant;

use althar_kit::engine::{self, Away, Stands};
use althar_kit_browser::{EngineScene, OPENS};
use gpui_kit::{App, Window};

/// What the place waits at.
#[derive(Clone, Copy, Debug)]
enum At {
    Coming(Stands),
    Opening(Instant),
}

#[derive(Default)]
pub(crate) struct Waiting(Option<At>);

/// How the place stands as it is drawn.
pub(crate) struct Place<'a> {
    /// It waits for the engine now: what it is for isn't there.
    pub waits: bool,
    /// What it is for has something to show: the page's first frame, or a line that says why there is none.
    pub shows: bool,
    /// Why it isn't there, in words.
    pub failed: Option<&'a str>,
}

impl Waiting {
    /// The scene as it stands now, where there is one.
    pub fn draw(
        &mut self,
        id: &'static str,
        place: Place,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<EngineScene> {
        let now = cx.background_executor().now();
        if let Some(why) = place.failed {
            self.0 = None;
            return Away::said(why).map(|away| EngineScene::away(id, away));
        }
        match self.moves(&place, engine::stands(cx), now)? {
            At::Coming(stands) => Some(EngineScene::coming(id, stands)),
            At::Opening(since) => {
                let along = now.saturating_duration_since(since).as_secs_f32();
                window.request_animation_frame();
                Some(EngineScene::opening(id, along / OPENS.as_secs_f32()))
            }
        }
    }

    /// Where it is at `now`, the engine standing as `engine` says; none once nothing waits.
    fn moves(&mut self, place: &Place, engine: Option<Stands>, now: Instant) -> Option<At> {
        self.0 = match (self.0, engine) {
            (Some(At::Coming(_)), _) if place.shows => Some(At::Opening(now)),
            (Some(At::Opening(since)), _) => {
                (now.saturating_duration_since(since) < OPENS).then_some(At::Opening(since))
            }
            (_, Some(stands)) if place.waits && !place.shows => Some(At::Coming(stands)),
            // It is here, and the page isn't yet: made whole meanwhile.
            (Some(At::Coming(stands)), None) => Some(At::Coming(stands.done(now))),
            (Some(At::Coming(stands)), _) => Some(At::Coming(stands)),
            (None, _) => None,
        };
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use althar_kit::engine::{Coming, Pace};

    use super::*;

    fn stands(along: f32, now: Instant) -> Stands {
        Stands {
            coming: Coming::Getting {
                got: (along * 100.) as u64,
                total: 100,
            },
            pace: Pace::new(along, now),
            stalled: false,
            again: false,
        }
    }

    const WAITS: Place = Place {
        waits: true,
        shows: false,
        failed: None,
    };
    const GOES: Place = Place {
        waits: false,
        shows: false,
        failed: None,
    };
    const SHOWS: Place = Place {
        waits: false,
        shows: true,
        failed: None,
    };

    #[test]
    fn it_stands_until_the_page_draws_and_then_opens_out_and_is_gone() {
        let t = Instant::now();
        let mut waiting = Waiting::default();
        assert!(waiting.moves(&WAITS, None, t).is_none(), "nothing comes");
        assert!(matches!(
            waiting.moves(&WAITS, Some(stands(0.4, t)), t),
            Some(At::Coming(_))
        ));
        // The engine is here, the page not yet: the drawing is made whole meanwhile.
        let Some(At::Coming(now)) = waiting.moves(&GOES, None, t) else {
            panic!("it stands still");
        };
        assert_eq!(now.pace.at(t + Duration::from_secs(5)), 2.);
        assert!(matches!(
            waiting.moves(&SHOWS, None, t),
            Some(At::Opening(_))
        ));
        assert!(waiting.moves(&SHOWS, None, t + OPENS / 2).is_some());
        assert!(waiting.moves(&SHOWS, None, t + OPENS).is_none());
        assert!(waiting.moves(&SHOWS, None, t + OPENS * 2).is_none());
    }

    #[test]
    fn a_page_that_is_there_never_stands_behind_it() {
        let t = Instant::now();
        let mut waiting = Waiting::default();
        // Another page's engine comes while this one shows, as one opened again does.
        assert!(waiting.moves(&SHOWS, Some(stands(0.4, t)), t).is_none());
        assert!(waiting.moves(&GOES, Some(stands(0.4, t)), t).is_none());
    }
}
