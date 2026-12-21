//! Where Althar shows while the person works in another app (apps/desktop/src/main/edge/edgeWindows.ts): its mark in
//! the tray, where the system shows one ([`tray`](crate::tray)), and the sheet a click on it opens beside it, 360 points
//! wide, kept on its screen's work area (`althar_shell::edge::sheet_bounds`). The mark shows a dot while something waits,
//! and its menu says how many; Open brings Althar's window forward, opened where none is, and Quit quits.
//!
//! Not as Electron's, said rather than approximated:
//! - **The sheet is made anew for each click and closed as it loses the focus.** Electron hides it and keeps it three
//!   minutes so it shows again at once, and makes it ready as the pointer comes over the mark; GPUI can't hide or show
//!   an OS window once open (crates/window/PORTING.md), so there is nothing to keep.
//! - **What the sheet draws stands in for the edge's screen** (renderer/features/edge, `EdgeView`: what waits listed as
//!   the home lists it, answered there, the work in progress at its foot), which the window crate hasn't ported: it says
//!   how many things wait and offers Open and Quit, as the mark's menu does. The screen comes in through one seam,
//!   [`Edge::draw_with`] (a [`SheetScreen`]), once the kit's `EdgeSheet` and the screen on it are ported.
//! - **The sheet opens at the top right of the primary screen's work area**, as Electron's does on Linux, but not beside
//!   the mark on a Mac or Windows, where Electron reads the tray's bounds: the mark's place can't be had in GPUI's
//!   points (`toggle_sheet`).
//! - **The island round a Mac's notch is drawn beside the mark, not in its place** ([`crate::island`], which says what
//!   it lacks: its sheet, and a look at it on a Mac). Electron shows one or the other, as Settings chooses; here a Mac
//!   keeps the mark in its menu bar, as one without a notch does, and the island comes with it where there is a notch.
//!
//! The mark is drawn for the panel's shade as Electron draws it (`dark_panel` below), following the desktop's switch.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_shell::edge::{Rect, SheetInput, Size, find_tray, gdbus, sheet_bounds, tray_items};
use althar_shell::windows::portal::follow_scheme;
use althar_shell::windows::scheme::{Scheme, dark_panel};
use althar_window::views::style::{self, EDGE, GAP};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
    WindowAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

use crate::island::Island;
use crate::tray::{self, Heard, Mark, Shown};

/// The sheet's width, its height before it has measured what it draws, and its gap from the screen's edge.
const SHEET: (f64, f64, f64) = (360.0, 420.0, 6.0);

/// What the edge asks of the app.
pub trait EdgeDoes: 'static {
    /// Brings Althar's window forward, opened where none is.
    fn bring_forward(&self, cx: &mut App);
    fn quit(&self, cx: &mut App);
}

/// The edge, on the window's thread.
pub struct Edge {
    mark: RefCell<Option<Box<dyn Mark>>>,
    waiting: Cell<u64>,
    sheet: RefCell<Option<AnyWindowHandle>>,
    /// The sheet asked for and not yet open: a second click meanwhile does nothing.
    opening: Cell<bool>,
    heard: async_channel::Sender<Heard>,
    does: Rc<dyn EdgeDoes>,
    /// Whether the mark is in the tray, for what reads it off the window's thread (quitting).
    in_tray: Arc<AtomicBool>,
    /// The desktop's colour scheme, as its Settings portal says it (Linux): none until it says.
    scheme: Cell<Option<Scheme>>,
    /// What the sheet is drawn with, once given.
    screen: RefCell<Option<SheetScreen>>,
    /// The island round a Mac's notch; none while the edge is being made, and one that never opens where there is no
    /// notch.
    island: RefCell<Option<Rc<Island>>>,
}

/// Whether the system shows a tray: as a build with the tests' hooks is told (`ALTHAR_FAKE_TRAY`, `1` or `0`), else
/// as the system says (`althar_shell::edge::find_tray`).
fn shows_tray() -> bool {
    if cfg!(feature = "test-hooks") {
        match std::env::var("ALTHAR_FAKE_TRAY").as_deref() {
            Ok("1") => return true,
            Ok("0") => return false,
            _ => {}
        }
    }
    find_tray(althar_shell::attention::notify::platform(), gdbus)
}

