//! Light or dark, as the window's scheme says (`shared/window/scheme.ts`). The main process sets the system's theme by
//! Settings › Appearance (light, dark, or as the system is), and the window's scheme follows it, so the window only has
//! to follow that. Set before anything draws, so the first frame is already in the right scheme, and kept while the
//! scheme changes.

/// The window's scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

/// Where the scheme comes from: `prefers-color-scheme: dark` in the renderer, the system's appearance here.
pub trait SchemeSource {
    fn dark(&self) -> bool;
    /// Calls `listener` with whether it is dark as the scheme changes, until the returned function is called.
    fn on_change(&self, listener: Box<dyn Fn(bool)>) -> Box<dyn FnOnce()>;
}

fn theme_of(dark: bool) -> Theme {
    if dark { Theme::Dark } else { Theme::Light }
}

/// Follows the scheme: `set` takes it at once and as it turns; returns what stops it.
pub fn follow_scheme(
    source: &dyn SchemeSource,
    set: impl Fn(Theme) + 'static,
) -> Box<dyn FnOnce()> {
    set(theme_of(source.dark()));
    source.on_change(Box::new(move |dark| set(theme_of(dark))))
}
