//! A terminal as the drawer draws it, what the kit's `TerminalView` holds (`TerminalSession`, the web's xterm.js): the
//! [`Emulator`]'s screen on a grid of its own, fitted to its room, with the keys, the pointer and the clipboard said to
//! the shell as an editor's terminal says them. The pane outlives the drawer: lowered or on another screen, it goes on
//! taking what its shell prints.
//!
//! Its cells are as wide and tall as xterm's WebGL renderer has them, whole pixels of the screen. Not ported: the box
//! drawing xterm draws itself rather than from the font, the marks of a find beside the scrollbar, and a middle click's
//! paste of what was last chosen on Linux.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use alacritty_terminal::vte::ansi::CursorShape;
use althar_kit::theme::ActiveTheme as _;
use althar_kit_chrome::terminal_view::{
    FindOptions, FindResults, KeyPress, TerminalAction, TerminalBackend, TerminalSession,
    action_of, mac_key_of, quoted_path,
};
use althar_tokens as tokens;
use gpui_kit::{
    AnyElement, App, AppContext as _, AsyncApp, Bounds, ClipboardItem, Context, CursorStyle,
    ElementInputHandler, Entity, EntityInputHandler, ExternalPaths, FocusHandle, Font,
    FontFeatures, FontStyle, FontWeight, Hsla, InteractiveElement as _, IntoElement, KeyDownEvent,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    Pixels, Render, Role, ScrollDelta, ScrollEvent, SharedString, Size as Area,
    StatefulInteractiveElement as _, StrikethroughStyle, Styled as _, Task, TestSupportExt as _,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div, fill, font, outline,
    point, px, size,
};

use super::emulator::{Emulator, Finding, Ink, Mark, Mods, Mouse, Run, Size, readable};
use crate::host::Platform;
use crate::views::style::colour;

const FONT: &str = "JetBrains Mono Variable";
const FONT_SIZE: f32 = 12.5;
/// A character's own height at that size, as Chromium measures the font's box, and how much of a line it is.
const CHARACTER: (f32, f32) = (7.5, 17.);
const LINE_HEIGHT: f32 = 1.2;
/// The room kept at the end for the scrollbar (`overviewRuler`).
const RULER: f32 = 8.;
/// How much an ink must stand out from what is under it (`minimumContrastRatio`).
const CONTRAST: f64 = 4.5;
/// How long the cursor shows, then doesn't.
const BLINK: Duration = Duration::from_millis(600);

/// Opens an address the shell printed.
pub type OnLink = Rc<dyn Fn(&str, &mut App)>;

/// Who hears the terminal.
#[derive(Clone)]
pub struct TerminalOn {
    /// What it sends its shell.
    pub typed: Rc<dyn Fn(&str)>,
    /// It was drawn, or drawn anew, at this size.
    pub sized: Rc<dyn Fn(Size)>,
    /// A link pressed with ⌘ or Ctrl held.
    pub link: OnLink,
}

/// Where the grid is, and how big a cell of it.
#[derive(Clone, Copy, Debug, Default)]
struct Placed {
    bounds: Bounds<Pixels>,
    cell: Area<Pixels>,
}

impl Placed {
    /// The cell at a place in the window, kept to the grid, and whether it is on its right half.
    fn at(&self, position: gpui_kit::Point<Pixels>) -> (usize, usize, bool) {
        let across = f32::from(position.x - self.bounds.origin.x).max(0.)
            / f32::from(self.cell.width).max(1.);
        let down = f32::from(position.y - self.bounds.origin.y).max(0.)
            / f32::from(self.cell.height).max(1.);
        (across as usize, down as usize, across.fract() >= 0.5)
    }
}

/// How big a cell is on this screen: whole pixels of it, as xterm draws them.
fn cell_of(window: &Window) -> Area<Pixels> {
    let scale = window.scale_factor();
    let width = (CHARACTER.0 * scale).floor();
    let height = ((CHARACTER.1 * scale).ceil() * LINE_HEIGHT).floor();
    size(px(width / scale), px(height / scale))
}

fn mods_of(modifiers: &Modifiers) -> Mods {
    Mods {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.control,
    }
}

