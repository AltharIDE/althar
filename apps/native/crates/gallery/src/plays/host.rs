//! What the driver does to a window, as operations both of the capture's apps take alike: input dispatched as the
//! platform would dispatch a person's, the clock stepped, frames drawn. The test app (the tree) runs the play and
//! keeps each operation on a tape; the headless app (the pixels) takes the same tape, so both end where the play
//! left the story, and a press the tape aimed at a part is checked against where the pixels' window drew it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    time::Duration,
};

use std::path::PathBuf;

use super::page::with_spans;
use althar_kit::{clock, observe};
use anyhow::{Result, bail};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, ClipboardEntry, ClipboardItem, DispatchPhase,
    ElementId, ExternalPaths, FocusHandle, HeadlessAppContext, IntoElement, Keystroke,
    MouseMoveEvent, PaintedText, Pixels, PlatformInput, Point, Styled, TestAppContext, Window,
    canvas,
};

/// One thing done to a window.
#[derive(Clone, Debug)]
pub enum Op {
    /// An event, as the platform hands it to the window.
    Input(PlatformInput),
    /// A key pressed as the platform presses one with text: its bindings first, else its text typed.
    Keystroke(Keystroke),
    /// The browser's own Tab where nothing took it: focus to the next stop, or the one before.
    FocusNext,
    FocusPrev,
    /// Focus put down: what `blur()` does.
    Blur,
    /// Focus put on an element: what `focus()` does.
    Focus(Held),
    /// Focus a scripted click gives what no pointer reaches: a press's, not the keyboard's.
    ClickFocus(Held),
    /// An element scrolled to a place, across and down: what setting `scrollTop` and `scrollLeft` does.
    ScrollTo(Held, Point<Pixels>),
    /// Text put on the clipboard, for a paste.
    Clipboard(String),
    /// Files put on the clipboard, as copying them in the system's file manager puts them.
    ClipboardFiles(Vec<PathBuf>),
    /// Files given to the page's file input, as picking them in the system's dialog gives them.
    GiveFiles(Vec<PathBuf>),
    /// The page deaf to the pointer, or hearing it again (`Deaf`).
    Deaf(bool),
    /// What the presses from here say they are at across the window (`observe::say_press_x`).
    PressX(Option<f32>),
    /// The page moved up under the window by so much, or back at 0 (`frame::raise`).
    Raise(Pixels),
    /// A frame: what waits for one runs, and the window is drawn, as the capture's own frames are.
    Frame,
    /// The clock moved on, and what it let run has run.
    Tick(Duration),
    /// What is ready to run has run.
    Park,
    /// The transitions waited for have ended, as a `transitionend` fired says.
    TransitionEnd,
    /// A part the next press is aimed at, and where the tree's window drew it: the pixels' window must agree.
    Aim {
        /// Its path of element ids, by which the other app's window finds it.
        path: Vec<ElementId>,
        bounds: Bounds<Pixels>,
    },
}

/// Where an element that takes focus or scrolls is found in either app's window: among the elements the CSS engine
/// drew, by its place in their order, or a node, by its path.
#[derive(Clone, Debug)]
pub enum Held {
    Dom(usize),
    Node(Vec<ElementId>),
}

impl Held {
    fn focus(&self, published: &Published) -> Option<FocusHandle> {
        match self {
            Held::Dom(at) => (with_spans(&published.dom).get(*at)?.interactive.as_ref())?
                .focus
                .clone(),
            Held::Node(path) => (published.nodes.iter())
                .find(|node| same_part(&node.path, path))
                .and_then(|node| node.said.as_ref()?.focus.clone()),
        }
    }

    fn scroll(&self, published: &Published) -> Option<Rc<RefCell<Point<Pixels>>>> {
        match self {
            Held::Dom(at) => (with_spans(&published.dom).get(*at)?.interactive.as_ref())?
                .scroll
                .clone(),
            Held::Node(_) => None,
        }
    }
}

