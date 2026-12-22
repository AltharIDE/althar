//! The island round a Mac's notch (apps/desktop/src/main/edge/edgeWindows.ts: `showIsland`, `placeIsland` and the
//! 80 ms `watch`; `holdEdge`'s `FOCUS_SETTLE`): a panel 600 by 640 points centred on the notch, clear but for what the
//! kit's `Island` draws, that never takes the keyboard, has no shadow, lets clicks through wherever it draws nothing,
//! and hides while one of Althar's own windows is in front. Where it goes, when it shows and when clicks go through
//! are decided in `althar_shell::edge` (`island_on_primary`, `Front`, `island_after`), which the tests hold; this
//! module only opens the window and does what they say, through the switches GPUI's patch 21 gave a window
//! (docs/plans/native/gpui.md, 5.1).
//!
//! What it draws is the edge's screen (`althar_window::features::edge`) on the kit's `Island`: how many calls wait, a call
//! as it comes, and, opened as the pointer rests on it, what waits, answered there.
//!
//! **Nobody has seen it on a notch.** It is built of GPUI's own calls, the same on every system, and a build with the
//! tests' hooks draws one round a notch it is told of (`ALTHAR_FAKE_NOTCH`), but a runner has no screen with one. To be
//! confirmed on such a Mac: that the panel sits over the menu bar rather than under it (gpui.md 5.1, point 5), that it
//! stays hidden when hidden as it is made, and that the island is centred on the notch.
//!
//! Not as Electron's, said rather than approximated:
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

use althar_client::Workspace;
use althar_kit::{text::Typed as _, theme::ActiveTheme as _};
use althar_kit_home::{Island as IslandPart, IslandProps, NotchSize};
use althar_shell::edge::{
    Front, ISLAND, IslandStands, Notch, POINTER, Point, Rect, Size, drawn_for, find_notch,
    island_after, island_drawn, island_on_primary,
};
use althar_window::features::edge::view::{EdgeHost, EdgePlaceShown, EdgeScreen};
use althar_window::views::live::Live;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, Entity, IntoElement,
    ParentElement, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, point, px, size,
};

use crate::edge::EdgeDoes;