/// The key as a browser names it, for the kit's own of a terminal's keys.
fn press_of(event: &KeyDownEvent) -> KeyPress {
    let key = &event.keystroke;
    KeyPress {
        key: match key.key.as_str() {
            "left" => "ArrowLeft".to_owned(),
            "right" => "ArrowRight".to_owned(),
            "backspace" => "Backspace".to_owned(),
            key => key.to_owned(),
        },
        meta: key.modifiers.platform,
        alt: key.modifiers.alt,
        ctrl: key.modifiers.control,
        shift: key.modifiers.shift,
    }
}

pub struct TerminalPane {
    /// Where its shell runs, as the status line names it.
    name: SharedString,
    emulator: Rc<RefCell<Emulator>>,
    session: Rc<RefCell<Option<TerminalSession>>>,
    focus: FocusHandle,
    platform: Platform,
    on: TerminalOn,
    placed: Rc<Cell<Placed>>,
    /// The mouse button down in it: the program's that runs there, or choosing text.
    pressed: Option<Pressed>,
    /// What is being composed, before it is typed.
    composing: String,
    /// The wheel's part of a line not yet scrolled.
    wheel: f32,
    /// The cursor is in the part of its blink where it shows.
    lit: bool,
    blinking: Option<Task<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    Choosing,
    Program(u8),
    Link,
}

impl TerminalPane {
    fn primary(&self, modifiers: &Modifiers) -> bool {
        if self.platform == Platform::Mac {
            modifiers.platform
        } else {
            modifiers.control
        }
    }

    /// Takes what its shell printed, and answers it.
    pub fn write(&mut self, text: &str, cx: &mut Context<TerminalPane>) {
        let answer = self.emulator.borrow_mut().write(text);
        if !answer.is_empty() {
            (self.on.typed)(&answer);
        }
        cx.notify();
    }

    /// Says something to the shell, as typed: the screen goes back to its end, and the cursor shows.
    fn say(&mut self, text: &str, cx: &mut Context<TerminalPane>) {
        {
            let mut emulator = self.emulator.borrow_mut();
            emulator.scroll_to_end();
            emulator.choose_none();
        }
        self.lit = true;
        self.blinking = None;
        (self.on.typed)(text);
        cx.notify();
    }

    fn paste_text(&mut self, text: &str, cx: &mut Context<TerminalPane>) {
        let pasted = self.emulator.borrow().pasted(text);
        self.say(&pasted, cx);
    }

