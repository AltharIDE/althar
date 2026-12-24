//! The system's accent, kept legible.

use althar_window::shared::window::accent::{
    AccentTokens, Rgb, Scheme, SystemAccentState, accent_tokens, contrast, hex_to_rgb,
    legible_shade, shifted, system_accent_state,
};

fn gnome_blue() -> Rgb {
    hex_to_rgb("#3584e4")
}
fn page(scheme: Scheme) -> Rgb {
    hex_to_rgb(if scheme == Scheme::Light {
        "#f4f2ec"
    } else {
        "#1c1a17"
    })
}
fn raised(scheme: Scheme) -> Rgb {
    hex_to_rgb(if scheme == Scheme::Light {
        "#fcfbf8"
    } else {
        "#25231f"
    })
}
const WHITE: Rgb = Rgb {
    r: 255,
    g: 255,
    b: 255,
};

fn tokens(accent: Rgb) -> AccentTokens {
    accent_tokens(accent).expect("keeps contrast in both schemes")
}

fn token(tokens: &AccentTokens, scheme: Scheme, name: &str) -> Rgb {
    let set = if scheme == Scheme::Light {
        &tokens.light
    } else {
        &tokens.dark
    };
    hex_to_rgb(&set[name])
}

#[test]
fn measures_contrast_as_wcag_does() {
    assert!((contrast(WHITE, hex_to_rgb("#000000")) - 21.0).abs() < 1e-5);
    assert_eq!(contrast(WHITE, WHITE), 1.0);
}

/// A colour with no blue in it gains none by being made into a shade of itself.
#[test]
fn a_shade_moved_by_nothing_is_the_colour_itself() {
    for color in [
        (237, 91, 0),
        (200, 136, 0),
        (230, 45, 66),
        (53, 132, 228),
        (255, 255, 255),
    ] {
        let (r, g, b) = color;
        assert_eq!(shifted(Rgb { r, g, b }, 0.), Rgb { r, g, b });
    }
}

#[test]
fn takes_the_nearest_shade_that_keeps_the_ratio_darker_on_light_lighter_on_dark() {
    let on_light = legible_shade(gnome_blue(), &[page(Scheme::Light)], 4.5, &[]).expect("a shade");
    assert!(contrast(on_light, page(Scheme::Light)) >= 4.5);
    let on_dark = legible_shade(hex_to_rgb("#1c4f9c"), &[page(Scheme::Dark)], 4.5, &[]);
    assert!(contrast(on_dark.unwrap_or(page(Scheme::Dark)), page(Scheme::Dark)) >= 4.5);
    // One that keeps it already is itself.
    assert_eq!(
        legible_shade(hex_to_rgb("#1a1a1a"), &[WHITE], 4.5, &[]),
        Some(hex_to_rgb("#1a1a1a"))
    );
}

#[test]
fn gives_every_violet_token_a_legible_shade_of_gnomes_blue_in_both_schemes() {
    let tokens = tokens(gnome_blue());
    assert!(
        contrast(
            token(&tokens, Scheme::Light, "--signal"),
            page(Scheme::Light)
        ) >= 4.5
    );
    assert!(contrast(WHITE, token(&tokens, Scheme::Light, "--signal-fill")) >= 4.5);
    assert!(contrast(token(&tokens, Scheme::Dark, "--signal"), page(Scheme::Dark)) >= 4.5);
    assert!(contrast(WHITE, token(&tokens, Scheme::Dark, "--signal-fill")) >= 4.5);
}

/// GNOME 47's accents, Breeze's blue and Windows' default.
const SYSTEM_ACCENTS: [&str; 11] = [
    "#3584e4", "#2190a4", "#3a944a", "#c88800", "#ed5b00", "#e62d42", "#d56199", "#9141ac",
    "#6f8396", "#3daee9", "#0078d4",
];

