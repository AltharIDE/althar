//! The end of what a terminal printed, kept for a window that attaches again (`keptOf`,
//! packages/runtime/src/workspace/launches/terminals.ts).

use std::collections::VecDeque;

use althar_kit::js::length;

/// How much of what a terminal printed is kept, as JavaScript counts it: about an editor's scrollback.
pub const KEPT: usize = 1_000_000;

/// Pieces shorter than this are kept as one, so keys echoed one by one take no more than what they say.
const TOGETHER: usize = 8 * 1024;

/// What is kept, in pieces, each with how long it is.
#[derive(Debug, Default)]
pub struct Kept {
    pieces: VecDeque<(String, usize)>,
    size: usize,
}

impl Kept {
    /// Adds what was printed, keeping the last `most` of it all at most, cut at a line's start so no escape is cut in two.
    pub fn add(&mut self, printed: &str, most: usize) {
        let size = length(printed);
        self.size += size;
        match self.pieces.back_mut() {
            Some((last, long)) if *long + size <= TOGETHER => {
                last.push_str(printed);
                *long += size;
            }
            _ => self.pieces.push_back((printed.to_owned(), size)),
        }
        while self.pieces.len() > 1
            && let Some((_, first)) = self.pieces.front()
            && self.size - first >= most
        {
            self.size -= first;
            self.pieces.pop_front();
        }
        let over = self.size.saturating_sub(most);
        if over > 0
            && let Some((first, size)) = self.pieces.front_mut()
        {
            let kept = from_a_line(first, over).to_owned();
            let left = length(&kept);
            self.size -= *size - left;
            (*first, *size) = (kept, left);
        }
    }

    pub fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|(piece, _)| piece.as_str())
            .collect()
    }

    pub fn size(&self) -> usize {
        self.size
    }
}

/// What of it comes after its first line's end past its first `units`; nothing where no line ends there.
fn from_a_line(text: &str, units: usize) -> &str {
    let mut before = 0;
    let past = text.char_indices().find(|(_, character)| {
        let is_past = before >= units;
        before += character.len_utf16();
        is_past && *character == '\n'
    });
    past.map_or("", |(at, _)| &text[at + 1..])
}
