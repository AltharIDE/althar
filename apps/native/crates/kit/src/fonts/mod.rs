//! The kit's fonts: Inter and JetBrains Mono from the files the web kit loads (@fontsource-variable), one static file
//! per weight its CSS asks for, made by `scripts/fonts.py` (which says why: GPUI draws a variable font only at its
//! default weight). A family is named as the CSS names it, and falls back glyph by glyph through the rest of its token's
//! stack, as a browser does past a font's unicode-range: so ↵ and ⌘, which the web kit's files leave out, come from the
//! same font on both sides.

mod files;

use std::borrow::Cow;

use althar_tokens as tokens;
use gpui_kit::{App, FontFallbacks, FontFeatures, SharedString};

/// The file of a family (as its CSS names it) at a weight the kit sets, for what draws words outside the window.
pub fn file(family: &str, weight: u16) -> Option<&'static [u8]> {
    (files::FILES.iter())
        .find(|(name, at, _)| *name == family && *at == weight)
        .map(|(_, _, bytes)| *bytes)
}

/// Loads every file into the app's text system, and into its SVG renderer, which sets a document's `<text>` from
/// fonts of its own and otherwise knows only the system's: there a family the kit names is found at the weight
/// asked (by the hundred, which is all usvg reads of a `font-weight`), and a name the system has no font by is
/// what Chromium draws for it (`SUBSTITUTES`). Fonts are only read; they cost their bytes, which the binary holds.
pub fn load(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = files::FILES
        .iter()
        .map(|(_, _, bytes)| Cow::Borrowed(*bytes))
        .collect();
    let documents = cx.svg_renderer();
    documents.add_fonts(fonts.clone());
    for (names, families) in SUBSTITUTES {
        for name in *names {
            documents.alias_font_family(name, families.iter().copied());
        }
    }
    // The files are the kit's own, checked when they are made: one that fails to load is a broken build.
    cx.text_system()
        .add_fonts(fonts)
        .expect("the kit's fonts load");
}

/// What a document's `<text>` is set in where it asks for a generic family, or for a name the system has no font
/// by: the first of these families that is there, as Chromium on Linux finds one. Chromium reads `sans-serif` as
/// Arial, `serif` as Times New Roman, which is also what it sets a list in where it finds none of its families,
/// and `monospace` as fontconfig's; and fontconfig gives for a font that isn't installed the one cut to its
/// measures: Liberation's, then Google's (Arimo, Tinos, Cousine), then DejaVu's. The page's own fonts don't come
/// into it for an `<img>`, so `system-ui` is the system's Inter where it has one, and only then the kit's;
/// `ui-monospace` it doesn't know, so that is left a name no font has.
const SUBSTITUTES: &[(&[&str], &[&str])] = &[
    (
        &["sans-serif", "Arial", "Helvetica"],
        &[
            "Arial",
            "Liberation Sans",
            "Arimo",
            "Helvetica",
            "DejaVu Sans",
        ],
    ),
    (
        &["serif", "Times New Roman", "Times"],
        &[
            "Times New Roman",
            "Liberation Serif",
            "Tinos",
            "DejaVu Serif",
        ],
    ),
    (
        &["monospace"],
        &["DejaVu Sans Mono", "Liberation Mono", "Courier New"],
    ),
    (
        &["Courier New", "Courier"],
        &[
            "Courier New",
            "Liberation Mono",
            "Cousine",
            "DejaVu Sans Mono",
        ],
    ),
    (
        &["system-ui", "ui-sans-serif"],
        &["Inter", "Inter Variable"],
    ),
];

/// One of the kit's font stacks, as a `font-family` token names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `--font`: Inter, for everything but code.
    Sans,
    /// `--mono`: JetBrains Mono, for code, commands, paths and labels set like them.
    Mono,
}

impl Family {
    /// The stack, first choice first.
    pub fn stack(self) -> &'static [&'static str] {
        match self {
            Family::Sans => tokens::FONT,
            Family::Mono => tokens::MONO,
        }
    }

    /// The family GPUI draws with: the stack's first, which the kit loads itself.
    pub fn name(self) -> SharedString {
        SharedString::new_static(self.stack()[0])
    }

    /// What a glyph the first family hasn't falls back to: the rest of the stack, in order. Names the system doesn't
    /// have are passed over, as a browser passes over them.
    pub fn fallbacks(self) -> FontFallbacks {
        FontFallbacks::from_fonts(
            self.stack()[1..]
                .iter()
                .map(|name| crate::css::stacked(name).to_string())
                .collect(),
        )
    }
}