    /// Does what a shortcut asks.
    fn act(&mut self, action: TerminalAction, cx: &mut Context<TerminalPane>) {
        match action {
            TerminalAction::Copy => {
                let chosen = self.emulator.borrow().chosen();
                if !chosen.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(chosen));
                }
            }
            TerminalAction::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.paste_text(&text, cx);
                }
            }
            TerminalAction::SelectAll => self.emulator.borrow_mut().choose_all(),
            TerminalAction::Clear => self.emulator.borrow_mut().clear(),
            TerminalAction::Find => {
                if let Some(session) = &*self.session.borrow() {
                    session.ask_find();
                }
            }
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<TerminalPane>) {
        let key = &event.keystroke;
        let modifiers = &key.modifiers;
        // The window's own toggle passes it by.
        if modifiers.control && key.key == "`" {
            return;
        }
        let press = press_of(event);
        let mac = self.platform == Platform::Mac;
        let selected = !self.emulator.borrow().chosen().is_empty();
        let pastes = mac && modifiers.platform && !modifiers.control && key.key == "v";
        let action = if pastes {
            Some(TerminalAction::Paste)
        } else {
            action_of(&press, self.platform.node_name(), selected)
        };
        if let Some(action) = action {
            cx.stop_propagation();
            return self.act(action, cx);
        }
        if mac && let Some(sent) = mac_key_of(&press) {
            cx.stop_propagation();
            return self.say(sent, cx);
        }
        // ⌘ with anything else is the window's (⌘W, ⌘1, ⌘,): never the shell's. Nor is the Windows key.
        if modifiers.platform {
            return;
        }
        if modifiers.shift && matches!(key.key.as_str(), "pageup" | "pagedown") {
            cx.stop_propagation();
            self.emulator.borrow_mut().scroll_page(key.key == "pageup");
            return cx.notify();
        }
        let sent = self
            .emulator
            .borrow()
            .key(&key.key, mods_of(modifiers), mac);
        if let Some(sent) = sent {
            cx.stop_propagation();
            self.say(&sent, cx);
        }
    }

    fn mouse(&self, mouse: Mouse, at: (usize, usize), modifiers: &Modifiers) -> bool {
        let sent = self
            .emulator
            .borrow()
            .mouse(mouse, at.0, at.1, mods_of(modifiers));
        if let Some(sent) = &sent {
            (self.on.typed)(sent);
        }
        sent.is_some()
    }

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<TerminalPane>,
    ) {
        self.focus.focus(window, cx);
        let (col, row, right) = self.placed.get().at(event.position);
        let button = match event.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return,
        };
        // Shift chooses text over a program that has the mouse.
        if self.emulator.borrow().takes_mouse() && !event.modifiers.shift {
            self.mouse(Mouse::Press(button), (col, row), &event.modifiers);
            self.pressed = Some(Pressed::Program(button));
            return;
        }
        if button != 0 {
            return;
        }
        let mut emulator = self.emulator.borrow_mut();
        if self.primary(&event.modifiers) && emulator.link_at(col, row).is_some() {
            self.pressed = Some(Pressed::Link);
            return;
        }
        if event.modifiers.shift && !emulator.chosen().is_empty() {
            emulator.choose_to(col, row, right);
        } else {
            emulator.choose(col, row, right, event.click_count);
        }
        self.pressed = Some(Pressed::Choosing);
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<TerminalPane>) {
        let placed = self.placed.get();
        let (col, row, right) = placed.at(event.position);
        match self.pressed {
            Some(Pressed::Choosing) => {
                let mut emulator = self.emulator.borrow_mut();
                // Past its edge, it scrolls on.
                if event.position.y < placed.bounds.top() {
                    emulator.scroll(1);
                } else if event.position.y > placed.bounds.bottom() {
                    emulator.scroll(-1);
                }
                emulator.choose_to(col, row, right);
                cx.notify();
            }
            Some(Pressed::Program(button)) => {
                self.mouse(Mouse::Move(Some(button)), (col, row), &event.modifiers);
            }
            Some(Pressed::Link) => {}
            None => {
                if placed.bounds.contains(&event.position) {
                    self.mouse(Mouse::Move(None), (col, row), &event.modifiers);
                }
            }
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<TerminalPane>) {
        let (col, row, _) = self.placed.get().at(event.position);
        match self.pressed.take() {
            Some(Pressed::Program(button)) => {
                self.mouse(Mouse::Release(button), (col, row), &event.modifiers);
            }
            Some(Pressed::Link) => {
                let link = self.emulator.borrow().link_at(col, row);
                if let Some(link) = link {
                    (self.on.link.clone())(&link, cx);
                }
            }
            _ => {}
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<TerminalPane>) {
        let placed = self.placed.get();
        self.wheel += match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(moved) => {
                f32::from(moved.y) / f32::from(placed.cell.height).max(1.)
            }
        };
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        cx.stop_propagation();
        if lines == 0. {
            return;
        }
        let (col, row, _) = placed.at(event.position);
        let wheel = if lines > 0. {
            Mouse::WheelUp
        } else {
            Mouse::WheelDown
        };
        let heard =
            (0..lines.abs() as usize).all(|_| self.mouse(wheel, (col, row), &event.modifiers));
        if !heard {
            self.emulator.borrow_mut().scroll(lines as i32);
        }
        cx.notify();
    }

    /// A dropped file's path is typed, as its shell reads it.
    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let system = self.platform.node_name();
        let paths: Vec<String> = paths
            .paths()
            .iter()
            .map(|path| quoted_path(&path.to_string_lossy(), system))
            .collect();
        if !paths.is_empty() {
            self.paste_text(&format!("{} ", paths.join(" ")), cx);
        }
        self.focus.focus(window, cx);
    }

    /// The cursor blinks while the terminal has the keys, and shows whole as it takes them.
    fn blink(&mut self, blinks: bool, cx: &mut Context<TerminalPane>) {
        if !blinks {
            self.blinking = None;
            self.lit = true;
        } else if self.blinking.is_none() {
            self.blinking = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let turned = this.update(cx, |this, cx| {
                        this.lit = !this.lit;
                        cx.notify();
                    });
                    if turned.is_err() {
                        break;
                    }
                }
            }));
        }
    }
}

