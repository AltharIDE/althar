//! The kit's QR codes, held to the web kit's: `scripts/qr.ts` writes the vendored encoder's modules for each text the
//! kit encodes (tests/qr/golden.json), and each is drawn here the same, module by module.

use althar_kit::qrcodegen::{qr_of, qr_path};
use serde::Deserialize;

#[derive(Deserialize)]
struct Golden {
    path: Path,
    codes: Vec<Code>,
}

#[derive(Deserialize)]
struct Path {
    text: String,
    quiet: usize,
    d: String,
}

#[derive(Deserialize)]
struct Code {
    text: String,
    size: Option<usize>,
    rows: Vec<String>,
}

#[test]
fn encodes_every_text_as_the_web_does() {
    let golden: Golden =
        serde_json::from_str(include_str!("qr/golden.json")).expect("the golden reads");
    for code in &golden.codes {
        let matrix = qr_of(&code.text);
        let short: String = code.text.chars().take(32).collect();
        assert_eq!(matrix.as_ref().map(|it| it.size), code.size, "{short}");
        let Some(matrix) = matrix else { continue };
        for (y, row) in code.rows.iter().enumerate() {
            let native: String = (0..matrix.size)
                .map(|x| if matrix.dark(x, y) { '#' } else { '.' })
                .collect();
            assert_eq!(&native, row, "{short}: row {y}");
        }
    }
    let matrix = qr_of(&golden.path.text).expect("fits");
    assert_eq!(qr_path(&matrix, golden.path.quiet), golden.path.d);
}
