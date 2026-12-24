//! Whether a setting is drawn on a settings page (`SettingsLayout`), where its section's rows sit on a white panel of
//! their own, or somewhere that gives them its own frame, as an opened module of the Control Center does.

use std::rc::Rc;

use althar_kit::primitives::{Provide, provided};
use gpui_kit::{Bounds, IntoElement, Pixels, ScrollHandle, point, px};

/// What `SettingsLayout` gives the parts on its page, as the web's `InSettingsPage` context does.
#[derive(Default)]
pub struct InSettingsPage {
    /// What scrolls the page; none where a setting is drawn on one without its layout.
    scroll: Option<ScrollHandle>,
}

impl InSettingsPage {
    /// `child`, on a settings page.
    pub fn provide(child: impl IntoElement) -> Provide {
        Provide::new(Rc::new(InSettingsPage::default()), child)
    }

    /// `child`, on the settings page that `scroll` scrolls.
    pub fn scrolled(scroll: ScrollHandle, child: impl IntoElement) -> Provide {
        let page = InSettingsPage {
            scroll: Some(scroll),
        };
        Provide::new(Rc::new(page), child)
    }
}

/// True on a settings page: the settings system draws its parts. Read as a part renders.
pub fn in_settings_page() -> bool {
    provided::<InSettingsPage>().is_some()
}

/// Set round what `SettingsLayout` draws, which is in the page's `<main>` and `<section>`.
pub(crate) struct InSection;

/// Whether what is drawn is inside a page's section, where a `<header>` isn't a banner, as Chromium's tree has it: a
/// part only told it is on a settings page (`InSettingsPage`) isn't inside one.
pub(crate) fn in_section() -> bool {
    provided::<InSection>().is_some()
}

/// What scrolls the settings page what is drawn is on, to bring a part into view. Read as a part renders.
pub fn page_scroll() -> Option<ScrollHandle> {
    provided::<InSettingsPage>().and_then(|page| page.scroll.clone())
}

/// How far a page is to be scrolled on from where it is for what is `tall`, its top `from` under the top of the `view`, to
/// come into it, as a browser's `scrollIntoView({ block: 'nearest' })` does: by its nearest edge where some of it is out of
/// sight, by its top where it is taller than the view, and not where it is in it already or fills it.
fn nearest(from: f32, tall: f32, view: f32) -> f32 {
    let past = from + tall - view;
    match (from < 0., past > 0.) {
        (true, true) | (false, false) => 0.,
        // Its nearest edge is the one that takes the page the less far.
        (true, false) => from.max(past),
        (false, true) => from.min(past),
    }
}

/// Brings what stands at `bounds` into view on the settings page `scroll` scrolls, clear of its top by `margin`.
pub(super) fn into_view(scroll: &ScrollHandle, bounds: Bounds<Pixels>, margin: f32) {
    let page = scroll.bounds();
    let from = f32::from(bounds.top() - page.top()) - margin;
    let on = nearest(
        from,
        f32::from(bounds.size.height) + margin,
        f32::from(page.size.height),
    );
    if on != 0. {
        let at = scroll.offset();
        scroll.set_offset(point(at.x, at.y - px(on)));
    }
}

#[cfg(test)]
mod tests {
    use super::nearest;

    #[test]
    fn nearest_brings_as_little_as_shows_it() {
        // In view, or filling it: left.
        assert_eq!(nearest(10., 100., 500.), 0.);
        assert_eq!(nearest(-10., 600., 500.), 0.);
        // Past the foot, by what is past it; taller than the view, by its top.
        assert_eq!(nearest(450., 100., 500.), 50.);
        assert_eq!(nearest(56., 800., 500.), 56.);
        // Over the top, by its top; taller than the view, by its foot.
        assert_eq!(nearest(-40., 100., 500.), -40.);
        assert_eq!(nearest(-700., 800., 500.), -400.);
    }
}