/// The colours a terminal is drawn in, from the kit's tokens.
struct Inks {
    theme: &'static tokens::Theme,
}

impl Inks {
    fn token(&self, ink: Ink) -> tokens::Rgba {
        let t = self.theme;
        let ansi = [
            t.ansi_black,
            t.ansi_red,
            t.ansi_green,
            t.ansi_yellow,
            t.ansi_blue,
            t.ansi_magenta,
            t.ansi_cyan,
            t.ansi_white,
            t.ansi_bright_black,
            t.ansi_bright_red,
            t.ansi_bright_green,
            t.ansi_bright_yellow,
            t.ansi_bright_blue,
            t.ansi_bright_magenta,
            t.ansi_bright_cyan,
            t.ansi_bright_white,
        ];
        match ink {
            Ink::Text => t.t_1,
            Ink::Paper => t.terminal_paper,
            Ink::Ansi(index) => ansi[usize::from(index) % ansi.len()],
            Ink::Mixed(r, g, b) => of_channels((r, g, b)),
        }
    }

    /// A run's ink, which reads against what is under it.
    fn ink(&self, run: &Run) -> Hsla {
        let (ink, paper) = (
            channels(self.token(run.ink)),
            channels(self.token(run.paper)),
        );
        let least = if run.dim { CONTRAST / 2. } else { CONTRAST };
        let ink = colour(of_channels(readable(ink, paper, least)));
        if run.dim { ink.opacity(0.5) } else { ink }
    }

    /// What is under a run, where it isn't the terminal's own paper.
    fn paper(&self, run: &Run, focused: bool) -> Option<Hsla> {
        let t = self.theme;
        match run.mark {
            Mark::At => Some(colour(t.terminal_match_chosen)),
            Mark::Found => Some(colour(t.terminal_match)),
            Mark::Chosen if focused => Some(colour(t.terminal_selection)),
            Mark::Chosen => Some(colour(t.terminal_selection_away)),
            Mark::None if run.paper == Ink::Paper => None,
            Mark::None => Some(colour(self.token(run.paper))),
        }
    }
}

fn channels(colour: tokens::Rgba) -> (u8, u8, u8) {
    let channel = |share: f32| (share * 255.).round() as u8;
    (channel(colour.r), channel(colour.g), channel(colour.b))
}

fn of_channels((r, g, b): (u8, u8, u8)) -> tokens::Rgba {
    tokens::Rgba::new(
        f32::from(r) / 255.,
        f32::from(g) / 255.,
        f32::from(b) / 255.,
        1.,
    )
}

fn font_of(run: &Run) -> Font {
    let mut font = font(FONT);
    // A character a cell: none joined to the next, as xterm draws them.
    font.features = FontFeatures::disable_ligatures();
    if run.bold {
        font.weight = FontWeight::BOLD;
    }
    if run.italic {
        font.style = FontStyle::Italic;
    }
    font
}

/// The screen, painted: what is under each run, its text a cell a character, then the cursor.
struct Paints {
    rows: Vec<Vec<Run>>,
    cursor: Option<super::emulator::Cursor>,
    scrolled: (usize, usize),
    inks: Inks,
    focused: bool,
    lit: bool,
}

