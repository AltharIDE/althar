//! What of glibc's Althar would ask for in a version newer than the oldest Linux it opens on (scripts/package/needs.ts): made
//! here, so that the program links to its own. `hypot` was made anew in 2.35, and a program linked where that is asks for it.

/// The length of (x, y), as C's.
#[unsafe(no_mangle)]
extern "C" fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

#[unsafe(no_mangle)]
extern "C" fn hypotf(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_length_is_the_same_by_ours() {
        // By std, whose own calls these are.
        assert_eq!(std::hint::black_box(3.0f64).hypot(4.0), 5.0);
        assert_eq!(std::hint::black_box(3.0f32).hypot(4.0), 5.0);
        assert_eq!(
            std::hint::black_box(f64::INFINITY).hypot(f64::NAN),
            f64::INFINITY
        );
        assert_eq!(
            std::hint::black_box(1e300f64).hypot(1e300),
            1e300 * std::f64::consts::SQRT_2
        );
    }
}
