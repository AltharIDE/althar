//! Markdown read as it grows, without reading all of it again for each word (`thread/Markdown/lexed.ts`).
//!
//! A block followed by another can't change as the text grows: the next words belong to the last block, or start one
//! of their own. So what was read before the last block is kept, and only the text from the last block on is read again.
//!
//! A link may name a definition anywhere in the text (`[docs][ref]`, then `[ref]: https://…`), before it or after. So
//! the text after the kept blocks is read knowing the definitions among them, and where it defines more itself, all of
//! it is read again. A footnote's mark is read with its note the same way, so a text that has any is read whole.

use gpui_kit::SharedString;
use markdown::mdast::Node;

use super::draw::{blocks_of, code_names_in};

/// A text as read so far.
#[derive(Default)]
pub struct Lexed {
    text: String,
    /// Its blocks, and how many of them, from the first, what comes next can't change.
    blocks: Vec<Node>,
    settled: usize,
    /// How much of the text the settled blocks cover, in bytes.
    covers: usize,
    /// The definitions among what is settled, as they were written, each on a line.
    defs: String,
    /// The names its blocks may name code by, in order, and how many are of the settled ones.
    names: Vec<SharedString>,
    named: usize,
    /// How many bytes were read the last time, for a test to hold what a word costs.
    pub read: usize,
}

impl Lexed {
    pub fn blocks(&self) -> &[Node] {
        &self.blocks
    }

    /// The names every block may name code by, each once.
    pub fn names(&self) -> Vec<SharedString> {
        let mut seen = std::collections::HashSet::new();
        (self.names.iter())
            .filter(|name| seen.insert((*name).clone()))
            .cloned()
            .collect()
    }

    /// Reads `text`: on from what settled where it still begins the same way, else from its start.
    pub fn read(&mut self, text: &str) {
        if self.text == text && self.read > 0 {
            return;
        }
        let kept = self.covers > 0
            && text.len() >= self.covers
            && text.as_bytes()[..self.covers] == self.text.as_bytes()[..self.covers]
            && text.is_char_boundary(self.covers);
        if !kept || !self.read_on(text) {
            *self = Lexed::default();
            self.read = text.len();
            self.take(blocks_of(text), text);
        }
        text.clone_into(&mut self.text);
    }

    /// Reads the text after what settled; false where it defines something a settled block may name.
    fn read_on(&mut self, text: &str) -> bool {
        let tail = &text[self.covers..];
        if tail.contains("[^") || defines(tail) {
            return false;
        }
        let known = match self.defs.is_empty() {
            true => String::new(),
            false => format!("{}\n", self.defs),
        };
        let mut blocks = blocks_of(&format!("{known}{tail}"));
        for block in &mut blocks {
            shift(block, self.covers as isize - known.len() as isize);
        }
        self.read = known.len() + tail.len();
        self.blocks.truncate(self.settled);
        self.names.truncate(self.named);
        self.take(blocks, text);
        true
    }

    /// Takes the blocks read after what settled, those before the last settled with it.
    fn take(&mut self, blocks: Vec<Node>, text: &str) {
        let start = |node: &Node| node.position().map(|at| at.start.offset);
        let last = blocks.last().and_then(start);
        let count = blocks.len();
        for (at, block) in blocks.into_iter().enumerate() {
            if at + 1 == count {
                // The last may still grow: what is before it is settled.
                (self.settled, self.named) = (self.blocks.len(), self.names.len());
            }
            self.names
                .extend(code_names_in(std::slice::from_ref(&block)));
            self.blocks.push(block);
        }
        let Some(covers) = last.filter(|_| self.settled > 0) else {
            return;
        };
        // From the start of a line, so what is indented before the last block is read with it.
        let covers = text[..covers].rfind('\n').map_or(0, |end| end + 1);
        for line in text[self.covers.min(covers)..covers].lines() {
            if defines(line) {
                self.defs
                    .push_str(line.trim_start_matches(['>', ' ', '\t']));
                self.defs.push('\n');
            }
        }
        self.covers = covers;
        if text[..covers].contains("[^") {
            // Notes are read with their marks: nothing is kept.
            (self.covers, self.settled) = (0, 0);
        }
    }
}

/// Whether a text writes a link's definition: a line that is `[name]: …`, in a quote or a list too.
fn defines(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start_matches(['>', ' ', '\t', '-', '*', '+']);
        line.starts_with('[') && line.contains("]:")
    })
}

