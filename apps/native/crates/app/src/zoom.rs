//! Text zoom (Cmd/Ctrl + 0, +, −), as Electron's View menu zooms the page (its `resetZoom`, `zoomIn` and `zoomOut`
//! roles): by half a level of Chromium's, each level a fifth bigger than the one before (110%, 120%, 131%), from 25% to
//! 500%; a workspace elsewhere has a zoom of its own, as its window had a storage of its own.
//!
//! Chromium's zoom makes a CSS pixel bigger, so the page lays out in fewer of them: so does GPUI's of a window
//! (`Window::set_page_zoom`).
//!
//! Kept with what the workspace's window keeps, as Chromium remembers a zoom for the origin in the profile, so it opens
//! zoomed as it was left.

use althar_window::state::Saved;

/// The least and the most Chromium zooms a page.
const LEAST: f32 = 0.25;
const MOST: f32 = 5.0;

/// What a level is times the one before.
const LEVEL: f32 = 1.2;

/// What the window keeps it under.
const KEPT: &str = "althar.zoom";

/// The zoom as it was left, or 100% where none is kept.
pub fn kept(saved: &Saved) -> f32 {
    let zoom = saved.get_json::<f32>(KEPT);
    zoom.filter(|zoom| (LEAST..=MOST).contains(zoom))
        .unwrap_or(1.0)
}

/// Keeps it for the next launch.
pub fn keep(saved: &Saved, zoom: f32) {
    match (zoom - 1.0).abs() < 0.001 {
        true => saved.remove(KEPT),
        false => saved.set_json(KEPT, &zoom),
    }
}

/// Keeps the zoom the Electron app was left at, for a person who has just moved from it.
pub fn moved(saved: &Saved, was: f64) {
    keep(saved, (was as f32).clamp(LEAST, MOST));
}

/// A change of zoom, as the menu asks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    Reset,
    In,
    Out,
}

/// The zoom after `change` from `now`: half a level up or down, staying at the ends, or 100%.
pub fn zoomed(now: f32, change: Zoom) -> f32 {
    // To the hundredth of a level: up and down again comes back to where it was.
    let level = (now.log(LEVEL) * 100.).round() / 100.;
    let level = match change {
        Zoom::Reset => 0.,
        Zoom::In => level + 0.5,
        Zoom::Out => level - 0.5,
    };
    LEVEL.powf(level).clamp(LEAST, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_by_half_a_level_and_stays_at_the_ends() {
        let near = |zoom: f32, wanted: f32| assert!((zoom - wanted).abs() < 0.001, "{zoom}");
        near(zoomed(1.0, Zoom::In), 1.0954);
        near(zoomed(zoomed(1.0, Zoom::In), Zoom::In), 1.2);
        near(zoomed(1.2, Zoom::In), 1.3145);
        near(zoomed(1.0, Zoom::Out), 0.9129);
        assert_eq!(zoomed(zoomed(1.0, Zoom::In), Zoom::Out), 1.0);
        assert_eq!(zoomed(5.0, Zoom::In), 5.0);
        assert_eq!(zoomed(0.25, Zoom::Out), 0.25);
        assert_eq!(zoomed(2.5, Zoom::Reset), 1.0);
    }

    #[test]
    fn opens_zoomed_as_it_was_left_each_workspace_as_its_own() {
        let saved = Saved::in_memory();
        assert_eq!(kept(&saved), 1.0);
        let zoom = zoomed(1.0, Zoom::In);
        keep(&saved, zoom);
        assert_eq!(kept(&saved), zoom);
        assert_eq!(kept(&saved.of_workspace("w1")), 1.0);
        for damaged in ["12", "0", "\"big\""] {
            saved.set(KEPT, damaged);
            assert_eq!(kept(&saved), 1.0);
        }
        keep(&saved, 1.0);
        assert_eq!(saved.get(KEPT), None);
        // From Electron, as it was there.
        moved(&saved, 1.2);
        assert_eq!(kept(&saved), 1.2);
        moved(&saved, 1.0);
        assert_eq!(saved.get(KEPT), None);
    }
}
