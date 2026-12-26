//! Which family a letter none of its words' own fonts has is drawn in, as Chromium chooses it on Windows, so words wrap and
//! are cut where a browser's are: the rest of the stack, then a browser's standard font, then a family by the letter's
//! script (Chromium 152's `font_fallback_win.cc`), then those with the most letters (`font_cache_skia_win.cc`). What none of
//! them has is left to DirectWrite's own fallback, as Chromium leaves it.

use std::ops::Range;

use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

/// What the choice asks of the fonts.
pub(crate) trait Fonts {
    /// Whether the words' own font, at this place of the text, has all of a cluster.
    fn own_has(&mut self, at: usize, cluster: &str) -> bool;
    /// The rest of the stack the words here are set in.
    fn stack(&self, at: usize) -> Vec<String>;
    /// Whether the system has a family.
    fn installed(&mut self, family: &str) -> bool;
    /// Whether a family has all of a cluster; none the system lacks does.
    fn has(&mut self, family: &str, cluster: &str) -> bool;
}

/// What the generic names and the standard font are in a browser whose person chose nothing else.
const STANDARD: &str = "Times New Roman";
const SYMBOLS: &str = "Segoe UI Symbol";

fn generic(name: &str) -> Option<&str> {
    match name {
        "sans-serif" => Some("Arial"),
        "monospace" => Some("Consolas"),
        // The system's own words, which the stacks name themselves; and the fonts of a Mac, which nobody has here.
        "system-ui" | "ui-monospace" | "-apple-system" | "BlinkMacSystemFont" => None,
        own => Some(own),
    }
}

/// The fonts Han is read in where words don't say their language: the system's.
pub(crate) fn han(locale: &str) -> &'static [&'static str] {
    let locale = locale.to_ascii_lowercase();
    match locale.split(['-', '_']).next() {
        Some("ja") => KANA,
        Some("ko") => HANGUL,
        Some("zh")
            if ["hant", "tw", "hk", "mo"]
                .iter()
                .any(|of| locale.contains(of)) =>
        {
            TRADITIONAL
        }
        _ => SIMPLIFIED,
    }
}

const KANA: &[&str] = &[
    "Noto Sans JP",
    "Noto Sans CJK JP",
    "Meiryo",
    "Yu Gothic",
    "MS PGothic",
    "Microsoft YaHei",
];
const HANGUL: &[&str] = &["Noto Sans KR", "Noto Sans CJK KR", "Malgun Gothic", "Gulim"];
const SIMPLIFIED: &[&str] = &[
    "Noto Sans SC",
    "Noto Sans CJK SC",
    "Microsoft YaHei",
    "SimSun",
];
const TRADITIONAL: &[&str] = &[
    "Noto Sans TC",
    "Noto Sans CJK TC",
    "Microsoft JhengHei",
    "PMingLiU",
];
const MATHS: &[&str] = &["Cambria Math", SYMBOLS, "Code2000"];
const SIGNS: &[&str] = &[SYMBOLS, "Segoe UI Emoji"];

/// Those with the most letters, asked once a script's own family lacks one.
const WIDE: &[&str] = &[
    "Tahoma",
    "Arial Unicode MS",
    "Lucida Sans Unicode",
    "Microsoft Sans Serif",
    "Palatino Linotype",
    "DejaVu Serif",
    "FreeSerif",
    "FreeSans",
    "Gentium",
    "GentiumAlt",
    "MS PGothic",
    "SimSun",
    "Gulim",
    "PMingLiU",
    "Code2000",
];
const WIDE_HAN: &[&str] = &[
    "Arial Unicode MS",
    "MS PGothic",
    "SimSun",
    "Gulim",
    "PMingLiU",
    "WenQuanYi Zen Hei",
    "AR PL ShanHeiSun Uni",
    "AR PL ZenKai Uni",
    "HAN NOM A",
    "Code2000",
];