/// The island, on the window's thread.
pub struct Island {
    /// The notch it goes round, on the primary screen; none where there is none.
    notch: Cell<Option<Notch>>,
    /// The notch was looked for: until then nothing is known of it.
    looked: Cell<bool>,
    /// It goes round the notch, as the person chose.
    wanted: Cell<bool>,
    /// Its window, once it is open.
    window: Cell<Option<AnyWindowHandle>>,
    /// Its window is being opened.
    opening: Cell<bool>,
    /// What its window draws.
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

/// The notch a build with the tests' hooks is told of (`ALTHAR_FAKE_NOTCH`, `190x32`): at the middle of the screen's top.
fn told_notch(screen: Size) -> Option<Notch> {
    if !cfg!(feature = "test-hooks") {
        return None;
    }
    let told = std::env::var("ALTHAR_FAKE_NOTCH").ok()?;
    let (width, height) = told.split_once('x')?;
    let (width, height) = (width.parse::<f64>().ok()?, height.parse::<f64>().ok()?);
    Some(Notch {
        x: (screen.width - width) / 2.0,
        y: 0.0,
        width,
        height,
    })
}

impl Island {
    /// Looks for a notch: on a Mac, off the window's thread (osascript takes a few tenths of a second), `looked` called
    /// once it is known. Elsewhere there is none, known at once. The island opens as it is asked to ([`Island::show`]).
    pub fn start(
        does: Rc<dyn EdgeDoes>,
        sheet: impl Fn() -> Option<AnyWindowHandle> + 'static,
        looked: impl FnOnce(&mut App) + 'static,
        cx: &mut App,
    ) -> Rc<Island> {
        let island = Rc::new(Island {
            notch: Cell::new(None),
            looked: Cell::new(true),
            wanted: Cell::new(false),
            window: Cell::new(None),
            opening: Cell::new(false),
            drawn: RefCell::new(None),
            waiting: Cell::new(0),
            measured: Rc::new(Cell::new(None)),
            stands: Cell::new(IslandStands::default()),
            front: Cell::new(Front::default()),
            does,
            sheet: Box::new(sheet),
        });
        let Some(primary) = cx.primary_display() else {
            return island;
        };
        let screen = primary.bounds().size;
        let screen = Size {
            width: f64::from(f32::from(screen.width)),
            height: f64::from(f32::from(screen.height)),
        };
        let on_primary = move |notch: Notch| island_on_primary(&notch, screen).map(|_| notch);
        if let Some(told) = told_notch(screen) {
            island.notch.set(on_primary(told));
            return island;
        }
        // Only a Mac's screen has a notch: nothing is asked elsewhere.
        if !cfg!(target_os = "macos") {
            return island;
        }
        let (found, finding) = async_channel::bounded(1);
        let asked = std::thread::Builder::new()
            .name("althar-notch".into())
            .spawn(move || {
                let _ = found.send_blocking(find_notch(screen.height));
            });
        if asked.is_err() {
            return island;
        }
        island.looked.set(false);
        let made = island.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            made.notch
                .set(finding.recv().await.ok().flatten().and_then(on_primary));
            made.looked.set(true);
            cx.update(looked);
        })
        .detach();
        island
    }

    /// Whether the notch was looked for.
    pub fn looked(&self) -> bool {
        self.looked.get()
    }

    /// The notch the island would go round.
    pub fn notch(&self) -> Option<Notch> {
        self.notch.get()
    }

    /// Whether the island is there, shown or stepped aside.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn standing(&self) -> Option<IslandStands> {
        self.window.get().map(|_| self.stands.get())
    }

    /// Its window, once it is open.
    #[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window.get()
    }

    /// Tells what it draws that the pointer is on it, or off it.
    pub fn point(&self, on: bool, cx: &mut App) {
        let drawn = self.drawn.borrow().clone();
        if let Some(screen) = drawn.and_then(|drawn| drawn.read(cx).screen()) {
            screen.update(cx, |screen, cx| screen.pointed(on, cx));
        }
    }

    /// Puts the island round the notch, or takes it away.
    pub fn show(self: &Rc<Island>, on: bool, cx: &mut App) {
        self.wanted.set(on);
        if !on {
            if let Some(window) = self.window.take() {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
            self.drawn.borrow_mut().take();
            return;
        }
        if self.window.get().is_none() && !self.opening.get() {
            self.open(cx);
        }
    }

    fn open(self: &Rc<Island>, cx: &mut App) {
        let (Some(notch), Some(primary)) = (self.notch.get(), cx.primary_display()) else {
            return;
        };
        let bounds = primary.bounds().size;
        let Some(place) = island_on_primary(
            &notch,
            Size {
                width: f64::from(f32::from(bounds.width)),
                height: f64::from(f32::from(bounds.height)),
            },
        ) else {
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
            display_id: Some(primary.id()),
            app_id: Some("althar".into()),
            ..Default::default()
        };
        let notch = drawn_for(&notch);
        self.opening.set(true);
        self.measured.set(None);
        let opens = self.clone();
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            // Typing stays where it was, the clear panel has no shadow round it, and clicks go through until the
            // pointer is on what it draws.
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
                screen: None,
            });
            *opens.drawn.borrow_mut() = Some(drawn.clone());
            drawn
        });
        let made = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            let opened = opened.await;
            made.opening.set(false);
            let window = match opened {
                Ok((window, _)) => window,
                Err(error) => {
                    eprintln!("The island didn't open: {error}");
                    return;
                }
            };
            made.window.set(Some(window));
            if !made.wanted.get() {
                cx.update(|cx| made.show(false, cx));
                return;
            }
            // The watch: every 80 ms while there is an island, as Electron's.
            let started = Instant::now();
            loop {
                cx.background_executor().timer(POINTER).await;
                if made.window.get() != Some(window)
                    || !cx.update(|cx| made.look(started.elapsed(), cx))
                {
                    return;
                }
            }
        })
        .detach();
    }

    /// How many things wait on the person changed: the island's count says so, until its screen counts them itself.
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
    /// lets clicks land on it while the pointer is on what it draws, and tells its screen so, which opens it. False
    /// once its window is gone.
    fn look(&self, now: Duration, cx: &mut App) -> bool {
        let Some(island) = self.window.get() else {
            return false;
        };
        let drawn = self.drawn.borrow().clone();
        if let Some(drawn) = &drawn {
            drawn.update(cx, |drawn, cx| drawn.follow(cx));
        }
        let said = self.althar_in_front(cx);
        let mut front = self.front.get();
        let front_now = front.hear(said, now);
        self.front.set(front);
        let was = self.stands.get();
        let measured = self.measured.get().map(island_drawn);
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
            let next = island_after(was, front_now, measured, own, pointer);
            if next.pointed != was.pointed {
                window.set_mouse_passthrough(!next.pointed);
            }
            if next.visible != was.visible {
                window.set_window_visible(next.visible);
            }
            next
        });
        let Ok(next) = looked else {
            self.window.set(None);
            self.drawn.borrow_mut().take();
            return false;
        };
        self.stands.set(next);
        if next.pointed != was.pointed {
            self.point(next.pointed, cx);
        }
        true
    }
}

