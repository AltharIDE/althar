//! The themes in the colours of the person's contrast theme, which Windows has: Chromium puts a page in them by itself
//! (`forced-colors`), each background the window's and all words one colour; here each token takes the system's colour its
//! role stands for. What Chromium loses this way still shows: a row that is chosen or under the pointer is the window's
//! colour with a little of the words' in it, and what floats has an edge where it had a shadow.
//!
//! What is a picture of its own keeps its colours: the terminal, a project's mark, and the dark sheet a picture opens over.

use althar_tokens::{self as tokens, Rgba, Scheme, Shadow, Value};

/// A contrast theme's colours, by the names CSS has for the system's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    /// `Canvas`: behind everything.
    pub canvas: Rgba,
    /// `CanvasText`.
    pub text: Rgba,
    /// `LinkText`.
    pub link: Rgba,
    /// `GrayText`: what is disabled.
    pub gray: Rgba,
    /// `Highlight`: what is chosen, and what a press does.
    pub highlight: Rgba,
    /// `HighlightText`: on that.
    pub highlight_text: Rgba,
}

/// What a token stands for.
#[derive(Clone, Copy, Debug)]
enum Role {
    Canvas,
    /// The canvas, seen through.
    Clear,
    /// The canvas with this much of the words' colour in it.
    Tinted(f32),
    Text,
    Link,
    Gray,
    Highlight,
    HighlightText,
    /// Behind the words selected, which keep their own colour.
    Selected,
}

const ROLES: &[(Role, &[&str])] = &[
    (
        Role::Canvas,
        &[
            "--n-0",
            "--n-1",
            "--n-2",
            "--n-3",
            "--chrome",
            "--paper",
            "--paper-plain",
            "--signal-paper",
            "--signal-raised",
            "--inset",
            "--well",
            "--float",
            "--sunk",
            "--frost",
            "--frost-faint",
            "--frost-sheet",
            "--frost-raised",
            "--frost-well",
            "--note-paper",
            "--on-ink",
            "--on-ink-2",
            "--on-ink-focus",
            "--knob",
            "--knob-off",
            "--segment-track",
            "--named-gutter",
            "--dot-cutout",
            "--page-sheet",
        ],
    ),
    (Role::Clear, &["--n-1-clear", "--n-2-clear"]),
    (
        Role::Tinted(0.12),
        &[
            "--hover-paper",
            "--hover-faint",
            "--chip",
            "--tile",
            "--you-lane",
            "--you-bubble",
            "--signal-dim",
            "--signal-peek",
            "--live-dim",
            "--danger-dim",
            "--frost-hover",
            "--frost-well-hover",
            "--named-line",
            "--add-line",
            "--add-gutter",
            "--del-line",
            "--del-gutter",
            "--tab-hover",
            "--field-hover",
        ],
    ),
    (
        Role::Tinted(0.22),
        &[
            "--n-4",
            "--n-5",
            "--n-5-hover",
            "--tile-hover",
            "--chosen",
            "--pressed-paper",
            "--segment-on",
            "--signal-hover",
            "--danger-hover",
            "--add-word",
            "--del-word",
            "--track",
            "--ring-track",
        ],
    ),
    (
        Role::Text,
        &[
            "--t-1",
            "--t-2",
            "--t-3",
            "--field-edge",
            "--field-edge-hover",
            "--signal-line",
            "--live",
            "--warm",
            "--danger",
            "--ok",
            "--ok-ink",
            "--scroll-thumb",
            "--live-step",
            "--track-done",
            "--wire",
            "--wire-live",
            "--add",
            "--del",
            "--traffic",
            "--ink-fill",
            "--ink-hover",
            "--ink-pressed",
            "--term-paper-ink",
            "--syn-keyword",
            "--syn-string",
            "--syn-fn",
            "--syn-type",
            "--syn-comment",
            "--syn-punct",
            "--named-edge",
            "--named-ink",
            "--note-line",
            "--add-ink",
            "--add-ink-2",
            "--add-sign",
            "--del-ink",
            "--del-ink-2",
            "--del-sign",
            "--bot",
            "--linear",
            "--linear-ink",
            "--icon-edge",
            "--face-edge",
            "--kbd-ink",
            "--kbd-ink-chosen",
        ],
    ),
    (
        Role::Link,
        &[
            "--signal",
            "--signal-bright",
            "--signal-ink",
            "--signal-pressed",
        ],
    ),
    // A line is a fill too, behind a switch that is off, whose knob has to show on it and which has to look off.
    (Role::Gray, &["--t-4", "--line", "--line-2", "--line-3"]),
    (
        Role::Highlight,
        &[
            "--signal-fill",
            "--signal-fill-hover",
            "--signal-fill-pressed",
        ],
    ),
    (Role::HighlightText, &["--on-signal"]),
    (Role::Selected, &["--selection"]),
];

/// What casts a shadow, which nothing does here: an edge instead.
const LIFTED: [&str; 7] = [
    "--lift",
    "--lift-card",
    "--lift-dialog",
    "--lift-2",
    "--lift-pop",
    "--lift-frost",
    "--frost-ring",
];

impl Contrast {
    /// Whether it is a dark one: what has a picture for each takes its own.
    pub fn dark(&self) -> bool {
        luminance(self.canvas) < luminance(self.text)
    }

