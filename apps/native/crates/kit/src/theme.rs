//! The theme the window shows: the kit's tokens on paper (`tokens.css`) or at night (`dark.css`), read whole. A part
//! names roles (`chip`, `line`, `kbd_ink`), never a theme, as the web kit's modules do (packages/ui/ARCHITECTURE.md,
//! "Two themes, one set of names"); switching the theme sets it for every window at once and draws them again, as the
//! root's `data-theme` does for the web kit (`lib/dom/theme.ts`).

mod contrast;

pub use contrast::Contrast;

use althar_tokens as tokens;
use gpui_kit::{
    App, Global, Hsla, Rgba, ScrollbarColor, ScrollbarLook, ScrollbarSize, Scrollbars,
    WindowAppearance, transparent_black,
};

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

/// Colours laid over both themes' own, each by its token's CSS name, as a sheet after the kit's lays them (the system's
/// accent over Althar's violet).
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub light: Vec<(&'static str, String)>,
    pub dark: Vec<(&'static str, String)>,
}

/// What is laid over the themes now, and each it was: a theme lives as long as the app, so one laid again is taken up
/// again rather than made again.
#[derive(Default)]
struct Over {
    made: Vec<(Laid, [&'static tokens::Theme; 2])>,
    now: Option<usize>,
    /// The person's contrast theme, over everything else, and each it was; and what shows once it is gone.
    contrasts: Vec<(Contrast, [&'static tokens::Theme; 2])>,
    contrast: Option<usize>,
    asked: Option<Appearance>,
}

impl Global for Over {}

/// A theme with colours laid over its own, each as the theme itself has its tokens.
fn laid_over(theme: &'static tokens::Theme, colours: &[(&'static str, String)]) -> tokens::Theme {
    let mut over = *theme;
    for (name, written) in colours {
        if let Some(read) = crate::css::value::colour_in(written, theme) {
            over.set(name, tokens::Value::Colour(read));
        }
    }
    over
}

impl Theme {
    /// Shows `appearance` in every window, from their next frame.
    pub fn set(appearance: Appearance, cx: &mut App) {
        let over = cx.default_global::<Over>();
        over.asked = Some(appearance);
        if let Some(at) = over.contrast {
            let (contrast, themes) = &over.contrasts[at];
            let (appearance, tokens) = match contrast.dark() {
                true => (Appearance::Dark, themes[1]),
                false => (Appearance::Light, themes[0]),
            };
            return Theme::show(Theme { appearance, tokens }, cx);
        }
        let tokens = match over.now {
            Some(at) => match appearance {
                Appearance::Light => over.made[at].1[0],
                Appearance::Dark => over.made[at].1[1],
            },
            None => appearance.tokens(),
        };
        Theme::show(Theme { appearance, tokens }, cx);
    }

    fn show(theme: Theme, cx: &mut App) {
        cx.set_global(theme);
        dress_scrollbars(cx);
        // What a part kept from frame to frame is drawn in, the theme among it.
        crate::css::kept::init(cx);
        cx.refresh_windows();
    }

    /// Lays colours over both themes, or takes away what was laid, in every window from their next frame.
    pub fn lay(laid: Option<Laid>, cx: &mut App) {
        let over = cx.default_global::<Over>();
        let now = laid.map(|laid| {
            if let Some(at) = over.made.iter().position(|(made, _)| *made == laid) {
                return at;
            }
            let made = [
                (&tokens::Theme::LIGHT, &laid.light),
                (&tokens::Theme::DARK, &laid.dark),
            ]
            .map(|(theme, colours)| &*Box::leak(Box::new(laid_over(theme, colours))));
            over.made.push((laid, made));
            over.made.len() - 1
        });
        if over.now == now {
            return;
        }
        over.now = now;
        Theme::set_again(cx);
    }

    /// Shows everything in the colours of the person's contrast theme, light or dark as it is, over what they chose here;
    /// or as they chose once it is gone.
    pub fn contrast(contrast: Option<Contrast>, cx: &mut App) {
        let over = cx.default_global::<Over>();
        let now = contrast.map(|contrast| {
            if let Some(at) = (over.contrasts.iter()).position(|(made, _)| *made == contrast) {
                return at;
            }
            let made = [&tokens::Theme::LIGHT, &tokens::Theme::DARK]
                .map(|theme| &*Box::leak(Box::new(contrast.over(theme))));
            over.contrasts.push((contrast, made));
            over.contrasts.len() - 1
        });
        if over.contrast != now {
            over.contrast = now;
            Theme::set_again(cx);
        }
    }

    fn set_again(cx: &mut App) {
        if let Some(asked) = cx.default_global::<Over>().asked {
            Theme::set(asked, cx);
        }
    }
}

/// Whose scrollbars the windows show: none asked for, a stable gutter alone keeps the room of one, as headless
/// Chromium has it in Storybook's shots.
struct Shown(Option<ScrollbarLook>);

impl Global for Shown {}

/// Shows scrollbars in every window, in the theme's colour: `look`'s, or the system's own where it says none.
pub fn show_scrollbars(look: Option<ScrollbarLook>, cx: &mut App) {
    cx.set_global(Shown(look));
    dress_scrollbars(cx);
}

/// `scrollbar-width: thin; scrollbar-color: var(--scroll-thumb) transparent`, which `base.css` gives everything.
fn dress_scrollbars(cx: &mut App) {
    let look = match cx.try_global::<Shown>() {
        Some(Shown(look)) => *look,
        None => Some(ScrollbarLook::Hidden),
    };
    let Some(theme) = cx.try_global::<Theme>() else {
        return;
    };
    let thumb = colour(theme.tokens.scroll_thumb);
    cx.set_scrollbars(Some(Scrollbars {
        look,
        size: ScrollbarSize::Thin,
        color: ScrollbarColor {
            thumb,
            track: transparent_black(),
        },
    }));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn lays_colours_over_both_themes_and_takes_them_away(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            Theme::set(Appearance::Light, cx);
            Theme::lay(
                Some(Laid {
                    light: vec![("--signal", "#102030".to_owned())],
                    dark: vec![
                        ("--signal", "#a0b0c0".to_owned()),
                        ("--signal-dim", "rgba(160, 176, 192, 0.13)".to_owned()),
                        (
                            "--signal-paper",
                            "color-mix(in oklab, #a0b0c0 7%, var(--n-1))".to_owned(),
                        ),
                    ],
                }),
                cx,
            );
            assert_eq!(cx.theme().tokens.signal.bytes(), [0x10, 0x20, 0x30, 255]);
            assert_eq!(cx.theme().tokens.t_1, tokens::Theme::LIGHT.t_1);
            // It stays laid as the theme changes.
            Theme::set(Appearance::Dark, cx);
            assert_eq!(cx.theme().tokens.signal.bytes(), [0xa0, 0xb0, 0xc0, 255]);
            assert_eq!(cx.theme().tokens.signal_dim.bytes(), [0xa0, 0xb0, 0xc0, 33]);
            assert_ne!(
                cx.theme().tokens.signal_paper,
                tokens::Theme::DARK.signal_paper
            );
            Theme::lay(None, cx);
            assert_eq!(cx.theme().tokens.signal, tokens::Theme::DARK.signal);
            // A contrast theme is over all of it, light or dark as it is, and what was chosen meanwhile shows after.
            let white = tokens::Rgba::new(1., 1., 1., 1.);
            let black = tokens::Rgba::new(0., 0., 0., 1.);
            let contrast = Contrast {
                canvas: white,
                text: black,
                link: black,
                gray: black,
                highlight: black,
                highlight_text: white,
            };
            Theme::contrast(Some(contrast), cx);
            assert_eq!(cx.theme().appearance, Appearance::Light);
            assert_eq!(cx.theme().tokens.n_1, white);
            Theme::set(Appearance::Dark, cx);
            assert_eq!(cx.theme().tokens.t_1, black);
            Theme::contrast(None, cx);
            assert_eq!(cx.theme().appearance, Appearance::Dark);
            assert_eq!(cx.theme().tokens.t_1, tokens::Theme::DARK.t_1);
        });
    }
}
