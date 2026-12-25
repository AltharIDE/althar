//! Althar's windows, as Electron's main keeps them (`windows/windows.ts`): each workspace has one window, made the first
//! time it is asked for, and takes turns with others in a place, one shown at a time (`althar_shell::windows::places`).
//! Here a place is an OS window, whose [`Frame`] holds the windows that share it: opening a workspace shows its window in
//! the place of the one that asked and parks that one behind it; `apart`, it has an OS window of its own, a step down and
//! to the right. Closing an OS window closes every workspace parked in it, each of their connections with the last window
//! on it.
//!
//! A window coming to a place shows once the picks made with it are heard, so of several made at once only the last
//! takes the place, and the others wait parked: Electron waits for each to have drawn, and here a window draws whole in
//! its first frame.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use althar_client::HERE;
use althar_client::elsewhere::controller::Opening;
use althar_client::elsewhere::model::WindowWorkspace;
use althar_shell::preferences::Appearance;
use althar_shell::windows::external::outside_address;
use althar_shell::windows::places::WindowPlaces;
use althar_shell::windows::{BESIDE, OPENS_AT, SMALLEST};
use althar_window::features::workspaces::behind_view::set_update_hosts;
use althar_window::features::workspaces::updating::UpdateHost;
use althar_window::navigation::place::{At, Place};
use althar_window::shared::code::open_in::WorkspaceEditors;
use althar_window::shared::code::view::set_editors_elsewhere;
use althar_window::views::{Frame, ProjectsMoved, WindowView};
use althar_words::words;
use gpui_kit::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Entity, Panicked, Pixels, WindowBounds,
    WindowId, WindowOptions, point, px, size,
};

use crate::elsewhere_host::ElsewhereHost;
#[cfg(feature = "test-hooks")]
use crate::hooks;
use crate::places::Places;
use crate::slow_frames;
use crate::{
    ATTENTION_HERE, Shell, ask_quit_in, chrome, computer, dictation, editors_elsewhere, elsewhere,
    freed, pages, quiet, window_host, window_icon, window_size, workspace_updates, zoom,
};
use althar_shell::quit::{LastClosed, last_closed_does};
use althar_shell::runtime::ToRuntime;
use althar_shell::services::packaged;
use althar_window::host::Hosted;

/// A window that can't be drawn so soon after it couldn't isn't tried the same way again.
const BROKE_AGAIN: Duration = Duration::from_secs(60);

/// Tells the specs' driver, which names a window as it was made, that it was made again.
pub(crate) fn made_again(before: &Entity<WindowView>, since: &Entity<WindowView>) {
    #[cfg(feature = "test-hooks")]
    crate::hooks::made_again(before, since);
    #[cfg(not(feature = "test-hooks"))]
    let _ = (before, since);
}

/// One of Althar's OS windows.
#[derive(Clone)]
pub(crate) struct OsWindow {
    pub handle: AnyWindowHandle,
    /// The windows it holds, one of them shown.
    pub frame: Entity<Frame>,
}

impl OsWindow {
    /// Each window it holds, by its workspace.
    pub fn views(&self, cx: &App) -> Vec<(String, Entity<WindowView>)> {
        let frame = self.frame.read(cx);
        frame
            .ids()
            .into_iter()
            .filter_map(|id| frame.window(&id).cloned().map(|view| (id, view)))
            .collect()
    }

    fn shown(&self, cx: &App) -> (String, Entity<WindowView>) {
        let frame = self.frame.read(cx);
        (frame.shown_id().to_owned(), frame.shown().clone())
    }
}

/// What is done with this computer's window once it is open.
type Then = Box<dyn FnOnce(&Entity<WindowView>, &mut App)>;

/// Althar's windows, as the shell keeps them.
#[derive(Default)]
pub(crate) struct Windows {
    /// The OS windows open, in the order each last had the focus.
    open: RefCell<Vec<OsWindow>>,
    /// Which workspaces' windows share a place, and how each stands there.
    places: RefCell<WindowPlaces<String>>,
    /// The OS window in front, while one of Althar's is.
    active: Cell<Option<WindowId>>,
    /// When a window last couldn't be drawn.
    broke: Cell<Option<Instant>>,
    /// Workspaces whose OS window is opening: asked for again meanwhile, none opens twice.
    opening: RefCell<Vec<String>>,
    /// What waits for this computer's window to be open.
    once_here: RefCell<Vec<Then>>,
}

impl Shell {
    /// Althar's OS windows open now, the last in front last.
    pub(crate) fn os_windows(&self) -> Vec<OsWindow> {
        self.windows.open.borrow().clone()
    }

