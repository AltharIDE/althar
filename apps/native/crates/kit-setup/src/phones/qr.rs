//! `setup/Phones/qr.ts`: a QR's modules and the one SVG path they make, on the kit's encoder
//! (`althar_kit::qrcodegen`, the web's `lib/qrcodegen`).

pub use althar_kit::qrcodegen::{QrMatrix, qr_of, qr_path};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_square_and_has_its_finders() {
        let matrix = qr_of("https://althar.ai/pair#x").expect("fits");
        assert!(matrix.size >= 21 && (matrix.size - 21).is_multiple_of(4));
        assert!(
            matrix.dark(0, 0) && matrix.dark(matrix.size - 1, 0) && matrix.dark(0, matrix.size - 1)
        );
    }

    #[test]
    fn the_path_draws_each_dark_module_inside_the_quiet_zone() {
        let matrix = qr_of("a").expect("fits");
        let path = qr_path(&matrix, 2);
        let dark = (0..matrix.size)
            .flat_map(|y| (0..matrix.size).map(move |x| (x, y)))
            .filter(|&(x, y)| matrix.dark(x, y))
            .count();
        assert_eq!(path.matches('M').count(), dark);
        assert!(path.starts_with("M2 2h1v1h-1z"));
    }

    #[test]
    fn a_text_too_long_makes_no_code() {
        assert!(qr_of(&"x".repeat(3000)).is_none());
    }
}
