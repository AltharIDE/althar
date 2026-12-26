//! The terminal's cells painted: the colours behind them, their words a run at a time, box characters as shapes, the
//! marks under words, the cursor, and the scrollbar with where the matches are along it.

use std::collections::HashMap;
use std::ops::Range;

use alacritty_terminal::index::{Column, Point as Cell};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{CursorShape, Rgb};
use althar_kit::fonts::Family;
use althar_tokens::Rgba as Token;
use gpui_kit::{
    App, Bounds, Font, FontFeatures, FontStyle, FontWeight, Hsla, PathBuilder, Pixels, Point, Rgba,
    SharedString, TextAlign, TextRun, UnderlineStyle, Window, fill, point, px, size,
};

use crate::boxes::{Shape, Weight, is_ground, shape_of};
use crate::colours::{Palette, ink_on, painted};
use crate::emulator::{Emulator, Size, Span, marks_on};

/// The kit's terminal: its type's size, and how much taller a line is than its letters.
const TYPE_SIZE: f32 = 12.5;
const LINE_HEIGHT: f32 = 1.2;
/// The room kept at the right for the scrollbar and the matches along it (`overviewRuler`).
pub const RULER: f32 = 8.0;
/// The least a scrollbar's thumb is.
const LEAST_THUMB: f32 = 20.0;

pub fn colour(token: Token) -> Hsla {
    Rgba {
        r: token.r,
        g: token.g,
        b: token.b,
        a: token.a,
    }
    .into()
}

fn font(bold: bool, italic: bool) -> Font {
    Font {
        family: Family::Mono.name(),
        // Letters each stand in their own cell: no two are drawn as one.
        features: FontFeatures::disable_ligatures(),
        fallbacks: Some(Family::Mono.fallbacks()),
        weight: if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        ..gpui_kit::font(Family::Mono.name())
    }
}

/// How large a cell is: whole pixels of the screen, as xterm.js makes them, so every row and column is as sharp as the
/// next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub width: f32,
    pub height: f32,
}

impl Metrics {
    pub fn measure(window: &Window) -> Metrics {
        let scale = window.scale_factor();
        let text = window.text_system();
        let id = text.resolve_font(&font(false, false));
        let size = px(TYPE_SIZE);
        let advance = text
            .advance(id, size, '0')
            .map_or(TYPE_SIZE * 0.6, |advance| f32::from(advance.width));
        let (ascent, descent) = (text.ascent(id, size), text.descent(id, size));
        Metrics::on_screen(advance, Metrics::tall(ascent.into(), descent.into()), scale)
    }

    /// How tall the letters are, as xterm.js reads it off a canvas (`fontBoundingBoxAscent` and `Descent`): each in
    /// whole CSS px, whatever the screen's scale.
    fn tall(ascent: f32, descent: f32) -> f32 {
        ascent.round() + descent.abs().round()
    }

    fn on_screen(advance: f32, tall: f32, scale: f32) -> Metrics {
        // A hair over a whole pixel is the measuring's, not the font's.
        let letters = (tall * scale - 0.01).ceil();
        Metrics {
            width: (advance * scale + 0.01).floor().max(1.0) / scale,
            height: (letters * LINE_HEIGHT + 0.01).floor().max(1.0) / scale,
        }
    }

    /// How far under where a line of text puts itself in a cell its words go, to stand on the whole pixel of the screen
    /// xterm.js puts them on: the letters' room centred in the cell, rounded down the screen, and their feet in it.
    fn lowered(ascent: f32, descent: f32, height: f32, scale: f32) -> f32 {
        let descent = descent.abs();
        let letters = (Metrics::tall(ascent, descent) * scale - 0.01).ceil();
        let top = ((height * scale - letters) / 2.0).round();
        let stands = (top + letters - descent * scale + 0.01).floor() / scale;
        stands - ((height - ascent - descent) / 2.0 + ascent)
    }

    /// How many cells a place holds, the ruler's room left out.
    pub fn fits(&self, bounds: Bounds<Pixels>) -> Option<Size> {
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        (width > 0.0 && height > 0.0).then(|| Size {
            cols: (((width - RULER) / self.width).floor() as usize).clamp(2, 2_000),
            rows: ((height / self.height).floor() as usize).clamp(1, 2_000),
        })
    }
}