    /// Althar's window in front, else the one that was last.
    pub(crate) fn front(&self, cx: &App) -> Option<OsWindow> {
        let open = self.windows.open.borrow();
        let active = cx.active_window();
        (open.iter().find(|one| Some(one.handle) == active))
            .or(open.last())
            .cloned()
    }

    /// The OS window that holds a workspace's window, shown or parked.
    pub(crate) fn holding(&self, id: &str, cx: &App) -> Option<OsWindow> {
        (self.windows.open.borrow().iter())
            .find(|one| one.frame.read(cx).window(id).is_some())
            .cloned()
    }

    /// A workspace's window, where there is one.
    pub(crate) fn view_of(&self, id: &str, cx: &App) -> Option<Entity<WindowView>> {
        let window = self.holding(id, cx)?;
        window.frame.read(cx).window(id).cloned()
    }

    /// The window on show in the OS window in front.
    pub(crate) fn shown(&self, cx: &App) -> Option<(String, Entity<WindowView>)> {
        self.front(cx).map(|window| window.shown(cx))
    }

    /// Does `then` with this computer's window: now where it is open, else once it is.
    pub(crate) fn on_here(
        &self,
        then: impl FnOnce(&Entity<WindowView>, &mut App) + 'static,
        cx: &mut App,
    ) {
        match self.view_of(HERE, cx) {
            Some(view) => then(&view, cx),
            None => self.windows.once_here.borrow_mut().push(Box::new(then)),
        }
    }

    /// Althar's icon clicked on the Dock: with no window open, one opens, whatever panel round the notch is.
    pub(crate) fn reopened(self: &Rc<Shell>, cx: &mut App) {
        if self.windows.open.borrow().is_empty() && !self.quitting.get() {
            self.open_here(cx);
        }
    }

    /// Opens an OS window on this computer's workspace, centred; none where one is opening.
    pub(crate) fn open_here(self: &Rc<Shell>, cx: &mut App) {
        // 1280×840, never smaller than 880×600, as Electron's opens (althar_shell::windows).
        let (width, height) = window_size().unwrap_or(OPENS_AT);
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        self.open_on(HERE, WindowWorkspace::Local, bounds, cx);
    }

    /// Opens an OS window on a workspace, with the window it has already where there is one.
    fn open_on(
        self: &Rc<Shell>,
        id: &str,
        workspace: WindowWorkspace,
        bounds: Bounds<Pixels>,
        cx: &mut App,
    ) {
        if self.windows.opening.borrow().iter().any(|one| one == id) {
            return;
        }
        self.set_up_windows(cx);
        // Parked in another's place: it leaves it, as it was, for its own.
        let kept = self.holding(id, cx).and_then(|window| {
            window.frame.update(cx, |frame, cx| {
                let view = frame.close(id);
                cx.notify();
                view
            })
        });
        let view = match kept {
            Some(view) => {
                view.update(cx, |view, cx| view.set_parked(false, cx));
                view
            }
            None => match self.window_on(id, workspace, cx) {
                Ok(view) => view,
                Err(why) => {
                    eprintln!("a workspace's window couldn't follow it: {why}");
                    return;
                }
            },
        };
        self.windows.places.borrow_mut().apart(&id.to_owned());
        let frame = cx.new(|_| Frame::new(id.to_owned(), view));
        self.open_frame(id, frame, WindowBounds::Windowed(bounds), cx);
    }

