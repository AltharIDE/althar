//! A new project's ink, the colour its mark is drawn in (the contract's `projects/inks.ts`). The runtime picks it when a
//! project is made without one; the window shows the same pick before the project is made, so the person can keep it or
//! choose another.

use althar_contract::ProjectInk;

/// The first ink, from where the seed (the project's id) points, that no other project has, while one is free. It is
/// chosen once, when the project is made, and kept until the person picks another: worked out again, it would change as
/// other projects come and go.
pub fn ink_for(seed: &str, taken: &[ProjectInk]) -> ProjectInk {
    let inks = ProjectInk::ALL;
    // FNV-1a: the same seed always starts at the same ink.
    let hash = seed.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    let start = hash as usize % inks.len();
    (0..inks.len())
        .map(|step| inks[(start + step) % inks.len()])
        .find(|ink| !taken.contains(ink))
        .unwrap_or(inks[start])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_ink_from_where_the_id_points() {
        // As the contract's inkFor picks them.
        assert_eq!(ink_for("", &[]), ProjectInk::ALL[0x811c_9dc5 % 12]);
        let first = ink_for("proj_1", &[]);
        assert_eq!(ink_for("proj_1", &[]), first);
        let next = ink_for("proj_1", &[first]);
        assert_ne!(next, first);
        assert_eq!(ink_for("proj_1", ProjectInk::ALL), first);
    }
}