/// `font-feature-settings` as the kit's root sets it (base.css): Inter's alternates. The web kit's files don't carry
/// these features (Google's subsets drop them), so on both sides they change nothing; they are set so the day the
/// files carry them, both sides change together. And no ligatures, as the root's words are set apart
/// ([`features`]).
pub fn root_features() -> FontFeatures {
    features(true, false)
}

/// The root's features, for words set with a letter-spacing (`spaced`) or without, and `tabular` figures or not.
/// Chromium joins no letters that are set apart, by `liga` and `clig` or by `calt`, which is how JetBrains Mono turns
/// `--` and `://` into one mark: with the root's letter-spacing, that is all code but where a module takes it off.
pub fn features(spaced: bool, tabular: bool) -> FontFeatures {
    let apart: &[(&str, u32)] = match spaced {
        true => &[("calt", 0), ("clig", 0), ("liga", 0)],
        false => &[],
    };
    let figures: &[(&str, u32)] = match tabular {
        true => &[("tnum", 1)],
        false => &[],
    };
    FontFeatures(std::sync::Arc::new(
        [tokens::root::FONT_FEATURES, apart, figures]
            .concat()
            .into_iter()
            .map(|(tag, value)| (tag.to_owned(), value))
            .collect(),
    ))
}

/// How wide what an `<input size>` holds is, of `letters` letters (twenty where it has no `size`) at `font` px, as
/// Chromium reckons it (`LayoutTextControlSingleLine::PreferredContentLogicalWidth`): all but one of them as wide as the
/// font's average (`OS/2.xAvgCharWidth`; on Windows, where it is told none, its x), and one as its widest (its `head`
/// table's box). It is reckoned in the screen's pixels, of the size the font is set at there: an average past a half and
/// the widest rounded to one, and the whole up.
pub fn input_width(family: Family, letters: usize, font: f32, scale: f32) -> f32 {
    input_width_on(cfg!(target_os = "windows"), family, letters, font, scale)
}

fn input_width_on(windows: bool, family: Family, letters: usize, font: f32, scale: f32) -> f32 {
    // Of the latin faces the web draws them in, in em.
    let (average, widest) = match (family, windows) {
        (Family::Sans, false) => (1250. / 2048., 5690. / 2048.),
        (Family::Sans, true) => (1118. / 2048., 5690. / 2048.),
        (Family::Mono, false) => (0.602, 2.905),
        (Family::Mono, true) => (0.6, 2.905),
    };
    let size = gpui_kit::chromium_font_size(font * scale);
    let average = f32::max(average * size, (average * size).round());
    let others = letters.saturating_sub(1) as f32;
    (others * average + (widest * size).round() - 0.001).ceil() / scale
}

#[cfg(test)]
mod tests {
    use std::{borrow::Cow, path::Path, sync::Arc};

    use gpui_kit::{DevicePixels, SvgRenderer, SvgSize, TestAppContext, TestDispatcher, size};

    use super::{Family, files::FILES, input_width_on, load};

    /// Chromium's own widths of an `<input>` in Inter, at a scale of 1 and of 2.
    #[test]
    fn an_input_is_as_wide_as_chromiums() {
        for (font, one, two) in [
            (11., 164., 158.5),
            (12., 173., 176.),
            (12.5, 187., 179.5),
            (13.5, 195., 194.5),
            (14., 210., 201.5),
            (16., 234., 234.5),
            (24., 352., 345.),
        ] {
            let width = |scale| input_width_on(false, Family::Sans, 20, font, scale);
            assert_eq!(width(1.), one, "{font}");
            assert_eq!(width(2.), two, "{font}");
        }
        // In its monospaced font, on a display of a scale between.
        let width = input_width_on(false, Family::Mono, 20, 13.5, 1.25);
        assert_eq!(width, 242. / 1.25);
    }