/// The families for a letter, the first the system has being the one asked, and those asked after it.
fn choices(
    letter: char,
    han: &'static [&'static str],
) -> (&'static [&'static str], &'static [&'static str]) {
    let code = letter as u32;
    if is_a_sign_and_an_emoji(code) {
        return (SIGNS, WIDE);
    }
    match code {
        0x1f100..=0x1f1ff | 0x1f600..=0x1f64f => return (SIGNS, WIDE),
        0x2600..=0x27bf
        | 0x2b00..=0x2bff
        | 0x10330..=0x1034f
        | 0x1f0a0..=0x1f0ff
        | 0x1f300..=0x1f5ff
        | 0x1f680..=0x1f77f => return (&[SYMBOLS], WIDE),
        0x2190..=0x23ff
        | 0x25a0..=0x25ff
        | 0x27c0..=0x27ff
        | 0x2900..=0x2aff
        | 0x1d400..=0x1d7ff
        | 0x1ee00..=0x1eeff
        | 0x1f780..=0x1f7ff => return (MATHS, WIDE),
        0x20000..=0x2ffff => {
            let by = match code {
                0x2ebf0..=0x2ee5f => &["SimSun-ExtG"],
                _ if han == TRADITIONAL => &["PMingLiU-ExtB"],
                _ => &["SimSun-ExtB"],
            };
            return (by, WIDE_HAN);
        }
        0x30000..=0x3ffff => return (&["SimSun-ExtG"], WIDE_HAN),
        0x10000.. => return (&[], WIDE),
        // Full-width letters, and the marks of what is written with Han.
        0xff01..=0xff5e | 0x3000..=0x303f => return (han, WIDE_HAN),
        _ => {}
    }
    let by: &[&str] = match letter.script() {
        Script::Han => return (han, WIDE_HAN),
        Script::Hiragana | Script::Katakana => KANA,
        // Its marks, which no one script has.
        _ if matches!(code, 0x3040..=0x30ff | 0xff65..=0xff9f) => KANA,
        Script::Hangul => HANGUL,
        Script::Bopomofo => TRADITIONAL,
        Script::Arabic => &["Tahoma", "Segoe UI"],
        Script::Armenian => &["Segoe UI", "Sylfaen"],
        Script::Bengali => &["Nirmala UI", "Vrinda"],
        Script::Braille | Script::Coptic => &[SYMBOLS],
        Script::Buginese => &["Leelawadee UI"],
        Script::Canadian_Aboriginal => &["Gadugi", "Euphemia"],
        Script::Cherokee => &["Gadugi", "Plantagenet"],
        Script::Cyrillic | Script::Greek | Script::Latin => &[STANDARD],
        Script::Devanagari => &["Nirmala UI", "Mangal"],
        Script::Ethiopic => &[
            "Nyala",
            "Abyssinica SIL",
            "Ethiopia Jiret",
            "Visual Geez Unicode",
            "GF Zemen Unicode",
            "Ebrima",
        ],
        Script::Georgian => &["Sylfaen", "Segoe UI"],
        Script::Glagolitic | Script::Ogham | Script::Runic => &["Segoe UI Historic", SYMBOLS],
        Script::Gujarati => &["Nirmala UI", "Shruti"],
        Script::Gurmukhi => &["Nirmala UI", "Raavi"],
        Script::Hebrew => &["David", "Segoe UI"],
        Script::Javanese => &["Javanese Text"],
        Script::Kannada => &["Tunga", "Nirmala UI"],
        Script::Khmer => &[
            "Leelawadee UI",
            "Khmer UI",
            "Khmer OS",
            "MoolBoran",
            "DaunPenh",
        ],
        Script::Lao => &[
            "Leelawadee UI",
            "Lao UI",
            "DokChampa",
            "Saysettha OT",
            "Phetsarath OT",
            "Code2000",
        ],
        Script::Lisu => &["Segoe UI"],
        Script::Malayalam => &["Nirmala UI", "Kartika"],
        Script::Meetei_Mayek | Script::Ol_Chiki => &["Nirmala UI"],
        Script::Mongolian => &["Mongolian Baiti"],
        Script::Myanmar => &["Myanmar Text", "Padauk", "Parabaik", "Myanmar3", "Code2000"],
        Script::New_Tai_Lue => &["Microsoft New Tai Lue"],
        Script::Nko | Script::Tifinagh | Script::Vai => &["Ebrima"],
        Script::Oriya => &["Kalinga", "ori1Uni", "Lohit Oriya", "Nirmala UI"],
        Script::Phags_Pa => &["Microsoft PhagsPa"],
        Script::Sinhala => &["Iskoola Pota", "AksharUnicode", "Nirmala UI"],
        Script::Syriac => &["Estrangelo Edessa", "Estrangelo Nisibin", "Code2000"],
        Script::Tai_Le => &["Microsoft Tai Le"],
        Script::Tamil => &["Nirmala UI", "Latha"],
        Script::Telugu => &["Nirmala UI", "Gautami"],
        Script::Thaana => &["MV Boli"],
        Script::Thai => &["Tahoma", "Leelawadee UI", "Leelawadee"],
        Script::Tibetan => &["Microsoft Himalaya", "Jomolhari", "Tibetan Machine Uni"],
        Script::Yi => &["Microsoft Yi Baiti", "Nuosu SIL", "Code2000"],
        _ => &[],
    };
    (by, WIDE)
}

