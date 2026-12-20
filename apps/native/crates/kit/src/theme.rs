//! The theme the window shows: the kit's tokens on paper (`tokens.css`) or at night (`dark.css`), read whole. A part
//! names roles (`chip`, `line`, `kbd_ink`), never a theme, as the web kit's modules do (packages/ui/ARCHITECTURE.md,
//! "Two themes, one set of names"); switching the theme sets it for every window at once and draws them again, as the
//! root's `data-theme` does for the web kit (`lib/dom/theme.ts`).

use althar_tokens as tokens;
use gpui_kit::{App, Global, Hsla, Rgba, WindowAppearance};

/// Which of the kit's two themes shows: Storybook's Light and Dark, the app's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Appearance {
    Light,
    Dark,
}

impl Appearance {
    /// The tokens of this theme.
    pub fn tokens(self) -> &'static tokens::Theme {
        match self {
            Appearance::Light => &tokens::Theme::LIGHT,
            Appearance::Dark => &tokens::Theme::DARK,
        }
    }

    /// The theme for what the system shows, for a window that follows it.
    pub fn of(system: WindowAppearance) -> Appearance {
        match system {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        }
    }

    /// As the gallery and Storybook's toolbar name it: `light` or `dark`.
    pub fn name(self) -> &'static str {
        match self {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }
}

/// The theme every window shows, kept as a global so a part reads it while it draws (`cx.theme()`).
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub appearance: Appearance,
    /// The theme's tokens: every colour and look that differs at night, by its role's name.
    pub tokens: &'static tokens::Theme,
}

impl Global for Theme {}

impl Theme {
    /// Shows `appearance` in every window, from their next frame.
    pub fn set(appearance: Appearance, cx: &mut App) {
        cx.set_global(Theme {
            appearance,
            tokens: appearance.tokens(),
        });
        cx.refresh_windows();
    }
}

/// The theme showing, from anything that holds the app.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// A token's colour as GPUI paints it: the same sRGB channels, not premultiplied, as CSS writes them.
pub fn colour(colour: tokens::Rgba) -> Hsla {
    Rgba {
        r: colour.r,
        g: colour.g,
        b: colour.b,
        a: colour.a,
    }
    .into()
}

/// `color-mix(in srgb, <colour> <share>, transparent)`: the colour itself, at `share` of its alpha. Mixing with
/// transparent in a premultiplied space keeps the channels and scales only the alpha, so this is exact.
pub fn wash(colour: Hsla, share: f32) -> Hsla {
    colour.opacity(share)
}
