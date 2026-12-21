//! The island round a Mac's notch (apps/desktop/src/main/edge/edgeWindows.ts: `showIsland`, `placeIsland` and the
//! 80 ms `watch`; `holdEdge`'s `FOCUS_SETTLE`): a panel 600 by 640 points centred on the notch, clear but for what the
//! kit's `Island` draws, that never takes the keyboard, has no shadow, lets clicks through wherever it draws nothing,
//! and hides while one of Althar's own windows is in front. Where it goes, when it shows and when clicks go through
//! are decided in `althar_shell::edge` (`island_on_primary`, `Front`, `island_after`), which the tests hold; this
//! module only opens the window and does what they say, through the switches GPUI's patch 21 gave a window
//! (docs/plans/native/gpui.md, 5.1).
//!
//! **Nothing here has run on a Mac.** It is built of GPUI's own calls, the same on every system, so it is compiled
//! and linted wherever the app is, but only a Mac with a notch opens it. To be confirmed there: that the panel sits
//! over the menu bar rather than under it (gpui.md 5.1, point 5), that it stays hidden when hidden as it is made, that
//! the island is centred on the notch, and that what it measures of itself (below) is the island and not its window.
//!
//! Not as Electron's, said rather than approximated:
//! - **The island stays closed.** Its sheet is the edge's screen (renderer/features/edge's `EdgeView` on the kit's
//!   `EdgeSheet`: what waits, answered there, the work in progress), which isn't ported: the same seam the tray's
//!   sheet waits on ([`crate::edge::SheetScreen`]). Until then it shows Althar's mark, which brings Althar's window
//!   forward, and how many calls wait; pointing at it or pressing its count opens nothing. With the sheet comes
//!   telling it that the pointer is on it (Electron's `althar:edge-pointed`), which opens it there.
//! - **A call just come in isn't said beside the notch** (`IslandProps::saying`): the edge is told how many wait, not
//!   which call came last, its project and kind.
//! - **The mark stays in the menu bar beside the island.** Electron takes it out where the island shows; until the
//!   island is seen working on a Mac and has its sheet, the mark is the way to Althar and to quitting it. The choice
//!   between the two (Settings' `EdgePlace`, kept with the preferences) isn't read here either: it isn't ported.
//! - **Only a notch on the primary screen is gone round**, and it is looked for once, as Althar starts: GPUI places a
//!   window from its screen's corner and its Mac displays don't say where they are among the others, and it can't
//!   move a window, so screens that change (Electron looks again 400 ms after) aren't followed.
//! - **Looking at the pointer redraws the island.** GPUI gives an app the pointer's place only as its last event
//!   said it, and a window that lets the pointer through hears none; the one public call that asks the system afresh
//!   is `Window::bounds_changed`, which also asks for a frame. So while the island shows it is drawn again every
//!   80 ms, where Electron's look costs nothing. A `Window` method that only reads the platform's pointer
//!   (`PlatformWindow::mouse_position`, there already) is the patch that ends it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_kit::{text::Typed as _, theme::ActiveTheme as _};
use althar_kit_home::{Island as IslandPart, IslandProps, NotchSize};
use althar_shell::edge::{
    Front, ISLAND, IslandStands, POINTER, Point, Rect, Size, drawn_for, find_notch, island_after,
    island_drawn, island_on_primary,
};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, Entity, IntoElement,
    ParentElement, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, point, px, size,
};

use crate::edge::EdgeDoes;

/// The island, on the window's thread.
pub struct Island {
    /// Its window, once it is open.
    window: Cell<Option<AnyWindowHandle>>,
    /// What its window draws, to be told how many wait.
    drawn: RefCell<Option<Entity<Drawn>>>,
    waiting: Cell<u64>,
    /// How large the island last drew, as its window laid it out; none until it has.
    measured: Rc<Cell<Option<Size>>>,
    /// Whether it shows, and whether clicks land on it.
    stands: Cell<IslandStands>,
    /// Whether Althar is in front, settled.
    front: Cell<Front>,
    does: Rc<dyn EdgeDoes>,
    /// The edge's other window, the tray's sheet, where one is open: with the island itself, not one of Althar's own
    /// windows, whose focus it steps aside for.
    sheet: Box<dyn Fn() -> Option<AnyWindowHandle>>,
}