/// What one operation did.
#[derive(Clone, Copy, Debug, Default)]
pub struct Done {
    /// For an event, whether it went through with nothing stopping it: the browser's default for it may run.
    /// For files given, whether the page has an input that took them.
    pub propagated: bool,
    /// For a frame, how many things asked for it.
    pub asked: usize,
    /// For a frame, how many of them are animations, as a play waits for them.
    pub animations: usize,
    /// Of those, the ones that end.
    pub ending: usize,
    /// For time passing, whether what the window shows changed meanwhile.
    pub changed: bool,
}

/// What a frame published, as the play reads it: the accessibility tree, the parts the kit recorded and the lines of
/// text painted.
#[derive(Clone, Default)]
pub struct Published {
    pub tree: Option<String>,
    pub nodes: Vec<observe::Node>,
    pub lines: Vec<PaintedText>,
    /// The parts named for the motion capture (`observe::ObservePart`).
    pub parts: Vec<observe::Part>,
    /// The elements the kit's CSS engine drew, as the web's elements a selector finds (`observe::dom_element`).
    pub dom: Vec<observe::Dom>,
    /// The lines painted at each place a foreign element was drawn at among them (`observe::Says::Slot`).
    pub slots: HashMap<observe::Place, Range<usize>>,
    /// Where focus is, and whether the last input was the keyboard's.
    pub focused: Option<FocusHandle>,
    pub keyboard: bool,
    /// How many of the display's pixels a pixel is.
    pub scale: f32,
}

/// A window in one of the capture's apps, as the driver acts on it.
pub trait Host {
    fn apply(&mut self, op: &Op) -> Result<Done>;
    /// What the last frame published.
    fn published(&self) -> &Published;
    /// How long until the display draws its next frame.
    fn next_frame(&self) -> Duration {
        FRAME
    }
    /// Draws the page as it is now, where what the play did last was drawn as it shows later.
    fn draw_now(&mut self) -> Result<()> {
        Ok(())
    }
}

/// A frame of a 60 Hz display, as the capture steps its own.
pub const FRAME: Duration = Duration::from_millis(16);

thread_local! {
    /// Whether the page is deaf to the pointer: it moves, and nothing hears it.
    static DEAF: Cell<bool> = const { Cell::new(false) };
}

