//! DirectWrite's text system, held to what the kit's text needs of it: the kit's own fonts found by the family their
//! files name, each weight its own face, and a font variable on `wght` drawn at the weight asked for. The kit's
//! inline tests hold its widths to Chromium's; these say why a width would be off, where no person has a Windows
//! machine to look at.

#![cfg(windows)]

use std::borrow::Cow;
use std::path::Path;

use gpui_kit::{Font, FontRun, FontWeight, PlatformTextSystem, font, px};
use gpui_platform_windows::DirectWriteTextSystem;

/// Words with wide and narrow letters, long enough that a step of weight shows in their width.
const WORDS: &str = "Hamburgefonstiv minimum 0123456789";

/// The kit's weights (`assets/fonts`): one file each.
const WEIGHTS: [f32; 14] = [
    400., 450., 500., 520., 540., 550., 560., 580., 600., 620., 640., 650., 700., 900.,
];

fn at(family: &'static str, weight: f32) -> Font {
    Font {
        weight: FontWeight(weight),
        ..font(family)
    }
}

/// How wide `WORDS` are in `font` at 64 px, having checked that every glyph is drawn in the font asked for.
fn width(system: &DirectWriteTextSystem, font: &Font) -> f32 {
    let font_id = system.font_id(font).expect("the font");
    let line = system.layout_line(
        WORDS,
        px(64.),
        &[FontRun {
            len: WORDS.len(),
            font_id,
        }],
    );
    assert!(!line.runs.is_empty(), "{font:?} shaped nothing");
    for run in &line.runs {
        assert_eq!(
            run.font_id, font_id,
            "{font:?} was drawn in another font than the one asked for"
        );
    }
    line.width.as_f32()
}

fn with_the_kits_fonts() -> DirectWriteTextSystem {
    let system = DirectWriteTextSystem::new().expect("DirectWrite");
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    let mut fonts = Vec::new();
    for entry in std::fs::read_dir(folder).expect("the kit's fonts") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "ttf") {
            fonts.push(Cow::Owned(std::fs::read(path).unwrap()));
        }
    }
    assert_eq!(fonts.len(), 28);
    system.add_fonts(fonts).expect("the fonts added");
    system
}

#[test]
fn the_kits_fonts_are_found_by_their_family_each_weight_its_own_face() {
    let system = with_the_kits_fonts();
    for (family, units_per_em, ascent) in [
        ("Inter Variable", 2048, 1984.),
        ("JetBrains Mono Variable", 1000, 1020.),
    ] {
        // The file's own metrics, not those of the font the system falls back to.
        for weight in WEIGHTS {
            let metrics = system.font_metrics(system.font_id(&at(family, weight)).unwrap());
            assert_eq!(
                (metrics.units_per_em, metrics.ascent),
                (units_per_em, ascent),
                "{family} at {weight}"
            );
        }
    }
    // Inter is wider at each heavier weight, so each weight was drawn from its own file. (JetBrains Mono is as wide
    // at every weight.)
    let widths: Vec<f32> = WEIGHTS
        .iter()
        .map(|&weight| width(&system, &at("Inter Variable", weight)))
        .collect();
    for (pair, weights) in widths.windows(2).zip(WEIGHTS.windows(2)) {
        assert!(
            pair[0] < pair[1],
            "Inter Variable at {} is {} px wide and at {} is {}: {widths:?}",
            weights[0],
            pair[0],
            weights[1],
            pair[1]
        );
    }
    let mono: Vec<f32> = WEIGHTS
        .iter()
        .map(|&weight| width(&system, &at("JetBrains Mono Variable", weight)))
        .collect();
    assert!(
        mono.iter().all(|&width| (width - mono[0]).abs() < 0.01),
        "{mono:?}"
    );
    // A weight between two files is one of them, as CSS picks it, never a font of the system's.
    let between = system.font_id(&at("Inter Variable", 530.)).unwrap();
    assert_eq!(system.font_metrics(between).units_per_em, 2048);
}

#[test]
fn a_font_variable_on_weight_is_drawn_at_the_weight_asked_for() {
    let system = DirectWriteTextSystem::new().expect("DirectWrite");
    let names = system.all_font_names();
    let installed = |family: &str| names.iter().any(|name| name == family);
    // Measuring tells one weight from another at all: Segoe UI's bold, a file of its own, is wider than its regular.
    let (regular, bold) = (
        width(&system, &at("Segoe UI", 400.)),
        width(&system, &at("Segoe UI", 700.)),
    );
    assert!(
        regular < bold,
        "Segoe UI is {regular} px at 400 and {bold} at 700"
    );
    // Windows' own variable fonts: Segoe UI Variable since Windows 11, Bahnschrift since Windows 10 1709. Each family
    // names a few weights and nothing between them: a face drawn at the nearest named weight is as wide at 450 as at
    // 400. Every one installed is measured and said, so a run says what this Windows has; one whose letters are as
    // wide at every weight (as a face drawn for signs may be) proves nothing either way, and one that widens with
    // each step is the weight asked for, drawn.
    let weights = [400., 450., 500., 550., 600., 650., 700.];
    let mut widened = Vec::new();
    let mut said = Vec::new();
    for family in [
        "Segoe UI Variable Text",
        "Segoe UI Variable Display",
        "Segoe UI Variable Small",
        "Segoe UI Variable",
        "Bahnschrift",
    ] {
        if !installed(family) {
            continue;
        }
        let widths: Vec<f32> = weights
            .iter()
            .map(|&weight| width(&system, &at(family, weight)))
            .collect();
        if widths.windows(2).all(|pair| pair[0] < pair[1]) {
            widened.push(family);
        }
        said.push(format!("{family}: {widths:?}"));
    }
    let variable: Vec<&String> = names
        .iter()
        .filter(|name| name.contains("Variable") || name.contains("Bahn"))
        .collect();
    println!("variable fonts here: {variable:?}\n{}", said.join("\n"));
    assert!(
        !widened.is_empty(),
        "no variable font of Windows' was wider at each of {weights:?} (installed: {variable:?}):\n{}",
        said.join("\n")
    );
}

/// Brackets round English in a sentence read from the right face the words they hold: what opens stands at their right, so
/// it is drawn as the one that closes is among English (UAX #9's L4). A line set from the left, whatever it says, has
/// them the wrong way round once it is put in the order it is seen.
#[test]
fn brackets_in_a_sentence_from_the_right_face_what_they_hold() {
    let system = DirectWriteTextSystem::new().expect("DirectWrite");
    let font_id = system.font_id(&font("Segoe UI")).expect("Segoe UI");
    let drawn_as = |text: &str, bracket: char| {
        let run = FontRun {
            len: text.len(),
            font_id,
        };
        let line = system.layout_line(text, px(16.), &[run]);
        let at = text.find(bracket).unwrap();
        let glyphs = line
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|glyph| (run.font_id, glyph)));
        let mut found = glyphs.filter(|(_, glyph)| glyph.index == at);
        let (font, glyph) = found.next().expect("the bracket's glyph");
        (font, glyph.id)
    };
    let english = "Open (Settings) now";
    let (opens, closes) = (drawn_as(english, '('), drawn_as(english, ')'));
    assert_ne!(opens, closes);
    for sentence in ["افتح (Settings) الآن", "פתח (Settings) עכשיו"] {
        assert_eq!(
            (drawn_as(sentence, '('), drawn_as(sentence, ')')),
            (closes, opens),
            "{sentence}"
        );
    }
}