    /// And on Windows, in the display's pixels at each scale: as measured in Electron there.
    #[test]
    fn an_input_is_as_wide_as_chromiums_on_windows() {
        let scales = [1., 1.25, 1.5, 1.75, 2.];
        let sans = [
            (10., [132., 168., 198., 239., 265.]),
            (11., [146., 190., 218., 262., 290.]),
            (11.5, [152., 192., 227., 265., 311.]),
            (12., [166., 198., 240., 276., 316.]),
            (12.5, [168., 214., 247., 289., 335.]),
            (13., [171., 216., 263., 299., 342.]),
            (13.5, [179., 222., 267., 313., 360.]),
            (14., [191., 239., 276., 323., 369.]),
            (14.5, [192., 240., 288., 336., 385.]),
            (15., [198., 247., 297., 346., 395.]),
            (16., [215., 265., 316., 369., 421.]),
            (17., [224., 287., 337., 392., 455.]),
            (18., [240., 297., 360., 415., 480.]),
            (20., [265., 335., 395., 461., 529.]),
            (24., [316., 395., 480., 554., 631.]),
            (30., [395., 493., 600., 697., 794.]),
        ];
        let mono = [
            (10., [143., 188., 215., 260., 286.]),
            (11., [165., 197., 238., 284., 315.]),
            (11.5, [166., 213., 247., 288., 333.]),
            (12., [172., 215., 261., 308., 344.]),
            (12.5, [188., 224., 268., 314., 358.]),
            (13., [190., 237., 285., 332., 380.]),
            (13.5, [193., 242., 290., 339., 386.]),
            (14., [201., 260., 308., 356., 404.]),
            (14.5, [213., 262., 311., 364., 415.]),
            (15., [215., 268., 331., 380., 429.]),
            (16., [236., 286., 344., 404., 458.]),
            (17., [243., 309., 365., 428., 487.]),
            (18., [261., 331., 386., 453., 523.]),
            (20., [286., 358., 429., 501., 572.]),
            (24., [344., 429., 523., 601., 690.]),
            (30., [429., 546., 644., 761., 858.]),
        ];
        for (family, widths) in [(Family::Sans, sans), (Family::Mono, mono)] {
            for (font, wide) in widths {
                for (scale, wide) in scales.into_iter().zip(wide) {
                    let width = input_width_on(true, family, 20, font, scale);
                    assert_eq!(
                        (width * scale).round(),
                        wide,
                        "{family:?} {font} at {scale}"
                    );
                }
            }
        }
    }

    /// A line of words as a document sets it, in `family` at `weight`.
    fn line(family: &str, weight: u16) -> String {
        format!(
            r#"<svg width="320" height="40" viewBox="0 0 320 40" xmlns="http://www.w3.org/2000/svg"><text x="4" y="28" font-family="{family}" font-size="20" font-weight="{weight}">Refunds re_3Pq 8821 fi</text></svg>"#
        )
    }

    /// What `renderer` draws of a document, as its pixels.
    fn drawn(renderer: &SvgRenderer, svg: &str) -> Vec<u8> {
        let parsed = renderer.parse_svg(svg.as_bytes()).unwrap();
        let image = renderer
            .render_parsed(
                &parsed,
                SvgSize::ExactSize(size(DevicePixels(320), DevicePixels(40))),
            )
            .unwrap();
        image.as_bytes(0).unwrap().to_vec()
    }

