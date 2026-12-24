//! Where Althar shows while the person works in another app (apps/desktop/src/main/edge/edgeWindows.ts): round a Mac's
//! notch, as an island ([`crate::island`]), where the person chose it and a screen has one; else as its mark in the menu
//! bar or the tray, where the system shows one ([`tray`](crate::tray)), and the sheet a click on it opens beside it. The
//! sheet is 360 points wide, as tall as what it holds up to its screen's work area (`althar_shell::edge::sheet_bounds`),
//! and draws the edge's screen (`althar_window::features::edge`): what waits on the person, answered there, and the work
//! in progress. The mark shows a dot while something waits; off a Mac its menu says how many, brings Althar's window
//! forward and quits.
//!
//! Not as Electron's, said rather than approximated:
//! - **The sheet is made anew for each click and closed as it loses the focus.** Electron hides it and keeps it three
//!   minutes so it shows again at once, and makes it ready as the pointer comes over the mark: its page takes a process
//!   and most of a second to start. Here a window opens with what the store holds, in its first frame.
//! - **Grown, the sheet keeps its top**, as GPUI can't move a window: over a taskbar at the foot of the screen it is
//!   opened as tall as it was last drawn, so it is off its place only where what waits changed since.
//! - **On a Mac the sheet opens on the primary screen**, where GPUI can place a window; clicked on another screen's menu
//!   bar, it opens at the primary's top right.
//!
//! The mark is drawn for the panel's shade as Electron draws it (`dark_panel` below), following the desktop's switch; on
//! a Mac it leaves the menu bar while one of Althar's windows is in front.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use althar_client::Workspace;
use althar_shell::edge::{
    EdgePlace, FOCUS_SETTLE, Rect, SheetInput, Size, edge_in, follow_tray, sheet_at_foot,
    sheet_bounds, tray_items,
};
use althar_shell::windows::portal::follow_scheme;
use althar_shell::windows::scheme::{Scheme, dark_panel};
use althar_window::features::edge::view::{EdgeHost, EdgePlaceShown, EdgeScreen};
use althar_window::views::live::Live;
use althar_window::views::style::{self, EDGE, GAP};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, Entity, InteractiveElement,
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
    /// Brings it forward on a task's thread.
    fn open_thread(&self, thread_id: &str, cx: &mut App);
    fn quit(&self, cx: &mut App);
    /// The desktop said its colour scheme, now or as it switched.
    fn scheme_said(&self, scheme: Option<Scheme>, cx: &mut App);
    /// This computer's workspace, once the window's store has opened it: what the edge lists.
    fn workspace(&self) -> Option<Rc<Workspace>>;
    /// Where the person chose the edge to be.
    fn chosen(&self) -> EdgePlace;
}

/// Where Althar stays in reach with its windows closed, as the edge last stood: nowhere until it is put somewhere.
#[derive(Default)]
pub struct Reach(Mutex<Option<althar_shell::quit::Edge>>);

impl Reach {
    fn say(&self, edge: althar_shell::quit::Edge) {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(edge);
    }