/// `Emoji`, outside the blocks of signs: one of them asked for as words is drawn in the signs' font.
fn is_a_sign_and_an_emoji(code: u32) -> bool {
    matches!(code,
        0xa9 | 0xae | 0x203c | 0x2049 | 0x2122 | 0x2139
        | 0x2194..=0x2199 | 0x21a9..=0x21aa | 0x231a..=0x231b | 0x2328 | 0x23cf
        | 0x23e9..=0x23f3 | 0x23f8..=0x23fa | 0x24c2 | 0x25aa..=0x25ab | 0x25b6 | 0x25c0
        | 0x25fb..=0x25fe | 0x2934..=0x2935 | 0x3030 | 0x303d | 0x3297 | 0x3299
        | 0x1f3fb..=0x1f3ff)
}

/// The signs a skin tone turns, `Emoji_Modifier_Base`.
fn takes_a_tone(letter: char) -> bool {
    matches!(letter as u32,
        0x261d | 0x26f9 | 0x270a..=0x270d | 0x1f385 | 0x1f3c2..=0x1f3c4 | 0x1f3c7 | 0x1f3ca..=0x1f3cc
        | 0x1f442..=0x1f443 | 0x1f446..=0x1f450 | 0x1f466..=0x1f478 | 0x1f47c | 0x1f481..=0x1f483
        | 0x1f485..=0x1f487 | 0x1f48f | 0x1f491 | 0x1f4aa | 0x1f574..=0x1f575 | 0x1f57a | 0x1f590
        | 0x1f595..=0x1f596 | 0x1f645..=0x1f647 | 0x1f64b..=0x1f64f | 0x1f6a3 | 0x1f6b4..=0x1f6b6
        | 0x1f6c0 | 0x1f6cc | 0x1f90c | 0x1f90f | 0x1f918..=0x1f91f | 0x1f926 | 0x1f930..=0x1f939
        | 0x1f93c..=0x1f93e | 0x1f977 | 0x1f9b5..=0x1f9b6 | 0x1f9b8..=0x1f9b9 | 0x1f9bb
        | 0x1f9cd..=0x1f9cf | 0x1f9d1..=0x1f9dd | 0x1fac3..=0x1fac5 | 0x1faf0..=0x1faf8)
}

/// An emoji's cluster without the swatch at its end: a skin tone after what takes none is a sign of its own.
pub(crate) fn without_a_swatch(text: &str, cluster: Range<usize>) -> Range<usize> {
    let mut before = text[cluster.clone()].char_indices().rev();
    let Some((at, '\u{1f3fb}'..='\u{1f3ff}')) = before.next() else {
        return cluster;
    };
    let turned = before.find(|(_, letter)| *letter != '\u{fe0f}');
    match turned {
        Some((_, letter)) if takes_a_tone(letter) => cluster,
        _ => cluster.start..cluster.start + at,
    }
}

/// A cluster of one stretch of a script, and where it is.
struct Lacking<'a> {
    at: usize,
    cluster: &'a str,
}

/// The families of the places in `text` its own fonts lack, where one is chosen. `runs` are where its fonts change, and
/// `emoji` what is drawn as such, in order.
pub(crate) fn families(
    text: &str,
    runs: impl IntoIterator<Item = usize>,
    emoji: &[Range<usize>],
    han: &'static [&'static str],
    fonts: &mut impl Fonts,
) -> Vec<(Range<usize>, String)> {
    let mut taken = Vec::new();
    if text.is_ascii() {
        return taken;
    }
    let mut ends = runs.into_iter().peekable();
    let mut emoji = emoji.iter().peekable();
    // The stretch of one script so far; what no one script has goes with the letters before it, or else those after.
    let mut lacking: Vec<Lacking> = Vec::new();
    let mut script: Option<Script> = None;
    for (at, cluster) in text.grapheme_indices(true) {
        while ends.next_if(|end| *end <= at).is_some() {
            choose(&mut lacking, han, fonts, &mut taken);
        }
        while emoji.next_if(|one| one.end <= at).is_some() {}
        let mut cluster = cluster;
        let mut at = at;
        if let Some(one) = emoji.peek().filter(|one| one.start <= at) {
            choose(&mut lacking, han, fonts, &mut taken);
            let end = at + cluster.len();
            if one.end >= end {
                continue;
            }
            // Its swatch, a sign of its own.
            cluster = &text[one.end..end];
            at = one.end;
        }
        let of = cluster
            .chars()
            .map(|letter| letter.script())
            .find(|of| !matches!(of, Script::Common | Script::Inherited | Script::Unknown));
        if let Some(of) = of {
            if script.is_some_and(|before| before != of) {
                choose(&mut lacking, han, fonts, &mut taken);
            }
            script = Some(of);
        }
        if !cluster.is_ascii() && !fonts.own_has(at, cluster) {
            lacking.push(Lacking { at, cluster });
        }
    }
    choose(&mut lacking, han, fonts, &mut taken);
    taken.sort_by_key(|(range, _)| range.start);
    // Beside each other in one family, they are shaped together.
    let mut joined: Vec<(Range<usize>, String)> = Vec::with_capacity(taken.len());
    for (range, family) in taken {
        match joined.last_mut() {
            Some((before, of)) if before.end == range.start && *of == family => {
                before.end = range.end
            }
            _ => joined.push((range, family)),
        }
    }
    joined
}

