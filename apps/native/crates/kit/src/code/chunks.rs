//! When a run of lines, as a file or a diff shows it, is long (`lib/code/chunks.ts`), and how wide a line is. On the web a
//! long one is laid out and painted a chunk at a time, as each comes near the screen (`content-visibility: auto`). Here what
//! shows it draws the lines about what shows and holds the rest's room (`CodeLines`, `Diff`), as every line drawn is laid out
//! again each frame.

/// Lines to a chunk of the web's; a run no longer than this is drawn whole.
pub const CHUNK: usize = 200;

/// How wide a line is, in characters as monospace draws them: a tab as two, the kit's tab size. In UTF-16 units, as
/// the web counts a string.
pub fn width_of(line: &str) -> usize {
    line.chars().map(char::len_utf16).sum::<usize>() + line.matches('\t').count()
}

#[cfg(test)]
mod tests {
    use super::width_of;

    #[test]
    fn a_line_is_as_wide_as_its_characters_with_a_tab_as_two() {
        assert_eq!(width_of("a\tb"), 4);
        assert_eq!(width_of("😀"), 2);
    }
}