#[test]
fn keeps_every_state_of_each_system_accent_legible_hovered_and_pressed_included_in_both_schemes() {
    for hex in SYSTEM_ACCENTS {
        let Some(tokens) = accent_tokens(hex_to_rgb(hex)) else {
            continue;
        };
        for scheme in [Scheme::Light, Scheme::Dark] {
            for fill in [
                "--signal-fill",
                "--signal-fill-hover",
                "--signal-fill-pressed",
            ] {
                assert!(
                    contrast(WHITE, token(&tokens, scheme, fill)) >= 4.5,
                    "{hex} {scheme:?} {fill}"
                );
            }
            for text in ["--signal", "--signal-bright", "--signal-pressed"] {
                for surface in [page(scheme), raised(scheme)] {
                    assert!(
                        contrast(token(&tokens, scheme, text), surface) >= 4.5,
                        "{hex} {scheme:?} {text}"
                    );
                }
            }
        }
    }
}

#[test]
fn gives_light_a_status_chip_ink_that_reads_on_the_accents_own_wash() {
    let light = tokens(gnome_blue());
    let ink = token(&light, Scheme::Light, "--signal-ink");
    let signal = token(&light, Scheme::Light, "--signal");
    let wash = |surface: Rgb| Rgb {
        r: (f64::from(signal.r) * 0.1 + f64::from(surface.r) * 0.9 + 0.5).floor() as u8,
        g: (f64::from(signal.g) * 0.1 + f64::from(surface.g) * 0.9 + 0.5).floor() as u8,
        b: (f64::from(signal.b) * 0.1 + f64::from(surface.b) * 0.9 + 0.5).floor() as u8,
    };
    assert!(contrast(ink, wash(page(Scheme::Light))) >= 4.5);
    assert!(contrast(ink, wash(hex_to_rgb("#fcfbf8"))) >= 4.5);
}

#[test]
fn sets_the_same_tokens_in_both_schemes_for_each_system_accent_so_none_leaks_from_light_into_dark()
{
    for hex in SYSTEM_ACCENTS {
        let Some(tokens) = accent_tokens(hex_to_rgb(hex)) else {
            continue;
        };
        for name in tokens.light.keys() {
            assert!(tokens.dark.contains_key(name), "{hex} {name}");
        }
    }
}

#[test]
fn gives_dark_a_status_chip_ink_that_reads_on_its_wash() {
    let dark = tokens(gnome_blue());
    let ink = token(&dark, Scheme::Dark, "--signal-ink");
    let signal = token(&dark, Scheme::Dark, "--signal");
    let page = hex_to_rgb("#1c1a17");
    let wash = Rgb {
        r: (f64::from(signal.r) * 0.13 + f64::from(page.r) * 0.87 + 0.5).floor() as u8,
        g: (f64::from(signal.g) * 0.13 + f64::from(page.g) * 0.87 + 0.5).floor() as u8,
        b: (f64::from(signal.b) * 0.13 + f64::from(page.b) * 0.87 + 0.5).floor() as u8,
    };
    assert!(contrast(ink, wash) >= 4.5);
}

#[test]
fn keeps_gnomes_blues_dark_hover_readable_under_white_words_still_lighter_than_its_fill() {
    let dark = tokens(gnome_blue());
    let fill = token(&dark, Scheme::Dark, "--signal-fill");
    let hover = token(&dark, Scheme::Dark, "--signal-fill-hover");
    assert!(contrast(WHITE, hover) >= 4.5);
    assert!(contrast(WHITE, hover) < contrast(WHITE, fill));
}

#[test]
fn keeps_althars_own_where_the_systems_is_too_light_or_too_dark_to_read_as_itself() {
    // GNOME's yellow and a near-black: either would have to move too far from itself.
    assert_eq!(accent_tokens(hex_to_rgb("#f5c211")), None);
    assert_eq!(accent_tokens(hex_to_rgb("#050505")), None);
    assert_eq!(
        system_accent_state(Some(hex_to_rgb("#f5c211"))),
        SystemAccentState::Illegible
    );
    assert_eq!(
        system_accent_state(Some(gnome_blue())),
        SystemAccentState::Used
    );
    assert_eq!(system_accent_state(None), SystemAccentState::None);
}