    pub fn now(&self) -> Option<althar_shell::quit::Edge> {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

/// Where the edge keeps Althar in reach: round the notch, where `place` says so, and in a tray where the system has one,
/// though a Mac's mark steps aside while one of Althar's windows is in front, as one is when Quit asks.
fn in_reach(place: EdgePlace, tray: bool) -> althar_shell::quit::Edge {
    althar_shell::quit::Edge {
        tray,
        notch_island: place == EdgePlace::Island,
    }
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
    /// Where Althar stays in reach with its windows closed, for quitting, which reads it off the window's thread.
    reach: Arc<Reach>,
    /// The system had no tray to take the mark, the last time it was asked for one.
    trayless: Cell<bool>,
    /// The desktop's colour scheme, as its Settings portal says it (Linux): none until it says.
    scheme: Cell<Option<Scheme>>,
    /// How tall the sheet last drew: what it opens as next.
    height: Cell<f64>,
    /// The island round a Mac's notch; none while the edge is being made.
    island: RefCell<Option<Rc<Island>>>,
    /// The system shows a tray, or a menu bar, to put the mark in.
    shows_tray: Cell<bool>,
    /// One of Althar's windows is in front.
    in_front: Cell<bool>,
    /// When the sheet last closed as something else came to the front.
    left: Cell<Option<Instant>>,
    /// The press on the mark that is still down puts the sheet away.
    puts_away: Cell<bool>,
    /// The sheet stands on the screen's foot, over a taskbar there.
    on_foot: Cell<bool>,
    /// How often the windows said whether they are in front: what was said before the last isn't taken.
    fronts: Cell<u64>,
}

/// How long after the sheet left the front a press on the mark is the one that took it away.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// Whether a press on the mark puts the sheet away, rather than opens it: it is open, or `left` the front as the press
/// itself took it, which Windows and a Mac may say before the press.
fn puts_away(open: bool, left: Option<Duration>) -> bool {
    open || left.is_some_and(|left| left < SAME_PRESS)
}

/// Says whether the system shows a tray, now and as that changes: as a build with the tests' hooks is told
/// (`ALTHAR_FAKE_TRAY`, `1` or `0`), else as the system says (`althar_shell::edge::follow_tray`).
fn follows_tray(changed: impl Fn(bool) + Send + 'static) {
    if cfg!(feature = "test-hooks") {
        match std::env::var("ALTHAR_FAKE_TRAY").as_deref() {
            Ok("1") => return changed(true),
            Ok("0") => return changed(false),
            _ => {}
        }
    }
    follow_tray(changed);
}

impl Edge {
    /// Starts the edge: whether there is a tray is asked off the window's thread (the bus can take two seconds), the mark
    /// put there once it says, and taken away where the panel that showed it goes.
    pub fn start(does: Rc<dyn EdgeDoes>, reach: Arc<Reach>, cx: &mut App) -> Rc<Edge> {
        let (heard, hearing) = async_channel::unbounded();
        let edge = Rc::new(Edge {
            mark: RefCell::new(None),
            waiting: Cell::new(0),
            sheet: RefCell::new(None),
            opening: Cell::new(false),
            heard,
            does,
            reach,
            trayless: Cell::new(false),
            scheme: Cell::new(None),
            height: Cell::new(SHEET.1),
            island: RefCell::new(None),
            shows_tray: Cell::new(false),
            in_front: Cell::new(false),
            fronts: Cell::new(0),
            left: Cell::new(None),
            puts_away: Cell::new(false),
            on_foot: Cell::new(false),
        });
        let (sheet, places) = (edge.clone(), edge.clone());
        let island = Island::start(
            edge.does.clone(),
            move || *sheet.sheet.borrow(),
            move |cx| places.apply(cx),
            cx,
        );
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
        let (found, finding) = async_channel::unbounded();
        follows_tray(move |shows| {
            let _ = found.send_blocking(shows);
        });
        let shown = edge.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(shows) = finding.recv().await {
                if shown.shows_tray.replace(shows) != shows {
                    cx.update(|cx| {
                        shown.apply(cx);
                        // Settings › Appearance says it as it draws.
                        cx.refresh_windows();
                    });
                }
            }
        })
        .detach();
        let hears = edge.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(heard) = hearing.recv().await {
                cx.update(|cx| hears.hear(heard, cx));
            }
        })
        .detach();
        edge
    }

    /// Puts it where it goes, as the person chose, the notch was looked for and the system said whether it has a tray: the
    /// island, or the mark. A Mac's mark leaves the menu bar while Althar is in front; elsewhere a tray's icon stays, as
    /// the system's own do.
    pub fn apply(self: &Rc<Edge>, cx: &mut App) {
        let island = self.island.borrow().clone();
        // Nothing is put anywhere until a Mac's notch was looked for: a mark that came and went would be a flash.
        let Some(island) = island.filter(|island| island.looked()) else {
            return;
        };
        let place = edge_in(self.does.chosen(), island.notch().as_ref());
        island.show(place == EdgePlace::Island, cx);
        let steps_aside = cfg!(target_os = "macos") && self.in_front.get();
        if place == EdgePlace::Menu && self.shows_tray.get() && !steps_aside {
            self.show_mark(cx);
        } else if self.mark.borrow_mut().take().is_some() {
            self.close_sheet(cx);
        }
        self.reach.say(in_reach(
            place,
            self.shows_tray.get() && !self.trayless.get(),
        ));
    }

    /// One of Althar's windows came to the front, or none of them is there now: taken once it has stood so for
    /// `FOCUS_SETTLE`, as moving between two of them leaves none in front on the way.
    pub fn front(self: &Rc<Edge>, in_front: bool, cx: &mut App) {
        let mine = self.fronts.get() + 1;
        self.fronts.set(mine);
        let edge = Rc::downgrade(self);
        cx.spawn(async move |cx: &mut AsyncApp| {
            cx.background_executor().timer(FOCUS_SETTLE).await;
            let Some(edge) = edge.upgrade() else {
                return;
            };
            if edge.fronts.get() == mine && edge.in_front.replace(in_front) != in_front {
                cx.update(|cx| edge.apply(cx));
            }
        })
        .detach();
    }

    /// Whether a screen has a notch, and the system a tray or a menu bar.
    pub fn room(&self) -> (bool, bool) {
        let notch = (self.island.borrow().as_ref()).is_some_and(|island| island.notch().is_some());
        (notch, self.shows_tray.get())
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
        self.hear(Heard::Clicked(None), cx);
    }

    /// Whether the sheet is open.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn sheet_open(&self) -> bool {
        self.sheet.borrow().is_some()
    }

    /// How the island round the notch stands, where there is one.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn island(&self) -> Option<althar_shell::edge::IslandStands> {
        self.island.borrow().as_ref()?.standing()
    }

    /// The edge's window on show: the sheet, else the island's.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn shown_window(&self) -> Option<AnyWindowHandle> {
        let sheet = *self.sheet.borrow();
        sheet.or_else(|| self.island.borrow().as_ref()?.window())
    }

    /// The pointer came onto the island, or left it, as the tests' driver says it where none can be moved.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn point(&self, on: bool, cx: &mut App) {
        if let Some(island) = self.island.borrow().clone() {
            island.point(on, cx);
        }
    }

    /// The desktop's scheme said: the mark is drawn for the panel's shade.
    fn scheme_now(self: &Rc<Edge>, scheme: Option<Scheme>, cx: &mut App) {
        self.scheme.set(scheme);
        self.does.scheme_said(scheme, cx);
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
        self.trayless.set(!self.in_tray());
    }

    fn hear(self: &Rc<Edge>, heard: Heard, cx: &mut App) {
        match heard {
            Heard::Pressed => {
                let left = self.left.get().map(|left| left.elapsed());
                self.puts_away
                    .set(puts_away(self.sheet.borrow().is_some(), left));
            }
            Heard::Clicked(_) if self.puts_away.take() => {
                self.close_sheet(cx);
            }
            Heard::Clicked(mark) => self.toggle_sheet(mark.map(tray::in_points), cx),
            Heard::Open => self.does.bring_forward(cx),
            Heard::Quit => self.does.quit(cx),
        }
    }

    /// Closes the sheet, where it is open; whether it was.
    fn close_sheet(&self, cx: &mut App) -> bool {
        let open = self.sheet.borrow_mut().take();
        let Some(sheet) = open else { return false };
        let _ = sheet.update(cx, |_, window, _| window.remove_window());
        true
    }

    /// Opens the sheet beside the mark, or closes it where it is open.
    fn toggle_sheet(self: &Rc<Edge>, mark: Option<Rect>, cx: &mut App) {
        if self.opening.get() || self.close_sheet(cx) {
            return;
        }
        let holds = |area: &Rect, mark: &Rect| {
            let (x, y) = (mark.x + mark.width / 2.0, mark.y + mark.height / 2.0);
            (area.x..area.x + area.width).contains(&x)
                && (area.y..area.y + area.height).contains(&y)
        };
        let primary = crate::displays::primary(cx);
        // The screen the mark is on, and the mark from where a window on that screen is placed from.
        let on = mark.and_then(|mark| {
            let (id, place) =
                (crate::displays::places(cx).into_iter()).find(|(_, place)| holds(place, &mark))?;
            let (x, y) = crate::displays::corner(place);
            let mark = Rect {
                x: mark.x - x,
                y: mark.y - y,
                ..mark
            };
            Some((cx.find_display(id)?, mark))
        });
        let mark = on.as_ref().map(|(_, mark)| *mark);
        let Some(display) = on.map(|(display, _)| display).or(primary) else {
            return;
        };
        let area = display.visible_bounds();
        let input = SheetInput {
            // A StatusNotifierItem never says where it is (Electron's Linux tray gives no bounds either): without it the
            // sheet goes to the top right of the work area.
            mark,
            work_area: Rect {
                x: f64::from(f32::from(area.origin.x)),
                y: f64::from(f32::from(area.origin.y)),
                width: f64::from(f32::from(area.size.width)),
                height: f64::from(f32::from(area.size.height)),
            },
            size: Size {
                width: SHEET.0,
                height: self.height.get(),
            },
            gap: SHEET.2,
            mac: cfg!(target_os = "macos"),
        };
        self.on_foot.set(sheet_at_foot(&input));
        let place = sheet_bounds(&input);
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
            app_id: Some(althar_shell::desktop_id().into()),
            ..Default::default()
        };
        let (edge, left) = (self.clone(), Rc::downgrade(self));
        let waiting = self.waiting.get();
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                // Gone from the front, it closes, as Electron's hides on blur.
                // Once it has been there: on Wayland a window opens behind, and comes to the front a moment later.
                let mut in_front = false;
                cx.observe_window_activation(window, move |_: &mut Sheet, window, _| {
                    let was = std::mem::replace(&mut in_front, window.is_window_active());
                    if was && !in_front {
                        if let Some(edge) = left.upgrade() {
                            edge.left.set(Some(Instant::now()));
                        }
                        window.remove_window();
                    }
                })
                .detach();
                let screen = edge.does.workspace().map(|workspace| {
                    let live = Live::new(workspace, cx);
                    let host = edge.host();
                    cx.new(|cx| EdgeScreen::new(live, EdgePlaceShown::Menu, host, cx))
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

    /// What the sheet's screen asks of the app: Althar's window, the sheet put away as it opens; and to be as tall as
    /// what it draws.
    fn host(self: &Rc<Edge>) -> EdgeHost {
        let (opens, sizes) = (self.clone(), self.clone());
        EdgeHost {
            open: Rc::new(move |thread, cx| {
                // Once the press is over: the sheet it was made in goes.
                let (opens, thread) = (opens.clone(), thread.map(str::to_owned));
                cx.defer(move |cx| {
                    opens.close_sheet(cx);
                    match thread {
                        Some(thread) => opens.does.open_thread(&thread, cx),
                        None => opens.does.bring_forward(cx),
                    }
                });
            }),
            drawn: Rc::new(move |drawn, window, cx| {
                let foot = sizes.on_foot.get();
                sizes.height.set(fit(drawn.size.height, foot, window, cx));
            }),
        }
    }

    /// The sheet closed, however it did.
    fn sheet_closed(&self) {
        self.sheet.borrow_mut().take();
    }
}

/// The tray's sheet: the edge's screen, or, while this computer's workspace hasn't opened (Althar just started, or its
/// store can't be read), how many things wait, Open and Quit.
pub struct Sheet {
    waiting: u64,
    edge: Rc<Edge>,
    screen: Option<Entity<EdgeScreen>>,
}

/// Sizes the sheet to what it draws, as Electron's sheet is told its page's height (`althar:edge-size`): never taller
/// than its screen's work area, less the gap at each end (`sheet_bounds`), past which it scrolls. The height it has.
/// One that stands `on_foot`, over a taskbar at the foot of the screen, keeps its foot there.
fn fit(drawn: gpui_kit::Pixels, on_foot: bool, window: &mut Window, cx: &mut App) -> f64 {
    let room = window
        .display(cx)
        .map(|display| display.visible_bounds().size.height - px(SHEET.2 as f32 * 2.0))
        .unwrap_or(drawn);
    let height = drawn.min(room).ceil();
    let now = window.bounds().size;
    if (now.height - height).abs() > px(1.0) {
        if on_foot {
            keep_foot(height, window, cx);
        } else {
            window.resize(size(now.width, height));
        }
    }
    f64::from(f32::from(height))
}

/// Makes a window of Windows' as tall as `height` with its foot where it is, once this frame is drawn: GPUI's own resize
/// keeps its top.
#[cfg(windows)]
fn keep_foot(height: gpui_kit::Pixels, window: &Window, cx: &App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };

    let Ok(RawWindowHandle::Win32(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    else {
        return;
    };
    let (window, tall) = (handle.hwnd.get(), f32::from(height) * window.scale_factor());
    cx.spawn(async move |_: &mut AsyncApp| {
        let window = window as windows_sys::Win32::Foundation::HWND;
        let mut whole: RECT = Default::default();
        let mut inside: RECT = Default::default();
        // SAFETY: a window that has gone meanwhile is refused; both rectangles are this call's own.
        unsafe {
            if GetWindowRect(window, &mut whole) == 0 || GetClientRect(window, &mut inside) == 0 {
                return;
            }
            let borders = (whole.bottom - whole.top) - inside.bottom;
            let tall = tall.round() as i32 + borders;
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                whole.left,
                whole.bottom - tall,
                whole.right - whole.left,
                tall,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    })
    .detach();
}

/// Only Windows says where its tray's icon is with a taskbar at the foot: a Mac's is at the top, and Linux's says nothing.
#[cfg(not(windows))]
fn keep_foot(height: gpui_kit::Pixels, window: &mut Window, _cx: &App) {
    let width = window.bounds().size.width;
    window.resize(size(width, height));
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.edge.sheet_closed();
    }
}

impl Render for Sheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Sheet>) -> impl IntoElement {
        if let Some(screen) = &self.screen {
            return screen.clone().into_any_element();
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
        let on_foot = self.edge.on_foot.get();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(GAP / 2.0))
            .p(px(GAP))
            .on_children_prepainted(move |children, window, cx| {
                if let (Some(first), Some(last)) = (children.first(), children.last()) {
                    fit(
                        last.bottom() - first.top() + px(GAP * 2.0),
                        on_foot,
                        window,
                        cx,
                    );
                }
            })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn althar_is_in_reach_in_a_macs_menu_bar_though_its_mark_steps_aside_and_round_the_notch() {
        // The mark isn't in the menu bar while the window that asks is in front: the bar is there all the same.
        assert!(in_reach(EdgePlace::Menu, true).tray);
        assert!(!in_reach(EdgePlace::Menu, true).notch_island);
        assert!(in_reach(EdgePlace::Island, false).notch_island);
        assert_eq!(in_reach(EdgePlace::Menu, false), Default::default());
    }
    #[test]
    fn a_press_on_the_mark_that_took_the_front_from_the_sheet_puts_it_away_and_opens_none() {
        assert!(puts_away(true, None));
        assert!(puts_away(false, Some(Duration::from_millis(40))));
        assert!(!puts_away(false, None));
        assert!(!puts_away(false, Some(Duration::from_secs(2))));
    }
}