/// Chooses for one stretch, as a browser shapes it: each family is given all it has of what is still lacking, and the first
/// letter left says which is asked next.
fn choose(
    lacking: &mut Vec<Lacking>,
    han: &'static [&'static str],
    fonts: &mut impl Fonts,
    taken: &mut Vec<(Range<usize>, String)>,
) {
    let Some(first) = lacking.first() else {
        return;
    };
    let stack = fonts.stack(first.at);
    let stack = stack.iter().filter_map(|name| generic(name));
    let stack: Vec<_> = stack.chain([STANDARD]).map(str::to_owned).collect();
    let mut give = |family: &str, lacking: &mut Vec<Lacking>, fonts: &mut _| {
        let before = lacking.len();
        lacking.retain(|one| {
            let has = Fonts::has(fonts, family, one.cluster);
            if has {
                taken.push((one.at..one.at + one.cluster.len(), family.to_owned()));
            }
            !has
        });
        lacking.len() < before
    };
    for family in &stack {
        give(family, lacking, fonts);
    }
    let mut asked = 0;
    while let Some(one) = lacking.get(asked) {
        let cluster = one.cluster;
        let letter = cluster.chars().next().unwrap_or_default();
        let (by, wide) = choices(letter, han);
        let by = by.iter().find(|family| fonts.installed(family));
        let family = (by.into_iter().chain(wide)).find(|family| fonts.has(family, cluster));
        // Given to none, it is DirectWrite's.
        if !family.is_some_and(|family| give(family, lacking, fonts)) {
            asked += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer with these families, each with the letters of its ranges.
    struct Computer {
        families: Vec<(&'static str, Vec<std::ops::RangeInclusive<char>>)>,
        own: Vec<std::ops::RangeInclusive<char>>,
        stack: Vec<&'static str>,
    }

    fn all(ranges: &[std::ops::RangeInclusive<char>], cluster: &str) -> bool {
        (cluster.chars()).all(|letter| ranges.iter().any(|range| range.contains(&letter)))
    }

    impl Fonts for Computer {
        fn own_has(&mut self, _: usize, cluster: &str) -> bool {
            all(&self.own, cluster)
        }
        fn stack(&self, _: usize) -> Vec<String> {
            self.stack.iter().map(|name| (*name).to_owned()).collect()
        }
        fn installed(&mut self, family: &str) -> bool {
            self.families.iter().any(|(name, _)| *name == family)
        }
        fn has(&mut self, family: &str, cluster: &str) -> bool {
            (self.families.iter()).any(|(name, has)| *name == family && all(has, cluster))
        }
    }

    /// As much of a Windows as these words ask of.
    fn windows(stack: &[&'static str]) -> Computer {
        let arabic = '\u{600}'..='\u{6ff}';
        let hebrew = '\u{590}'..='\u{5ff}';
        let thai = '\u{e00}'..='\u{e7f}';
        let (marks, kana) = ('\u{3000}'..='\u{303f}', '\u{3040}'..='\u{30ff}');
        let (han, wide) = ('\u{4e00}'..='\u{9fff}', '\u{ff00}'..='\u{ff5f}');
        let accents = '\u{300}'..='\u{36f}';
        Computer {
            families: vec![
                (
                    "Segoe UI",
                    vec![arabic.clone(), hebrew.clone(), ' '..='~', accents.clone()],
                ),
                ("Consolas", vec![' '..='~', accents]),
                (STANDARD, vec![arabic.clone(), hebrew.clone(), ' '..='~']),
                ("Tahoma", vec![arabic, hebrew, thai.clone()]),
                ("Leelawadee UI", vec![thai]),
                (
                    "Yu Gothic",
                    vec![marks.clone(), kana.clone(), han.clone(), wide.clone()],
                ),
                ("Microsoft YaHei", vec![marks, kana, han, wide]),
                ("Malgun Gothic", vec!['\u{ac00}'..='\u{d7a3}']),
                ("Cambria Math", vec!['\u{2190}'..='\u{23ff}']),
                (
                    SYMBOLS,
                    vec!['\u{2190}'..='\u{27bf}', '\u{1f3fb}'..='\u{1f3ff}'],
                ),
                ("SimSun-ExtB", vec!['\u{20000}'..='\u{2a6df}']),
            ],
            own: vec!['\0'..='~', '\u{301}'..='\u{301}', '\u{2192}'..='\u{2192}'],
            stack: stack.to_vec(),
        }
    }

    const SANS: &[&str] = &[
        "Inter",
        "-apple-system",
        "Segoe UI",
        "system-ui",
        "sans-serif",
    ];
    const MONO: &[&str] = &[
        "JetBrains Mono",
        "ui-monospace",
        "SF Mono",
        "Menlo",
        "Consolas",
    ];

    fn drawn(text: &str, stack: &[&'static str]) -> Vec<(String, String)> {
        let families = families(text, [], &[], han("en-US"), &mut windows(stack));
        let families = families.into_iter();
        families
            .map(|(range, family)| (text[range].to_owned(), family))
            .collect()
    }
    fn said(words: &[(&str, &str)]) -> Vec<(String, String)> {
        let words = words.iter();
        words
            .map(|(text, family)| ((*text).to_owned(), (*family).to_owned()))
            .collect()
    }

    /// As Electron said of each on Windows, by `CSS.getPlatformFontsForNode`.
    #[test]
    fn a_letter_its_words_lack_is_drawn_in_chromiums_family() {
        assert_eq!(drawn("Refunds → 1", SANS), []);
        // The stack's first, and among monospaced words the standard font.
        assert_eq!(drawn("متجر v2", SANS), said(&[("متجر", "Segoe UI")]));
        assert_eq!(drawn("متجر v2", MONO), said(&[("متجر", STANDARD)]));
        assert_eq!(drawn("บันทึก", SANS), said(&[("บันทึก", "Tahoma")]));
        assert_eq!(
            drawn("환불 1분", SANS),
            said(&[("환불", "Malgun Gothic"), ("분", "Malgun Gothic")])
        );
        assert_eq!(
            drawn("⇄ ⌘", SANS),
            said(&[("⇄", "Cambria Math"), ("⌘", "Cambria Math")])
        );
        assert_eq!(drawn("𠀀", SANS), said(&[("𠀀", "SimSun-ExtB")]));
        // A letter with an accent its font lacks is another font's whole.
        assert_eq!(
            drawn("n\u{302}\u{303} n", SANS),
            said(&[("n\u{302}\u{303}", "Segoe UI")])
        );
    }

    #[test]
    fn japanese_is_drawn_by_its_scripts_and_its_marks_go_with_them() {
        assert_eq!(
            drawn("セッションを維持し、", SANS),
            said(&[
                ("セッションを", "Yu Gothic"),
                ("維持", "Microsoft YaHei"),
                ("し、", "Yu Gothic"),
            ])
        );
        assert_eq!(
            drawn("截图，按（新）", SANS),
            said(&[("截图，按（新）", "Microsoft YaHei")])
        );
        // A mark first is asked by itself, and what follows it goes with it.
        assert_eq!(
            drawn("「デプロイ」", SANS),
            said(&[("「デプロイ」", "Microsoft YaHei")])
        );
    }

    #[test]
    fn han_is_read_in_the_systems_language() {
        assert_eq!(han("ja-JP"), KANA);
        assert_eq!(han("zh-Hant-TW"), TRADITIONAL);
        assert_eq!(han("zh-CN"), SIMPLIFIED);
        assert_eq!(han("ko-KR"), HANGUL);
    }

    #[test]
    fn a_skin_tone_after_what_takes_none_is_a_sign() {
        let split = |text: &str| without_a_swatch(text, 0..text.len()).end;
        assert_eq!(split("💱🏽"), "💱".len());
        assert_eq!(split("👍🏿"), "👍🏿".len());
        assert_eq!(split("☝\u{fe0f}🏿"), "☝\u{fe0f}🏿".len());
        assert_eq!(split("👩🏽‍💻"), "👩🏽‍💻".len());
        assert_eq!(split("🏽"), 0);
        let text = "💱🏽";
        let emoji = [without_a_swatch(text, 0..text.len())];
        let families = families(text, [], &emoji, han("en-US"), &mut windows(SANS));
        assert_eq!(families, [("💱".len()..text.len(), SYMBOLS.to_owned())]);
    }
}