impl Paints {
    fn paint(self, placed: Placed, window: &mut Window, cx: &mut App) {
        let Placed { bounds, cell } = placed;
        let at = |col: usize, row: usize| {
            point(
                bounds.origin.x + cell.width * col as f32,
                bounds.origin.y + cell.height * row as f32,
            )
        };
        for (row, runs) in self.rows.iter().enumerate() {
            for run in runs {
                let origin = at(run.col, row);
                if let Some(paper) = self.inks.paper(run, self.focused) {
                    let room = size(cell.width * run.cells as f32, cell.height);
                    window.paint_quad(fill(Bounds::new(origin, room), paper));
                }
                let ink = self.inks.ink(run);
                let text: SharedString = run.text.clone().into();
                let shaped = window.text_system().shape_line(
                    text.clone(),
                    px(FONT_SIZE),
                    &[TextRun {
                        len: text.len(),
                        font: font_of(run),
                        color: ink,
                        background_color: None,
                        underline: run.underline.then_some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(ink),
                            wavy: false,
                            offset: None,
                        }),
                        strikethrough: run.strikethrough.then_some(StrikethroughStyle {
                            thickness: px(1.),
                            color: Some(ink),
                        }),
                    }],
                    (!run.wide).then_some(cell.width),
                );
                let painted = shaped.paint(origin, cell.height, TextAlign::Left, None, window, cx);
                if let Err(error) = painted {
                    eprintln!("a terminal's line wasn't drawn: {error}");
                }
            }
        }
        if let Some(cursor) = self.cursor {
            let place = Bounds::new(at(cursor.col, cursor.row), cell);
            let ink = colour(self.inks.theme.t_1);
            if !self.focused {
                window.paint_quad(outline(place, ink, Default::default()));
            } else if self.lit || !cursor.blinks {
                let shown = match cursor.shape {
                    CursorShape::Beam => Bounds::new(place.origin, size(px(1.), cell.height)),
                    CursorShape::Underline => Bounds::new(
                        point(place.origin.x, place.bottom() - px(1.)),
                        size(cell.width, px(1.)),
                    ),
                    _ => place,
                };
                // A block lets the character under it through.
                let over = matches!(cursor.shape, CursorShape::Block | CursorShape::HollowBlock);
                window.paint_quad(fill(shown, if over { ink.opacity(0.5) } else { ink }));
            }
        }
        // Scrolled up, where in all of it this is.
        let (up, history) = self.scrolled;
        if up > 0 {
            let height = f32::from(bounds.size.height);
            let rows = f32::from(bounds.size.height) / f32::from(cell.height).max(1.);
            let all = history as f32 + rows;
            let thumb = (height * rows / all).max(20.);
            let top = (height - thumb) * (1. - up as f32 / history.max(1) as f32);
            let place = Bounds::new(
                point(bounds.right() - px(RULER), bounds.top() + px(top)),
                size(px(RULER - 2.), px(thumb)),
            );
            window.paint_quad(
                fill(place, colour(self.inks.theme.line_3)).corner_radii(px((RULER - 2.) / 2.)),
            );
        }
    }
}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TerminalPane>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let (shown, text) = {
            let emulator = self.emulator.borrow();
            let blinks = emulator.cursor().is_some_and(|cursor| cursor.blinks);
            (blinks, emulator.text())
        };
        self.blink(focused && shown, cx);
        let (emulator, placed, sized) = (
            self.emulator.clone(),
            self.placed.clone(),
            self.on.sized.clone(),
        );
        let (theme, lit) = (cx.theme().tokens, self.lit);
        let (pane, focus) = (cx.entity(), self.focus.clone());
        let grid = canvas(
            move |bounds, window, _| {
                let now = Placed {
                    bounds,
                    cell: cell_of(window),
                };
                placed.set(now);
                let across = (f32::from(bounds.size.width) - RULER) / f32::from(now.cell.width);
                let down = f32::from(bounds.size.height) / f32::from(now.cell.height);
                let fits = Size {
                    cols: (across.max(2.)) as usize,
                    rows: (down.max(1.)) as usize,
                };
                // Fitted before it is drawn, so no frame shows it at another size.
                if bounds.size.width > px(RULER) && emulator.borrow().size() != fits {
                    emulator.borrow_mut().resize(fits);
                }
                sized(fits);
                let emulator = emulator.borrow();
                let paints = Paints {
                    rows: emulator.rows(),
                    cursor: emulator.cursor(),
                    scrolled: emulator.scrolled(),
                    inks: Inks { theme },
                    focused,
                    lit,
                };
                (now, paints)
            },
            move |bounds, (placed, paints), window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, pane.clone()), cx);
                // Heard over the whole window, so choosing goes on past the terminal's edge.
                let moves = pane.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        moves.update(cx, |this, cx| this.mouse_moved(event, cx));
                    }
                });
                let ups = pane.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.bubble() {
                        ups.update(cx, |this, cx| this.mouse_up(event, cx));
                    }
                });
                paints.paint(placed, window, cx);
            },
        );
        div()
            .id("terminal")
            .role(Role::Terminal)
            .aria_label(self.name.clone())
            .aria_value(text)
            // Named as a field is, so the window's and the screen's own keys leave what is typed in it alone.
            .key_context("Terminal Input")
            .track_focus(&self.focus.clone().tab_index(0).tab_stop(true))
            .size_full()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key_down))
            .on_any_mouse_down(cx.listener(Self::mouse_down))
            // A press elsewhere takes the keys from it, whatever it is on, as a browser's does.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.focus.is_focused(window) {
                    window.blur(cx);
                }
            }))
            .on_scroll(cx.listener(Self::wheel))
            .on_drop(cx.listener(Self::dropped))
            .child(grid.size_full())
            .test_support()
    }
}