/// What the island's window draws, over nothing: the edge's screen, or, while this computer's workspace hasn't opened,
/// the island at rest with how many wait.
struct Drawn {
    /// The notch it is drawn round, in whole points.
    notch: NotchSize,
    waiting: u64,
    does: Rc<dyn EdgeDoes>,
    /// Where it says how large the island drew, for the pointer to be watched against.
    measured: Rc<Cell<Option<Size>>>,
    /// The edge's screen, and the workspace it is of.
    screen: Option<(Rc<Workspace>, Entity<EdgeScreen>)>,
}

impl Drawn {
    fn screen(&self) -> Option<Entity<EdgeScreen>> {
        self.screen.as_ref().map(|(_, screen)| screen.clone())
    }

    /// Follows this computer's workspace: its screen is made once it has opened, and again where another took its place,
    /// as when the runtime was started anew on another profile.
    fn follow(&mut self, cx: &mut Context<Drawn>) {
        let now = self.does.workspace();
        let same = match (&now, &self.screen) {
            (Some(now), Some((of, _))) => Rc::ptr_eq(now, of),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.screen = now.map(|workspace| {
            let live = Live::new(workspace.clone(), cx);
            let (does, measured) = (self.does.clone(), self.measured.clone());
            let host = EdgeHost {
                open: Rc::new(move |thread, cx| match thread {
                    Some(thread) => does.open_thread(thread, cx),
                    None => does.bring_forward(cx),
                }),
                drawn: Rc::new(move |drawn, _, _| measured.set(Some(size_of(drawn)))),
            };
            let place = EdgePlaceShown::Island { notch: self.notch };
            let screen = cx.new(|cx| EdgeScreen::new(live, place, host, cx));
            (workspace, screen)
        });
        cx.notify();
    }
}

fn size_of(drawn: Bounds<gpui_kit::Pixels>) -> Size {
    Size {
        width: f64::from(f32::from(drawn.size.width)),
        height: f64::from(f32::from(drawn.size.height)),
    }
}

impl Render for Drawn {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Drawn>) -> impl IntoElement {
        if let Some((_, screen)) = &self.screen {
            return screen.clone().into_any_element();
        }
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
                measured.set(children.first().copied().map(size_of));
            })
            .child(
                IslandPart::new(
                    "island",
                    IslandProps {
                        notch: self.notch,
                        waiting: u32::try_from(self.waiting).unwrap_or(u32::MAX),
                        saying: None,
                        open: Some(false),
                        default_open: false,
                    },
                )
                .on_open_app(move |_, cx| does.bring_forward(cx)),
            )
            .into_any_element()
    }
}