impl Edge {
    /// Starts the edge: whether there is a tray is asked off the window's thread (the bus can take two seconds), and
    /// the mark put there once it says.
    pub fn start(does: Rc<dyn EdgeDoes>, in_tray: Arc<AtomicBool>, cx: &mut App) -> Rc<Edge> {
        let (heard, hearing) = async_channel::unbounded();
        let edge = Rc::new(Edge {
            mark: RefCell::new(None),
            waiting: Cell::new(0),
            sheet: RefCell::new(None),
            opening: Cell::new(false),
            heard,
            does,
            in_tray,
            scheme: Cell::new(None),
            screen: RefCell::new(None),
            island: RefCell::new(None),
        });
        let sheet = edge.clone();
        let island = Island::start(edge.does.clone(), move || *sheet.sheet.borrow(), cx);
        *edge.island.borrow_mut() = Some(island);
        // The panel's shade follows the desktop's scheme, and the mark is drawn again as it switches.
        let (switched, switches) = async_channel::unbounded();
        follow_scheme(move |scheme| {
            let _ = switched.send_blocking(scheme);
        });
        let follows = edge.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(scheme) = switches.recv().await {
                cx.update(|cx| follows.scheme_now(scheme, cx));
            }
        })
        .detach();
        let (found, finding) = async_channel::bounded(1);
        let asked = std::thread::Builder::new()
            .name("althar-tray".into())
            .spawn(move || {
                let _ = found.send_blocking(shows_tray());
            });
        if asked.is_ok() {
            let shown = edge.clone();
            cx.spawn(async move |cx: &mut AsyncApp| {
                if finding.recv().await == Ok(true) {
                    cx.update(|cx| shown.show_mark(cx));
                }
            })
            .detach();
        }
        let hears = edge.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(heard) = hearing.recv().await {
                cx.update(|cx| hears.hear(heard, cx));
            }
        })
        .detach();
        edge
    }

    /// Draws the sheet with the edge's screen from its next opening on, in place of the stand-in. Nothing calls it
    /// until the edge's screen is ported.
    #[allow(dead_code)]
    pub fn draw_with(&self, screen: SheetScreen) {
        *self.screen.borrow_mut() = Some(screen);
    }

    /// Whether Althar's mark is in the tray: where it is, closing the last window leaves Althar there.
    pub fn in_tray(&self) -> bool {
        self.mark.borrow().is_some()
    }

    /// How many things wait on the person changed: the mark's dot and its menu say so.
    pub fn waiting(self: &Rc<Edge>, count: u64, cx: &mut App) {
        if self.waiting.replace(count) == count {
            return;
        }
        let shown = self.shown(cx);
        if let Some(mark) = self.mark.borrow_mut().as_mut() {
            mark.show(shown);
        }
        let island = self.island.borrow().clone();
        if let Some(island) = island {
            island.waiting(count, cx);
        }
        if let Some(sheet) = *self.sheet.borrow() {
            let _ = sheet.update(cx, |root, _, cx| {
                if let Ok(sheet) = root.downcast::<Sheet>() {
                    sheet.update(cx, |sheet, cx| {
                        sheet.waiting = count;
                        cx.notify();
                    });
                }
            });
        }
    }

    /// A click on the mark, as the tests' driver makes one where no tray can be pressed.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn clicked(self: &Rc<Edge>, cx: &mut App) {
        self.hear(Heard::Clicked, cx);
    }

    /// Whether the sheet is open.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn sheet_open(&self) -> bool {
        self.sheet.borrow().is_some()
    }

    /// The desktop's scheme said: the mark is drawn for the panel's shade.
    fn scheme_now(self: &Rc<Edge>, scheme: Option<Scheme>, cx: &mut App) {
        self.scheme.set(scheme);
        let shown = self.shown(cx);
        if let Some(mark) = self.mark.borrow_mut().as_mut() {
            mark.show(shown);
        }
    }

    /// Whether the panel the mark sits on is dark, as Electron's main reads it: on Linux the desktop's scheme (most
    /// panels are dark, so it is dark unless the scheme says light); Windows' taskbar follows the system's theme
    /// (`SystemUsesLightTheme`), not the apps'; a Mac's mark is a template the menu bar colours itself.
    fn dark_panel(&self, cx: &App) -> bool {
        if cfg!(target_os = "linux") {
            return dark_panel(self.scheme.get());
        }
        #[cfg(windows)]
        if let Some(light) = althar_shell::windows::portal::taskbar_light() {
            return !light;
        }
        matches!(
            cx.window_appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        )
    }

    fn shown(&self, cx: &App) -> Shown {
        let platform = althar_shell::attention::notify::platform();
        let dark = self.dark_panel(cx);
        let waiting = self.waiting.get();
        Shown {
            picture: tray::picture(platform, dark, waiting > 0).1,
            menu: tray_items(waiting),
        }
    }

    fn show_mark(self: &Rc<Edge>, cx: &mut App) {
        if self.in_tray() {
            return;
        }
        *self.mark.borrow_mut() = tray::put(self.shown(cx), self.heard.clone());
        self.in_tray.store(self.in_tray(), Ordering::SeqCst);
    }

    fn hear(self: &Rc<Edge>, heard: Heard, cx: &mut App) {
        match heard {
            Heard::Clicked => self.toggle_sheet(cx),
            Heard::Open => self.does.bring_forward(cx),
            Heard::Quit => self.does.quit(cx),
        }
    }

    /// Opens the sheet beside the mark, or closes it where it is open.
    fn toggle_sheet(self: &Rc<Edge>, cx: &mut App) {
        if self.opening.get() {
            return;
        }
        let open = self.sheet.borrow_mut().take();
        if let Some(sheet) = open {
            let _ = sheet.update(cx, |_, window, _| window.remove_window());
            return;
        }
        let Some(display) = cx.primary_display() else {
            return;
        };
        let area = display.visible_bounds();
        let place = sheet_bounds(&SheetInput {
            // Where the mark is isn't known in GPUI's points: a StatusNotifierItem never says (Electron's Linux tray
            // gives no bounds either), and tray-icon says it in physical pixels, which GPUI's displays give no scale
            // to turn into points. So the sheet goes to the top right of the primary screen's work area, as Electron's
            // does where the tray gives no bounds; beside the mark on a Mac and Windows is still to come.
            mark: None,
            work_area: Rect {
                x: f64::from(f32::from(area.origin.x)),
                y: f64::from(f32::from(area.origin.y)),
                width: f64::from(f32::from(area.size.width)),
                height: f64::from(f32::from(area.size.height)),
            },
            size: Size {
                width: SHEET.0,
                height: SHEET.1,
            },
            gap: SHEET.2,
            mac: cfg!(target_os = "macos"),
        });
        let bounds = Bounds {
            origin: point(px(place.x as f32), px(place.y as f32)),
            size: size(px(place.width as f32), px(place.height as f32)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: true,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            display_id: Some(display.id()),
            app_id: Some("althar".into()),
            ..Default::default()
        };
        let edge = self.clone();
        let waiting = self.waiting.get();
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                // Gone from the front, it closes, as Electron's hides on blur.
                cx.observe_window_activation(window, |_: &mut Sheet, window, _| {
                    if !window.is_window_active() {
                        window.remove_window();
                    }
                })
                .detach();
                let maker = edge.screen.borrow().clone();
                let screen = maker.map(|make| {
                    let opens = edge.clone();
                    make(
                        SheetAsk {
                            waiting,
                            open_app: Rc::new(move |cx: &mut App| opens.does.bring_forward(cx)),
                        },
                        window,
                        cx,
                    )
                });
                Sheet {
                    waiting,
                    edge: edge.clone(),
                    screen,
                }
            })
        });
        self.opening.set(true);
        let edge = self.clone();
        cx.spawn(async move |_: &mut AsyncApp| {
            match opened.await {
                Ok((sheet, _)) => *edge.sheet.borrow_mut() = Some(sheet),
                Err(error) => eprintln!("The tray's sheet didn't open: {error}"),
            }
            edge.opening.set(false);
        })
        .detach();
    }

    /// The sheet closed, however it did.
    fn sheet_closed(&self) {
        self.sheet.borrow_mut().take();
    }
}

