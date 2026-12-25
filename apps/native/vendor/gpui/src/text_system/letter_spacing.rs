use unicode_segmentation::GraphemeCursor;

/// Whether the letter at `at` in `text` is of a script whose letters join, so that a browser sets no space after it (CSS
/// Text, "cursive scripts"). A figure or a point is of the script before it, or after it where none is, and a space of none.
///
/// The text system on Linux asks it of the script itself, as its shaper knows it.
pub fn letters_join(text: &str, at: usize) -> bool {
    let Some(here) = text[at..].chars().next() else {
        return false;
    };
    if here.is_whitespace() {
        return false;
    }
    let of_a_script = |letter: &char| letter.is_alphabetic();
    let letter = Some(here)
        .filter(of_a_script)
        .or_else(|| text[..at].chars().rev().find(of_a_script))
        .or_else(|| text[at..].chars().find(of_a_script));
    letter.is_some_and(is_of_joined_letters)
}

/// Where the letter starts that what stands at `at` in `text` is of: an accent's own is before it.
pub fn letter_start(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    if cursor.is_boundary(text, 0).unwrap_or(true) {
        return at;
    }
    cursor.prev_boundary(text, 0).ok().flatten().unwrap_or(at)
}

/// Has each glyph of a run that reads from the left at no later a place in its text than those drawn after it. `places` has
/// each glyph's, in the order they are drawn: a vowel sign drawn before the letters it is written after (क्षि) is where they
/// start, as HarfBuzz has it, so what is selected from there has them.
pub fn places_as_drawn(places: &mut [usize]) {
    let mut after = usize::MAX;
    for place in places.iter_mut().rev() {
        after = after.min(*place);
        *place = after;
    }
}

/// The blocks of Arabic, Syriac, N'Ko, Mandaic, Mongolian, Phags-pa, Manichaean, Psalter Pahlavi, Hanifi Rohingya, Sogdian
/// and Adlam.
fn is_of_joined_letters(letter: char) -> bool {
    matches!(letter as u32,
        0x0600..=0x077f
        | 0x07c0..=0x07ff
        | 0x0840..=0x08ff
        | 0x1800..=0x18af
        | 0xa840..=0xa87f
        | 0xfb50..=0xfdff
        | 0xfe70..=0xfefe
        | 0x10ac0..=0x10aff
        | 0x10b80..=0x10baf
        | 0x10d00..=0x10d3f
        | 0x10f30..=0x10f6f
        | 0x1e900..=0x1e95f
        | 0x1ee00..=0x1eeff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_drawn_before_its_letters_is_where_they_start() {
        // `क्षि ह é`: the sign, its letters as one glyph, a space, and on.
        let mut places = [3, 0, 4, 5, 6, 7];
        places_as_drawn(&mut places);
        assert_eq!(places, [0, 0, 4, 5, 6, 7]);
        // An accent drawn after its letter keeps its own.
        let mut places = [0, 1, 2];
        places_as_drawn(&mut places);
        assert_eq!(places, [0, 1, 2]);
    }

    #[test]
    fn letters_that_join_are_told_with_what_stands_among_them() {
        let joined = |text: &str| -> String {
            let letters = text.char_indices();
            letters
                .map(|(at, _)| if letters_join(text, at) { 'j' } else { '.' })
                .collect()
        };
        assert_eq!(joined("abc, 1"), "......");
        assert_eq!(joined("تحد 10."), "jjj.jjj");
        assert_eq!(joined("10 تح a1"), "jj.jj...");
        // Hebrew's don't, nor Thai's.
        assert_eq!(joined("מכי ทั่"), ".......");
        assert_eq!(joined("12 !"), "....");
    }

    #[test]
    fn an_accent_is_of_its_letter() {
        let text = "e\u{301}\u{302}e";
        assert_eq!([0, 1, 3, 5].map(|at| letter_start(text, at)), [0, 0, 0, 5]);
    }
}
