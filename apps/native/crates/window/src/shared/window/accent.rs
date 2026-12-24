//! The system's accent as the window's own (`shared/window/accent.ts`; Settings › Appearance › Accent, ADR-098): where
//! the person chose the system's, its colour takes the place of Althar's violet, for focus rings, selection, and what
//! violet marks and fills, in both schemes. Only where it stays legible: as the desktops do themselves (libadwaita
//! derives a darker accent for text on light), each use takes the nearest shade of the system's colour, its lightness
//! moved no further than [`MAX_SHIFT`], that keeps WCAG's contrast against what it sits on (4.5:1 for words, 3:1 for a
//! ring). Where any use can't, in either scheme, the colour is too far from legible to still read as the system's, and
//! Althar keeps its own.

use althar_tokens::oklab::{from_oklab, to_linear, to_oklab};
use indexmap::IndexMap;

/// A colour, as the desktop says the system's accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// How far in OKLab lightness a shade may move from the system's colour and still be it.
pub const MAX_SHIFT: f64 = 0.22;

/// What the accent sits on, from the kit's tokens: the page and raised sheets in each scheme, and the ink a focus ring
/// may sit on.
struct Surfaces {
    page: &'static str,
    raised: &'static str,
    ink: &'static str,
}

const LIGHT: Surfaces = Surfaces {
    page: "#f4f2ec",
    raised: "#fcfbf8",
    ink: "#141417",
};
const DARK: Surfaces = Surfaces {
    page: "#1c1a17",
    raised: "#25231f",
    ink: "#ddd7cc",
};

const WHITE: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};

/// A scheme the tokens are made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// How far each scheme's state shades move from the colour they come from, in OKLab lightness.
struct States {
    text_bright: f64,
    text_pressed: f64,
    fill_hover: f64,
    fill_pressed: f64,
}

const LIGHT_STATES: States = States {
    text_bright: -0.04,
    text_pressed: -0.08,
    fill_hover: -0.04,
    fill_pressed: -0.08,
};
const DARK_STATES: States = States {
    text_bright: 0.04,
    text_pressed: -0.04,
    fill_hover: 0.03,
    fill_pressed: -0.03,
};

/// `Number.parseInt(hex.slice(1), 16)` as a colour.
pub fn hex_to_rgb(hex: &str) -> Rgb {
    let n = u32::from_str_radix(hex.get(1..).unwrap_or(""), 16).unwrap_or(0);
    Rgb {
        r: ((n >> 16) & 255) as u8,
        g: ((n >> 8) & 255) as u8,
        b: (n & 255) as u8,
    }
}