/// The tray's sheet: how many things wait, Open and Quit, standing in for the edge's screen (see the module's doc).
pub struct Sheet {
    waiting: u64,
    edge: Rc<Edge>,
    /// The edge's screen, where the app was given one ([`SheetScreen`]); the stand-in below where not.
    screen: Option<AnyView>,
}

/// What the tray's sheet is drawn with: the edge's screen (renderer/features/edge's `EdgeView` on the kit's
/// `EdgeSheet`: what waits as the home lists it, answered there, the work in progress at its foot), made as the sheet
/// opens. The kit's EdgeSheet is being ported beside this (claude/native-kit-board-home-browser); until a screen is
/// given ([`Edge::draw_with`]), the sheet draws its stand-in: how many wait, Open and Quit.
pub type SheetScreen = Rc<dyn Fn(SheetAsk, &mut Window, &mut App) -> AnyView>;

/// What the sheet's screen is given: how many wait as the mark counts them, and how to bring Althar's window forward
/// (the `EdgeSheet`'s `onOpenApp`, and a need's line opening its thread after it).
#[derive(Clone)]
// Read by the edge's screen, which isn't given yet.
#[allow(dead_code)]
pub struct SheetAsk {
    pub waiting: u64,
    pub open_app: Rc<dyn Fn(&mut App)>,
}