impl Island {
    /// Starts the island: on a Mac, the notch is asked for off the window's thread (osascript takes a few tenths of
    /// a second), and the island opened round it once it is found on the primary screen. Elsewhere, and on a Mac
    /// without one, there is none, and telling it of what waits does nothing.
    pub fn start(
        does: Rc<dyn EdgeDoes>,
        sheet: impl Fn() -> Option<AnyWindowHandle> + 'static,
        cx: &mut App,
    ) -> Rc<Island> {
        let island = Rc::new(Island {
            window: Cell::new(None),
            drawn: RefCell::new(None),
            waiting: Cell::new(0),
            measured: Rc::new(Cell::new(None)),
            stands: Cell::new(IslandStands::default()),
            front: Cell::new(Front::default()),
            does,
            sheet: Box::new(sheet),
        });
        // Only a Mac's screen has a notch: nothing is asked elsewhere.
        if !cfg!(target_os = "macos") {
            return island;
        }
        let Some(primary) = cx.primary_display() else {
            return island;
        };
        let display = primary.id();
        let screen = primary.bounds().size;
        let screen = Size {
            width: f64::from(f32::from(screen.width)),
            height: f64::from(f32::from(screen.height)),
        };
        let (found, finding) = async_channel::bounded(1);
        let asked = std::thread::Builder::new()
            .name("althar-notch".into())
            .spawn(move || {
                let _ = found.send_blocking(find_notch(screen.height));
            });
        if asked.is_err() {
            return island;
        }
        let made = island.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let Ok(Some(notch)) = finding.recv().await else {
                return;
            };
            let Some(place) = island_on_primary(&notch, screen) else {
                return;
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(place.x as f32), px(place.y as f32)),
                    size: size(px(place.width as f32), px(place.height as f32)),
                })),
                titlebar: None,
                // Shown without taking the focus (Electron's `showInactive`); a pop-up is a panel that doesn't make
                // Althar the active app, over the menu bar, on every Space.
                focus: false,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                display_id: Some(display),
                app_id: Some("althar".into()),
                ..Default::default()
            };
            let notch = drawn_for(&notch);
            let opens = made.clone();
            let opened = cx.update(|cx| {
                gpui_kit::open_window(options, cx, move |window, cx| {
                    // Typing stays where it was, the clear panel has no shadow round it, and clicks go through until
                    // the pointer is on what it draws.
                    window.set_focusable(false);
                    window.set_window_shadow(false);
                    window.set_mouse_passthrough(true);
                    // Made while Althar is in front, it starts hidden, as Electron's is shown only if it isn't.
                    let front = opens.althar_in_front(cx);
                    if front {
                        window.set_window_visible(false);
                    }
                    opens.front.set(Front::starting(front));
                    opens.stands.set(IslandStands {
                        visible: !front,
                        pointed: false,
                    });
                    let drawn = cx.new(|_| Drawn {
                        notch: NotchSize {
                            width: notch.width as f32,
                            height: notch.height as f32,
                        },
                        waiting: opens.waiting.get(),
                        does: opens.does.clone(),
                        measured: opens.measured.clone(),
                    });
                    *opens.drawn.borrow_mut() = Some(drawn.clone());
                    drawn
                })
            });
            match opened.await {
                Ok((window, _)) => made.window.set(Some(window)),
                Err(error) => {
                    eprintln!("The island didn't open: {error}");
                    return;
                }
            }
            // The watch: every 80 ms while there is an island, as Electron's.
            let started = Instant::now();
            loop {
                cx.background_executor().timer(POINTER).await;
                if !cx.update(|cx| made.look(started.elapsed(), cx)) {
                    return;
                }
            }
        })
        .detach();
        island
    }

    /// How many things wait on the person changed: the island's count says so.
    pub fn waiting(&self, count: u64, cx: &mut App) {
        self.waiting.set(count);
        if let Some(drawn) = self.drawn.borrow().as_ref() {
            drawn.update(cx, |drawn, cx| {
                drawn.waiting = count;
                cx.notify();
            });
        }
    }

    /// Whether one of Althar's own windows has the focus: any but the island and the tray's sheet. A window in the
    /// middle of its own update can't be asked and counts as not having it.
    fn althar_in_front(&self, cx: &mut App) -> bool {
        let edge = [self.window.get(), (self.sheet)()];
        cx.windows()
            .into_iter()
            .filter(|window| !edge.contains(&Some(*window)))
            .any(|window| {
                window
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false)
            })
    }

    /// One look, `now` since the watch began: hides the island while Althar is in front and shows it when it isn't,
    /// and lets clicks land on it while the pointer is on what it draws. False once its window is gone.
    fn look(&self, now: Duration, cx: &mut App) -> bool {
        let Some(island) = self.window.get() else {
            return false;
        };
        let said = self.althar_in_front(cx);
        let mut front = self.front.get();
        let front_now = front.hear(said, now);
        self.front.set(front);
        let was = self.stands.get();
        let drawn = self.measured.get().map(island_drawn);
        let looked = island.update(cx, |_, window, cx| {
            // GPUI says the pointer from the window's own corner, so the window is at nothing here. It is asked
            // afresh (see the module's doc on what that costs) only where the answer is read: while the island shows.
            let pointer = if was.visible && !front_now {
                window.bounds_changed(cx);
                let at = window.mouse_position();
                Point {
                    x: f64::from(f32::from(at.x)),
                    y: f64::from(f32::from(at.y)),
                }
            } else {
                Point { x: -1.0, y: -1.0 }
            };
            let own = Rect {
                x: 0.0,
                y: 0.0,
                width: ISLAND.width,
                height: ISLAND.height,
            };
            let next = island_after(was, front_now, drawn, own, pointer);
            if next.pointed != was.pointed {
                window.set_mouse_passthrough(!next.pointed);
            }
            if next.visible != was.visible {
                window.set_window_visible(next.visible);
            }
            next
        });
        match looked {
            Ok(next) => {
                self.stands.set(next);
                true
            }
            Err(_) => {
                self.window.set(None);
                self.drawn.borrow_mut().take();
                false
            }
        }
    }
}