    /// Opens an OS window on the windows `frame` holds, the one on `id` shown.
    fn open_frame(
        self: &Rc<Shell>,
        id: &str,
        frame: Entity<Frame>,
        bounds: WindowBounds,
        cx: &mut App,
    ) {
        self.windows.opening.borrow_mut().push(id.to_owned());
        let dressed = self.chrome.now();
        let (titlebar, decorations) =
            chrome::dress(&dressed, words().kit.chrome.project_tabs.althar.to_owned());
        let framed = decorations == gpui_kit::WindowDecorations::Server;
        // Beside no other, it stands where its system centres a window.
        let centred = bounds == WindowBounds::centered(None, bounds.get_bounds().size, cx);
        let options = WindowOptions {
            window_bounds: Some(bounds),
            window_min_size: Some(size(px(SMALLEST.0), px(SMALLEST.1))),
            titlebar: Some(titlebar),
            app_id: Some(althar_shell::desktop_id().into()),
            // Its frame, or none, as the desktop has it (chrome.rs).
            window_decorations: Some(decorations),
            // Althar's icon for the desktop, at the size X11's property takes (Electron's `windowIcon`).
            icon: window_icon(),
            focus: !quiet::on(),
            ..Default::default()
        };
        let shell = self.clone();
        let launch = self.services.launch().clone();
        let log = self.services.log().clone();
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            let made = window.window_handle().window_id().as_u64();
            launch.mark("renderer-entry", None, Some(made));
            quiet::clear(window);
            if centred {
                chrome::centre(window);
            }
            slow_frames::watch(log, window, cx);
            window.on_next_frame(|_, _| println!("first frame"));
            if !framed {
                chrome::without_frame(window);
            }
            // In front as it opens, until the system says otherwise.
            shell
                .windows
                .active
                .set(Some(window.window_handle().window_id()));
            // The OS window draws the window shown among those it holds: a workspace's window parked behind another
            // stays alive in it, as GPUI can't hide or move an OS window once open.
            let activated = shell.clone();
            frame.update(cx, |_, cx| {
                cx.observe_window_activation(window, move |frame: &mut Frame, window, cx| {
                    let active = window.is_window_active();
                    if active {
                        activated.services.usage().window_opened();
                        frame.shown().read(cx).came_forward(cx);
                    } else {
                        freed::once_settled(cx);
                    }
                    let (shell, id) = (activated.clone(), window.window_handle().window_id());
                    // Once the window's own update is over: the edge steps aside while it is in front.
                    cx.defer(move |cx| shell.activated(id, active, cx));
                })
                .detach();
                // The system switched to dark or light: the windows follow it where the person has them do so. On Linux
                // the desktop's portal says it (`scheme_said`).
                let preferences = shell.services.preferences().clone();
                cx.observe_window_appearance(window, move |_, _, cx| {
                    if !cfg!(target_os = "linux")
                        && preferences.now().appearance == Appearance::System
                    {
                        window_host::show_appearance("system", cx);
                    }
                })
                .detach();
            });
            // Zoomed as the person chose for the workspace on show (zoom.rs).
            let zoomed = |frame: &Entity<Frame>, window: &mut gpui_kit::Window, cx: &mut App| {
                let zoom = zoom::kept(frame.read(cx).shown().read(cx).saved());
                if window.page_zoom() != zoom {
                    window.set_page_zoom(zoom, cx);
                }
            };
            zoomed(&frame, window, cx);
            window
                .observe(&frame, cx, move |frame, window, cx| {
                    zoomed(&frame, window, cx)
                })
                .detach();
            cx.new(|_| chrome::Edged::new(frame, framed))
        });
        let (shell, id) = (self.clone(), id.to_owned());
        cx.spawn(async move |cx: &mut AsyncApp| {
            let opened = opening.await;
            shell.windows.opening.borrow_mut().retain(|one| *one != id);
            match opened {
                Ok((handle, root)) => cx.update(|cx| {
                    let frame = root.read(cx).frame.clone();
                    shell.os_window_opened(OsWindow { handle, frame }, &id, cx);
                }),
                Err(error) => {
                    let said = [("error", error.to_string().into())];
                    (shell.services.log()).error("Althar's window didn't open", &said);
                    // With another open, it is seen; with none, nobody would know it runs.
                    if shell.windows.open.borrow().is_empty() {
                        (cx.background_executor())
                            .spawn(async { crate::unopened::say() })
                            .await;
                        cx.update(|cx| shell.quit(cx));
                    }
                }
            }
        })
        .detach();
    }

    /// What every window needs of the app, set as each opens, and as Althar starts at login with none.
    pub fn set_up_windows(self: &Rc<Shell>, cx: &mut App) {
        dictation::set_up(&Places::here().profile, cx);
        let (opens, asks) = (self.clone(), self.clone());
        let log = self.services.log().clone();
        computer::set_up(
            move |thread, cx| {
                let thread = thread.to_owned();
                opens.forward_here(cx);
                opens.on_here(
                    move |view, cx| view.update(cx, |view, cx| view.go_to_asking(&thread, cx)),
                    cx,
                );
            },
            move |cx| !asks.quitting.get() && asks.view_of(HERE, cx).is_some(),
            move || {
                #[cfg(target_os = "linux")]
                crate::hotkey::ask_the_desktop(&log);
                #[cfg(not(target_os = "linux"))]
                let _ = &log;
            },
            cx,
        );
        let elsewhere = self.elsewhere.clone();
        let async_cx = cx.to_async();
        let editors = move |id: &str| {
            let one = elsewhere.saved_of(id)?;
            Some(Rc::new(editors_elsewhere::AppEditorsElsewhere {
                reach: one.reach,
                cx: async_cx.clone(),
            }) as Rc<dyn WorkspaceEditors>)
        };
        set_editors_elsewhere(editors, cx);
        // A link pressed opens in the browser, as the window it is in may: over https, or on this computer; one on a
        // workspace elsewhere only what the web reaches (Electron's `setWindowOpenHandler`).
        let opens = |address: &str, cx: &mut App| {
            if althar_window::views::host(cx).open_preview(address, cx) {
                return;
            }
            if let Some(address) = outside_address(address) {
                althar_window::views::host(cx).open_page(&address);
            }
        };
        althar_kit::links::opened_by(opens, cx);
        // What a page's pane sends out has been judged there, a page of the network's or a workspace's own among it; and is
        // here again, as what says it is a page's process: a web page's address, and nothing else, whoever says it.
        let outside = |address: &str, _: &mut App| {
            crate::window_host::browse(althar_web::addresses::outside_of(address));
        };
        althar_kit::links::outside_by(outside, cx);
        let elsewhere = self.elsewhere.clone();
        let updates = move |id: &str| {
            elsewhere.owner_of(id)?;
            Some(Rc::new(workspace_updates::UpdatesOf {
                id: id.to_owned(),
                elsewhere: elsewhere.clone(),
            }) as Rc<dyn UpdateHost>)
        };
        set_update_hosts(updates, cx);
        if !cx.has_global::<pages::Pages>() {
            pages::set_up(&Places::here().profile, cx);
            pages::reach_through(self.here.runtime().clone());
        }
    }

    /// Makes a workspace's window, following it from now.
    fn window_on(
        self: &Rc<Shell>,
        id: &str,
        workspace: WindowWorkspace,
        cx: &mut App,
    ) -> Result<Entity<WindowView>, String> {
        // What a workspace elsewhere's window keeps is its own (its tabs, its drafts).
        let saved = match workspace.workspace() {
            Some(elsewhere) => self.saved.of_workspace(&elsewhere.workspace_id),
            None => self.saved.clone(),
        };
        let host: Hosted = match id {
            HERE => self.host.clone(),
            _ => {
                let saved = workspace.workspace();
                Rc::new(ElsewhereHost {
                    here: self.host.clone(),
                    id: id.to_owned(),
                    over_ssh: saved.is_some_and(|one| one.ssh().is_some()),
                    pictures: (self.pictures).of(saved.map(|one| one.workspace_id.clone())),
                    previews: self.previews.clone(),
                    cx: cx.to_async(),
                    elsewhere: self.elsewhere.clone(),
                })
            }
        };
        if self.elsewhere.owner_of(id).is_none() {
            self.elsewhere.made(id, workspace)?;
        }
        let view = cx.new(|cx| {
            WindowView::new(
                id,
                self.workspaces.clone(),
                saved,
                host,
                self.stores.clone(),
                cx,
            )
        });
        let bar = chrome::window_chrome(&self.chrome.now());
        let asked = self.clone();
        view.update(cx, |view, cx| {
            view.set_chrome(bar, cx);
            view.on_workspaces_menu(asked.workspaces_menu());
            view.on_ask(move |ask, cx| asked.ask(ask, cx));
            view.on_used(freed::once_settled);
            view.on_drawn(freed::once_drawn);
            if id == HERE {
                // The runtime's background work and the first look for updates wait for it.
                let services = self.services.clone();
                view.on_first_screen(move |cx| {
                    services.first_screen();
                    freed::once_settled(cx);
                });
                return;
            }
            let elsewhere = self.elsewhere.clone();
            view.on_elsewhere(move |id| elsewhere.saved_of(id));
            let shell = self.clone();
            let async_cx = cx.to_async();
            view.on_tools_here(move |id| shell.tools_here(id, &async_cx));
            view.go(Place::on(id.to_owned(), At::Home { chat: None }), cx);
        });
        // What it reads of its workspace's projects is told as it changes.
        let (shell, on) = (self.clone(), id.to_owned());
        cx.observe(&view, move |view, cx| shell.report_of(&on, &view, cx))
            .detach();
        let (shell, on) = (self.clone(), id.to_owned());
        cx.subscribe(&view, move |view, _: &ProjectsMoved, cx| {
            shell.report_of(&on, &view, cx);
        })
        .detach();
        Ok(view)
    }

    /// Makes a workspace's window again from what it kept, where it was or at `place`, as a page's reload does.
    pub(crate) fn remake(
        self: &Rc<Shell>,
        id: &str,
        place: Option<At>,
        cx: &mut App,
    ) -> Result<Entity<WindowView>, String> {
        let window = self.holding(id, cx).ok_or("no window is on it")?;
        let view = self.window_again(id, &window.frame, place, cx)?;
        if id == HERE {
            pages::show_beside(view.clone(), cx);
            pages::open_from(&view, self.services.preferences().clone(), cx);
        }
        Ok(view)
    }

    /// The window on `id` made again in the `frame` that holds it.
    fn window_again(
        self: &Rc<Shell>,
        id: &str,
        frame: &Entity<Frame>,
        place: Option<At>,
        cx: &mut App,
    ) -> Result<Entity<WindowView>, String> {
        let workspace = match id {
            HERE => WindowWorkspace::Local,
            _ => {
                let saved = self.elsewhere.controller().list()?;
                let saved = saved.into_iter().find(|one| one.id == id);
                WindowWorkspace::of(saved.ok_or("this computer doesn't have it")?)
            }
        };
        let view = self.window_on(id, workspace, cx)?;
        let before = frame.read(cx).window(id).cloned();
        let at = match place {
            Some(place) => Some(Place::on(id.to_owned(), place)),
            None => before.map(|before| before.read(cx).navigator().asked().clone()),
        };
        if let Some(at) = at {
            view.update(cx, |view, cx| view.go(at, cx));
        }
        frame.update(cx, |frame, cx| frame.replace(id, view.clone(), cx));
        Ok(view)
    }

    /// Althar's own code failed in a window. A press that did is over, and the window stands as it left it, as a page does
    /// after an error in a handler of it. One that couldn't be drawn closes, and opens again where it stood, on what it
    /// showed; where that can't be drawn either, it says so, and what it was on is left for Home. What the person typed is in
    /// their drafts, and the runtime and the other windows go on.
    pub(crate) fn panicked(self: &Rc<Shell>, panicked: Panicked, cx: &mut App) {
        if !panicked.drawing {
            return;
        }
        althar_kit::panicked::out_of_every_part(cx);
        let gone = {
            let mut open = self.windows.open.borrow_mut();
            let at = open.iter().position(|one| one.handle == panicked.window);
            at.map(|at| open.remove(at))
        };
        let Some(OsWindow { frame, .. }) = gone.filter(|_| !self.quitting.get()) else {
            return;
        };
        let now = cx.background_executor().now();
        let again = (self.windows.broke.replace(Some(now)))
            .is_some_and(|last| now.duration_since(last) < BROKE_AGAIN);
        self.services
            .log()
            .error("A window couldn't be drawn", &[("again", again.into())]);
        let made = panicked.window.window_id().as_u64();
        self.services.reports().window_gone(made);
        if self.windows.active.get() == Some(panicked.window.window_id()) {
            self.windows.active.set(None);
        }
        let id = frame.read(cx).shown_id().to_owned();
        // A dialog over it may be what couldn't be: it goes.
        frame.update(cx, |frame, cx| frame.show_over(None, cx));
        let before = frame.read(cx).shown().clone();
        match self.window_again(&id, &frame, None, cx) {
            Ok(view) => {
                made_again(&before, &view);
                if again {
                    view.update(cx, |view, cx| view.break_down(cx));
                }
            }
            Err(why) => {
                let said = [("error", why.into())];
                (self.services.log()).error("A window wasn't made again", &said);
            }
        }
        self.open_frame(&id, frame, panicked.bounds, cx);
    }

    /// Whether a window that couldn't be drawn is on its way back.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn opens_again(&self) -> bool {
        self.windows.broke.get().is_some() && !self.windows.opening.borrow().is_empty()
    }

    /// The person's new language, as Settings keeps it: the menu says it at once, the runtime is told, and every window
    /// is made again in it, where it was (Electron's `changeLanguage`).
    pub(crate) fn change_language(self: &Rc<Shell>, setting: &str, cx: &mut App) {
        let locale = crate::put_in_use(setting);
        crate::menus::say(packaged(), !packaged(), cx);
        self.here.runtime().post(ToRuntime::Language {
            locale: locale.to_owned(),
        });
        for window in self.os_windows() {
            for (id, before) in window.views(cx) {
                match self.remake(&id, None, cx) {
                    Ok(since) => made_again(&before, &since),
                    Err(why) => eprintln!("a window wasn't made again in the new language: {why}"),
                }
            }
        }
        cx.refresh_windows();
    }

    /// An OS window has opened on a workspace: what waited for it is done.
    fn os_window_opened(self: &Rc<Shell>, window: OsWindow, id: &str, cx: &mut App) {
        self.windows.open.borrow_mut().push(window.clone());
        self.services.usage().window_opened();
        self.count_windows();
        self.refocus(cx);
        if let Some(token) = althar_shell::activation::take()
            && !quiet::on()
        {
            let _ = (window.handle).update(cx, |_, window, _| window.activate_window_with(token));
        }
        let view = window.frame.read(cx).shown().clone();
        if id == HERE {
            pages::show_beside(view.clone(), cx);
            pages::open_from(&view, self.services.preferences().clone(), cx);
            // The runtime may have been ready before there were pages to ask of.
            pages::look_for_settled(self.services.clone());
            crate::engine_ahead::watch(&view, self.services.clone(), cx);
        }
        // Quit's question, if it waited for this window, is asked in it now.
        let waiting = self.waiting_ask.borrow_mut().take();
        if let Some((asked, answered)) = waiting {
            ask_quit_in(&view, &asked, answered, cx);
        }
        // Links held until there was a window go to it now.
        let held = self.links.borrow_mut().windows_open();
        for does in held {
            self.link_does(does, cx);
        }
        if id == HERE {
            let once = self.windows.once_here.take();
            for then in once {
                then(&view, cx);
            }
        }
    }

    /// How many of Althar's windows are open, for quitting, which reads it from a thread of its own.
    fn count_windows(&self) {
        let count = self.windows.open.borrow().len();
        (self.app_quit.windows).store(count, std::sync::atomic::Ordering::SeqCst);
    }

    /// An OS window came to the front, or left it.
    fn activated(self: &Rc<Shell>, id: WindowId, active: bool, cx: &mut App) {
        if active {
            self.windows.active.set(Some(id));
            // The last in front is last.
            let mut open = self.windows.open.borrow_mut();
            if let Some(at) = open.iter().position(|one| one.handle.window_id() == id) {
                let window = open.remove(at);
                open.push(window);
            }
        } else if self.windows.active.get() == Some(id) {
            self.windows.active.set(None);
        }
        self.refocus(cx);
        let front = self.windows.active.get().is_some();
        if let Some(edge) = self.edge.borrow().clone() {
            edge.front(front, cx);
        }
    }

    /// Says which workspace the window in front is on, for attention: what shows already isn't notified of.
    fn refocus(&self, cx: &App) {
        let active = self.windows.active.get();
        let open = self.windows.open.borrow();
        let focused = open
            .iter()
            .find(|one| Some(one.handle.window_id()) == active)
            .map(|window| attention_of(window.frame.read(cx).shown_id()));
        self.window_hooks.focused(focused);
    }

    /// Hands `to` the place `from` has: `to` shows where `from` was, parked behind it, still on its workspace. Where
    /// `from` is parked itself, the place is the window shown there.
    fn swap(self: &Rc<Shell>, from: &str, to: &str, cx: &mut App) {
        let (from, to) = (from.to_owned(), to.to_owned());
        let shown = {
            let mut places = self.windows.places.borrow_mut();
            let shown = if places.is_parked(&from) {
                places.shown_by(&from).unwrap_or(from)
            } else {
                from
            };
            places.shown(&to, Some(&shown));
            shown
        };
        let Some(place) = self.holding(&shown, cx) else {
            return;
        };
        // Parked in another OS window: it comes to this one.
        if let Some(other) = self.holding(&to, cx)
            && other.handle != place.handle
        {
            let view = other.frame.update(cx, |frame, _| frame.close(&to));
            if let Some(view) = view {
                place
                    .frame
                    .update(cx, |frame, cx| frame.park(&to, view, cx));
            }
        }
        place.frame.update(cx, |frame, cx| frame.show(&to, cx));
        self.refocus(cx);
    }

    /// Back from a workspace's window to the one parked behind it; with none, opened apart, it closes.
    pub(crate) fn go_back(self: &Rc<Shell>, from: &str, cx: &mut App) {
        let behind = (self.windows.places.borrow()).behind(&from.to_owned());
        match behind {
            Some(behind) => self.swap(from, &behind, cx),
            None => {
                if let Some(window) = self.holding(from, cx) {
                    // Once the press that asked is over.
                    cx.defer(move |cx| {
                        let _ = (window.handle).update(cx, |_, window, _| window.remove_window());
                    });
                }
            }
        }
    }

    /// Brings a workspace's window forward; parked, it takes its place back from the window shown there.
    pub(crate) fn reveal(self: &Rc<Shell>, id: &str, cx: &mut App) {
        let id = id.to_owned();
        let shown = {
            let mut places = self.windows.places.borrow_mut();
            if places.is_coming(&id) {
                // The latest pick there, to show once the picks with it are heard.
                places.ask(&id, None);
                None
            } else if places.is_parked(&id) {
                places.shown_by(&id)
            } else {
                None
            }
        };
        if let Some(shown) = shown {
            self.swap(&shown, &id, cx);
        }
        if let Some(window) = self.holding(&id, cx) {
            self.bring_forward(&window, cx);
        }
    }

    fn bring_forward(&self, window: &OsWindow, cx: &mut App) {
        #[cfg(feature = "test-hooks")]
        hooks::came_forward();
        if !quiet::on() {
            // By the click it comes forward for, where that was on something of the desktop's.
            let token = althar_shell::activation::take();
            let _ = (window.handle).update(cx, |_, window, _| match token {
                Some(token) => window.activate_window_with(token),
                None => window.activate_window(),
            });
        }
        quiet::activate(cx);
    }

    /// Brings this computer's window forward, out from behind another workspace's where it is parked, or opens one.
    pub(crate) fn forward_here(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        if self.holding(HERE, cx).is_some() {
            return self.reveal(HERE, cx);
        }
        #[cfg(feature = "test-hooks")]
        hooks::came_forward();
        self.open_here(cx);
        quiet::activate(cx);
    }

    /// Brings Althar's window forward as it is, on whatever workspace it is on, from wherever the person is, opened
    /// again where it was closed.
    pub(crate) fn forward(self: &Rc<Shell>, cx: &mut App) {
        if self.quitting.get() {
            return;
        }
        match self.front(cx) {
            Some(window) => self.bring_forward(&window, cx),
            None => self.forward_here(cx),
        }
    }

    /// A workspace opened, as the person asked (Electron's `openWorkspace`): its window shown in the place of the one
    /// that asked, made the first time; brought forward where it shows in another OS window already; or `apart`, in one
    /// of its own. On its home, the project asked for, or New project.
    pub(crate) fn opened(self: &Rc<Shell>, opening: Opening, cx: &mut App) {
        let id = elsewhere::id_of(&opening);
        let asking = (self.elsewhere.window_of(opening.from))
            .filter(|asking| self.holding(asking, cx).is_some());
        // Manage workspaces, or the dialog it was connected in, asked for it: over once its window shows.
        if let Some(asking) = &asking {
            self.manage(asking, false, cx);
        }
        let apart = opening.apart || asking.is_none();
        let beside = asking
            .as_deref()
            .and_then(|asking| self.holding(asking, cx));
        let bounds = |cx: &mut App| {
            let from = beside.as_ref().and_then(|window| {
                (window.handle)
                    .update(cx, |_, window, _| window.window_bounds().get_bounds())
                    .ok()
            });
            match from {
                Some(from) => Bounds {
                    origin: from.origin + point(px(BESIDE), px(BESIDE)),
                    size: from.size,
                },
                None => Bounds::centered(None, size(px(OPENS_AT.0), px(OPENS_AT.1)), cx),
            }
        };
        let (parked, coming) = {
            let places = self.windows.places.borrow();
            (places.is_parked(&id), places.is_coming(&id))
        };
        match (self.holding(&id, cx), asking) {
            (Some(_), Some(asking)) if asking == id && !coming && !parked => {
                self.windows.places.borrow_mut().overtake(&asking);
            }
            // A window of its own, out from where it is parked or coming.
            (Some(_), _) if apart && (parked || coming) => {
                let bounds = bounds(cx);
                self.open_on(&id, opening.workspace.clone(), bounds, cx);
            }
            // Coming still: the latest pick where it was asked from.
            (Some(held), Some(asking)) if coming => {
                self.windows.places.borrow_mut().ask(&id, Some(&asking));
                if let Some(place) = self.holding(&asking, cx)
                    && place.handle != held.handle
                    && let Some(view) = held.frame.update(cx, |frame, _| frame.close(&id))
                {
                    place
                        .frame
                        .update(cx, |frame, cx| frame.park(&id, view, cx));
                }
            }
            (Some(_), Some(asking)) if parked => self.swap(&asking, &id, cx),
            // Shown in another OS window: it comes forward, and a workspace still coming where it was asked from is
            // overtaken.
            (Some(window), asking) => {
                if let Some(asking) = asking.filter(|_| !apart) {
                    self.windows.places.borrow_mut().overtake(&asking);
                }
                self.bring_forward(&window, cx);
            }
            (None, Some(asking)) if !apart => {
                let Some(place) = self.holding(&asking, cx) else {
                    return;
                };
                let view = match self.window_on(&id, opening.workspace.clone(), cx) {
                    Ok(view) => view,
                    Err(why) => {
                        eprintln!("a workspace's window couldn't follow it: {why}");
                        return;
                    }
                };
                place
                    .frame
                    .update(cx, |frame, cx| frame.park(&id, view, cx));
                (self.windows.places.borrow_mut()).add(&id, Some(&asking));
                let (shell, id) = (self.clone(), id.clone());
                // A turn later: picks made with this one are heard first.
                cx.spawn(async move |cx: &mut AsyncApp| cx.update(|cx| shell.ready(&id, cx)))
                    .detach();
            }
            (None, _) => {
                let bounds = bounds(cx);
                self.open_on(&id, opening.workspace.clone(), bounds, cx);
            }
        }
        self.tell(&id, opening, cx);
    }

    /// A window coming is ready: the place is its own where it is still the latest pick there; overtaken, it waits
    /// parked.
    fn ready(self: &Rc<Shell>, id: &str, cx: &mut App) {
        let from = (self.windows.places.borrow_mut()).ready(&id.to_owned());
        if let Some(from) = from {
            self.swap(&from, id, cx);
        }
    }

    /// Has a workspace's window, once it is open, go where its opening asked.
    fn tell(self: &Rc<Shell>, id: &str, opening: Opening, cx: &mut App) {
        let (project, fresh, folder) = (opening.project_id, opening.fresh, opening.folder);
        if project.is_none() && !fresh {
            return;
        }
        let id = id.to_owned();
        let goes = {
            let id = id.clone();
            move |view: &Entity<WindowView>, cx: &mut App| {
                view.update(cx, |view, cx| {
                    if let Some(project_id) = project {
                        let at = At::Project {
                            project_id,
                            search: Default::default(),
                        };
                        view.go(Place::on(id, at), cx);
                    }
                    match folder {
                        Some(folder) => view.new_project_with(folder, cx),
                        None if fresh => view.new_project(cx),
                        None => {}
                    }
                })
            }
        };
        match self.view_of(&id, cx) {
            Some(view) => goes(&view, cx),
            // Its OS window opens still: a turn later it is there.
            None => {
                let shell = self.clone();
                cx.spawn(async move |cx: &mut AsyncApp| {
                    while shell.windows.opening.borrow().contains(&id) {
                        (cx.background_executor())
                            .timer(std::time::Duration::from_millis(10))
                            .await;
                    }
                    cx.update(|cx| {
                        if let Some(view) = shell.view_of(&id, cx) {
                            goes(&view, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// A window closed: where it was one of Althar's, every workspace it held goes with it. The last one does as
    /// closing it does in Electron's main (`althar_shell::quit`): on a Mac nothing; elsewhere it stays in the tray where
    /// its mark is, saying so the first time, carries on where the person keeps Althar working in the background, and
    /// otherwise quits, asking first while work runs.
    pub(crate) fn closed(self: &Rc<Shell>, cx: &mut App) {
        let there = cx.windows();
        let gone: Vec<OsWindow> = {
            let mut open = self.windows.open.borrow_mut();
            let (kept, gone) = (open.drain(..)).partition(|one| there.contains(&one.handle));
            *open = kept;
            gone
        };
        // What closed was another: the tray's sheet.
        if gone.is_empty() {
            return;
        }
        // Counted before a question asked in it is a cancel: with no window left, one may come back.
        self.count_windows();
        // With Quit's question in the last one, that is a Cancel, which brings a window back where nothing else keeps
        // Althar in reach.
        let asked = self.windows.open.borrow().is_empty() && self.quit_state.window_closed();
        let quitting = self.quitting.get();
        for window in &gone {
            let id = window.handle.window_id().as_u64();
            self.services.reports().window_gone(id);
            if self.windows.active.get() == Some(window.handle.window_id()) {
                self.windows.active.set(None);
            }
            for (id, view) in window.views(cx) {
                self.windows.places.borrow_mut().gone(&id);
                view.read(cx).gone(cx);
                self.reported.borrow_mut().remove(&id);
                self.previews.closed(&id, cx);
                if !quitting {
                    self.elsewhere.closed(&id);
                }
            }
        }
        if quitting {
            return;
        }
        self.refocus(cx);
        if let Some(edge) = self.edge.borrow().clone() {
            edge.front(self.windows.active.get().is_some(), cx);
        }
        if !self.windows.open.borrow().is_empty() {
            return;
        }
        computer::stop(words().main.processes.computer.window_closed);
        // With no window left to draw, the background work starts all the same (Electron's `window-all-closed`).
        self.services.launch().first_screen();
        // Another is on its way, asked for as this one went: Althar isn't left without one.
        if !self.windows.opening.borrow().is_empty() {
            return;
        }
        pages::window_closed();
        if asked {
            return;
        }
        if !self.quit_testing.without_asking {
            self.quit_state.last_closed();
            return;
        }
        // The tests' quiet quitting: as a person's, with nothing asked or said.
        let edge = self.edge.borrow().clone();
        let tray = edge.is_some_and(|edge| edge.in_tray());
        let keeping_on = self.services.preferences().now().keep_working_on_close;
        match last_closed_does(cfg!(target_os = "macos"), tray, keeping_on) {
            LastClosed::Quit => self.quit(cx),
            LastClosed::Stay | LastClosed::Tray => {}
        }
    }
}

/// A workspace as attention names it: this computer's `local`, another by the id it is saved under.
fn attention_of(id: &str) -> String {
    if id == HERE {
        ATTENTION_HERE.to_owned()
    } else {
        id.to_owned()
    }
}