/// Sizes the sheet to what it draws, as Electron's sheet is told its page's height (`althar:edge-size`): GPUI can't
/// move a window, so it grows or shrinks from where it opened, which is where Electron's goes too while the mark's
/// place is unknown (the top of the work area). Never taller than its screen's work area, less the gap at each end
/// (`sheet_bounds`).
fn fit(children: &[Bounds<gpui_kit::Pixels>], padding: f32, window: &mut Window, cx: &mut App) {
    let (Some(first), Some(last)) = (children.first(), children.last()) else {
        return;
    };
    let drawn = last.bottom() - first.top() + px(padding);
    let room = window
        .display(cx)
        .map(|display| display.visible_bounds().size.height - px(SHEET.2 as f32 * 2.0))
        .unwrap_or(drawn);
    let height = drawn.min(room).ceil();
    let now = window.bounds().size;
    if (now.height - height).abs() > px(1.0) {
        window.resize(size(now.width, height));
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.edge.sheet_closed();
    }
}

impl Render for Sheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Sheet>) -> impl IntoElement {
        if let Some(screen) = &self.screen {
            return div()
                .size_full()
                .on_children_prepainted(|children, window, cx| fit(&children, 0.0, window, cx))
                .child(screen.clone())
                .into_any_element();
        }
        let theme = style::theme();
        let said = &words().main.app.edge;
        let row = |id: &'static str, label: String| {
            div()
                .id(id)
                .px(px(EDGE))
                .py(px(GAP))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|row| row.bg(style::colour(theme.n_3)))
                .child(label)
        };
        let open = self.edge.clone();
        let quit = self.edge.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP / 2.0))
            .p(px(GAP))
            // Sized to what it draws, as Electron's sheet is told its page's height (`althar:edge-size`): GPUI can't move
            // a window, so it grows or shrinks from where it opened, which is where Electron's goes too while the mark's
            // place is unknown (the top of the work area).
            .on_children_prepainted(|children, window, cx| fit(&children, GAP * 2.0, window, cx))
            .bg(style::colour(theme.n_1))
            .text_color(style::colour(theme.t_1))
            .text_size(style::text())
            .line_height(style::line())
            .child(row("open", said.open.to_owned()).on_click(cx.listener(
                move |_, _, window, cx| {
                    window.remove_window();
                    open.does.bring_forward(cx);
                },
            )))
            .when_some(
                (self.waiting > 0).then(|| said.waiting(self.waiting as f64)),
                |sheet, waits| {
                    sheet.child(
                        div()
                            .px(px(EDGE))
                            .text_color(style::colour(theme.t_2))
                            .child(waits),
                    )
                },
            )
            .child(div().h(px(1.0)).mx(px(EDGE)).bg(style::colour(theme.line)))
            .child(row("quit", said.quit.to_owned()).on_click(cx.listener(
                move |_, _, window, cx| {
                    window.remove_window();
                    quit.does.quit(cx);
                },
            )))
            .into_any_element()
    }
}
