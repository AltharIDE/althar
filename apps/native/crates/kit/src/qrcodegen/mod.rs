//! QR codes, as the phone's pairing draws them (`packages/ui/src/setup/Phones/qr.ts` on the vendored encoder,
//! `lib/qrcodegen`): Nayuki's QR Code generator, here its Rust edition (the `qrcodegen` crate, the same library and
//! version as the web's vendored TypeScript), at error correction L, which a screen's clean code needs and keeps least
//! dense. `scripts/qr.ts` writes the web's modules for the texts the kit encodes (a pairing link and code among them),
//! and the crate's tests hold these to them, module by module (`tests/qr.rs`).

use ::qrcodegen::{QrCode, QrCodeEcc};

/// A QR's modules: dark or not, `size` square.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    modules: Vec<bool>,
}

impl QrMatrix {
    /// Whether the module at (`x`, `y`) is dark: light outside the code, as the web's `getModule` has it.
    pub fn dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }
}

/// The QR of `text`, or None where it is past what a QR holds (a workspace whose certificate is large makes such a
/// code: the code to paste stays).
pub fn qr_of(text: &str) -> Option<QrMatrix> {
    let code = QrCode::encode_text(text, QrCodeEcc::Low).ok()?;
    let size = code.size() as usize;
    let modules = (0..size)
        .flat_map(|y| (0..size).map(move |x| (x, y)))
        .map(|(x, y)| code.get_module(x as i32, y as i32))
        .collect();
    Some(QrMatrix { size, modules })
}

/// One SVG path for every dark module, with a quiet zone of `quiet` modules around (`qrPath`): what the web draws, for
/// a picture of it kept as SVG.
pub fn qr_path(matrix: &QrMatrix, quiet: usize) -> String {
    let mut d = String::new();
    for y in 0..matrix.size {
        for x in 0..matrix.size {
            if matrix.dark(x, y) {
                d.push_str(&format!("M{} {}h1v1h-1z", x + quiet, y + quiet));
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_short_text_at_the_smallest_size_and_refuses_one_too_long() {
        let matrix = qr_of("Hello, world!").expect("fits");
        assert_eq!(matrix.size, 21);
        // A finder's corner is dark, and nothing past the code is.
        assert!(matrix.dark(0, 0) && !matrix.dark(21, 0));
        assert!(qr_of(&"x".repeat(3000)).is_none());
    }
}
