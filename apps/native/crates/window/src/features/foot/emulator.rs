//! A terminal's screen, as its shell writes it: what xterm.js is to the renderer's `TerminalSession`
//! (`packages/ui/src/chrome/TerminalView/session.ts`), on Alacritty's grid and parser, configured as the renderer's is
//! (ten thousand lines kept, a blinking bar for a cursor, no clipboard for the shell). It holds what a terminal is
//! without a window: what it was sent, what is chosen and found in it, and what a key, a paste or the mouse says to the
//! shell. The view draws it ([`super::terminal`]).
//!
//! What differs from xterm.js: a find by regular expression matches neither `^` nor `$` at a line's ends, as Alacritty's
//! search reads the grid as one text.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{
    Color, CursorShape, CursorStyle, NamedColor, Processor, Rgb, StdSyncHandler,
};
use regex::Regex;

/// The lines kept above the screen.
const SCROLLBACK: usize = 10_000;
/// The most matches a find marks.
const MOST_FOUND: usize = 2_000;

/// A web address in what a shell prints, as xterm's web links find it: never with the punctuation that ends a sentence.
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"https?://[^\s"'!*(){}|\\^<>`]*[^\s"':,.!?{}|\\^~\[\]`()<>]"#)
        .expect("the links' pattern is a regular expression")
});

/// How many characters the terminal is wide and tall.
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

/// A cell's colour: the terminal's own, one of the sixteen the theme gives, or one the shell mixed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Text,
    Paper,
    Ansi(u8),
    Mixed(u8, u8, u8),
}

/// How a run of cells is marked, under its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    None,
    /// The person chose it.
    Chosen,
    /// A match of what they find.
    Found,
    /// The match find is on.
    At,
}

/// Cells of a row drawn alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub col: usize,
    /// How many cells it takes: twice its characters, where they are wide.
    pub cells: usize,
    pub text: String,
    pub ink: Ink,
    pub paper: Ink,
    pub mark: Mark,
    pub bold: bool,
    pub italic: bool,
    pub dim: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub wide: bool,
}

/// Where the cursor is, and its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub col: usize,
    pub row: usize,
    pub shape: CursorShape,
    pub blinks: bool,
}

/// The modifiers down with a key or the mouse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    /// xterm's number for them: 1, and what each adds.
    fn number(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }
}

/// What the mouse did, as a program that asked for it hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Press(u8),
    Release(u8),
    /// Moved, with a button down or none.
    Move(Option<u8>),
    WheelUp,
    WheelDown,
}

/// How a find matches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Finding {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// What the terminal answers its shell itself: where the cursor is, what it can do.
#[derive(Clone, Default)]
struct Answers(Rc<RefCell<String>>);

impl EventListener for Answers {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            self.0.borrow_mut().push_str(&text);
        }
    }
}

#[derive(Default)]
struct Found {
    matches: Vec<Match>,
    at: Option<usize>,
}

pub struct Emulator {
    term: Term<Answers>,
    parser: Processor<StdSyncHandler>,
    answers: Answers,
    found: Found,
    words: String,
}

impl Emulator {
    pub fn new(size: Size) -> Emulator {
        let answers = Answers::default();
        let config = Config {
            scrolling_history: SCROLLBACK,
            default_cursor_style: CursorStyle {
                shape: CursorShape::Beam,
                blinking: true,
            },
            // The shell never reads or writes the person's clipboard.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        Emulator {
            term: Term::new(config, &size, answers.clone()),
            parser: Processor::new(),
            answers,
            found: Found::default(),
            words: String::new(),
        }
    }

    /// Takes what the shell printed, and gives what the terminal answers it.
    #[must_use]
    pub fn write(&mut self, text: &str) -> String {
        self.parser.advance(&mut self.term, text.as_bytes());
        std::mem::take(&mut *self.answers.0.borrow_mut())
    }

    pub fn size(&self) -> Size {
        Size {
            cols: self.term.columns(),
            rows: self.term.screen_lines(),
        }
    }

    pub fn resize(&mut self, size: Size) {
        self.term.resize(size);
    }

    /// Forgets everything but the line the cursor is on, which goes to the top: a Mac's ⌘K.
    pub fn clear(&mut self) {
        let row = self.term.grid().cursor.point.line.0 + 1;
        // What is above goes up into the scrollback, which then goes.
        if row > 1 {
            let _ = self.write(&format!("\x1b7\x1b[{};1H", self.size().rows));
            let _ = self.write(&"\n".repeat((row - 1) as usize));
            let _ = self.write(&format!("\x1b8\x1b[{}A", row - 1));
        }
        self.term.grid_mut().clear_history();
        self.term.selection = None;
    }

    fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    /// How far up it is scrolled, of how many lines above the screen.
    pub fn scrolled(&self) -> (usize, usize) {
        (
            self.term.grid().display_offset(),
            self.term.grid().history_size(),
        )
    }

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

    // ---- What is chosen ----

    /// The cell of the screen as it is scrolled, as a place in the grid.
    fn point(&self, col: usize, row: usize) -> Point {
        let size = self.size();
        let offset = self.term.grid().display_offset() as i32;
        Point::new(
            Line(row.min(size.rows - 1) as i32 - offset),
            Column(col.min(size.cols - 1)),
        )
    }

    /// Starts choosing at a cell: by the character, or by the word or the line where it is clicked twice or three times.
    /// `right`: on the cell's right half.
    pub fn choose(&mut self, col: usize, row: usize, right: bool, clicks: usize) {
        let kind = match clicks {
            0 | 1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        let point = self.point(col, row);
        self.term.selection = Some(Selection::new(kind, point, side(right)));
    }

    pub fn choose_to(&mut self, col: usize, row: usize, right: bool) {
        let point = self.point(col, row);
        if let Some(selection) = &mut self.term.selection {
            selection.update(point, side(right));
        }
    }

    pub fn choose_all(&mut self) {
        let start = Point::new(self.term.topmost_line(), Column(0));
        let end = Point::new(self.term.bottommost_line(), self.term.last_column());
        self.choose_between(start, end);
    }

    pub fn choose_none(&mut self) {
        self.term.selection = None;
    }

    fn choose_between(&mut self, start: Point, end: Point) {
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        self.term.selection = Some(selection);
    }

    /// What is chosen, as text; empty for nothing.
    pub fn chosen(&self) -> String {
        self.term.selection_to_string().unwrap_or_default()
    }

    // ---- Find ----

    fn look(&mut self, finding: Finding) {
        self.found = Found::default();
        if self.words.is_empty() {
            return;
        }
        let mut pattern = if finding.regex {
            self.words.clone()
        } else {
            regex::escape(&self.words)
        };
        if finding.whole_word {
            pattern = format!(r"(?-u:\b)(?:{pattern})(?-u:\b)");
        }
        let case = if finding.case_sensitive {
            "(?-i)"
        } else {
            "(?i)"
        };
        // Half a pattern is typed before a whole one: it finds nothing yet.
        let Ok(mut search) = RegexSearch::new(&format!("{case}{pattern}")) else {
            return;
        };
        let start = Point::new(self.term.topmost_line(), Column(0));
        let end = Point::new(self.term.bottommost_line(), self.term.last_column());
        self.found.matches = RegexIter::new(start, end, Direction::Right, &self.term, &mut search)
            .take(MOST_FOUND)
            .collect();
    }

    /// Goes to match `at`: chosen, and in view.
    fn go_to(&mut self, at: usize) {
        self.found.at = Some(at);
        let (start, end) = (
            *self.found.matches[at].start(),
            *self.found.matches[at].end(),
        );
        self.choose_between(start, end);
        self.term.scroll_to_point(start);
    }

    /// Finds `words` from what is chosen, as they are typed; whether it found any.
    pub fn find(&mut self, words: &str, finding: Finding) -> bool {
        self.words = words.to_owned();
        let from = self.chosen_start();
        self.look(finding);
        if self.found.matches.is_empty() {
            self.choose_none();
            return false;
        }
        let at = from
            .and_then(|from| {
                self.found
                    .matches
                    .iter()
                    .position(|one| *one.start() >= from)
            })
            .unwrap_or(0);
        self.go_to(at);
        true
    }

    fn chosen_start(&self) -> Option<Point> {
        let selection = self.term.selection.as_ref()?;
        Some(selection.to_range(&self.term)?.start)
    }

    /// The next match of what was last found, or the one before, round from the end; whether there was one.
    pub fn find_again(&mut self, finding: Finding, back: bool) -> bool {
        let from = self.chosen_start();
        self.look(finding);
        let count = self.found.matches.len();
        if count == 0 {
            return false;
        }
        let matches = &self.found.matches;
        let at = match (from, back) {
            (None, false) => 0,
            (None, true) => count - 1,
            (Some(from), false) => matches
                .iter()
                .position(|one| *one.start() > from)
                .unwrap_or(0),
            (Some(from), true) => matches
                .iter()
                .rposition(|one| *one.start() < from)
                .unwrap_or(count - 1),
        };
        self.go_to(at);
        true
    }

    /// Finding is over: its marks go, and what it chose.
    pub fn end_find(&mut self) {
        self.words.clear();
        self.found = Found::default();
        self.choose_none();
    }

    /// Which match it is on, and of how many.
    pub fn found(&self) -> (Option<usize>, usize) {
        (self.found.at, self.found.matches.len())
    }

    // ---- What it shows ----

    fn mark_of(&self, point: Point) -> Mark {
        let found = &self.found;
        // Matches are in order, and none overlaps another.
        let at = found.matches.partition_point(|one| *one.end() < point);
        match found.matches.get(at) {
            Some(one) if one.contains(&point) => {
                if found.at == Some(at) {
                    Mark::At
                } else {
                    Mark::Found
                }
            }
            _ => Mark::None,
        }
    }

    /// The screen as it is scrolled, a row at a time, each as the runs it is drawn in. A cell with nothing on it is in no
    /// run.
    pub fn rows(&self) -> Vec<Vec<Run>> {
        let content = self.term.renderable_content();
        let (offset, selection) = (content.display_offset as i32, content.selection);
        let mut rows: Vec<Vec<Run>> = vec![Vec::new(); self.size().rows];
        for cell in content.display_iter {
            let flags = cell.flags;
            if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let Some(row) = usize::try_from(cell.point.line.0 + offset)
                .ok()
                .and_then(|row| rows.get_mut(row))
            else {
                continue;
            };
            let found = self.mark_of(cell.point);
            let chosen = selection.is_some_and(|range| range.contains(cell.point));
            let mark = match found {
                Mark::None if chosen => Mark::Chosen,
                found => found,
            };
            let run = run_of(cell.cell, cell.point.column.0, mark);
            let nothing = run.text == " "
                && run.paper == Ink::Paper
                && mark == Mark::None
                && !run.underline
                && !run.strikethrough;
            if nothing {
                continue;
            }
            match row.last_mut() {
                Some(last) if follows(last, &run) => {
                    last.cells += run.cells;
                    last.text.push_str(&run.text);
                }
                _ => row.push(run),
            }
        }
        rows
    }

    /// The cursor, where it shows on the screen as it is scrolled.
    pub fn cursor(&self) -> Option<Cursor> {
        let cursor = self.term.renderable_content().cursor;
        if cursor.shape == CursorShape::Hidden {
            return None;
        }
        let row = cursor.point.line.0 + self.term.grid().display_offset() as i32;
        let row = usize::try_from(row).ok()?;
        (row < self.size().rows).then(|| Cursor {
            col: cursor.point.column.0,
            row,
            shape: cursor.shape,
            blinks: self.term.cursor_style().blinking,
        })
    }

    /// What the screen says, a line a row, as a screen reader reads it.
    pub fn text(&self) -> String {
        let offset = self.term.grid().display_offset() as i32;
        let size = self.size();
        let lines: Vec<String> = (0..size.rows as i32)
            .map(|row| {
                let row = &self.term.grid()[Line(row - offset)];
                let line: String = (0..size.cols)
                    .map(|col| &row[Column(col)])
                    .filter(|cell| !cell.flags.contains(Flags::WIDE_CHAR_SPACER))
                    .map(|cell| cell.c)
                    .collect();
                line.trim_end().to_owned()
            })
            .collect();
        lines.join("\n").trim_end().to_owned()
    }

    /// The address at a cell: the one its text is a link to, or the one written there, over the lines it wraps on.
    pub fn link_at(&self, col: usize, row: usize) -> Option<String> {
        let point = self.point(col, row);
        let grid = self.term.grid();
        if let Some(link) = grid[point].hyperlink() {
            return Some(link.uri().to_owned());
        }
        let (start, end) = (
            self.term.line_search_left(point),
            self.term.line_search_right(point),
        );
        let (mut line, mut under) = (String::new(), None);
        let mut at = start;
        loop {
            if at == point {
                under = Some(line.len());
            }
            line.push(grid[at].c);
            if at >= end {
                break;
            }
            at = at.add(&self.term, Boundary::Grid, 1);
        }
        let under = under?;
        LINK.find_iter(&line)
            .find(|link| link.range().contains(&under))
            .map(|link| link.as_str().to_owned())
    }

    // ---- What the shell hears ----

    /// What a paste sends: its lines ended as Enter ends one, and marked as a paste where the shell asked for that.
    pub fn pasted(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if self.mode().contains(TermMode::BRACKETED_PASTE) {
            format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', ""))
        } else {
            text
        }
    }

    /// What a key sends, named as GPUI names it; none for one that types what it says, or says nothing to a shell.
    /// `alt_types`: Alt writes characters, as on a Mac.
    pub fn key(&self, key: &str, mods: Mods, alt_types: bool) -> Option<String> {
        let number = mods.number();
        let app = self.mode().contains(TermMode::APP_CURSOR);
        let arrow = |letter: char| {
            Some(if number > 1 {
                format!("\x1b[1;{number}{letter}")
            } else if app {
                format!("\x1bO{letter}")
            } else {
                format!("\x1b[{letter}")
            })
        };
        let tilde = |code: u8| {
            Some(if number > 1 {
                format!("\x1b[{code};{number}~")
            } else {
                format!("\x1b[{code}~")
            })
        };
        let after_alt = |text: &str| {
            Some(if mods.alt {
                format!("\x1b{text}")
            } else {
                text.to_owned()
            })
        };
        match key {
            "enter" => after_alt("\r"),
            "backspace" => after_alt(if mods.ctrl { "\x08" } else { "\x7f" }),
            "tab" if mods.shift => Some("\x1b[Z".to_owned()),
            "tab" => Some("\t".to_owned()),
            "escape" => after_alt("\x1b"),
            "up" => arrow('A'),
            "down" => arrow('B'),
            "right" => arrow('C'),
            "left" => arrow('D'),
            "home" => arrow('H'),
            "end" => arrow('F'),
            "insert" => tilde(2),
            "delete" => tilde(3),
            "pageup" => tilde(5),
            "pagedown" => tilde(6),
            "f1" | "f2" | "f3" | "f4" => {
                let letter = char::from(b'P' + key.as_bytes()[1] - b'1');
                Some(if number > 1 {
                    format!("\x1b[1;{number}{letter}")
                } else {
                    format!("\x1bO{letter}")
                })
            }
            "f5" => tilde(15),
            "f6" => tilde(17),
            "f7" => tilde(18),
            "f8" => tilde(19),
            "f9" => tilde(20),
            "f10" => tilde(21),
            "f11" => tilde(23),
            "f12" => tilde(24),
            "space" if mods.ctrl => Some("\0".to_owned()),
            _ => {
                let mut chars = key.chars();
                let char = chars.next().filter(|_| chars.next().is_none())?;
                if mods.ctrl && !mods.shift {
                    let code = match char.to_ascii_lowercase() {
                        letter @ 'a'..='z' => letter as u8 & 0x1f,
                        '@' | '2' => 0,
                        '[' | '3' => 0x1b,
                        '\\' | '4' => 0x1c,
                        ']' | '5' => 0x1d,
                        '6' => 0x1e,
                        '/' | '7' | '-' => 0x1f,
                        '8' => 0x7f,
                        _ => return None,
                    };
                    return after_alt(char::from(code).encode_utf8(&mut [0; 4]));
                }
                if mods.alt && !mods.ctrl && !alt_types {
                    let typed: String = if mods.shift {
                        char.to_uppercase().collect()
                    } else {
                        char.to_string()
                    };
                    return after_alt(&typed);
                }
                None
            }
        }
    }

    /// Whether what runs asked for the mouse: a click there is its own, not a choice of text.
    pub fn takes_mouse(&self) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE)
    }

    /// What the mouse sends at a cell; none where what runs didn't ask to hear it. The wheel over a program on its own
    /// screen that didn't ask moves it as the arrows do.
    pub fn mouse(&self, mouse: Mouse, col: usize, row: usize, mods: Mods) -> Option<String> {
        let mode = self.mode();
        if !self.takes_mouse() {
            let scrolls = mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
            return match mouse {
                Mouse::WheelUp if scrolls => self.key("up", Mods::default(), false),
                Mouse::WheelDown if scrolls => self.key("down", Mods::default(), false),
                _ => None,
            };
        }
        let heard = match mouse {
            Mouse::Move(Some(_)) => mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION),
            Mouse::Move(None) => mode.contains(TermMode::MOUSE_MOTION),
            _ => true,
        };
        if !heard {
            return None;
        }
        let released = matches!(mouse, Mouse::Release(_));
        let button = match mouse {
            Mouse::Press(button) | Mouse::Release(button) => button,
            Mouse::Move(button) => 32 + button.unwrap_or(3),
            Mouse::WheelUp => 64,
            Mouse::WheelDown => 65,
        };
        let held = 4 * u8::from(mods.shift) + 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
        let (x, y) = (col + 1, row + 1);
        if mode.contains(TermMode::SGR_MOUSE) {
            let end = if released { 'm' } else { 'M' };
            return Some(format!("\x1b[<{};{x};{y}{end}", button + held));
        }
        let button = if released { 3 } else { button } + held;
        let at = |place: usize| char::from_u32(32 + place.min(223) as u32).unwrap_or(' ');
        Some(format!("\x1b[M{}{}{}", at(button.into()), at(x), at(y)))
    }
}

fn side(right: bool) -> Side {
    if right { Side::Right } else { Side::Left }
}

fn ink_of(color: Color) -> Ink {
    match color {
        Color::Spec(Rgb { r, g, b }) => Ink::Mixed(r, g, b),
        Color::Indexed(index) => indexed(index),
        Color::Named(named) => match named {
            NamedColor::Background => Ink::Paper,
            NamedColor::DimBlack => Ink::Ansi(0),
            NamedColor::DimRed => Ink::Ansi(1),
            NamedColor::DimGreen => Ink::Ansi(2),
            NamedColor::DimYellow => Ink::Ansi(3),
            NamedColor::DimBlue => Ink::Ansi(4),
            NamedColor::DimMagenta => Ink::Ansi(5),
            NamedColor::DimCyan => Ink::Ansi(6),
            NamedColor::DimWhite => Ink::Ansi(7),
            named if (named as usize) < 16 => Ink::Ansi(named as u8),
            _ => Ink::Text,
        },
    }
}

/// One of the 256: the theme's sixteen, a cube of six levels a channel, then grays.
fn indexed(index: u8) -> Ink {
    let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
    match index {
        0..=15 => Ink::Ansi(index),
        16..=231 => {
            let at = index - 16;
            Ink::Mixed(level(at / 36), level(at / 6 % 6), level(at % 6))
        }
        _ => {
            let gray = 8 + (index - 232) * 10;
            Ink::Mixed(gray, gray, gray)
        }
    }
}

fn run_of(cell: &Cell, col: usize, mark: Mark) -> Run {
    let flags = cell.flags;
    let (mut ink, mut paper) = (ink_of(cell.fg), ink_of(cell.bg));
    if flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut ink, &mut paper);
    }
    let wide = flags.contains(Flags::WIDE_CHAR);
    let shown = if flags.contains(Flags::HIDDEN) || cell.c == '\t' {
        ' '
    } else {
        cell.c
    };
    let mut text = shown.to_string();
    text.extend(cell.zerowidth().into_iter().flatten());
    Run {
        col,
        cells: if wide { 2 } else { 1 },
        text,
        ink,
        paper,
        mark,
        bold: flags.contains(Flags::BOLD),
        italic: flags.contains(Flags::ITALIC),
        dim: flags.contains(Flags::DIM),
        underline: flags.intersects(Flags::ALL_UNDERLINES) || cell.hyperlink().is_some(),
        strikethrough: flags.contains(Flags::STRIKEOUT),
        wide,
    }
}

/// Whether a cell goes on from a run, drawn alike. A wide one, or one of several characters, is drawn on its own, so each
/// of a run's characters is one cell.
fn follows(last: &Run, next: &Run) -> bool {
    let single = |run: &Run| !run.wide && run.text.chars().count() == run.cells;
    single(last)
        && single(next)
        && last.col + last.cells == next.col
        && last.ink == next.ink
        && last.paper == next.paper
        && last.mark == next.mark
        && last.bold == next.bold
        && last.italic == next.italic
        && last.dim == next.dim
        && last.underline == next.underline
        && last.strikethrough == next.strikethrough
}

// ---- Contrast ----

type Channels = (u8, u8, u8);

fn luminance((r, g, b): Channels) -> f64 {
    let linear = |channel: u8| {
        let share = f64::from(channel) / 255.;
        if share <= 0.03928 {
            share / 12.92
        } else {
            ((share + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn contrast(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `ink` on `paper`, moved darker or lighter until it reads against it, a tenth at a time as xterm moves it.
pub fn readable(ink: Channels, paper: Channels, least: f64) -> Channels {
    let under = luminance(paper);
    let reads = |ink: Channels| contrast(luminance(ink), under);
    if reads(ink) >= least {
        return ink;
    }
    let darker = |channel: u8| channel - (f64::from(channel) * 0.1).ceil() as u8;
    let lighter = |channel: u8| channel + (f64::from(255 - channel) * 0.1).ceil() as u8;
    let toward = |mut ink: Channels, step: &dyn Fn(u8) -> u8, end: Channels| {
        while reads(ink) < least && ink != end {
            ink = (step(ink.0), step(ink.1), step(ink.2));
        }
        ink
    };
    let dark = || toward(ink, &darker, (0, 0, 0));
    let light = || toward(ink, &lighter, (255, 255, 255));
    let darkens = luminance(ink) < under;
    let first = if darkens { dark() } else { light() };
    if reads(first) >= least {
        return first;
    }
    let second = if darkens { light() } else { dark() };
    if reads(first) > reads(second) {
        first
    } else {
        second
    }
}
