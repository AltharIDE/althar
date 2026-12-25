//! The terminal in the window: sized to its place, drawn, and given the keys, the mouse, the clipboard and what is
//! dropped on it, as the kit's terminal is on the web (`TerminalView/session.ts`).

use std::cell::{Cell as Held, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alacritty_terminal::index::{Point as Cell, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::TermMode;
use althar_kit::ActiveTheme as _;
use althar_kit::observe::Observe as _;
use althar_kit_chrome::terminal_view::{
    FindHand, FindOptions, TerminalAction, TerminalBackend, TerminalSession, action_of, mac_key_of,
    quoted_path,
};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, CursorStyle,
    ElementInputHandler, Entity, EntityInputHandler, ExternalPaths, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, NoAction, ParentElement as _, Pixels, Point,
    Render, Role, ScrollDelta, ScrollEvent, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, UTF16Selection, Window, canvas, div, point, px, size,
};

use crate::colours::Palette;
use crate::draw::{self, Drawing, Metrics, RULER, thumb};
use crate::emulator::{Emulator, Link, Size};
use crate::keys::{MouseDid, key_press, mouse_said, pasted, sent_by};

/// The keys this answers itself, whatever holds it binds them to.
const CONTEXT: &str = "AltharTerminal";
/// How long the cursor shows, and then doesn't (xterm.js's `BLINK_INTERVAL`).
const BLINK: Duration = Duration::from_millis(600);
/// How long the scrollbar stays once it was last scrolled.
const SCROLLBAR: Duration = Duration::from_millis(800);
/// How often a selection pulled past the edge scrolls on.
const PULL: Duration = Duration::from_millis(50);
/// How long after more was printed a find looks again.
const FOUND_AGAIN: Duration = Duration::from_millis(200);

type OnData = Rc<dyn Fn(&str, &mut App)>;
type OnResize = Rc<dyn Fn(usize, usize, &mut App)>;
type OnLink = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What a terminal is given (`TerminalSessionOptions`).
#[derive(Clone)]
pub struct Options {
    /// What was typed or pasted, or the terminal answered, for the shell.
    pub on_data: OnData,
    /// Its size in characters, as it is first drawn and each time it changes.
    pub on_resize: OnResize,
    /// A link pressed with the primary key held.
    pub on_link: Option<OnLink>,
}

/// The system's keys, as the kit names systems.
const SYSTEM: &str = if cfg!(target_os = "macos") {
    "darwin"
} else if cfg!(windows) {
    "win32"
} else {
    "linux"
};
const MAC: bool = cfg!(target_os = "macos");

struct Shared {
    emulator: RefCell<Emulator>,
    options: Options,
    finds: FindHand,
    /// The size its owner was last told.
    told: Held<Option<Size>>,
}

impl Shared {
    fn say_found(&self) {
        self.finds.set_results(self.emulator.borrow().results());
    }
}

/// One of the person's terminals, kept while it is open: it moves between places without being made again. Clones are
/// the same.
#[derive(Clone)]
pub struct Terminal {
    shared: Rc<Shared>,
    pane: Entity<Pane>,
}

impl Terminal {
    pub fn new(options: Options, cx: &mut App) -> Terminal {
        bind_keys(cx);
        let shared = Rc::new(Shared {
            // Until it is drawn it holds a usual size, as xterm.js does.
            emulator: RefCell::new(Emulator::new(Size { cols: 80, rows: 24 })),
            options,
            finds: FindHand::default(),
            told: Held::new(None),
        });
        let pane = cx.new(|cx| Pane::new(shared.clone(), cx));
        Terminal { shared, pane }
    }

    /// The session the kit's `TerminalView` draws.
    pub fn session(&self) -> TerminalSession {
        TerminalSession::found_by(Rc::new(self.clone()), self.shared.finds.clone())
    }

    /// What the shell printed.
    pub fn write(&self, printed: &str, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.write(printed, cx));
    }

    pub fn downgrade(&self) -> WeakTerminal {
        WeakTerminal {
            pane: self.pane.downgrade(),
        }
    }

    /// Does what a shortcut or the terminal's menu asks.
    pub fn act(&self, action: TerminalAction, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.act(action, cx));
    }

    /// Whether the keys are its shell's now.
    pub fn focused(&self, window: &Window, cx: &App) -> bool {
        self.pane.read(cx).focus.is_focused(window)
    }

    /// Its size in characters, as it was last fitted.
    pub fn size(&self) -> (usize, usize) {
        let size = self.shared.emulator.borrow().size();
        (size.cols, size.rows)
    }

    /// The rows it shows, without the empty cells at their ends.
    pub fn rows(&self) -> Vec<String> {
        let emulator = self.shared.emulator.borrow();
        (0..emulator.size().rows)
            .map(|row| {
                let line: String = emulator.row(row).iter().map(|cell| cell.c).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }
}

/// A terminal for what must not keep it: what its shell prints through.
#[derive(Clone)]
pub struct WeakTerminal {
    pane: gpui_kit::WeakEntity<Pane>,
}

impl WeakTerminal {
    /// What the shell printed, where the terminal is still there.
    pub fn write(&self, printed: &str, cx: &mut App) {
        let _ = self.pane.update(cx, |pane, cx| pane.write(printed, cx));
    }
}

impl TerminalBackend for Terminal {
    fn selection(&self) -> String {
        self.shared.emulator.borrow().selection()
    }
    fn find(&self, words: &str, options: FindOptions) -> bool {
        let found = self.shared.emulator.borrow_mut().find(words, options);
        self.shared.say_found();
        found
    }
    fn find_again(&self, options: FindOptions, backward: bool) -> bool {
        let found = (self.shared.emulator.borrow_mut()).find_again(options, backward);
        self.shared.say_found();
        found
    }
    fn end_find(&self) {
        self.shared.emulator.borrow_mut().end_find();
        self.shared.say_found();
    }
    fn focus(&self, window: &mut Window, cx: &mut App) {
        let focus = self.pane.read(cx).focus.clone();
        window.focus(&focus, cx);
    }
    fn host(&self, _: &mut Window, _: &mut App) -> AnyElement {
        self.pane.clone().into_any_element()
    }
}

/// The window's root moves the focus by Tab and copies by the system's key: in a terminal they are the shell's, or
/// copy what is selected in it. Said as the app starts: keys bound have every window drawn whole, which the first terminal
/// opened would wait for.
pub fn bind_keys(cx: &mut App) {
    struct Bound;
    impl gpui_kit::Global for Bound {}
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys(
        ["tab", "shift-tab", "ctrl-c", "cmd-c"]
            .map(|key| KeyBinding::new(key, NoAction, Some(CONTEXT))),
    );
}

/// What the pressed mouse is doing.
enum Pressed {
    /// Selecting, and where the pointer is, for scrolling on past the edge.
    Selecting(Point<Pixels>),
    /// Told to the program, by its button.
    Told(MouseButton),
    /// On a link, opened if it is let go on it.
    Link(Link),
    /// Holding the scrollbar's thumb, this far below its top.
    Thumb(f32),
}

/// The terminal's own view.
pub struct Pane {
    shared: Rc<Shared>,
    focus: FocusHandle,
    /// Where it was last laid out, and its cells' size there.
    place: Bounds<Pixels>,
    cell: Metrics,
    marked: Option<String>,
    pressed: Option<Pressed>,
    /// The link under the pointer.
    link: Option<Link>,
    /// The cell the program was last told the pointer is over.
    over: Option<(usize, usize)>,
    /// What was scrolled short of a line.
    rest: f32,
    scrolled_at: Option<Instant>,
    over_scrollbar: bool,
    blink: bool,
    blinking: Option<Task<()>>,
    pulling: Option<Task<()>>,
    letting_go: Option<Task<()>>,
    finding: Option<Task<()>>,
    fading: Option<Task<()>>,
    focused: bool,
    watching: Vec<Subscription>,
}

impl Focusable for Pane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Pane {
    fn new(shared: Rc<Shared>, cx: &mut Context<Self>) -> Pane {
        Pane {
            shared,
            focus: cx.focus_handle().tab_stop(true),
            place: Bounds::default(),
            cell: Metrics {
                width: 7.5,
                height: 19.5,
            },
            marked: None,
            pressed: None,
            link: None,
            over: None,
            rest: 0.0,
            scrolled_at: None,
            over_scrollbar: false,
            blink: true,
            blinking: None,
            pulling: None,
            letting_go: None,
            finding: None,
            fading: None,
            focused: false,
            watching: Vec::new(),
        }
    }

    fn mode(&self) -> TermMode {
        self.shared.emulator.borrow().mode()
    }

    fn palette(cx: &App) -> Palette {
        Palette::of(cx.theme().appearance.tokens())
    }

    fn write(&mut self, printed: &str, cx: &mut Context<Self>) {
        let palette = Self::palette(cx);
        let (answer, until) = {
            let mut emulator = self.shared.emulator.borrow_mut();
            (emulator.feed(printed, &palette), emulator.held_until())
        };
        self.say(&answer, cx);
        self.letting_go = until.map(|until| {
            let wait = until.saturating_duration_since(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    let palette = Self::palette(cx);
                    let answer = this.shared.emulator.borrow_mut().let_go(&palette);
                    this.say(&answer, cx);
                    cx.notify();
                });
            })
        });
        let finding = !self.shared.emulator.borrow().found().0.is_empty();
        if finding && self.finding.is_none() {
            self.finding = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FOUND_AGAIN).await;
                let _ = this.update(cx, |this, cx| {
                    this.finding = None;
                    if this.shared.emulator.borrow_mut().refresh_find() {
                        this.shared.say_found();
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    /// Sends the shell what the terminal itself answers.
    fn say(&self, data: &str, cx: &mut Context<Self>) {
        if !data.is_empty() {
            let on_data = self.shared.options.on_data.clone();
            on_data(data, cx);
        }
    }

    /// Sends the shell what the person typed: what was selected is let go, and the end of it is in sight again.
    fn typed(&mut self, data: &str, cx: &mut Context<Self>) {
        {
            let mut emulator = self.shared.emulator.borrow_mut();
            emulator.select_none();
            emulator.scroll_to_end();
        }
        self.say(data, cx);
        self.steady(cx);
        cx.notify();
    }

    fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        if !text.is_empty() {
            let text = pasted(text, self.mode());
            self.typed(&text, cx);
        }
    }

    fn act(&mut self, action: TerminalAction, cx: &mut Context<Self>) {
        match action {
            TerminalAction::Copy => {
                let chosen = self.shared.emulator.borrow().selection();
                if !chosen.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(chosen));
                }
            }
            TerminalAction::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.paste(&text, cx);
                }
            }
            TerminalAction::SelectAll => {
                self.shared.emulator.borrow_mut().select_all();
                self.keep_primary(cx);
            }
            TerminalAction::Clear => self.shared.emulator.borrow_mut().clear(),
            TerminalAction::Find => self.shared.finds.ask_find(),
        }
        cx.notify();
    }

    // ---- The cursor's blink ----

    /// The cursor shows from now, and blinks on from there while it has the keys.
    fn steady(&mut self, cx: &mut Context<Self>) {
        self.blink = true;
        self.blinking = self.focused.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let gone = this.update(cx, |this, cx| {
                        let cursor = this.shared.emulator.borrow().cursor();
                        let blinks = cursor.is_some_and(|(_, _, style)| style.blinking);
                        let shown = !blinks || !this.blink;
                        if shown != this.blink {
                            this.blink = shown;
                            cx.notify();
                        }
                    });
                    if gone.is_err() {
                        return;
                    }
                }
            })
        });
    }

    fn focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.steady(cx);
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            self.say(if focused { "\x1b[I" } else { "\x1b[O" }, cx);
        }
        cx.notify();
    }

    // ---- Its place ----

    fn laid_out(&mut self, place: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.place = place;
        self.cell = Metrics::measure(window);
        let Some(size) = self.cell.fits(place) else {
            return;
        };
        if self.shared.told.replace(Some(size)) == Some(size) {
            return;
        }
        self.shared.emulator.borrow_mut().resize(size);
        // Its owner hears of it once this frame is drawn, as it may draw again for it.
        let on_resize = self.shared.options.on_resize.clone();
        cx.defer(move |cx| on_resize(size.cols, size.rows, cx));
    }

    /// The row and column under a point, kept on the screen, and which half of the cell it is in.
    fn cell_at(&self, at: Point<Pixels>) -> (usize, usize, Side) {
        let Size { cols, rows } = self.shared.emulator.borrow().size();
        let x = f32::from(at.x - self.place.origin.x) / self.cell.width;
        let y = f32::from(at.y - self.place.origin.y) / self.cell.height;
        let row = (y.max(0.0) as usize).min(rows - 1);
        if x >= cols as f32 {
            return (row, cols - 1, Side::Right);
        }
        let x = x.max(0.0);
        let side = if x.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        (row, x as usize, side)
    }

    fn point_at(&self, at: Point<Pixels>) -> (Cell, Side) {
        let (row, col, side) = self.cell_at(at);
        (self.shared.emulator.borrow().point(row, col), side)
    }

    fn on_scrollbar(&self, at: Point<Pixels>) -> bool {
        at.x >= self.place.right() - px(RULER) && self.place.contains(&at)
    }

    fn thumb(&self) -> Option<(f32, f32)> {
        let emulator = self.shared.emulator.borrow();
        thumb(
            f32::from(self.place.size.height),
            emulator.size().rows,
            emulator.history(),
            emulator.scrolled(),
        )
    }

    // ---- The mouse ----

    /// Tells a program that asked for the mouse what it did; whether it did ask.
    fn tell(
        &self,
        did: MouseDid,
        button: Option<MouseButton>,
        at: Point<Pixels>,
        held: &Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        let (row, col, _) = self.cell_at(at);
        let button = button.and_then(|button| match button {
            MouseButton::Left => Some(0),
            MouseButton::Middle => Some(1),
            MouseButton::Right => Some(2),
            _ => None,
        });
        let said = mouse_said(did, button, col, row, held, self.mode());
        if let Some(said) = &said {
            self.say(said, cx);
        }
        said.is_some()
    }

    /// Whether the mouse is the program's now: it asked for it, and the person doesn't hold the key that keeps it theirs.
    fn is_programs(&self, held: &Modifiers) -> bool {
        self.mode().intersects(TermMode::MOUSE_MODE) && !(if MAC { held.alt } else { held.shift })
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = event.position;
        let held = &event.modifiers;
        if event.button == MouseButton::Left && self.on_scrollbar(at) {
            if let Some((top, height)) = self.thumb() {
                let y = f32::from(at.y - self.place.origin.y);
                let within = if (top..top + height).contains(&y) {
                    y - top
                } else {
                    height / 2.0
                };
                self.pressed = Some(Pressed::Thumb(within));
                self.drag_thumb(at, cx);
            }
            return;
        }
        if event.button == MouseButton::Left && held.secondary(cx) {
            self.point_over(at);
            if let Some(link) = self.link.clone() {
                self.pressed = Some(Pressed::Link(link));
                return;
            }
        }
        if self.is_programs(held) {
            self.tell(MouseDid::Down, Some(event.button), at, held, cx);
            self.pressed = Some(Pressed::Told(event.button));
            return;
        }
        let (point, side) = self.point_at(at);
        match event.button {
            MouseButton::Left => {
                let mut emulator = self.shared.emulator.borrow_mut();
                if held.shift && emulator.selected().is_some() {
                    emulator.select_to(point, side);
                } else {
                    let kind = match event.click_count {
                        2 => SelectionType::Semantic,
                        3.. => SelectionType::Lines,
                        // A column of it, as an editor selects one.
                        _ if held.alt && !MAC => SelectionType::Block,
                        _ => SelectionType::Simple,
                    };
                    emulator.select(kind, point, side);
                }
                self.pressed = Some(Pressed::Selecting(at));
            }
            // A Mac's right press takes the word under it.
            MouseButton::Right if MAC => {
                self.shared.emulator.borrow_mut().select_word(point);
            }
            MouseButton::Middle => self.paste_primary(cx),
            _ => {}
        }
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = event.position;
        match &mut self.pressed {
            Some(Pressed::Selecting(last)) => {
                *last = at;
                self.pull(cx);
                return;
            }
            Some(Pressed::Thumb(_)) => return self.drag_thumb(at, cx),
            Some(Pressed::Told(button)) => {
                let button = *button;
                return self.told_moved(Some(button), at, &event.modifiers, cx);
            }
            Some(Pressed::Link(_)) | None => {}
        }
        let over = self.on_scrollbar(at);
        if over != self.over_scrollbar {
            self.over_scrollbar = over;
            cx.notify();
        }
        if !self.place.contains(&at) {
            if self.link.take().is_some() {
                cx.notify();
            }
            return;
        }
        let before = self.link.clone();
        self.point_over(at);
        if before != self.link {
            cx.notify();
        }
        if self.is_programs(&event.modifiers) {
            self.told_moved(None, at, &event.modifiers, cx);
        }
    }

    /// Says the pointer moved, once for each cell it is over.
    fn told_moved(
        &mut self,
        button: Option<MouseButton>,
        at: Point<Pixels>,
        held: &Modifiers,
        cx: &mut Context<Self>,
    ) {
        let (row, col, _) = self.cell_at(at);
        if self.over.replace((row, col)) != Some((row, col)) {
            self.tell(MouseDid::Moved, button, at, held, cx);
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.pulling = None;
        match self.pressed.take() {
            Some(Pressed::Told(button)) if button == event.button => {
                self.tell(
                    MouseDid::Up,
                    Some(button),
                    event.position,
                    &event.modifiers,
                    cx,
                );
            }
            Some(Pressed::Selecting(_)) if event.button == MouseButton::Left => {
                self.keep_primary(cx);
            }
            Some(Pressed::Link(link)) if event.button == MouseButton::Left => {
                self.point_over(event.position);
                if self.link.as_ref() == Some(&link)
                    && let Some(on_link) = self.shared.options.on_link.clone()
                {
                    on_link(&link.url, window, cx);
                }
            }
            Some(Pressed::Thumb(_)) if event.button == MouseButton::Left => {}
            // Another button than the one held.
            pressed => self.pressed = pressed,
        }
        cx.notify();
    }

    fn point_over(&mut self, at: Point<Pixels>) {
        let (point, _) = self.point_at(at);
        self.link = self.shared.emulator.borrow().link_at(point);
    }

    /// Takes the selection to the pointer, scrolling on while it is past the top or the foot.
    fn pull(&mut self, cx: &mut Context<Self>) {
        let Some(Pressed::Selecting(at)) = self.pressed else {
            return;
        };
        let past = if at.y < self.place.top() {
            (self.place.top() - at.y, 1)
        } else if at.y > self.place.bottom() {
            (at.y - self.place.bottom(), -1)
        } else {
            (px(0.0), 0)
        };
        if past.1 != 0 {
            // Further past the edge is faster, up to fifteen lines at a time.
            let lines = 1 + (f32::from(past.0) / 50.0 * 14.0).min(14.0) as i32;
            self.shared.emulator.borrow_mut().scroll(past.1 * lines);
        }
        let (point, side) = self.point_at(at);
        self.shared.emulator.borrow_mut().select_to(point, side);
        self.pulling = (past.1 != 0).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PULL).await;
                let _ = this.update(cx, |this, cx| this.pull(cx));
            })
        });
        cx.notify();
    }

    fn drag_thumb(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(Pressed::Thumb(within)), Some((_, height))) = (&self.pressed, self.thumb())
        else {
            return;
        };
        let room = f32::from(self.place.size.height) - height;
        let top = f32::from(at.y - self.place.origin.y) - within;
        let above = if room > 0.0 {
            (top / room).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mut emulator = self.shared.emulator.borrow_mut();
        let history = emulator.history();
        emulator.scroll_to(((1.0 - above) * history as f32).round() as usize);
        drop(emulator);
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / self.cell.height,
            // A notch is three lines, as xterm.js reads a browser's wheel.
            ScrollDelta::Lines(delta) => delta.y,
        } + self.rest;
        let whole = lines.trunc();
        self.rest = lines - whole;
        let count = whole as i32;
        if count == 0 {
            return;
        }
        let up = count > 0;
        let held = &event.modifiers;
        if self.is_programs(held) {
            let did = if up {
                MouseDid::WheelUp
            } else {
                MouseDid::WheelDown
            };
            for _ in 0..count.unsigned_abs().min(20) {
                self.tell(did, None, event.position, held, cx);
            }
            return;
        }
        let mode = self.mode();
        if mode.contains(TermMode::ALT_SCREEN) {
            // A full-screen program that doesn't read the mouse is scrolled by its arrows.
            if mode.contains(TermMode::ALTERNATE_SCROLL) {
                let start = if mode.contains(TermMode::APP_CURSOR) {
                    "\x1bO"
                } else {
                    "\x1b["
                };
                let one = format!("{start}{}", if up { 'A' } else { 'B' });
                self.say(&one.repeat(count.unsigned_abs().min(100) as usize), cx);
            }
            return;
        }
        self.scroll(count, cx);
    }

    fn scroll(&mut self, lines: i32, cx: &mut Context<Self>) {
        self.shared.emulator.borrow_mut().scroll(lines);
        self.scrolled_at = Some(Instant::now());
        self.fading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SCROLLBAR).await;
            let _ = this.update(cx, |this, cx| {
                this.scrolled_at = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// What is selected is Linux's primary selection, which a middle press pastes, as every terminal there has it.
    fn keep_primary(&self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        {
            let chosen = self.shared.emulator.borrow().selection();
            if !chosen.is_empty() {
                cx.write_to_primary(ClipboardItem::new_string(chosen));
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    fn paste_primary(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "linux")]
        if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
            self.paste(&text, cx);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cx;
    }

    fn dropped(&mut self, files: &ExternalPaths, cx: &mut Context<Self>) {
        let paths: Vec<String> = (files.paths().iter())
            .map(|path| quoted_path(&path.to_string_lossy(), SYSTEM))
            .collect();
        if !paths.is_empty() {
            self.paste(&format!("{} ", paths.join(" ")), cx);
        }
    }

    // ---- The keys ----

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        // The window's own toggle passes it by, and what an input method is composing is its own.
        if key.modifiers.control && key.key == "`" || self.marked.is_some() {
            return;
        }
        let press = key_press(key);
        let selected = !self.shared.emulator.borrow().selection().is_empty();
        if let Some(action) = action_of(&press, SYSTEM, selected) {
            self.act(action, cx);
            return cx.stop_propagation();
        }
        // The system's other keys for copy and paste, which the web page has from its browser.
        if !MAC && key.key == "insert" && (key.modifiers.shift || key.modifiers.control) {
            self.act(
                if key.modifiers.shift {
                    TerminalAction::Paste
                } else {
                    TerminalAction::Copy
                },
                cx,
            );
            return cx.stop_propagation();
        }
        if MAC {
            if press.meta && press.key == "v" && !press.ctrl && !press.alt && !press.shift {
                self.act(TerminalAction::Paste, cx);
                return cx.stop_propagation();
            }
            if let Some(sent) = mac_key_of(&press) {
                self.typed(sent, cx);
                return cx.stop_propagation();
            }
            // ⌘ with anything else is the window's: never the shell's.
            if press.meta {
                return;
            }
        }
        if key.modifiers.shift && matches!(key.key.as_str(), "pageup" | "pagedown") {
            (self.shared.emulator.borrow_mut()).scroll_page(key.key == "pageup");
            self.scroll(0, cx);
            return cx.stop_propagation();
        }
        // AltGr writes a character on its own.
        if event.prefer_character_input {
            return;
        }
        if let Some(sent) = sent_by(key, self.mode(), MAC) {
            self.typed(&sent, cx);
            cx.stop_propagation();
        }
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

impl EntityInputHandler for Pane {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        adjusted: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.marked.as_ref()?.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        String::from_utf16(&units[range]).ok()
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.marked.as_deref().map_or(0, utf16_len);
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.marked.as_deref().map(|marked| 0..utf16_len(marked))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(marked) = self.marked.take() {
            self.typed(&marked, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = None;
        if text.is_empty() {
            return cx.notify();
        }
        self.typed(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = (!text.is_empty()).then(|| text.to_owned());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (row, col, _) = self.shared.emulator.borrow().cursor()?;
        let at = point(
            px(col as f32 * self.cell.width),
            px(row as f32 * self.cell.height),
        );
        Some(Bounds::new(
            element.origin + at,
            size(px(self.cell.width), px(self.cell.height)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.watching.is_empty() {
            self.watching = vec![
                cx.on_focus(&self.focus, window, |this, window, cx| {
                    this.focused(window.is_window_active(), cx);
                }),
                cx.on_blur(&self.focus, window, |this, _, cx| this.focused(false, cx)),
                cx.observe_window_activation(window, |this, window, cx| {
                    let has = this.focus.is_focused(window) && window.is_window_active();
                    this.focused(has, cx);
                }),
            ];
        }
        let (laying, drawing, focus) = (cx.entity(), cx.entity(), self.focus.clone());
        let surface = canvas(
            move |bounds, window, cx| {
                laying.update(cx, |this, cx| this.laid_out(bounds, window, cx));
            },
            move |bounds, (), window, cx| {
                window.handle_input(
                    &focus,
                    ElementInputHandler::new(bounds, drawing.clone()),
                    cx,
                );
                let palette = Self::palette(cx);
                let (shared, link, marked, cell, scrollbar, focused, blink) = {
                    let this = drawing.read(cx);
                    let held = matches!(this.pressed, Some(Pressed::Thumb(_)));
                    let shows = held || this.over_scrollbar || this.scrolled_at.is_some();
                    (
                        this.shared.clone(),
                        this.link.clone(),
                        this.marked.clone(),
                        this.cell,
                        shows.then_some(held || this.over_scrollbar),
                        this.focused,
                        this.blink,
                    )
                };
                let drawn = Drawing {
                    bounds,
                    cell,
                    palette: &palette,
                    focused,
                    blink,
                    marked: marked.as_deref(),
                    link: link.as_ref().map(|link| &link.span),
                    scrollbar,
                };
                draw::paint(&shared.emulator.borrow(), &drawn, window, cx);
                // The mouse held on past the edge is still this terminal's.
                let moved = drawing.downgrade();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        let _ = moved.update(cx, |this, cx| {
                            if this.place.contains(&event.position)
                                || this.pressed.is_some()
                                || this.link.is_some()
                                || this.over_scrollbar
                            {
                                this.mouse_moved(event, cx);
                            }
                        });
                    }
                });
                let up = drawing.downgrade();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.bubble() {
                        let _ = up.update(cx, |this, cx| {
                            if this.pressed.is_some() {
                                this.mouse_up(event, window, cx);
                            }
                        });
                    }
                });
            },
        )
        .size_full();
        let cursor = if self.over_scrollbar || self.mode().intersects(TermMode::MOUSE_MODE) {
            CursorStyle::Arrow
        } else if self.link.is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        let down = |button| {
            (
                button,
                cx.listener(|this: &mut Self, event: &MouseDownEvent, window, cx| {
                    this.mouse_down(event, window, cx);
                }),
            )
        };
        let [left, middle, right] =
            [MouseButton::Left, MouseButton::Middle, MouseButton::Right].map(down);
        // What is typed into (xterm's "Terminal input"), where the cursor is, as large as a cell.
        let input = self.shared.emulator.borrow().cursor().map(|(row, col, _)| {
            div()
                .id("terminal-input")
                .role(Role::TextInput)
                .aria_label("Terminal input")
                .absolute()
                .left(px(col as f32 * self.cell.width))
                .top(px(row as f32 * self.cell.height))
                .w(px(self.cell.width))
                .h(px(self.cell.height))
                .observe()
        });
        div()
            .id("terminal")
            .role(Role::Terminal)
            .aria_label("Terminal")
            .key_context(CONTEXT)
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor(cursor)
            // A press anywhere else takes the keys from its shell, as the web's page does.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.focus.is_focused(window) {
                    window.blur(cx);
                }
            }))
            .on_mouse_down(left.0, left.1)
            .on_mouse_down(middle.0, middle.1)
            .on_mouse_down(right.0, right.1)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.wheel(event, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.key_down(event, cx);
            }))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.dropped(files, cx);
                window.focus(&this.focus, cx);
            }))
            .child(surface)
            .children(input)
            .observe()
    }
}