/// What the island's window draws: the kit's `Island` round the notch, closed (see the module's doc), over nothing.
struct Drawn {
    /// The notch it is drawn round, in whole points.
    notch: NotchSize,
    waiting: u64,
    does: Rc<dyn EdgeDoes>,
    /// Where it says how large the island drew, for the pointer to be watched against.
    measured: Rc<Cell<Option<Size>>>,
}

impl Render for Drawn {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Drawn>) -> impl IntoElement {
        let does = self.does.clone();
        let measured = self.measured.clone();
        // The island's own style puts it at the top of what holds it, centred: this is as large as the window, which
        // is centred on the notch. Its words are set in the kit's root type, as every part of the kit expects of what
        // holds it.
        div()
            .relative()
            .size_full()
            .root_type(cx.theme())
            // How large the island drew, as Electron's page tells main where it draws (`althar:edge-drawn`).
            .on_children_prepainted(move |children, _, _| {
                measured.set(children.first().map(|island| Size {
                    width: f64::from(f32::from(island.size.width)),
                    height: f64::from(f32::from(island.size.height)),
                }));
            })
            .child(
                IslandPart::new(
                    "island",
                    IslandProps {
                        notch: self.notch,
                        waiting: u32::try_from(self.waiting).unwrap_or(u32::MAX),
                        saying: None,
                        // Held closed until it has a sheet to open.
                        open: Some(false),
                        default_open: false,
                    },
                )
                .on_open_app(move |_, cx| does.bring_forward(cx)),
            )
    }
}