/// Moves where a node stands in its source by `by` bytes, and all it holds.
fn shift(node: &mut Node, by: isize) {
    if let Some(at) = node.position_mut() {
        at.start.offset = at.start.offset.saturating_add_signed(by);
        at.end.offset = at.end.offset.saturating_add_signed(by);
    }
    for child in node.children_mut().into_iter().flatten() {
        shift(child, by);
    }
}

/// The web's tests (`tests/thread/Markdown/MarkdownStreaming.test.tsx`, "markdown read as it grows").
#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `text` a character at a time, each cut against reading all of it; how many cuts read on.
    #[track_caller]
    fn grows(text: &str) -> usize {
        let (mut read, mut on) = (Lexed::default(), 0);
        for cut in (1..=text.len()).filter(|cut| text.is_char_boundary(*cut)) {
            read.read(&text[..cut]);
            let mut whole = Lexed::default();
            whole.read(&text[..cut]);
            assert_eq!(
                offsets(read.blocks()),
                offsets(whole.blocks()),
                "{:?}",
                &text[..cut]
            );
            assert_eq!(read.names(), whole.names(), "{:?}", &text[..cut]);
            on += usize::from(read.read < cut);
        }
        on
    }

    /// Blocks as they read: what each is and says, and where it starts. Where one ends isn't compared: the parser ends
    /// a fence left open before its last line break or after it by what the text before it is, which changes nothing
    /// of whether it reads as closed.
    fn offsets(blocks: &[Node]) -> Vec<String> {
        fn say(node: &Node, out: &mut String) {
            let at = node.position().map(|at| at.start.offset);
            let kind = format!("{node:?}");
            let kind = kind.split([' ', '{', '(']).next().unwrap_or_default();
            out.push_str(&format!("{kind}{at:?}"));
            match node.children() {
                Some(children) => children.iter().for_each(|child| say(child, out)),
                None => out.push_str(&node.to_string()),
            }
        }
        (blocks.iter())
            .map(|block| {
                let mut out = String::new();
                say(block, &mut out);
                out
            })
            .collect()
    }

    const ANSWER: &str = "It doesn't yet: the wait lives — in memory, so a restart forgets it.\n\nThe change, in short:\n\n1. A column `reset_at` on `src/polls.ts`.\n2. **Follow.ts** writes it when GitHub refuses.\n   - and clears it after\n3. MergeLine.ts reads it back.\n\n```ts\nconst resume = (poll: ChangePoll, now: number) =>\n  poll.resetAt === null ? 0 : poll.resetAt - now\n\n```\n\n| Case | First poll |\n| --- | --- |\n| Not limited | at once |\n\n> A quote, with a [link](https://example.com) in it.\n\nSetext heading\n--------------\n\n- a\n\n- b\n\nThe end, *with feeling*.";

    #[test]
    fn reads_every_cut_of_an_answer_as_reading_all_of_it_would_keeping_what_settled() {
        // Most cuts read on from what settled, rather than all of it.
        assert!(grows(ANSWER) > ANSWER.len() / 2);
    }

    #[test]
    fn reads_all_of_it_again_where_it_no_longer_begins_as_it_did() {
        let mut read = Lexed::default();
        read.read("One.\n\nTwo.\n\nThree");
        read.read("Uno.\n\nTwo.\n\nThree");
        let said: Vec<String> = read.blocks().iter().map(ToString::to_string).collect();
        assert_eq!(said, ["Uno.", "Two.", "Three"]);
    }

    #[test]
    fn reads_a_link_by_its_definition_written_after_it_or_before() {
        grows(
            "[docs][ref] first.\n\n[ref]: https://example.com\n\nThen [again][ref], and [other][two].\n\n> [two]: https://two.example\n\nEnd, [again][two].\n\nAnd [docs][ref].",
        );
        grows("A note[^1] here.\n\nAnother.\n\n[^1]: What it says.\n\nEnd.");
    }

    #[test]
    fn a_word_added_to_a_long_text_reads_its_last_block_alone() {
        let long = super::super::growing::message(200 * 1024);
        let mut read = Lexed::default();
        read.read(&long);
        read.read(&format!("{long}More"));
        read.read(&format!("{long}More words"));
        assert!(read.read < 400, "{}", read.read);
    }
}
