//! The kit's code colouring held to Shiki's: each snippet in `tests/syntax/corpus`, one for every language the kit
//! loads, coloured here and by the web kit's own `slices()` (`bun apps/native/scripts/syntax.ts` writes what Shiki
//! gives to `tests/syntax/golden.json`), compared line by line: every run of one ink, its words and its ink, the same.

use std::{collections::BTreeMap, fs, path::Path};

use althar_kit::code::{SHIKI, Style, shiki, stretches};
use serde::Deserialize;

#[derive(Deserialize)]
struct Golden {
    shiki: String,
    slice: usize,
    languages: BTreeMap<String, Language>,
}

#[derive(Deserialize)]
struct Language {
    file: String,
    lines: Vec<Vec<Vec<String>>>,
}

/// A run's ink as the golden writes it: the colour's name, `+i` for italic and `+b` for bold; nothing for none.
fn key(style: Style) -> String {
    let mut key = style
        .ink
        .map(|ink| ink.name())
        .unwrap_or_default()
        .to_owned();
    if style.italic {
        key.push_str("+i");
    }
    if style.bold {
        key.push_str("+b");
    }
    key
}

/// Languages the native colouring is known to part from Shiki's in, and why; each must still part (so it is taken off
/// this list once it doesn't), and no other may.
///
/// - Swift: irosashi 0.4.0 keeps, in a rule it pushes, the anchor its begin left (`tokenizer/line.rs`,
///   `anchor_position: Some(m.end())`), where vscode-textmate keeps the anchor from before the push, and so restores
///   after a pop. Swift's inherited types end on `(?!\G)` once a type name inside them pops: in irosashi `\G` is
///   still at the name's end there, so the type runs on over `,` and `{`, and the struct's body is never entered.
///   Shiki (vscode-textmate) ends it after the name. One line fixes irosashi: push the anchor from before the push.
const KNOWN: &[&str] = &["swift"];

fn read() -> Golden {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/syntax/golden.json");
    serde_json::from_str(&fs::read_to_string(path).expect("the golden")).expect("the golden reads")
}

#[test]
fn colours_every_language_as_shiki_does() {
    let golden = read();
    assert_eq!(
        golden.shiki, SHIKI,
        "the golden is of another Shiki: run the script again"
    );
    assert_eq!(golden.slice, shiki::SLICE);
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/syntax/corpus");
    let mut differ = Vec::new();
    let mut report = Vec::new();
    for (lang, expected) in &golden.languages {
        let source = fs::read_to_string(corpus.join(&expected.file)).expect("the snippet");
        let text = source.strip_suffix('\n').unwrap_or(&source);
        let lines = shiki::colour(text.to_owned(), lang).expect("a grammar");
        let rows: Vec<&str> = text.split('\n').collect();
        assert_eq!(lines.len(), expected.lines.len(), "{lang}: how many lines");
        let known = KNOWN.contains(&lang.as_str());
        let mut same = 0;
        for (at, (runs, want)) in lines.iter().zip(&expected.lines).enumerate() {
            let row = rows[at].strip_suffix('\r').unwrap_or(rows[at]);
            let got: Vec<Vec<String>> = stretches(row, runs)
                .map(|(text, style)| match key(style) {
                    key if key.is_empty() => vec![text.to_owned()],
                    key => vec![text.to_owned(), key],
                })
                .collect();
            if got == *want {
                same += 1;
            } else if !known {
                differ.push(format!(
                    "{lang} line {}:\n  shiki:  {}\n  native: {}",
                    at + 1,
                    serde_json::to_string(want).unwrap_or_default(),
                    serde_json::to_string(&got).unwrap_or_default()
                ));
            }
        }
        report.push(format!(
            "{lang}: {same}/{} lines{}",
            lines.len(),
            if known { " (known to part)" } else { "" }
        ));
        if known {
            assert!(
                same < lines.len(),
                "{lang} is coloured as Shiki colours it now: take it off KNOWN"
            );
        }
    }
    println!("{}", report.join("\n"));
    assert!(
        differ.is_empty(),
        "{} lines differ from Shiki's:\n{}",
        differ.len(),
        differ.join("\n")
    );
}
