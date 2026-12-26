//! A terminal's text: what a shell prints put on a grid by `alacritty_terminal`, its history behind it, and what the
//! person does with it: scrolls it, selects of it, clears it, finds in it, presses its links. It draws nothing and
//! starts nothing: the shell is the runtime's, what it prints is fed here ([`Emulator::feed`]) and what the terminal
//! answers it is handed back.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Processor};
use althar_kit_chrome::terminal_view::{FindOptions, FindResults};
use regex::{Regex, RegexBuilder};

use crate::colours::Palette;

/// How many lines past the screen are kept.
const HISTORY: usize = 10_000;
/// What a double press's word ends at (xterm.js's `wordSeparator`).
const SEPARATORS: &str = " ()[]{}',\"`\t";
/// The most matches a find marks (the kit's `highlightLimit`).
const MOST_MATCHES: usize = 2_000;
/// The longest line a link is looked for in, in cells.
const LONGEST_LINK: usize = 2_048;

/// A link as the web's terminal finds one (`WebLinksAddon`): from its scheme to where a sentence would end it.
static LINK: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r##"(?:https?|HTTPS?)://[^\s"'!*(){}|\\^<>`]*[^\s"':,.!?{}|\\^~\[\]`()<>]"##).ok()
});

/// A sequence longer than any a program means is passed over whole.
const LONGEST_SEQUENCE: usize = 1_024;
/// And a title, a link or a list of colours (OSC) longer than this, which the parser keeps as it comes: one never ended would
/// take memory for as long as a program prints.
const LONGEST_STRING: usize = 4_096;

/// Keeps a letter's repeat (REP, `CSI n b`) to a row, as tmux does: a program asks for a run of blanks or a line drawn, and eight
/// bytes asking for 65,535 letters, over and over, would hold the window's thread for seconds. And a string (OSC) to what one
/// means, passed over whole where it is longer.
#[derive(Default)]
struct Repeats {
    /// A sequence begun and not ended yet, which may be a repeat, or a string too long.
    begun: Vec<u8>,
    within: Within,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Within {
    #[default]
    Text,
    /// After an ESC.
    Escape,
    /// In a CSI's numbers.
    Numbers,
    /// The same, too long to be kept.
    TooLong,
    /// In a string's words, as many bytes as they are.
    String(usize),
}

impl Repeats {
    /// What is printed, with each repeat kept to `cols`: a sequence the print ends within waits for the rest of it.
    fn kept<'a>(&mut self, printed: &'a str, cols: usize) -> Cow<'a, [u8]> {
        if self.within == Within::Text && !printed.contains('\x1b') {
            return Cow::Borrowed(printed.as_bytes());
        }
        let mut out = Vec::with_capacity(printed.len());
        for &byte in printed.as_bytes() {
            // Begins again wherever it comes.
            if byte == 0x1b {
                out.append(&mut self.begun);
                self.begun.push(byte);
                self.within = Within::Escape;
                continue;
            }
            match self.within {
                Within::Text => out.push(byte),
                Within::Escape => {
                    self.begun.push(byte);
                    match byte {
                        b'[' => self.within = Within::Numbers,
                        b']' => self.within = Within::String(0),
                        // What a control does within a sequence it does at once, and the sequence goes on.
                        0..=0x17 | 0x19 | 0x1c..=0x1f => {}
                        _ => self.ends(&mut out),
                    }
                }
                // Ended by a bell, or called off; and by an ESC, which is above.
                Within::String(long) => {
                    if long < LONGEST_STRING {
                        self.begun.push(byte);
                    } else {
                        self.begun.clear();
                    }
                    match byte {
                        0x07 | 0x18 | 0x1a => self.ends(&mut out),
                        _ => self.within = Within::String((long + 1).min(LONGEST_STRING)),
                    }
                }
                Within::Numbers | Within::TooLong => match byte {
                    0..=0x17 | 0x19 | 0x1c..=0x1f | b'0'..=b';' | 0x7f => {
                        if self.within == Within::Numbers {
                            self.begun.push(byte);
                            if self.begun.len() > LONGEST_SEQUENCE {
                                self.begun.clear();
                                self.within = Within::TooLong;
                            }
                        }
                    }
                    _ if self.within == Within::TooLong => {
                        // Its end is read by the parser as text otherwise.
                        self.within = Within::Text;
                    }
                    b'b' if self.asks() > cols => {
                        // The controls within it, then the repeat.
                        out.extend(self.begun[1..].iter().filter(|byte| **byte < 0x20));
                        out.extend(format!("\x1b[{cols}b").into_bytes());
                        self.begun.clear();
                        self.within = Within::Text;
                    }
                    _ => {
                        self.begun.push(byte);
                        self.ends(&mut out);
                    }
                },
            }
        }
        Cow::Owned(out)
    }

    /// The sequence's first number.
    fn asks(&self) -> usize {
        (self.begun.iter().skip(2))
            .take_while(|byte| !matches!(byte, b';' | b':'))
            .filter(|byte| byte.is_ascii_digit())
            .fold(0usize, |number, digit| {
                number
                    .saturating_mul(10)
                    .saturating_add((digit - b'0') as usize)
            })
    }

    fn ends(&mut self, out: &mut Vec<u8>) {
        out.append(&mut self.begun);
        self.within = Within::Text;
    }
}

