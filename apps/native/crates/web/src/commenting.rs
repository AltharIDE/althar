//! The person pointing at a page beside the conversation to comment on it (pages.ts's `point`, `stopPointing`, `find` and
//! `pins`): the element they press, where it shows and a picture of it; the element found again as a comment is opened; and
//! the pins of the comments made on the page, drawn by the in-page driver wherever they are found.
//!
//! Each asks the page and waits for it, so each is called off the window's thread; pointing waits as long as the person
//! takes.

use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::addresses::{FrameKind, refusal_of, sign_in_of};
use crate::agent::Agent;
use crate::beside::{Beside, arrived, locked};
use crate::devices::{Viewport, device_of};
use crate::picked::{BoxRect, CROP_MARGIN, CROP_TALLEST, Picked, crop_of, picked_of, scaled};
use crate::web::Holding;

/// How long the person may take to press something: past it, pointing lets go.
const POINTS_FOR: Duration = Duration::from_secs(60 * 60);
/// How long the page may take over anything else it is asked.
const ANSWERS: Duration = Duration::from_secs(5);
/// How long a picture may take to come.
const PICTURED: Duration = Duration::from_secs(10);
/// The widest an element's picture is, in pixels: a wider one is made smaller (pages.ts's `CROP_WIDEST`).
const CROP_WIDEST: f64 = 1_600.0;

/// An element pointed at on a page.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointed {
    pub picked: Picked,
    /// Where it shows in the page's view, in points.
    pub at: BoxRect,
    /// A picture of it, a PNG; none where the page can't give one, never without the comment.
    pub crop: Option<Vec<u8>>,
    pub address: String,
    pub viewport: Viewport,
}

/// A comment's pin: its number in the composer, its element, and the page it was made on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagePin {
    pub n: u32,
    pub selector: String,
    pub address: String,
}

/// Which of the pins were found on the page as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    pub address: String,
    pub found: Vec<u32>,
}

/// What the person says with a key while they point: to stop, to point at what holds the element or back at what it
/// holds, or to take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointing {
    Stop,
    Widen,
    Narrow,
    Take,
}

impl Pointing {
    /// Its name in the page's overlay.
    fn method(self) -> &'static str {
        match self {
            Pointing::Stop => "stop",
            Pointing::Widen => "widen",
            Pointing::Narrow => "narrow",
            Pointing::Take => "take",
        }
    }
}

impl Beside {
    fn touches(&self, owner: &str, on: bool) {
        let Some((page, standing)) = self.held(owner) else {
            return;
        };
        let mobile = device_of(locked(&standing).viewport).is_some_and(|device| device.mobile);
        if let Some(devtools) = self.web().devtools(page).filter(|_| mobile) {
            let params = if on {
                json!({ "enabled": true, "configuration": "mobile" })
            } else {
                json!({ "enabled": false })
            };
            let _ = devtools.call("Emulation.setEmitTouchEventsForMouse", params, PICTURED);
        }
    }

    /// Points at the owner's page: the element the person presses; none where they stopped, or it is pointed at already.
    pub fn person_point(&self, owner: &str) -> Option<Pointed> {
        self.person_points_with(owner, self.holds(owner))
    }

    /// Holds back what the person does in the owner's page: taken as they ask to point, so a press they make at once, before
    /// the page points, picks what it lands on and isn't the page's.
    pub fn holds(&self, owner: &str) -> Option<Holding> {
        self.page_of(owner).map(|page| self.web().holds(page))
    }

    /// Points as [`Beside::person_point`] does, letting what was held back go once the page points, or can't.
    pub fn person_points_with(&self, owner: &str, holding: Option<Holding>) -> Option<Pointed> {
        let (page, standing) = self.held(owner)?;
        {
            let mut standing = locked(&standing);
            if standing.pointing {
                return None;
            }
            standing.pointing = true;
        }
        self.changed(owner);
        // The person's press picks the element: not a finger's on a phone's viewport.
        self.touches(owner, false);
        let picked = self.web().devtools(page).and_then(|devtools| {
            let agent = Agent::new(&devtools, self.overlay(), self.mac());
            let said = (agent.overlay_at("point", POINTS_FOR, move || drop(holding))).ok()?;
            picked_of(&said)
        });
        let pointed = picked.and_then(|picked| self.pictured(owner, picked));
        locked(&standing).pointing = false;
        self.touches(owner, true);
        self.changed(owner);
        pointed
    }