    fn colour(&self, role: Role) -> Rgba {
        match role {
            Role::Canvas => self.canvas,
            Role::Clear => Rgba {
                a: 0.,
                ..self.canvas
            },
            Role::Tinted(share) => {
                let mix = |canvas: f32, text: f32| canvas + (text - canvas) * share;
                Rgba::new(
                    mix(self.canvas.r, self.text.r),
                    mix(self.canvas.g, self.text.g),
                    mix(self.canvas.b, self.text.b),
                    1.,
                )
            }
            Role::Text => self.text,
            Role::Link => self.link,
            Role::Gray => self.gray,
            Role::Highlight => self.highlight,
            Role::HighlightText => self.highlight_text,
            Role::Selected => Rgba {
                a: 0.4,
                ..self.highlight
            },
        }
    }

    /// A theme in its colours. It lives as long as the app, as every theme does.
    pub(super) fn over(&self, theme: &tokens::Theme) -> tokens::Theme {
        let mut over = *theme;
        over.scheme = match self.dark() {
            true => Scheme::Dark,
            false => Scheme::Light,
        };
        for (role, names) in ROLES {
            for name in *names {
                // Not every part's own token is set in both themes: what isn't there has nothing to colour.
                if theme.get(name).is_some() {
                    over.set(name, Value::Colour(self.colour(*role)));
                }
            }
        }
        let edge: &'static [Shadow] = Box::leak(Box::new([Shadow {
            x: 0.,
            y: 0.,
            blur: 0.,
            spread: 1.,
            colour: self.text,
            inset: false,
        }]));
        for name in LIFTED {
            over.set(name, Value::Shadows(edge));
        }
        over
    }
}

/// How light a colour is, as WCAG measures it.
fn luminance(colour: Rgba) -> f32 {
    let linear = |channel: f32| match channel <= 0.04045 {
        true => channel / 12.92,
        false => ((channel + 0.055) / 1.055).powf(2.4),
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colour(hex: u32) -> Rgba {
        let channel = |at: u32| ((hex >> at) & 0xff) as f32 / 255.;
        Rgba::new(channel(16), channel(8), channel(0), 1.)
    }

    /// Windows 11's own four: Aquatic, Desert, Dusk and Night sky.
    fn windows() -> [Contrast; 4] {
        [
            [0x202020, 0xffffff, 0x75e9fc, 0xa6a6a6, 0x8ee3f0, 0x263b50],
            [0xfffaef, 0x3d3d3d, 0x1c5e75, 0x676767, 0x903909, 0xfff5e3],
            [0x2d3236, 0xffffff, 0x70ebde, 0xa6a6a6, 0xa1bfde, 0x212d3b],
            [0x000000, 0xffffff, 0x8080ff, 0xa6a6a6, 0xd6b4fd, 0x2b2b2b],
        ]
        .map(
            |[canvas, text, link, gray, highlight, highlight_text]| Contrast {
                canvas: colour(canvas),
                text: colour(text),
                link: colour(link),
                gray: colour(gray),
                highlight: colour(highlight),
                highlight_text: colour(highlight_text),
            },
        )
    }

    #[test]
    fn words_read_on_whatever_they_stand_on() {
        let ratio = |one: Rgba, other: Rgba| {
            let (one, other) = (luminance(one) + 0.05, luminance(other) + 0.05);
            one.max(other) / one.min(other)
        };
        for contrast in windows() {
            for theme in [&tokens::Theme::LIGHT, &tokens::Theme::DARK] {
                let t = contrast.over(theme);
                for on in [t.n_1, t.paper, t.chrome, t.hover_paper, t.chosen, t.n_4] {
                    for words in [t.t_1, t.t_2, t.t_3, t.danger, t.ok_ink, t.syn_string] {
                        assert!(ratio(words, on) >= 4.5, "{words:?} on {on:?}");
                    }
                }
                assert!(ratio(t.on_signal, t.signal_fill) >= 4.5);
                assert!(ratio(t.on_ink, t.ink_fill) >= 4.5);
                // A line, and a switch off: its knob on its track, which isn't the track of one on.
                assert!(ratio(t.line_2, t.n_1) >= 3. && ratio(t.knob_off, t.line_2) >= 3.);
                assert_ne!(t.line_2, t.ink_fill);
                assert_eq!(t.lift_pop[0].colour, contrast.text);
            }
        }
        assert_eq!(windows().map(|it| it.dark()), [true, false, true, true]);
    }

    /// Each name is a token's, so none is misspelt; and every colour both themes have is given a role, or kept on purpose.
    #[test]
    fn every_colour_has_a_role_or_is_kept_on_purpose() {
        let kept = |name: &str| {
            [
                "--ansi-",
                "--terminal-",
                "--project-",
                "--logo-",
                "--linear-tile",
            ]
            .iter()
            .any(|family| name.starts_with(family))
                || [
                    "--term",
                    "--term-raised",
                    "--scrim",
                    "--scrim-dark",
                    "--shadow",
                    "--qr-tile",
                    "--desk",
                    "--taskbar",
                    "--taskbar-edge",
                    "--taskbar-ink",
                    "--kbd-fill-wash",
                    "--kbd-fill-ring",
                    "--glow-lift",
                    "--icon-edge",
                ]
                .contains(&name)
        };
        let named = |name: &str| ROLES.iter().any(|(_, names)| names.contains(&name));
        for (_, names) in ROLES {
            for name in *names {
                let known = [&tokens::Theme::LIGHT, &tokens::Theme::DARK]
                    .iter()
                    .any(|theme| theme.get(name).is_some());
                assert!(known, "{name} is no token");
            }
        }
        for name in tokens::Theme::NAMES {
            if let Some(Value::Colour(_)) = tokens::Theme::LIGHT.get(name) {
                assert!(named(name) || kept(name), "{name} has no role");
            }
        }
    }
}