/// A part of the frame that makes the page deaf to the pointer while it is said to be (`Op::Deaf`): drawn first, its
/// listener hears a move before anything else and stops it there, as the web's capture-phase listener does. The
/// pointer has moved all the same: `:hover` goes, while what the page made of the pointer stays.
pub fn deafness() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |_, _, window, _| {
            window.on_mouse_event(|_: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && DEAF.get() {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Does `op` to `window`, keeping what the frame published where `keep` is given.
fn apply(op: &Op, window: &mut Window, cx: &mut App, keep: Option<&mut Published>) -> Result<Done> {
    let mut done = Done::default();
    match op {
        Op::Input(event) => done.propagated = window.dispatch_event(event.clone(), cx).propagate,
        Op::Keystroke(keystroke) => {
            done.propagated = !window.dispatch_keystroke(keystroke.clone(), cx)
        }
        Op::FocusNext => window.focus_next(cx),
        Op::FocusPrev => window.focus_prev(cx),
        Op::Blur => window.blur(cx),
        Op::TransitionEnd => althar_kit::motion::end_all(window, cx),
        Op::Clipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
        Op::ClipboardFiles(paths) => cx.write_to_clipboard(ClipboardItem {
            entries: vec![ClipboardEntry::ExternalPaths(ExternalPaths(
                paths.clone().into(),
            ))],
        }),
        Op::GiveFiles(paths) => {
            done.propagated = althar_kit::files::picker::give_files(paths.clone(), window, cx)
        }
        Op::Deaf(deaf) => DEAF.set(*deaf),
        Op::PressX(x) => observe::say_press_x(*x),
        Op::Raise(by) => crate::frame::raise(*by),
        Op::Frame => {
            observe::begin_frame(window);
            // Kept for either window: the elements that take focus and scroll are, beside the lines.
            window.keep_painted_text(true);
            done.asked = window.simulate_next_frame(cx);
            // A dialog that opened and went before a frame showed it leaves a copy nobody sees, which the page waits for.
            let unseen = window.leaves_unseen(cx.background_executor().now());
            done.animations = crate::frame::frame_asked(done.asked + usize::from(unseen));
            done.ending = done.animations.saturating_sub(observe::asked_for_ever());
            window.refresh();
            window.draw(cx).clear(cx);
            crate::frame::check_kept(window);
            if let Some(keep) = keep {
                *keep = Published {
                    tree: window.debug_a11y_tree_json(),
                    nodes: observe::nodes(window),
                    lines: observe::painted_text(window),
                    parts: observe::parts(window),
                    dom: observe::dom(window),
                    slots: observe::slots(window),
                    focused: window.focused(cx),
                    keyboard: althar_kit::control::focus_shows(window),
                    scale: window.scale_factor(),
                };
            }
            window.keep_painted_text(false);
        }
        Op::Tick(_)
        | Op::Park
        | Op::Aim { .. }
        | Op::Focus(_)
        | Op::ClickFocus(_)
        | Op::ScrollTo(..) => {}
    }
    Ok(done)
}

/// What an operation on an element a frame published is done to: its focus given, or its scroll set, for `window` to
/// draw from the next frame. An element the window didn't draw is left.
fn hold(op: &Op, published: &Published, window: &mut Window, cx: &mut App) {
    match op {
        Op::Focus(held) | Op::ClickFocus(held) => {
            if let Some(focus) = held.focus(published) {
                if matches!(op, Op::ClickFocus(_)) {
                    althar_kit::primitives::press_brings_focus(&focus, cx);
                }
                window.focus(&focus, cx);
            }
        }
        Op::ScrollTo(held, to) => {
            if let Some(scroll) = held.scroll(published) {
                *scroll.borrow_mut() = Point::default() - *to;
                window.refresh();
            }
        }
        _ => {}
    }
}

/// The capture's test app, where a screen reader is simulated: the play runs here.
pub struct Tree<'a> {
    pub cx: &'a TestAppContext,
    pub window: AnyWindowHandle,
    published: Published,
}

impl<'a> Tree<'a> {
    pub fn new(cx: &'a TestAppContext, window: AnyWindowHandle) -> Tree<'a> {
        Tree {
            cx,
            window,
            published: Published::default(),
        }
    }
}

impl Host for Tree<'_> {
    fn apply(&mut self, op: &Op) -> Result<Done> {
        match op {
            Op::Tick(by) => {
                let window = self.window;
                let drawn = || {
                    (self.cx.clone()).update_window(window, |_, window, _| observe::drawn(window))
                };
                let before = drawn()?;
                clock::pass(*by);
                self.cx.executor().advance_clock(*by);
                self.cx.run_until_parked();
                Ok(Done {
                    changed: drawn()? != before,
                    ..Done::default()
                })
            }
            Op::Park => {
                self.cx.run_until_parked();
                Ok(Done::default())
            }
            Op::Focus(_) | Op::ClickFocus(_) | Op::ScrollTo(..) => {
                let published = &self.published;
                (self.cx.clone())
                    .update_window(self.window, |_, window, cx| hold(op, published, window, cx))?;
                Ok(Done::default())
            }
            _ => {
                let published = &mut self.published;
                self.cx
                    .clone()
                    .update_window(self.window, |_, window, cx| {
                        apply(op, window, cx, Some(published))
                    })?
            }
        }
    }

    fn published(&self) -> &Published {
        &self.published
    }
}

/// The capture's headless app, which draws the pixels: it takes the tape the play left.
pub struct Headless<'a> {
    pub cx: &'a mut HeadlessAppContext,
    pub window: AnyWindowHandle,
    published: Published,
}

impl<'a> Headless<'a> {
    pub fn new(cx: &'a mut HeadlessAppContext, window: AnyWindowHandle) -> Headless<'a> {
        Headless {
            cx,
            window,
            published: Published::default(),
        }
    }
}

impl Host for Headless<'_> {
    fn apply(&mut self, op: &Op) -> Result<Done> {
        match op {
            Op::Tick(by) => {
                clock::pass(*by);
                self.cx.advance_clock(*by);
                self.cx.run_until_parked();
                Ok(Done::default())
            }
            Op::Park => {
                self.cx.run_until_parked();
                Ok(Done::default())
            }
            Op::Frame => {
                // Only the parts are read here, to hold a press to where the tree's window drew its part.
                let done = self
                    .cx
                    .update_window(self.window, |_, window, cx| apply(op, window, cx, None))??;
                (self.published.nodes, self.published.dom) =
                    self.cx.update_window(self.window, |_, window, _| {
                        (observe::nodes(window), observe::dom(window))
                    })?;
                Ok(done)
            }
            Op::Focus(_) | Op::ClickFocus(_) | Op::ScrollTo(..) => {
                let published = &self.published;
                (self.cx)
                    .update_window(self.window, |_, window, cx| hold(op, published, window, cx))?;
                Ok(Done::default())
            }
            _ => self
                .cx
                .update_window(self.window, |_, window, cx| apply(op, window, cx, None))?,
        }
    }

    fn published(&self) -> &Published {
        &self.published
    }
}

/// The tree's window, keeping each operation on the tape the pixels' window takes after.
pub struct Recording<H> {
    pub host: H,
    pub tape: Vec<Op>,
}

impl<H: Host> Recording<H> {
    pub fn new(host: H) -> Recording<H> {
        Recording {
            host,
            tape: Vec::new(),
        }
    }

    pub fn apply(&mut self, op: Op) -> Result<Done> {
        let done = self.host.apply(&op)?;
        self.tape.push(op);
        Ok(done)
    }

    pub fn published(&self) -> &Published {
        self.host.published()
    }

    pub fn next_frame(&self) -> Duration {
        self.host.next_frame()
    }

    /// Not on the tape: the pixels' window draws no frame ahead of its time.
    pub fn draw_now(&mut self) -> Result<()> {
        self.host.draw_now()
    }
}

/// Takes the tape in the pixels' window; where it went another way than the tree's (a part aimed at drawn elsewhere,
/// or not at all), says where.
pub fn replay(tape: &[Op], host: &mut impl Host) -> Result<Option<String>> {
    let mut diverged = None;
    for op in tape {
        if let Op::Aim { path, bounds } = op
            && diverged.is_none()
        {
            let drawn = host
                .published()
                .nodes
                .iter()
                .find(|drawn| same_part(&drawn.path, path))
                .map(|drawn| drawn.bounds);
            diverged = match drawn {
                None => Some(format!(
                    "a part the play pressed at {bounds:?} isn't drawn there"
                )),
                Some(drawn) if !near(drawn, *bounds) => Some(format!(
                    "a part the play pressed at {bounds:?} is drawn at {drawn:?}"
                )),
                Some(_) => None,
            };
        }
        host.apply(op)?;
    }
    Ok(diverged)
}

/// Whether two paths name the same part in the two apps' windows: the same but for their views, which each app
/// numbers as it makes them.
fn same_part(one: &[ElementId], two: &[ElementId]) -> bool {
    let named = |path: &[ElementId]| {
        path.iter()
            .filter(|id| !matches!(id, ElementId::View(_)))
            .cloned()
            .collect::<Vec<_>>()
    };
    !two.is_empty() && named(one) == named(two)
}

fn near(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let close = |x: Pixels, y: Pixels| (f32::from(x) - f32::from(y)).abs() < 0.5;
    close(a.left(), b.left())
        && close(a.top(), b.top())
        && close(a.right(), b.right())
        && close(a.bottom(), b.bottom())
}

/// Fails where the tree's window has no accessibility tree to read: the screen reader didn't connect.
pub fn tree_of(published: &Published) -> Result<&str> {
    match &published.tree {
        Some(tree) => Ok(tree),
        None => bail!("GPUI built no accessibility tree: the screen reader didn't connect"),
    }
}