    /// Stops pointing, as Escape on the page does.
    pub fn person_stop_pointing(&self, owner: &str) {
        self.person_points(owner, Pointing::Stop);
    }

    /// What a key says while the person points: nothing once they no longer are.
    pub fn person_points(&self, owner: &str, says: Pointing) {
        let Some((page, standing)) = self.held(owner) else {
            return;
        };
        if locked(&standing).pointing {
            self.asks(page, says.method(), &[]);
        }
    }

    fn asks(&self, page: crate::protocol::PageId, method: &str, args: &[Value]) -> Option<Value> {
        let devtools = self.web().devtools(page)?;
        let agent = Agent::new(&devtools, self.overlay(), self.mac());
        agent.ask_overlay(method, args, ANSWERS).ok()
    }

    /// An element found again, brought into view: going back to its page first where it is elsewhere. None where it is no
    /// longer there.
    pub fn person_find(&self, owner: &str, selector: &str, address: &str) -> Option<Pointed> {
        let (page, standing) = self.held(owner)?;
        let (here, loads) = {
            let standing = locked(&standing);
            (standing.url.clone(), standing.loads)
        };
        if here != address {
            if refusal_of(address, FrameKind::Top).is_some() || sign_in_of(address).is_some() {
                return None;
            }
            self.go(owner, page, address);
            arrived(&standing, loads);
            if locked(&standing).url != address {
                return None;
            }
        }
        let said = self.asks(page, "find", &[json!(selector)])?;
        self.pictured(owner, picked_of(&said)?)
    }

    /// Draws the pins of the comments made on the page as it is now, and says which it found.
    pub fn person_pins(&self, owner: &str, pins: &[PagePin]) -> Option<Pinned> {
        let (page, standing) = self.held(owner)?;
        let address = locked(&standing).url.clone();
        let shown: Vec<Value> = pins
            .iter()
            .filter(|pin| pin.address == address)
            .map(|pin| json!({ "n": pin.n, "selector": pin.selector }))
            .collect();
        {
            let mut standing = locked(&standing);
            if shown.is_empty() && !standing.pinned {
                return None;
            }
            standing.pinned = !shown.is_empty();
        }
        let found = self.asks(page, "pins", &[json!(shown)])?;
        // The page went elsewhere meanwhile: what was found was of the one before.
        (locked(&standing).url == address).then(|| Pinned {
            address,
            found: found
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|n| u32::try_from(n.as_u64()?).ok())
                .collect(),
        })
    }

    fn pictured(&self, owner: &str, picked: Picked) -> Option<Pointed> {
        let (page, standing) = self.held(owner)?;
        let (address, viewport, scale) = {
            let standing = locked(&standing);
            (standing.url.clone(), standing.viewport, standing.scale)
        };
        let clip = crop_of(picked.rect, picked.page, CROP_MARGIN, CROP_TALLEST);
        let crop = clip.zip(self.web().devtools(page)).and_then(|(clip, devtools)| {
            // Where the person has scrolled to: a clip is the document's, the element's place the view's.
            let metrics = devtools.call("Page.getLayoutMetrics", json!({}), PICTURED).ok()?;
            let view = &metrics["cssVisualViewport"];
            let (x, y) = (
                view["pageX"].as_f64().unwrap_or(0.0),
                view["pageY"].as_f64().unwrap_or(0.0),
            );
            let ratio = (metrics["visualViewport"]["clientWidth"].as_f64())
                .zip(view["clientWidth"].as_f64())
                .map_or(1.0, |(drawn, laid)| drawn / laid.max(1.0));
            let shot = devtools.call(
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "clip": {
                        "x": clip.x + x, "y": clip.y + y, "width": clip.width, "height": clip.height,
                        "scale": (CROP_WIDEST / (clip.width * ratio)).min(1.0),
                    },
                }),
                PICTURED,
            );
            let shot = shot.ok()?;
            let png = base64::engine::general_purpose::STANDARD.decode(shot["data"].as_str()?);
            png.ok()
        });
        Some(Pointed {
            at: scaled(picked.rect, scale),
            crop,
            address,
            viewport,
            picked,
        })
    }
}
