//! The system's accent as the window's own (`shared/window/accent.ts`; Settings › Appearance › Accent, ADR-098): where
//! the person chose the system's, its colour takes the place of Althar's violet, for focus rings, selection, and what
//! violet marks and fills, in both schemes. Only where it stays legible: as the desktops do themselves (libadwaita
//! derives a darker accent for text on light), each use takes the nearest shade of the system's colour, its lightness
//! moved no further than [`MAX_SHIFT`], that keeps WCAG's contrast against what it sits on (4.5:1 for words, 3:1 for a
//! ring). Where any use can't, in either scheme, the colour is too far from legible to still read as the system's, and
//! Althar keeps its own.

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

fn to_linear(c: u8) -> f64 {
    let v = f64::from(c) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f64) -> u8 {
    let c = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    // `Math.round` of a value in 0..=255.
    (c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8
}

/// WCAG's relative luminance.
pub fn luminance(Rgb { r, g, b }: Rgb) -> f64 {
    0.2126 * to_linear(r) + 0.7152 * to_linear(g) + 0.0722 * to_linear(b)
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

type Lab = [f64; 3];

fn to_oklab(Rgb { r, g, b }: Rgb) -> Lab {
    let (lr, lg, lb) = (to_linear(r), to_linear(g), to_linear(b));
    let l = (0.412_221_470_8 * lr + 0.536_332_536_3 * lg + 0.051_445_992_9 * lb).cbrt();
    let m = (0.211_903_498_2 * lr + 0.680_699_545_1 * lg + 0.107_396_956_6 * lb).cbrt();
    let s = (0.088_302_461_9 * lr + 0.281_718_837_6 * lg + 0.629_978_700_5 * lb).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

fn from_oklab([lightness, a, b]: Lab) -> Rgb {
    let l = (lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (lightness - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    Rgb {
        r: from_linear(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        g: from_linear(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        b: from_linear(-0.000_419_608_6 * l - 0.703_426_659_2 * m + 1.707_614_701 * s),
    }
}

/// The colour with its OKLab lightness moved by `by`.
pub fn shifted(color: Rgb, by: f64) -> Rgb {
    let [lightness, a, b] = to_oklab(color);
    from_oklab([(lightness + by).clamp(0.0, 1.0), a, b])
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

/// The style sheet that lays them over the kit's, a step more specific than its `:root` and `:root[data-theme='dark']`.
pub fn accent_sheet(tokens: &AccentTokens) -> String {
    let block = |values: &Tokens| {
        values
            .iter()
            .map(|(name, value)| format!("  {name}: {value};"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        ":root:root {{\n{}\n}}\n:root:root[data-theme='dark'] {{\n{}\n}}\n",
        block(&tokens.light),
        block(&tokens.dark)
    )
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
