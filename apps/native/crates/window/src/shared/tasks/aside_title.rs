//! A title for a chat from the person's words (`shared/tasks/asideTitle.ts`).

/// The longest a task's title may be (the runtime's `TITLE_LENGTH`).
pub const TITLE: usize = 60;

/// A title for a chat from the person's words, an aside's or one started on the home: their first line, cut at a word to
/// fit a task's title. Lengths count UTF-16 units, as the renderer's do.
pub fn aside_title(words: &str) -> String {
    let line = words.trim().split('\n').next().unwrap_or("").trim();
    let units: Vec<u16> = line.encode_utf16().collect();
    if units.len() <= TITLE {
        return line.to_string();
    }
    let cut = String::from_utf16_lossy(&units[..TITLE - 1]);
    let cut_units: Vec<u16> = cut.encode_utf16().collect();
    let at = cut_units
        .iter()
        .rposition(|unit| *unit == u16::from(b' '))
        .unwrap_or(0)
        .max(TITLE / 2);
    let kept = String::from_utf16_lossy(&cut_units[..at.min(cut_units.len())]);
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_short_first_line() {
        assert_eq!(aside_title("  Fix the bug\nmore"), "Fix the bug");
    }

    #[test]
    fn cuts_a_long_line_at_a_word() {
        let said = "word ".repeat(30);
        let title = aside_title(&said);
        assert!(title.ends_with("word…"), "{title}");
        assert!(title.encode_utf16().count() <= TITLE);
    }
}
