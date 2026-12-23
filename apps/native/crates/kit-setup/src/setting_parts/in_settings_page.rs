//! Whether a setting is drawn on a settings page (`SettingsLayout`), where its section's rows sit on a white panel of
//! their own, or somewhere that gives them its own frame, as an opened module of the Control Center does.

use std::rc::Rc;

use althar_kit::primitives::{Provide, provided};
use gpui_kit::{IntoElement, ScrollHandle, point, px};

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

/// Back to the settings page's top, where what is drawn is on one.
pub(super) fn to_the_top() {
    if let Some(scroll) = provided::<InSettingsPage>().and_then(|page| page.scroll.clone()) {
        scroll.set_offset(point(px(0.), px(0.)));
    }
}
