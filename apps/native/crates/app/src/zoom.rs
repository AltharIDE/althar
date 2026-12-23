//! Text zoom (Cmd/Ctrl + 0, +, −), as Electron's View menu zooms the page (its `resetZoom`, `zoomIn` and `zoomOut`
//! roles): through Chromium's preset steps, from 25% to 500%, the same for every window of Althar's, as Chromium keeps
//! one zoom for every page of the same origin.
//!
//! Chromium's zoom makes a CSS pixel bigger, so the page lays out in fewer of them: here the window is laid out at its
//! size divided by the zoom and painted scaled by it from its top left (GPUI's paint scale, which maps the pointer
//! back), which is the same picture, text shaped at the size it is drawn.
//!
//! Kept with what the window keeps, as Chromium remembers a zoom for the origin in the profile, so it opens zoomed as it
//! was left.

use std::cell::Cell;
use std::rc::Rc;

use crate::chrome::with_edges;
use althar_window::state::Saved;
use althar_window::views::Frame;
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div, point, scaled,
};

/// Chromium's preset zoom factors (`kPresetZoomFactors`), the steps zooming in and out goes through.
pub const STEPS: [f32; 17] = [
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    0.75,
    0.8,
    0.9,
    1.0,
    1.1,
    1.25,
    1.5,
    1.75,
    2.0,
    2.5,
    3.0,
    4.0,
    5.0,
];

/// What the window keeps it under.
const KEPT: &str = "althar.zoom";

/// The zoom as it was left: one of the steps, or 100% where none is kept.
pub fn kept(saved: &Saved) -> f32 {
    let zoom = saved.get_json::<f32>(KEPT);
    let step = |zoom: f32| STEPS.into_iter().find(|step| (step - zoom).abs() < 0.001);
    zoom.and_then(step).unwrap_or(1.0)
}

/// Keeps it for the next launch.
pub fn keep(saved: &Saved, zoom: f32) {
    match (zoom - 1.0).abs() < f32::EPSILON {
        true => saved.remove(KEPT),
        false => saved.set_json(KEPT, &zoom),
    }
}

/// Keeps the zoom the Electron app was left at, for a person who has just moved from it: the nearest step to it.
pub fn moved(saved: &Saved, was: f64) {
    let far = |step: f32| (f64::from(step) - was).abs();
    if let Some(step) = STEPS.into_iter().min_by(|a, b| far(*a).total_cmp(&far(*b))) {
        keep(saved, step);
    }
}

/// A change of zoom, as the menu asks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    Reset,
    In,
    Out,
}

/// The zoom after `change` from `now`: the next step up or down, staying at the ends, or 100%.
pub fn zoomed(now: f32, change: Zoom) -> f32 {
    const CLOSE: f32 = 0.001;
    match change {
        Zoom::Reset => 1.0,
        Zoom::In => STEPS
            .iter()
            .copied()
            .find(|step| *step > now + CLOSE)
            .unwrap_or(STEPS[STEPS.len() - 1]),
        Zoom::Out => STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < now - CLOSE)
            .unwrap_or(STEPS[0]),
    }
}

/// The OS window's root: its frame, laid out at the window's size divided by the zoom and painted scaled by it.
pub struct Zoomed {
    pub frame: Entity<Frame>,
    zoom: Rc<Cell<f32>>,
    /// The system draws the window's frame, and resizes it by that.
    framed: bool,
}

impl Zoomed {
    pub fn new(frame: Entity<Frame>, zoom: Rc<Cell<f32>>, framed: bool) -> Zoomed {
        Zoomed {
            frame,
            zoom,
            framed,
        }
    }
}

impl Render for Zoomed {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Zoomed>) -> impl IntoElement {
        let zoom = self.zoom.get();
        if (zoom - 1.0).abs() < f32::EPSILON {
            return with_edges(
                div().size_full().child(self.frame.clone()),
                self.framed,
                window,
            );
        }
        let size = window.viewport_size();
        with_edges(
            div().size_full().child(
                div().w(size.width / zoom).h(size.height / zoom).child(
                    scaled(self.frame.clone(), zoom)
                        .origin(point(0.0, 0.0))
                        .zoom(),
                ),
            ),
            self.framed,
            window,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_through_chromiums_steps_and_stays_at_their_ends() {
        assert_eq!(zoomed(1.0, Zoom::In), 1.1);
        assert_eq!(zoomed(1.1, Zoom::In), 1.25);
        assert_eq!(zoomed(1.0, Zoom::Out), 0.9);
        assert_eq!(zoomed(0.9, Zoom::Out), 0.8);
        assert_eq!(zoomed(5.0, Zoom::In), 5.0);
        assert_eq!(zoomed(0.25, Zoom::Out), 0.25);
        assert_eq!(zoomed(2.5, Zoom::Reset), 1.0);
        // A zoom between steps goes to the next one either way.
        assert_eq!(zoomed(1.2, Zoom::In), 1.25);
        assert_eq!(zoomed(1.2, Zoom::Out), 1.1);
    }

    #[test]
    fn opens_zoomed_as_it_was_left() {
        let saved = Saved::in_memory();
        assert_eq!(kept(&saved), 1.0);
        for zoom in STEPS {
            keep(&saved, zoom);
            assert_eq!(kept(&saved), zoom);
        }
        saved.set(KEPT, "12");
        assert_eq!(kept(&saved), 1.0);
        keep(&saved, 1.0);
        assert_eq!(saved.get(KEPT), None);
        // From Electron, whose menu goes by half levels: 109.5%, 120%.
        moved(&saved, 1.2_f64.sqrt());
        assert_eq!(kept(&saved), 1.1);
        moved(&saved, 1.2);
        assert_eq!(kept(&saved), 1.25);
        moved(&saved, 1.0);
        assert_eq!(saved.get(KEPT), None);
    }
}