/// A size in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// What the grid says as it takes what is fed to it, kept until the feeding is done.
#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<Event>>>);

impl EventListener for Heard {
    fn send_event(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}

/// Where a match or a link stands: its first cell and its last.
pub type Span = RangeInclusive<Point>;

/// A link under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub url: String,
    pub span: Span,
}

/// What is being found, and where it was.
#[derive(Default)]
struct Finding {
    words: String,
    options: FindOptions,
    matches: Vec<Span>,
    chosen: Option<Span>,
    /// More was printed since the matches were found.
    stale: bool,
}

pub struct Emulator {
    term: Term<Heard>,
    parser: Processor,
    repeats: Repeats,
    heard: Heard,
    finding: Finding,
}

/// A line as it was written, however many rows it wraps over: its text, and the cell each of its bytes came from.
struct Written {
    text: String,
    /// Each character's place in `text`, and its cell.
    cells: Vec<(usize, Point)>,
}

impl Written {
    /// The cells of a part of the text.
    fn span(&self, from: usize, to: usize) -> Option<Span> {
        let at = |byte: usize| self.cells.partition_point(|(start, _)| *start <= byte);
        let first = at(from).checked_sub(1)?;
        let last = at(to.checked_sub(1)?).checked_sub(1)?;
        Some(self.cells.get(first)?.1..=self.cells.get(last)?.1)
    }
}

/// A terminal is at least two cells wide and one tall: in one a cell wide, a wide character is wrapped for ever, a line
/// kept each time.
fn roomy(size: Size) -> Size {
    Size {
        cols: size.cols.max(2),
        rows: size.rows.max(1),
    }
}

impl Emulator {
    pub fn new(size: Size) -> Emulator {
        let heard = Heard::default();
        let config = Config {
            scrolling_history: HISTORY,
            semantic_escape_chars: SEPARATORS.into(),
            // The kit's cursor: a bar that blinks, until a program asks for another.
            default_cursor_style: CursorStyle {
                shape: CursorShape::Beam,
                blinking: true,
            },
            // What a terminal prints never reaches the clipboard, nor reads it.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        Emulator {
            term: Term::new(config, &roomy(size), heard.clone()),
            parser: Processor::new(),
            repeats: Repeats::default(),
            heard,
            finding: Finding::default(),
        }
    }

    /// What the shell printed; what the terminal answers it (where the cursor is, what its colours are).
    pub fn feed(&mut self, printed: &str, palette: &Palette) -> String {
        let printed = self.repeats.kept(printed, self.term.columns());
        self.parser.advance(&mut self.term, &printed);
        self.finding.stale = true;
        self.answers(palette)
    }