/// What is drawn besides the grid.
pub struct Drawing<'a> {
    pub bounds: Bounds<Pixels>,
    pub cell: Metrics,
    pub palette: &'a Palette,
    /// It has the keys, in a window that has them.
    pub focused: bool,
    /// The cursor shows in this part of its blink.
    pub blink: bool,
    /// What an input method is composing.
    pub marked: Option<&'a str>,
    /// The link under the pointer.
    pub link: Option<&'a Span>,
    /// The scrollbar shows, and is held or under the pointer.
    pub scrollbar: Option<bool>,
}

/// Where the scrollbar's thumb is, from the top, and how tall; none where nothing is past the screen.
pub fn thumb(tall: f32, rows: usize, history: usize, scrolled: usize) -> Option<(f32, f32)> {
    if history == 0 || tall <= 0.0 {
        return None;
    }
    let all = (rows + history) as f32;
    let height = (tall * rows as f32 / all).max(LEAST_THUMB).min(tall);
    let above = (history - scrolled.min(history)) as f32 / history as f32;
    Some(((tall - height) * above, height))
}

/// Which columns of a line a span covers.
fn columns(span: &Span, line: alacritty_terminal::index::Line, cols: usize) -> Range<usize> {
    let (start, end) = (span.start(), span.end());
    if line < start.line || line > end.line {
        return 0..0;
    }
    let from = if line == start.line {
        start.column.0
    } else {
        0
    };
    let to = if line == end.line {
        end.column.0 + 1
    } else {
        cols
    };
    from..to
}

/// How a run of cells' words are worn.
#[derive(Clone, Copy, PartialEq)]
struct Worn {
    ink: Token,
    bold: bool,
    italic: bool,
}

struct Painter<'a, 'w> {
    d: &'a Drawing<'a>,
    window: &'w mut Window,
    cx: &'w mut App,
    origin: Point<Pixels>,
    /// A pixel of the screen.
    one: f32,
}

pub fn paint(emulator: &Emulator, d: &Drawing<'_>, window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    let snap = |at: Pixels| px((f32::from(at) * scale).round() / scale);
    let origin = point(snap(d.bounds.origin.x), snap(d.bounds.origin.y));
    let mut painter = Painter {
        d,
        window,
        cx,
        origin,
        one: 1.0 / scale,
    };
    painter.grid(emulator);
    painter.scrollbar(emulator);
}

impl Painter<'_, '_> {
    fn at(&self, row: usize, col: usize) -> Point<Pixels> {
        self.origin
            + point(
                px(col as f32 * self.d.cell.width),
                px(row as f32 * self.d.cell.height),
            )
    }

    fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, colour: Hsla, from: Point<Pixels>) {
        self.window.paint_quad(fill(
            Bounds::new(from + point(px(x), px(y)), size(px(width), px(height))),
            colour,
        ));
    }

    fn grid(&mut self, emulator: &Emulator) {
        let (d, palette) = (self.d, self.d.palette);
        let Size { cols, rows } = emulator.size();
        let changed = emulator.term().colors();
        let selected = emulator.selected();
        let (matches, chosen) = emulator.found();
        let cursor = emulator.cursor();
        // A program that changed the paper itself has all of it changed.
        let paper = palette.colour(
            alacritty_terminal::vte::ansi::Color::Named(
                alacritty_terminal::vte::ansi::NamedColor::Background,
            ),
            changed,
        );
        if paper != palette.paper {
            self.window
                .paint_quad(fill(d.bounds, colour(painted(paper))));
        }
        let mut inks: HashMap<(u32, u32, bool), Token> = HashMap::new();
        let packed = |c: Rgb| u32::from_be_bytes([0, c.r, c.g, c.b]);
        for row in 0..rows {
            let line = emulator.line_of(row);
            let cells = emulator.row(row);
            // What is behind each cell, and what its words are before they are made readable on it.
            let mut grounds = Vec::with_capacity(cols);
            let mut words = Vec::with_capacity(cols);
            let marks: Vec<(Range<usize>, Token)> = matches
                .iter()
                .filter(|one| Some(*one) != chosen)
                .map(|one| (one, palette.matched))
                .chain(chosen.map(|one| (one, palette.matched_chosen)))
                .map(|(one, ground)| (columns(one, line, cols), ground))
                .filter(|(range, _)| !range.is_empty())
                .collect();
            for (col, cell) in cells.iter().enumerate() {
                let (mut ground, mut ink) = (
                    palette.colour(cell.bg, changed),
                    palette.colour(cell.fg, changed),
                );
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut ground, &mut ink);
                }
                let over = |top: Token, under: Rgb| {
                    let [r, g, b] = top.over(painted(under));
                    Rgb { r, g, b }
                };
                let mark = marks.iter().rev().find(|(range, _)| range.contains(&col));
                if let Some((_, matched)) = mark {
                    ground = over(*matched, ground);
                } else if selected.is_some_and(|range| range.contains(Cell::new(line, Column(col))))
                {
                    let shade = if d.focused {
                        palette.selection
                    } else {
                        palette.selection_away
                    };
                    ground = over(shade, ground);
                }
                if d.focused
                    && d.blink
                    && let Some((at, column, style)) = cursor
                    && style.shape == CursorShape::Block
                    && (at, column) == (row, col)
                {
                    (ground, ink) = (palette.ink, palette.paper);
                }
                grounds.push(ground);
                words.push(ink);
            }
            // The colours behind, alike ones in one piece.
            let mut from = 0;
            while from < cols {
                let ground = grounds[from];
                let to = (from..cols)
                    .find(|&at| grounds[at] != ground)
                    .unwrap_or(cols);
                if ground != paper {
                    let at = self.at(row, from);
                    self.fill(
                        0.0,
                        0.0,
                        (to - from) as f32 * d.cell.width,
                        d.cell.height,
                        colour(painted(ground)),
                        at,
                    );
                }
                from = to;
            }
            // The words, those worn alike in one piece where each is as wide as its cell.
            let mut run = String::new();
            let mut started = 0;
            let mut worn: Option<Worn> = None;
            for (col, cell) in cells.iter().enumerate() {
                let hidden = cell.flags.intersects(
                    Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER,
                );
                let dim = cell.flags.contains(Flags::DIM);
                let ink = if is_ground(cell.c) {
                    painted(words[col]).alpha(if dim { 0.5 } else { 1.0 })
                } else {
                    *inks
                        .entry((packed(grounds[col]), packed(words[col]), dim))
                        .or_insert_with(|| ink_on(grounds[col], words[col], dim))
                };
                let blank = hidden || cell.c == ' ' || cell.c == '\t';
                let plain = cell.c.is_ascii_graphic() && cell.zerowidth().is_none() && !hidden;
                let now = Worn {
                    ink,
                    bold: cell.flags.contains(Flags::BOLD),
                    italic: cell.flags.contains(Flags::ITALIC),
                };
                if (plain && worn.is_some_and(|worn| worn != now)) || !(plain || blank) {
                    self.words(row, started, &mut run, worn.take());
                }
                if plain {
                    if run.is_empty() {
                        started = col;
                        worn = Some(now);
                    }
                    run.push(cell.c);
                } else if blank && !run.is_empty() {
                    run.push(' ');
                } else if !blank {
                    if let Some(shape) = shape_of(cell.c) {
                        self.shape(shape, row, col, colour(ink));
                    } else {
                        let mut text = String::from(cell.c);
                        text.extend(marks_on(cell));
                        let wide = cell.flags.contains(Flags::WIDE_CHAR);
                        self.letter(row, col, text, now, if wide { 2.0 } else { 1.0 });
                    }
                }
                self.marks(row, col, cell, ink, d.link, line);
            }
            self.words(row, started, &mut run, worn.take());
        }
        if let Some((row, col, style)) = cursor {
            if let Some(marked) = d.marked {
                self.composing(row, col, cols, marked);
            } else {
                self.cursor(emulator, row, col, style.shape);
            }
        }
    }

    fn words(&mut self, row: usize, col: usize, run: &mut String, worn: Option<Worn>) {
        let text = std::mem::take(run);
        let text = text.trim_end();
        let Some(worn) = worn.filter(|_| !text.is_empty()) else {
            return;
        };
        self.text(
            row,
            col,
            text.to_owned(),
            worn,
            TYPE_SIZE,
            Some(self.d.cell.width),
        );
    }

    /// One character wider than a cell, or not of the font: at its own cell, made to fit the cells it has.
    fn letter(&mut self, row: usize, col: usize, text: String, worn: Worn, cells: f32) {
        let room = cells * self.d.cell.width;
        let run = Self::run(text.len(), worn);
        let wide = self
            .window
            .text_system()
            .shape_line(text.clone().into(), px(TYPE_SIZE), &[run], None)
            .width();
        let ratio = room / f32::from(wide).max(0.1);
        // One a hair wider is left as it is.
        let size = if ratio < 0.94 {
            TYPE_SIZE * ratio
        } else {
            TYPE_SIZE
        };
        self.text(row, col, text, worn, size, None);
    }

    fn run(len: usize, worn: Worn) -> TextRun {
        TextRun {
            len,
            font: font(worn.bold, worn.italic),
            color: colour(worn.ink),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    fn text(
        &mut self,
        row: usize,
        col: usize,
        text: String,
        worn: Worn,
        size: f32,
        cell: Option<f32>,
    ) {
        let run = Self::run(text.len(), worn);
        let line = self.window.text_system().shape_line(
            SharedString::from(text),
            px(size),
            &[run],
            cell.map(px),
        );
        let system = self.window.text_system();
        let own = system.resolve_font(&font(false, false));
        let ascent = f32::from(system.ascent(own, px(TYPE_SIZE)));
        let descent = f32::from(system.descent(own, px(TYPE_SIZE)));
        let scale = self.window.scale_factor();
        let lowered = Metrics::lowered(ascent, descent, self.d.cell.height, scale);
        let at = self.at(row, col) + point(px(0.0), px(lowered));
        let height = px(self.d.cell.height);
        let _ = line.paint(at, height, TextAlign::Left, None, self.window, self.cx);
    }

    /// The lines under and through a cell's words: a program's, and a link's under the pointer.
    fn marks(
        &mut self,
        row: usize,
        col: usize,
        cell: &alacritty_terminal::term::cell::Cell,
        ink: Token,
        link: Option<&Span>,
        line: alacritty_terminal::index::Line,
    ) {
        let linked = link.is_some_and(|span| span.contains(&Cell::new(line, Column(col))));
        if !linked
            && !cell
                .flags
                .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
        {
            return;
        }
        let (width, height, one) = (self.d.cell.width, self.d.cell.height, self.one);
        let thick = (TYPE_SIZE / 15.0 / one).round().max(1.0) * one;
        let at = self.at(row, col);
        let under = cell.underline_color().map_or(ink, |own| {
            painted(self.d.palette.colour(own, &Default::default()))
        });
        let shade = colour(under);
        let base = height - 3.0 * one.max(thick);
        let flags = cell.flags;
        if flags.contains(Flags::UNDERCURL) {
            self.window.paint_underline(
                at + point(px(0.0), px(base - thick)),
                px(width),
                &UnderlineStyle {
                    thickness: px(thick),
                    color: Some(shade),
                    wavy: true,
                    ..UnderlineStyle::default()
                },
            );
        } else if flags.contains(Flags::DOUBLE_UNDERLINE) {
            self.fill(0.0, base, width, thick, shade, at);
            self.fill(0.0, base + 2.0 * thick, width, thick, shade, at);
        } else if flags.contains(Flags::DOTTED_UNDERLINE) {
            let mut x = 0.0;
            while x < width {
                self.fill(x, base, thick.min(width - x), thick, shade, at);
                x += 2.0 * thick;
            }
        } else if flags.contains(Flags::DASHED_UNDERLINE) {
            self.fill(0.0, base, width * 0.6, thick, shade, at);
        } else if flags.contains(Flags::UNDERLINE) || linked {
            self.fill(0.0, base, width, thick, shade, at);
        }
        if flags.contains(Flags::STRIKEOUT) {
            let middle = ((height / 2.0) / one).round() * one;
            self.fill(0.0, middle, width, thick, colour(ink), at);
        }
    }

    fn shape(&mut self, shape: Shape, row: usize, col: usize, ink: Hsla) {
        let (width, height, one) = (self.d.cell.width, self.d.cell.height, self.one);
        let at = self.at(row, col);
        let light = (1.0 / one).round() * one;
        let snap = |n: f32| (n / one).round() * one;
        let (middle, half) = (snap((width - light) / 2.0), snap((height - light) / 2.0));
        match shape {
            Shape::Lines([left, right, up, down]) => {
                // How far a line reaches past the middle, so that corners meet.
                let across = |weight| match weight {
                    Weight::None => 0.0,
                    Weight::Light => light,
                    Weight::Heavy => 3.0 * light,
                    Weight::Double => 3.0 * light,
                };
                let tall = across(left).max(across(right));
                let wide = across(up).max(across(down));
                let (x, y) = (
                    snap((width - wide.max(light)) / 2.0),
                    snap((height - tall.max(light)) / 2.0),
                );
                // A double line's two are joined at a corner on its outside, and left open within: each of the two goes
                // on to the far or the near one it meets.
                for (weight, to_right) in [(left, false), (right, true)] {
                    for (piece, y) in strokes(weight, half, light) {
                        let meets = |other: Weight| other != Weight::None;
                        let inner = weight == Weight::Double
                            && wide == 3.0 * light
                            && (piece == 0 && meets(up) || piece == 1 && meets(down));
                        let (from, to) = if to_right {
                            (if inner { x + 2.0 * light } else { x }, width)
                        } else {
                            (
                                0.0,
                                if inner {
                                    x + light
                                } else {
                                    x + wide.max(light)
                                },
                            )
                        };
                        let thick = if weight == Weight::Heavy { 3.0 } else { 1.0 } * light;
                        self.fill(from, y, to - from, thick, ink, at);
                    }
                }
                for (weight, to_foot) in [(up, false), (down, true)] {
                    for (piece, x) in strokes(weight, middle, light) {
                        let meets = |other: Weight| other != Weight::None;
                        let inner = weight == Weight::Double
                            && tall == 3.0 * light
                            && (piece == 0 && meets(left) || piece == 1 && meets(right));
                        let (from, to) = if to_foot {
                            (if inner { y + 2.0 * light } else { y }, height)
                        } else {
                            (
                                0.0,
                                if inner {
                                    y + light
                                } else {
                                    y + tall.max(light)
                                },
                            )
                        };
                        let thick = if weight == Weight::Heavy { 3.0 } else { 1.0 } * light;
                        self.fill(x, from, thick, to - from, ink, at);
                    }
                }
            }
            Shape::Dashes { down, heavy, count } => {
                let thick = if heavy { 3.0 * light } else { light };
                let (middle, half) = if heavy {
                    (middle - light, half - light)
                } else {
                    (middle, half)
                };
                let long = if down { height } else { width } / f32::from(count);
                for dash in 0..count {
                    let from = f32::from(dash) * long + long * 0.2;
                    if down {
                        self.fill(middle, from, thick, long * 0.6, ink, at);
                    } else {
                        self.fill(from, half, long * 0.6, thick, ink, at);
                    }
                }
            }
            Shape::Arc { right, down } => {
                let mut path = PathBuilder::stroke(px(light));
                let (x, y) = (middle + light / 2.0, half + light / 2.0);
                let radius = (width / 2.0).min(height / 2.0);
                let side = if right { width } else { 0.0 };
                let end = if down { height } else { 0.0 };
                let bend = if down { y + radius } else { y - radius };
                let to = |x: f32, y: f32| at + point(px(x), px(y));
                path.move_to(to(x, end));
                path.line_to(to(x, bend));
                path.curve_to(to(side, y), to(x, y));
                if let Ok(path) = path.build() {
                    self.window.paint_path(path, ink);
                }
            }
            Shape::Diagonal { rising, falling } => {
                for (drawn, from, to) in [(rising, height, 0.0), (falling, 0.0, height)] {
                    if drawn {
                        let mut path = PathBuilder::stroke(px(light));
                        path.move_to(at + point(px(0.0), px(from)));
                        path.line_to(at + point(px(width), px(to)));
                        if let Ok(path) = path.build() {
                            self.window.paint_path(path, ink);
                        }
                    }
                }
            }
            Shape::Quarters(shown) => {
                let (x, y) = (snap(width / 2.0), snap(height / 2.0));
                for (part, shown) in shown.into_iter().enumerate() {
                    if shown {
                        let (left, top) = (part % 2 == 0, part < 2);
                        self.fill(
                            if left { 0.0 } else { x },
                            if top { 0.0 } else { y },
                            if left { x } else { width - x },
                            if top { y } else { height - y },
                            ink,
                            at,
                        );
                    }
                }
            }
            Shape::Block([left, top, wide, tall]) => {
                let x = |n: u8| snap(width * f32::from(n) / 8.0);
                let y = |n: u8| snap(height * f32::from(n) / 8.0);
                let (from, above) = (x(left), y(top));
                self.fill(
                    from,
                    above,
                    x(left + wide) - from,
                    y(top + tall) - above,
                    ink,
                    at,
                );
            }
            Shape::Shade(strength) => self.fill(0.0, 0.0, width, height, ink.opacity(strength), at),
            Shape::Arrow { right } => {
                let (flat, tip) = if right { (0.0, width) } else { (width, 0.0) };
                let mut path = PathBuilder::fill();
                path.move_to(at + point(px(flat), px(0.0)));
                path.line_to(at + point(px(tip), px(height / 2.0)));
                path.line_to(at + point(px(flat), px(height)));
                path.close();
                if let Ok(path) = path.build() {
                    self.window.paint_path(path, ink);
                }
            }
        }
    }

    fn cursor(&mut self, emulator: &Emulator, row: usize, col: usize, shape: CursorShape) {
        let (height, one) = (self.d.cell.height, self.one);
        let wide = emulator.row(row)[col].flags.contains(Flags::WIDE_CHAR);
        let width = self.d.cell.width * if wide { 2.0 } else { 1.0 };
        let at = self.at(row, col);
        let ink = colour(painted(self.d.palette.ink));
        let line = (1.0 / one).round() * one;
        if !self.d.focused {
            for (x, y, w, h) in [
                (0.0, 0.0, width, line),
                (0.0, height - line, width, line),
                (0.0, line, line, height - 2.0 * line),
                (width - line, line, line, height - 2.0 * line),
            ] {
                self.fill(x, y, w, h, ink, at);
            }
            return;
        }
        if !self.d.blink {
            return;
        }
        match shape {
            CursorShape::Beam => self.fill(0.0, 0.0, line, height, ink, at),
            CursorShape::Underline => self.fill(0.0, height - line, width, line, ink, at),
            // A block is the cell itself, its colours turned about.
            _ => {}
        }
    }

    /// What an input method is composing, over the cells it would be written in, its end the cursor.
    fn composing(&mut self, row: usize, col: usize, cols: usize, marked: &str) {
        let ink = self.d.palette.ink;
        let worn = Worn {
            ink: painted(ink),
            bold: false,
            italic: false,
        };
        let run = Self::run(marked.len(), worn);
        let line = self.window.text_system().shape_line(
            SharedString::from(marked.to_owned()),
            px(TYPE_SIZE),
            &[run],
            None,
        );
        let width = f32::from(line.width());
        // Kept in sight: one longer than the rest of its row starts further back.
        let room = cols as f32 * self.d.cell.width;
        let back = (col as f32 * self.d.cell.width + width - room).max(0.0);
        let at = self.at(row, col) - point(px(back), px(0.0));
        let (height, one) = (self.d.cell.height, self.one);
        self.fill(
            0.0,
            0.0,
            width,
            height,
            colour(painted(self.d.palette.paper)),
            at,
        );
        let _ = line.paint(at, px(height), TextAlign::Left, None, self.window, self.cx);
        let ink = colour(painted(ink));
        self.fill(0.0, height - 2.0 * one, width, one, ink, at);
        self.fill(width, 0.0, one, height, ink, at);
    }

    fn scrollbar(&mut self, emulator: &Emulator) {
        let tall = f32::from(self.d.bounds.size.height);
        let (rows, history) = (emulator.size().rows, emulator.history());
        let from = self.origin + point(self.d.bounds.size.width - px(RULER), px(0.0));
        if let Some(held) = self.d.scrollbar
            && let Some((top, height)) = thumb(tall, rows, history, emulator.scrolled())
        {
            let palette = self.d.palette;
            let shade = if held {
                palette.thumb_held
            } else {
                palette.thumb
            };
            self.fill(0.0, top, RULER, height, colour(shade), from);
        }
        let (matches, chosen) = emulator.found();
        let all = (rows + history) as f32;
        for one in matches {
            let palette = self.d.palette;
            let shade = if Some(one) == chosen {
                palette.matched_chosen
            } else {
                palette.matched
            };
            let line = (one.start().line.0 + history as i32) as f32;
            let y = (tall * line / all).min(tall - 2.0);
            self.fill(0.0, y, RULER, 2.0, colour(shade), from);
        }
    }
}

/// Where the lines of a weight are, by which of a double's two each is, round a line one light stroke wide at `middle`.
fn strokes(weight: Weight, middle: f32, light: f32) -> impl Iterator<Item = (usize, f32)> {
    let at = match weight {
        Weight::None => [None, None],
        Weight::Light => [Some(middle), None],
        Weight::Heavy => [Some(middle - light), None],
        Weight::Double => [Some(middle - light), Some(middle + light)],
    };
    at.into_iter().flatten().enumerate()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_is_whole_pixels_of_the_screen() {
        // JetBrains Mono at 12.5: 7.5 wide, 12.75 over its baseline and 3.75 under it.
        let tall = Metrics::tall(12.75, 3.75);
        let one = Metrics::on_screen(7.5, tall, 1.0);
        assert_eq!((one.width, one.height), (7.0, 20.0));
        let two = Metrics::on_screen(7.5, tall, 2.0);
        assert_eq!((two.width, two.height), (7.5, 20.0));
    }

    /// JetBrains Mono at 12.5 px, whose words stood a pixel above xterm.js's on a screen of one pixel to a px.
    #[test]
    fn its_words_stand_on_the_pixel_the_webs_do() {
        let (ascent, descent) = (12.75, 3.75);
        let base = |height: f32| (height - ascent - descent) / 2.0 + ascent;
        let stands = |scale| base(20.0) + Metrics::lowered(ascent, descent, 20.0, scale);
        assert_eq!(base(20.0), 14.5);
        assert_eq!(stands(1.0), 15.0);
        assert_eq!(stands(2.0), 14.5);
    }

    #[test]
    fn a_place_holds_the_cells_that_fit_beside_the_ruler() {
        let cell = Metrics {
            width: 7.5,
            height: 19.5,
        };
        let place = |w, h| Bounds::new(Point::default(), size(px(w), px(h)));
        assert_eq!(
            cell.fits(place(608.0, 195.0)),
            Some(Size { cols: 80, rows: 10 })
        );
        assert_eq!(
            cell.fits(place(607.0, 194.0)),
            Some(Size { cols: 79, rows: 9 })
        );
        assert_eq!(cell.fits(place(0.0, 200.0)), None);
        assert_eq!(cell.fits(place(4.0, 4.0)), Some(Size { cols: 2, rows: 1 }));
    }

    #[test]
    fn the_thumb_goes_from_the_top_to_the_foot() {
        assert_eq!(thumb(100.0, 10, 0, 0), None);
        assert_eq!(thumb(100.0, 10, 10, 0), Some((50.0, 50.0)));
        assert_eq!(thumb(100.0, 10, 10, 10), Some((0.0, 50.0)));
        assert_eq!(thumb(100.0, 10, 9_990, 0), Some((80.0, 20.0)));
    }
}
