//! A long run of lines, as a file or a diff shows it, drawn in chunks (`lib/code/chunks.ts`). On the web each chunk is
//! laid out and painted only once it comes near the screen (`content-visibility: auto`), held until then at the height
//! its lines will take; every line is still in the page, so it is found, selected and copied as ever. A chunk takes its
//! lines' colours once it comes near too, so a long file's colours cost the window what is seen, not the whole file.
//!
//! Natively each draws what is near the screen by its own strips (`kit-reads`: a diff's, a file's lines): what this keeps is
//! the web's chunk ([`CHUNK`]) and how wide a line is.

/// Lines to a chunk; a run no longer than this is drawn whole.
pub const CHUNK: usize = 200;

/// How wide a line is, in characters as monospace draws them: a tab as two, the kit's tab size. In UTF-16 units, as
/// the web counts a string.
pub fn width_of(line: &str) -> usize {
    line.chars().map(char::len_utf16).sum::<usize>() + line.matches('\t').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_as_wide_as_its_characters_a_tab_two() {
        assert_eq!(width_of("a\tb"), 4);
        assert_eq!(width_of("😀"), 2);
    }
}