    /// Until when what a program holds back to draw at once (`?2026`) may be held; none while nothing is.
    pub fn held_until(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    /// Shows what a program held back and never let go.
    pub fn let_go(&mut self, palette: &Palette) -> String {
        self.parser.stop_sync(&mut self.term);
        self.answers(palette)
    }

    fn answers(&mut self, palette: &Palette) -> String {
        let mut answer = String::new();
        for event in self.heard.0.take() {
            match event {
                Event::PtyWrite(text) => answer.push_str(&text),
                Event::ColorRequest(index, said) => {
                    answer.push_str(&said(palette.at(index, self.term.colors())));
                }
                _ => {}
            }
        }
        answer
    }

    pub fn size(&self) -> Size {
        Size {
            cols: self.term.columns(),
            rows: self.term.screen_lines(),
        }
    }

    pub fn resize(&mut self, size: Size) {
        self.term.resize(roomy(size));
        self.finding.stale = true;
    }

    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    pub fn term(&self) -> &Term<impl EventListener> {
        &self.term
    }

    /// The cells of a row of the screen as it is scrolled, 0 at its top.
    pub fn row(&self, row: usize) -> &[Cell] {
        &self.term.grid()[self.line_of(row)][..]
    }

    /// The line of the grid a row of the screen shows.
    pub fn line_of(&self, row: usize) -> Line {
        Line(row as i32 - self.scrolled() as i32)
    }

    /// The cursor's row and column on the screen as it is scrolled, and its style; none while it is hidden or out of sight.
    pub fn cursor(&self) -> Option<(usize, usize, CursorStyle)> {
        let style = self.term.cursor_style();
        if !self.mode().contains(TermMode::SHOW_CURSOR) || style.shape == CursorShape::Hidden {
            return None;
        }
        let at = self.term.grid().cursor.point;
        let row = usize::try_from(at.line.0 + self.scrolled() as i32).ok()?;
        (row < self.term.screen_lines()).then_some((row, at.column.0, style))
    }

    // ---- Scrolling ----

    /// How many lines above its end it is scrolled.
    pub fn scrolled(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// How many lines are above the screen.
    pub fn history(&self) -> usize {
        self.term.history_size()
    }

    /// Scrolls up by `lines`, down where it is less than none.
    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_page(&mut self, up: bool) {
        self.term
            .scroll_display(if up { Scroll::PageUp } else { Scroll::PageDown });
    }

    pub fn scroll_to_end(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    /// Scrolls to `lines` above the end.
    pub fn scroll_to(&mut self, lines: usize) {
        self.scroll(lines as i32 - self.scrolled() as i32);
    }

    /// Clears what was printed, the line the cursor is on staying, at the top (xterm.js's `clear`).
    pub fn clear(&mut self) {
        if self.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let rows = self.term.screen_lines() as i32;
        let grid = self.term.grid_mut();
        let line = grid.cursor.point.line;
        if line > 0 {
            grid.scroll_up(&(Line(0)..Line(rows)), line.0 as usize);
            grid.cursor.point.line = Line(0);
        }
        if rows > 1 {
            grid.reset_region(Line(1)..);
        }
        grid.clear_history();
        self.term.selection = None;
        self.finding.stale = true;
    }

    // ---- Selecting ----

    /// The cell shown at a row and column of the screen, kept on the grid.
    pub fn point(&self, row: usize, col: usize) -> Point {
        let row = row.min(self.term.screen_lines() - 1);
        Point::new(self.line_of(row), Column(col.min(self.term.columns() - 1)))
    }

    pub fn select(&mut self, kind: SelectionType, at: Point, side: Side) {
        self.term.selection = Some(Selection::new(kind, at, side));
    }

    /// Takes the selection's moving end to a cell; from there, where nothing is selected.
    pub fn select_to(&mut self, at: Point, side: Side) {
        match &mut self.term.selection {
            Some(selection) => selection.update(at, side),
            None => self.select(SelectionType::Simple, at, side),
        }
    }

    pub fn select_all(&mut self) {
        let mut all = Selection::new(
            SelectionType::Simple,
            Point::new(self.term.topmost_line(), Column(0)),
            Side::Left,
        );
        all.update(
            Point::new(self.term.bottommost_line(), self.term.last_column()),
            Side::Right,
        );
        self.term.selection = Some(all);
    }

    pub fn select_none(&mut self) {
        self.term.selection = None;
    }

    /// The word at a cell, unless what is there is selected already (a Mac's right press).
    pub fn select_word(&mut self, at: Point) {
        if self.selected().is_some_and(|range| range.contains(at)) {
            return;
        }
        self.select(SelectionType::Semantic, at, Side::Left);
    }

    pub fn selected(&self) -> Option<SelectionRange> {
        self.term.selection.as_ref()?.to_range(&self.term)
    }

    /// The words selected: lines that wrapped as they were written, none with the empty cells after it.
    pub fn selection(&self) -> String {
        self.term.selection_to_string().unwrap_or_default()
    }

    // ---- Finding ----

    /// The rows of the line `at` is part of, as it was written: its first and its last.
    fn rows_of(&self, at: Line) -> (Line, Line) {
        let from = self.term.line_search_left(Point::new(at, Column(0))).line;
        let to = self.term.line_search_right(Point::new(at, Column(0))).line;
        (from, to)
    }

    fn lines(&self, from: Line, to: Line) -> Written {
        let mut written = Written {
            text: String::new(),
            cells: Vec::new(),
        };
        let mut line = from;
        while line <= to {
            for (col, cell) in self.term.grid()[line].into_iter().enumerate() {
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                let at = Point::new(line, Column(col));
                written.cells.push((written.text.len(), at));
                written.text.push(if cell.c == '\t' { ' ' } else { cell.c });
                written.text.extend(marks_on(cell));
            }
            line += 1;
        }
        written
    }

    fn matches(&self) -> Vec<Span> {
        let Finding { words, options, .. } = &self.finding;
        if words.is_empty() {
            return Vec::new();
        }
        let pattern = if options.regex {
            words.clone()
        } else {
            regex::escape(words)
        };
        let Ok(pattern) = RegexBuilder::new(&pattern)
            .case_insensitive(!options.case_sensitive)
            .size_limit(1 << 20)
            .build()
        else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let (mut line, last) = (self.term.topmost_line(), self.term.bottommost_line());
        while line <= last {
            let mut end = line;
            while end < last
                && self.term.grid()[end][self.term.last_column()]
                    .flags
                    .contains(Flags::WRAPLINE)
            {
                end += 1;
            }
            let written = self.lines(line, end);
            for one in pattern.find_iter(&written.text) {
                if one.is_empty()
                    || options.whole_word && !whole_word(&written.text, one.start(), one.end())
                {
                    continue;
                }
                found.extend(written.span(one.start(), one.end()));
                if found.len() == MOST_MATCHES {
                    return found;
                }
            }
            line = end + 1;
        }
        found
    }

    /// Finds `words`, from the match chosen while they are typed on; whether it found any.
    pub fn find(&mut self, words: &str, options: FindOptions) -> bool {
        let from = self
            .finding
            .chosen
            .as_ref()
            .map(|span| *span.start())
            .or_else(|| self.selected().map(|range| range.start));
        self.finding.words = words.to_owned();
        self.finding.options = options;
        self.finding.matches = self.matches();
        self.finding.stale = false;
        let from = from.unwrap_or_else(|| Point::new(self.term.topmost_line(), Column(0)));
        let next = (self.finding.matches.iter())
            .find(|span| *span.start() >= from)
            .or(self.finding.matches.first())
            .cloned();
        self.choose(next)
    }

    /// The match after the one chosen, or before it, round from the end to the start.
    pub fn find_again(&mut self, options: FindOptions, back: bool) -> bool {
        if options != self.finding.options || self.finding.stale {
            self.finding.options = options;
            self.finding.matches = self.matches();
            self.finding.stale = false;
        }
        let (all, chosen) = (&self.finding.matches, &self.finding.chosen);
        let at = chosen.as_ref().map(|span| *span.start());
        let next = match (at, back) {
            (None, false) => all.first(),
            (None, true) => all.last(),
            (Some(at), false) => all.iter().find(|span| *span.start() > at).or(all.first()),
            (Some(at), true) => all.iter().rfind(|span| *span.start() < at).or(all.last()),
        }
        .cloned();
        self.choose(next)
    }

    /// Selects a match and brings it in sight, to the middle where it was out of it.
    fn choose(&mut self, span: Option<Span>) -> bool {
        self.finding.chosen = span.clone();
        let Some(span) = span else {
            self.term.selection = None;
            return false;
        };
        self.select(SelectionType::Simple, *span.start(), Side::Left);
        self.select_to(*span.end(), Side::Right);
        let rows = self.term.screen_lines() as i32;
        let row = span.start().line.0 + self.scrolled() as i32;
        if !(0..rows).contains(&row) {
            self.scroll_to((rows / 2 - span.start().line.0).max(0) as usize);
        }
        true
    }

    pub fn end_find(&mut self) {
        self.finding = Finding::default();
        self.term.selection = None;
    }

    /// Finds again where more was printed since; whether what was found changed.
    pub fn refresh_find(&mut self) -> bool {
        if !std::mem::take(&mut self.finding.stale) || self.finding.words.is_empty() {
            return false;
        }
        let matches = self.matches();
        // The one chosen moved up with its text, as what is selected does; gone past the top, or another selected by hand, none is.
        let selected = self.selected().map(|range| range.start);
        let chosen = (matches.iter())
            .find(|span| Some(*span.start()) == selected)
            .cloned();
        let changed = matches != self.finding.matches || chosen != self.finding.chosen;
        (self.finding.matches, self.finding.chosen) = (matches, chosen);
        changed
    }

    /// The matches marked now, and the one chosen.
    pub fn found(&self) -> (&[Span], Option<&Span>) {
        (&self.finding.matches, self.finding.chosen.as_ref())
    }

    pub fn results(&self) -> FindResults {
        let chosen = (self.finding.chosen.as_ref())
            .and_then(|chosen| self.finding.matches.iter().position(|one| one == chosen));
        FindResults {
            index: chosen.map_or(-1, |at| at as i32),
            count: self.finding.matches.len(),
        }
    }

    // ---- Links ----

    /// The link at a cell: one a program said (OSC 8), else one written there.
    pub fn link_at(&self, at: Point) -> Option<Link> {
        let row = &self.term.grid()[at.line];
        if let Some(said) = row[at.column].hyperlink() {
            let is = |col: usize| row[Column(col)].hyperlink().as_ref() == Some(&said);
            let mut span = (at.column.0, at.column.0);
            while span.0 > 0 && is(span.0 - 1) {
                span.0 -= 1;
            }
            while span.1 + 1 < self.term.columns() && is(span.1 + 1) {
                span.1 += 1;
            }
            // Only what a browser opens: never a file or a program's own scheme.
            let url = said.uri().to_owned();
            return (url.starts_with("https://") || url.starts_with("http://")).then(|| Link {
                url,
                span: Point::new(at.line, Column(span.0))..=Point::new(at.line, Column(span.1)),
            });
        }
        let (from, to) = self.rows_of(at.line);
        // Looked at as the pointer moves: one far too long isn't written out to find so.
        if (to.0 - from.0) as usize * self.term.columns() > LONGEST_LINK {
            return None;
        }
        let written = self.lines(from, to);
        if written.cells.len() > LONGEST_LINK {
            return None;
        }
        LINK.as_ref()?.find_iter(&written.text).find_map(|one| {
            let span = written.span(one.start(), one.end())?;
            span.contains(&at).then(|| Link {
                url: one.as_str().to_owned(),
                span,
            })
        })
    }
}

/// The marks over a cell's letter, as many as a letter of any script has: a program may print them without end, and all are
/// shaped again each time the row is drawn.
pub(crate) fn marks_on(cell: &Cell) -> impl Iterator<Item = char> + '_ {
    cell.zerowidth()
        .unwrap_or_default()
        .iter()
        .copied()
        .take(16)
}

/// Whether what is on either side of a part of `text` ends a word (the find addon's `_isWholeWord`).
fn whole_word(text: &str, from: usize, to: usize) -> bool {
    let ends = |c: Option<char>| c.is_none_or(|c| " ~!@#$%^&*()+`-=[]{}|\\;:\"',./<>?".contains(c));
    ends(text[..from].chars().next_back()) && ends(text[to..].chars().next())
}

#[cfg(test)]
mod tests {
    use althar_tokens::Theme;

    use super::*;

    fn printed(cols: usize, rows: usize, text: &str) -> Emulator {
        let mut made = Emulator::new(Size { cols, rows });
        made.feed(text, &Palette::of(Theme::light()));
        made
    }

    fn rows(made: &Emulator) -> Vec<String> {
        (0..made.size().rows)
            .map(|row| {
                let line: String = made.row(row).iter().map(|cell| cell.c).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }

    const PLAIN: FindOptions = FindOptions {
        case_sensitive: false,
        whole_word: false,
        regex: false,
    };

    #[test]
    fn a_wide_character_in_a_terminal_too_narrow_for_it_ends() {
        let mut made = printed(1, 3, "\u{4e2d}\u{1f469}a");
        assert_eq!(made.size().cols, 2);
        made.resize(Size { cols: 0, rows: 0 });
        made.feed("\u{4e2d}", &Palette::of(Theme::light()));
        assert_eq!((made.size().cols, made.size().rows), (2, 1));
    }

    #[test]
    fn what_a_shell_prints_is_on_the_grid_and_its_questions_are_answered() {
        let palette = Palette::of(Theme::light());
        let mut made = Emulator::new(Size { cols: 20, rows: 3 });
        assert_eq!(made.feed("one\r\n\x1b[31mtwo\x1b[0m", &palette), "");
        assert_eq!(rows(&made), ["one", "two", ""]);
        assert_eq!(made.cursor().map(|(row, col, _)| (row, col)), Some((1, 3)));
        assert_eq!(made.feed("\x1b[6n", &palette), "\x1b[2;4R");
        assert_eq!(
            made.feed("\x1b]11;?\x07", &palette),
            "\x1b]11;rgb:ffff/ffff/ffff\x07"
        );
        // A program can't put words on the person's clipboard, nor read it.
        assert_eq!(made.feed("\x1b]52;c;aGk=\x07\x1b]52;c;?\x07", &palette), "");
    }

    #[test]
    fn a_piece_cut_anywhere_is_put_together() {
        let palette = Palette::of(Theme::light());
        let mut made = Emulator::new(Size { cols: 20, rows: 1 });
        for piece in ["a\x1b", "[3", "1mb\x1b[", "0mc"] {
            made.feed(piece, &palette);
        }
        assert_eq!(rows(&made), ["abc"]);
    }

    #[test]
    fn it_is_cleared_but_for_the_line_being_typed() {
        let mut made = printed(20, 3, "1\r\n2\r\n3\r\n4\r\n$ ls");
        assert_eq!(
            (made.history(), rows(&made)),
            (2, vec!["3".into(), "4".into(), "$ ls".into()])
        );
        made.clear();
        assert_eq!(made.history(), 0);
        assert_eq!(rows(&made), ["$ ls", "", ""]);
        assert_eq!(made.cursor().map(|(row, col, _)| (row, col)), Some((0, 4)));
    }

    #[test]
    fn it_scrolls_through_what_was_printed_and_stays_there_as_more_comes() {
        let mut made = printed(20, 2, "1\r\n2\r\n3\r\n4");
        made.scroll(1);
        assert_eq!(rows(&made), ["2", "3"]);
        assert_eq!(made.cursor(), None, "the cursor's line is out of sight");
        made.feed("\r\n5", &Palette::of(Theme::light()));
        assert_eq!(rows(&made), ["2", "3"]);
        made.scroll_to_end();
        assert_eq!(rows(&made), ["4", "5"]);
    }

    #[test]
    fn a_wrapped_line_is_selected_as_it_was_written() {
        let mut made = printed(5, 4, "abcdefgh  \r\nxy");
        made.select_all();
        assert_eq!(made.selection().trim_end(), "abcdefgh\nxy");
        made.select_none();
        made.select_word(made.point(1, 0));
        assert_eq!(made.selection(), "abcdefgh");
    }

    #[test]
    fn words_are_found_across_the_history_and_gone_round() {
        let mut made = printed(8, 2, "Foo 1\r\nfoobar\r\nx\r\nlonglongfoo\r\nend");
        assert!(made.find("foo", PLAIN));
        assert_eq!(made.results(), FindResults { index: 0, count: 3 });
        assert_eq!(
            (made.selection(), made.scrolled()),
            ("Foo".into(), made.history())
        );
        // One that wraps from one row to the next is one match.
        assert!(made.find_again(PLAIN, true));
        assert_eq!((made.results().index, made.selection()), (2, "foo".into()));
        assert!(made.find_again(PLAIN, false));
        assert_eq!(made.results().index, 0, "round to the first");

        let whole = FindOptions {
            whole_word: true,
            ..PLAIN
        };
        assert!(made.find("foo", whole));
        assert_eq!(made.results().count, 1);
        let cased = FindOptions {
            case_sensitive: true,
            ..PLAIN
        };
        assert!(made.find("foo", cased));
        assert_eq!(made.results().count, 2);
        let regex = FindOptions {
            regex: true,
            ..PLAIN
        };
        assert!(made.find("fo+b.r", regex));
        assert_eq!(made.selection(), "foobar");
        assert!(!made.find("(", regex), "one half typed finds nothing");
        assert_eq!(made.results(), FindResults::default());
    }

    #[test]
    fn what_is_printed_while_finding_is_found_too() {
        let mut made = printed(20, 3, "foo\r\n");
        made.find("foo", PLAIN);
        made.feed("foo\r\n", &Palette::of(Theme::light()));
        assert!(made.refresh_find());
        assert_eq!(made.results(), FindResults { index: 0, count: 2 });
        assert!(!made.refresh_find());
        made.end_find();
        assert_eq!(
            (made.results(), made.selection()),
            (FindResults::default(), String::new())
        );
    }

    #[test]
    fn a_letter_is_repeated_no_further_than_a_row_however_it_is_asked() {
        for asks in [
            "\x1b[65535b",
            "\x1b[65535;1b",
            "\x1b[00000065535b",
            "\x1b[655\x0735b",
            "\x1b\x07[65535b",
        ] {
            let made = printed(20, 3, &format!("x{asks}"));
            assert_eq!(made.term.history_size(), 0, "{asks:?}");
            assert_eq!(rows(&made)[1], "x", "{asks:?}");
            // In two prints, wherever it is cut.
            for at in 1..asks.len() {
                let mut made = printed(20, 3, &format!("x{}", &asks[..at]));
                made.feed(&asks[at..], &Palette::of(Theme::light()));
                assert_eq!(made.term.history_size(), 0, "{asks:?} at {at}");
                assert_eq!(rows(&made)[1], "x", "{asks:?} at {at}");
            }
        }
        // One that is asked for less is as it was, and so is every other sequence.
        let made = printed(20, 3, "x\x1b[4by\x1b[31mz\x1b]0;b\x07\x1b[1;3H!");
        assert_eq!(rows(&made)[0], "xx!xxyz");
        let long = format!("a\x1b[{}b", "9;".repeat(4_000));
        assert_eq!(rows(&printed(20, 3, &(long + "c")))[0], "ac");
    }

    #[test]
    fn a_title_or_a_link_longer_than_one_means_is_passed_over_and_never_kept() {
        let palette = Palette::of(Theme::light());
        let mut made = Emulator::new(Size { cols: 20, rows: 3 });
        // One never ended keeps nothing of what comes.
        made.feed("a\x1b]0;", &palette);
        for _ in 0..100 {
            made.feed(&"t".repeat(10_000), &palette);
            assert!(made.repeats.begun.len() <= LONGEST_STRING + 2);
        }
        made.feed("\x07b", &palette);
        assert_eq!(rows(&made)[0], "ab");
        // Nor does a link too long link what it is over; one a program means does, wherever it is cut.
        for (url, links) in [
            (format!("http://a/{}", "u".repeat(5_000)), false),
            (format!("http://a/{}", "u".repeat(2_000)), true),
        ] {
            for end in ["\x07", "\x1b\\"] {
                let said = format!("\x1b]8;;{url}{end}x\x1b]8;;{end}y");
                for at in [1, 2, 9, said.len() - 4] {
                    let mut made = Emulator::new(Size { cols: 20, rows: 3 });
                    made.feed(&said[..at], &palette);
                    made.feed(&said[at..], &palette);
                    assert_eq!(rows(&made)[0], "xy");
                    let link = made.link_at(Point::new(Line(0), Column(0)));
                    assert_eq!(link.map(|link| link.url), links.then(|| url.clone()));
                }
            }
        }
    }

    #[test]
    fn the_match_chosen_moves_up_with_its_text() {
        let light = &Palette::of(Theme::light());
        let mut made = printed(20, 3, "foo one\r\nfoo two\r\n");
        made.find("foo", PLAIN);
        made.find_again(PLAIN, false);
        assert_eq!(made.results(), FindResults { index: 1, count: 2 });
        made.feed("foo three\r\nfoo four\r\n", light);
        assert!(made.refresh_find());
        assert_eq!(made.results(), FindResults { index: 1, count: 4 });
        let chosen = made.found().1.unwrap().start().line;
        assert_eq!(made.lines(chosen, chosen).text.trim_end(), "foo two");
    }

    #[test]
    fn marks_without_end_over_one_letter_are_drawn_as_a_few() {
        let made = printed(20, 3, &format!("e{}x", "\u{301}".repeat(100_000)));
        let line = made.lines(Line(0), Line(0)).text;
        assert_eq!(line.trim_end().chars().count(), 18);
    }

    #[test]
    fn a_link_ends_where_its_sentence_does_and_may_wrap() {
        let made = printed(20, 4, "see (http://localhost:5173/a?b=1). ok\r\nnone");
        let link = made.link_at(made.point(0, 6)).unwrap();
        assert_eq!(link.url, "http://localhost:5173/a?b=1");
        assert_eq!(
            made.link_at(made.point(1, 3)).map(|one| one.url),
            Some(link.url)
        );
        assert_eq!(made.link_at(made.point(0, 1)), None);
        assert_eq!(made.link_at(made.point(2, 1)), None);
    }

    #[test]
    fn a_link_a_program_says_is_one_only_where_a_browser_opens_it() {
        let made = printed(
            30,
            1,
            "\x1b]8;;https://a.test/x\x1b\\docs\x1b]8;;\x1b\\ \x1b]8;;file:///etc/passwd\x1b\\file\x1b]8;;\x1b\\",
        );
        let link = made.link_at(made.point(0, 2)).unwrap();
        assert_eq!(link.url, "https://a.test/x");
        assert_eq!(
            (link.span.start().column, link.span.end().column),
            (Column(0), Column(3))
        );
        assert_eq!(made.link_at(made.point(0, 6)), None);
    }

    #[test]
    fn what_a_program_holds_back_is_let_go_in_time() {
        let palette = Palette::of(Theme::light());
        let mut made = Emulator::new(Size { cols: 10, rows: 1 });
        made.feed("\x1b[?2026hhi", &palette);
        assert_eq!(rows(&made), [""]);
        assert!(made.held_until().is_some());
        made.let_go(&palette);
        assert_eq!(rows(&made), ["hi"]);
    }
}