pub fn rgb_to_hex(Rgb { r, g, b }: Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Its channels, from 0 to 1.
fn channels(Rgb { r, g, b }: Rgb) -> [f64; 3] {
    [r, g, b].map(|c| f64::from(c) / 255.0)
}

/// WCAG's relative luminance.
pub fn luminance(color: Rgb) -> f64 {
    let [r, g, b] = channels(color).map(to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG's contrast ratio, 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (one, other) = (luminance(a), luminance(b));
    let (hi, lo) = if one >= other {
        (one, other)
    } else {
        (other, one)
    };
    (hi + 0.05) / (lo + 0.05)
}

/// The colour with its OKLab lightness moved by `by`.
pub fn shifted(color: Rgb, by: f64) -> Rgb {
    let [lightness, a, b] = to_oklab(channels(color));
    // `Math.round` of a value in 0..=255.
    let [r, g, b] = from_oklab([(lightness + by).clamp(0.0, 1.0), a, b])
        .map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
    Rgb { r, g, b }
}

/// The nearest shade of `color` that keeps `ratio` against every one of `against`: itself where it already does, else
/// moved darker or lighter (whichever the surfaces call for) a step at a time up to [`MAX_SHIFT`]; nothing where none
/// does. With `states`, the lightness offsets its hover and pressed shades take from it, each of those must keep the
/// ratio too, so a hover that lightens a fill never lightens it past legible.
pub fn legible_shade(color: Rgb, against: &[Rgb], ratio: f64, states: &[f64]) -> Option<Rgb> {
    let legible = |shade: Rgb| {
        against
            .iter()
            .all(|surface| contrast(shade, *surface) >= ratio)
    };
    let keeps = |shade: Rgb| legible(shade) && states.iter().all(|by| legible(shifted(shade, *by)));
    if keeps(color) {
        return Some(color);
    }
    // Lighter on dark surfaces, darker on light ones.
    let direction = if against
        .iter()
        .all(|surface| luminance(*surface) > luminance(color))
    {
        -1.0
    } else {
        1.0
    };
    let mut step = 0.01;
    while step <= MAX_SHIFT + 1e-9 {
        let shade = shifted(color, direction * step);
        if keeps(shade) {
            return Some(shade);
        }
        step += 0.01;
    }
    None
}

fn rgba(Rgb { r, g, b }: Rgb, alpha: &str) -> String {
    format!("rgba({r}, {g}, {b}, {alpha})")
}

/// The tokens of one scheme, in the order they are laid.
pub type Tokens = IndexMap<&'static str, String>;

/// The kit's violet tokens, from the system's accent, for one scheme; nothing where any of them can't be made legible.
fn tokens_for(accent: Rgb, scheme: Scheme) -> Option<Tokens> {
    let (surfaces, by) = match scheme {
        Scheme::Light => (&LIGHT, &LIGHT_STATES),
        Scheme::Dark => (&DARK, &DARK_STATES),
    };
    // Violet as words and marks on the page and on sheets, its brighter and pressed shades as well.
    let text = legible_shade(
        accent,
        &[hex_to_rgb(surfaces.page), hex_to_rgb(surfaces.raised)],
        4.5,
        &[by.text_bright, by.text_pressed],
    )?;
    // Violet as a fill with white words on it, hovered and pressed as well.
    let fill = legible_shade(accent, &[WHITE], 4.5, &[by.fill_hover, by.fill_pressed])?;
    // A focus ring on an ink fill.
    let on_ink = legible_shade(accent, &[hex_to_rgb(surfaces.ink)], 3.0, &[])?;
    let hex = rgb_to_hex;
    let mut tokens: Tokens = IndexMap::new();
    tokens.insert("--signal", hex(text));
    tokens.insert("--signal-bright", hex(shifted(text, by.text_bright)));
    tokens.insert("--signal-pressed", hex(shifted(text, by.text_pressed)));
    tokens.insert("--signal-fill", hex(fill));
    tokens.insert("--signal-fill-hover", hex(shifted(fill, by.fill_hover)));
    tokens.insert("--signal-fill-pressed", hex(shifted(fill, by.fill_pressed)));
    tokens.insert("--on-ink-focus", hex(on_ink));
    // Light: violet as words on its own wash (a status chip) needs a shade of its own, the wash lightening what is under
    // the words.
    let wash = |surface: Rgb| Rgb {
        r: (f64::from(text.r) * 0.1 + f64::from(surface.r) * 0.9 + 0.5).floor() as u8,
        g: (f64::from(text.g) * 0.1 + f64::from(surface.g) * 0.9 + 0.5).floor() as u8,
        b: (f64::from(text.b) * 0.1 + f64::from(surface.b) * 0.9 + 0.5).floor() as u8,
    };
    match scheme {
        Scheme::Light => {
            let ink = legible_shade(
                text,
                &[
                    wash(hex_to_rgb(surfaces.page)),
                    wash(hex_to_rgb(surfaces.raised)),
                ],
                4.5,
                &[],
            );
            // Where no shade reads on the wash, the chip keeps the accent itself rather than refusing the accent.
            tokens.insert("--signal-ink", hex(ink.unwrap_or(text)));
            tokens.insert("--signal-dim", rgba(text, "0.1"));
            tokens.insert("--selection", rgba(text, "0.1"));
            tokens.insert("--signal-line", rgba(text, "0.32"));
            tokens.insert("--signal-hover", rgba(text, "0.16"));
            tokens.insert(
                "--signal-paper",
                format!("color-mix(in oklab, {} 7%, #ffffff)", hex(accent)),
            );
        }
        Scheme::Dark => {
            // Dark's chip words are the accent itself, as in dark.css; the key is here so the light block's never leaks
            // into dark.
            tokens.insert("--signal-ink", hex(text));
            tokens.insert("--signal-dim", rgba(text, "0.13"));
            tokens.insert("--selection", rgba(text, "0.34"));
            tokens.insert("--signal-line", rgba(text, "0.42"));
            tokens.insert("--signal-hover", rgba(text, "0.22"));
            tokens.insert(
                "--signal-paper",
                format!("color-mix(in oklab, {} 7%, var(--n-1))", hex(text)),
            );
            tokens.insert(
                "--signal-raised",
                format!("color-mix(in oklab, {} 5%, var(--paper))", hex(text)),
            );
        }
    }
    Some(tokens)
}

/// The kit's violet tokens from the system's accent, light and dark.
#[derive(Clone, Debug, PartialEq)]
pub struct AccentTokens {
    pub light: Tokens,
    pub dark: Tokens,
}

/// The kit's violet tokens from the system's accent, light and dark; nothing where it can't keep contrast in both.
pub fn accent_tokens(accent: Rgb) -> Option<AccentTokens> {
    Some(AccentTokens {
        light: tokens_for(accent, Scheme::Light)?,
        dark: tokens_for(accent, Scheme::Dark)?,
    })
}

/// What the accent setting can say of the system's colour: there is none, it is used, or it can't be made legible here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAccentState {
    None,
    Used,
    Illegible,
}

/// The system's accent as it is laid over Althar's (`SystemAccent.tsx`): where Settings › Appearance says so, there is
/// one, and it keeps contrast.
pub fn laid_accent(source: &str, accent: Option<Rgb>) -> Option<AccentTokens> {
    (source == "system")
        .then_some(accent)
        .flatten()
        .and_then(accent_tokens)
}

/// Where the system's accent stands, for the setting's note.
pub fn system_accent_state(accent: Option<Rgb>) -> SystemAccentState {
    match accent {
        None => SystemAccentState::None,
        Some(accent) if accent_tokens(accent).is_none() => SystemAccentState::Illegible,
        Some(_) => SystemAccentState::Used,
    }
}