    /// Whether anything was drawn.
    fn inked(pixels: &[u8]) -> bool {
        pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0)
    }

    /// Whether the system has a font by this name: a renderer left to it draws the name's words otherwise than it
    /// draws those of a name no font has.
    fn installed(system: &SvgRenderer, family: &str) -> bool {
        let words = drawn(system, &line(family, 400));
        inked(&words) && words != drawn(system, &line("A Family No Machine Has", 400))
    }

    /// The SVG renderer has the kit's fonts once they are loaded: a family the kit names is its file at the weight
    /// asked, which a renderer left to the system's fonts doesn't find.
    #[test]
    fn a_document_s_text_finds_the_kit_s_fonts() {
        let app = TestAppContext::build(TestDispatcher::new(0), None);
        let kit = app.update(|cx| {
            load(cx);
            cx.svg_renderer()
        });
        let sans = drawn(&kit, &line("Inter Variable", 400));
        let mono = drawn(&kit, &line("JetBrains Mono Variable", 400));
        assert!(inked(&sans) && inked(&mono));
        // Each is its own family: were neither found, both would be the renderer's last resort.
        assert_ne!(sans, mono);

        // Each file is found by its family at its weight: drawn as a renderer that has that file alone draws it.
        // By the hundred only: usvg reads no other `font-weight`, and keeps 400 for one.
        for (family, weight, bytes) in FILES.iter().filter(|(_, weight, _)| weight % 100 == 0) {
            let alone = SvgRenderer::new(Arc::new(()));
            alone.add_fonts(vec![Cow::Borrowed(*bytes)]);
            assert_eq!(
                drawn(&kit, &line(family, *weight)),
                drawn(&alone, &line(family, *weight)),
                "{family} at {weight}"
            );
        }
        assert_ne!(sans, drawn(&kit, &line("Inter Variable", 600)));
    }

    /// A name the system has no font by is set in what Chromium sets it in, here as its capture's machine has them
    /// (in an `<img>`, compared pixel for pixel): the page fixture's own families (fixtures/thread/pages.ts) and
    /// the generic ones in Liberation's fonts and DejaVu Sans Mono, a list none of whose families is found in
    /// Liberation Serif, and `system-ui` in the system's Inter. Each holds where the machine has the font and none
    /// that comes before it; on another it is passed over.
    #[test]
    fn a_name_no_font_has_is_what_chromium_sets_it_in() {
        let app = TestAppContext::build(TestDispatcher::new(0), None);
        let kit = app.update(|cx| {
            load(cx);
            cx.svg_renderer()
        });
        let system = SvgRenderer::new(Arc::new(()));
        for (asked, family, before) in [
            (
                "Helvetica, Arial",
                "Liberation Sans",
                &["Helvetica", "Arial"][..],
            ),
            ("Menlo, monospace", "DejaVu Sans Mono", &["Menlo"]),
            ("sans-serif", "Liberation Sans", &["Arial"]),
            ("Sans-Serif", "Liberation Sans", &["Arial"]),
            ("arial", "Liberation Sans", &["Arial"]),
            ("monospace", "DejaVu Sans Mono", &[]),
            ("ui-monospace, monospace", "DejaVu Sans Mono", &[]),
            ("serif", "Liberation Serif", &["Times New Roman"]),
            ("Times", "Liberation Serif", &["Times", "Times New Roman"]),
            ("ui-monospace", "Liberation Serif", &["Times New Roman"]),
            (
                "A Family No Machine Has",
                "Liberation Serif",
                &["Times New Roman"],
            ),
            ("Courier New", "Liberation Mono", &["Courier New"]),
            ("Courier", "Liberation Mono", &["Courier", "Courier New"]),
            ("system-ui", "Inter", &[]),
            ("ui-sans-serif", "Inter", &[]),
        ] {
            if !installed(&system, family) || before.iter().any(|name| installed(&system, name)) {
                continue;
            }
            assert_eq!(
                drawn(&kit, &line(asked, 400)),
                drawn(&kit, &line(family, 400)),
                "{asked}"
            );
        }
        // Where the system has no Inter, `system-ui` is the kit's.
        if !installed(&system, "Inter") {
            assert_eq!(
                drawn(&kit, &line("system-ui", 400)),
                drawn(&kit, &line("Inter Variable", 400))
            );
        }
        // The fixture's two aren't passed over where they are: a machine that keeps them where Debian does has them.
        for (file, family) in [
            (
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "Liberation Sans",
            ),
            (
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "DejaVu Sans Mono",
            ),
        ] {
            if Path::new(file).exists() {
                assert!(installed(&system, family), "{family}");
            }
        }
    }

    /// What GPUI's renderer makes of a name given families (`alias_font_family`), which [`load`] leans on: a name
    /// no font has is the first of them that is there, in whatever case it is asked, and a family that is there by
    /// the name is itself.
    #[test]
    fn a_name_given_families_is_the_first_there_unless_a_font_has_the_name() {
        let renderer = SvgRenderer::new(Arc::new(()));
        renderer.add_fonts(
            FILES
                .iter()
                .map(|(_, _, bytes)| Cow::Borrowed(*bytes))
                .collect(),
        );
        let sans = drawn(&renderer, &line("Inter Variable", 400));
        let mono = drawn(&renderer, &line("JetBrains Mono Variable", 400));
        renderer.alias_font_family(
            "A Family No Machine Has",
            [
                "Another No Machine Has",
                "Inter Variable",
                "JetBrains Mono Variable",
            ],
        );
        renderer.alias_font_family("JetBrains Mono Variable", ["Inter Variable"]);
        assert_eq!(
            drawn(&renderer, &line("a family no machine has", 400)),
            sans
        );
        assert_eq!(
            drawn(&renderer, &line("JetBrains Mono Variable", 400)),
            mono
        );
        assert_ne!(sans, mono);
    }

    /// Letters set apart join into no ligature, as Chromium has them; set as the font has them, they may.
    #[test]
    fn letters_set_apart_do_not_join() {
        let of = |spaced: bool, name: &str| {
            let features = super::features(spaced, false);
            let found = features.tag_value_list().iter();
            found
                .filter(|(tag, _)| tag == name)
                .map(|(_, value)| *value)
                .next_back()
        };
        for name in ["calt", "clig", "liga"] {
            assert_eq!(of(true, name), Some(0), "{name}");
            assert_ne!(of(false, name), Some(0), "{name}");
        }
    }
}