impl EntityInputHandler for TerminalPane {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.composing.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing.clear();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.paste_text(&text, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing.clear();
        if !text.is_empty() {
            self.say(text, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing = text.to_owned();
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let placed = self.placed.get();
        let cursor = self.emulator.borrow().cursor()?;
        let origin = point(
            placed.bounds.origin.x + placed.cell.width * cursor.col as f32,
            placed.bounds.origin.y + placed.cell.height * cursor.row as f32,
        );
        Some(Bounds::new(origin, placed.cell))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui_kit::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// What the kit's view asks of the terminal.
struct Backend {
    pane: Entity<TerminalPane>,
    emulator: Rc<RefCell<Emulator>>,
    focus: FocusHandle,
    session: Rc<RefCell<Option<TerminalSession>>>,
    cx: AsyncApp,
}

impl Backend {
    /// What a find did shows: how many there are and which is chosen, and the terminal again.
    fn found(&self) {
        let (at, count) = self.emulator.borrow().found();
        if let Some(session) = &*self.session.borrow() {
            session.set_results(FindResults {
                index: at.map_or(-1, |at| at as i32),
                count,
            });
        }
        let pane = self.pane.downgrade();
        self.cx
            .spawn(async move |cx| {
                let _ = pane.update(cx, |_, cx| cx.notify());
            })
            .detach();
    }
}

fn finding(options: FindOptions) -> Finding {
    Finding {
        case_sensitive: options.case_sensitive,
        whole_word: options.whole_word,
        regex: options.regex,
    }
}

impl TerminalBackend for Backend {
    fn selection(&self) -> String {
        self.emulator.borrow().chosen()
    }

    fn find(&self, words: &str, options: FindOptions) -> bool {
        let any = self.emulator.borrow_mut().find(words, finding(options));
        self.found();
        any
    }

    fn find_again(&self, options: FindOptions, backward: bool) -> bool {
        let any = self
            .emulator
            .borrow_mut()
            .find_again(finding(options), backward);
        self.found();
        any
    }

    fn end_find(&self) {
        self.emulator.borrow_mut().end_find();
        self.found();
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    fn host(&self, _: &mut Window, _: &mut App) -> AnyElement {
        self.pane.clone().into_any_element()
    }
}

/// A terminal as the window keeps it, until it is closed.
pub struct KeptTerminal {
    pub pane: Entity<TerminalPane>,
    pub focus: FocusHandle,
    pub session: TerminalSession,
    /// The pane's own hold of the session, which holds the pane.
    held: Rc<RefCell<Option<TerminalSession>>>,
}

impl KeptTerminal {
    /// Its screen, with the keys' `focus`: the terminal's own, the same however often its shell is attached afresh.
    pub fn new(
        name: SharedString,
        on: TerminalOn,
        platform: Platform,
        focus: FocusHandle,
        cx: &mut App,
    ) -> KeptTerminal {
        // As wide as a shell is until it is drawn.
        let emulator = Rc::new(RefCell::new(Emulator::new(Size { cols: 80, rows: 24 })));
        let held: Rc<RefCell<Option<TerminalSession>>> = Rc::default();
        let pane = cx.new(|_| TerminalPane {
            name,
            emulator: emulator.clone(),
            session: held.clone(),
            focus: focus.clone(),
            platform,
            on,
            placed: Rc::default(),
            pressed: None,
            composing: String::new(),
            wheel: 0.,
            lit: true,
            blinking: None,
        });
        let session = TerminalSession::new(Rc::new(Backend {
            pane: pane.clone(),
            emulator,
            focus: focus.clone(),
            session: held.clone(),
            cx: cx.to_async(),
        }));
        *held.borrow_mut() = Some(session.clone());
        KeptTerminal {
            pane,
            focus,
            session,
            held,
        }
    }
}

impl Drop for KeptTerminal {
    fn drop(&mut self) {
        self.held.borrow_mut().take();
    }
}
