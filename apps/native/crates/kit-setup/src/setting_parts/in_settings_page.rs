//! Whether a setting is drawn on a settings page (`SettingsLayout`), where its section's rows sit on a white panel of
//! their own, or somewhere that gives them its own frame, as an opened module of the Control Center does.

use std::rc::Rc;

use althar_kit::primitives::{Provide, provided};
use gpui_kit::IntoElement;

/// What `SettingsLayout` gives the parts on its page, as the web's `InSettingsPage` context does.
pub struct InSettingsPage;

impl InSettingsPage {
    /// `child`, on a settings page.
    pub fn provide(child: impl IntoElement) -> Provide {
        Provide::new(Rc::new(InSettingsPage), child)
    }
}

/// True on a settings page: the settings system draws its parts. Read as a part renders.
pub fn in_settings_page() -> bool {
    provided::<InSettingsPage>().is_some()
}
