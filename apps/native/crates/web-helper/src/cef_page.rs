//! One page's handlers: what CEF tells the helper of a page, passed on to the window as lines, and its frames painted
//! into the page's shared mapping.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use althar_web::addresses::sign_in_of;
use althar_web::frames::{Frames, SLOTS};
use althar_web::protocol::{FromHelper, PageId, Purpose};
use althar_web::tunnels::Way;
use cef::*;

use crate::dragging::{self, Drag, Fell};
use crate::{pages, say};

/// The system's own cursor, which the helper never looks at: CEF names its type on Linux and Windows, and hands a bare
/// pointer on macOS.
#[cfg(target_os = "macos")]
type CursorHandle = *mut u8;

/// A permission's bit among those a page asked for: CEF's flags are unsigned on Linux and macOS, signed on Windows.
#[cfg(not(windows))]
fn bit(raw: u32) -> u32 {
    raw
}
#[cfg(windows)]
fn bit(raw: i32) -> u32 {
    raw as u32
}

/// What a page's size is, and where its frames go.
pub struct View {
    /// In points.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub frames: Option<Frames>,
    /// The slot the next frame goes in.
    pub slot: u32,
    /// The page's last frame as Chromium painted it, kept to lay a popup over: its width, height and pixels.
    pub last: Option<(u32, u32, Vec<u8>)>,
    /// A `<select>`'s list while it shows: where it is in points, and its pixels once painted.
    pub popup: Option<Popup>,
    /// What is dragged from the page, drawn under the pointer.
    pub dragged: Option<Floating>,
}

/// A popup Chromium paints apart from the page.
pub struct Popup {
    pub rect: Rect,
    pub pixels: Option<(u32, u32, Vec<u8>)>,
}

/// A picture that goes with the pointer: its pixels, blue first, their colour multiplied by their alpha.
pub struct Floating {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Where the pointer holds it, in points from its corner.
    pub grip: (i32, i32),
    /// Where the pointer is in the page, in points, while it is over it.
    pub at: Option<(i32, i32)>,
}

impl View {
    /// The page's last frame with the popup and what is dragged over it, into the next slot; the slot it went in, where it did.
    fn draw(&mut self) -> Option<(u32, u32, u32)> {
        let (width, height, pixels) = self.last.as_ref()?;
        let (width, height) = (*width, *height);
        let scaled = |points: i32| (points as f32 * self.scale).round() as i32;
        let mut pixels = std::borrow::Cow::Borrowed(pixels.as_slice());
        if let Some((popup, (top_width, top_height, top))) = self
            .popup
            .as_ref()
            .and_then(|popup| popup.pixels.as_ref().map(|p| (popup, p)))
        {
            althar_web::frames::composite(
                pixels.to_mut(),
                width,
                height,
                top,
                *top_width,
                *top_height,
                scaled(popup.rect.x),
                scaled(popup.rect.y),
            );
        }
        if let Some((dragged, at)) = self
            .dragged
            .as_ref()
            .and_then(|dragged| dragged.at.map(|at| (dragged, at)))
        {
            althar_web::frames::blend(
                pixels.to_mut(),
                (width, height),
                &dragged.pixels,
                (dragged.width, dragged.height),
                (scaled(at.0 - dragged.grip.0), scaled(at.1 - dragged.grip.1)),
            );
        }
        let slot = self.slot;
        let frames = self.frames.as_ref()?;
        if frames.paint(slot, width, height, &pixels, width as usize * 4) {
            self.slot = (slot + 1) % SLOTS;
            Some((slot, width, height))
        } else {
            None
        }
    }
}

/// What a page's handlers share.
pub struct Shared {
    pub page: PageId,
    pub purpose: Purpose,
    /// The ports of Althar's own listeners, which no request may reach.
    pub listening: Vec<u16>,
    /// For a shot, the only origins its frames may be at.
    pub allowed: Vec<String>,
    pub view: Mutex<View>,
    /// The dialog the page shows, held until it is answered.
    pub dialog: Mutex<Option<Held<JsdialogCallback>>>,
    /// The file picker the page asked for, held until the person chooses.
    pub choosing: Mutex<Option<Held<FileDialogCallback>>>,
    /// The mouse's buttons held on the page, as CEF's flags say them.
    pub buttons: AtomicU32,
    /// What is dragged over the page, and what fell on it last.
    pub drag: Mutex<Option<Drag>>,
    pub fell: Mutex<Option<Fell>>,
    /// The tunnels to runs on workers the page opened, and the host Althar sent it to, while it is going there.
    pub ways: Mutex<Vec<Way>>,
    pub sent: Mutex<Option<(String, Instant)>>,
    /// Althar moved the page itself (the bar's back, forward and reload), until the move sets out: the page's own
    /// `history.back()` looks the same to CEF, and is nobody's but the page's.
    pub moved: AtomicBool,
    /// The page asked for a window, and goes there itself instead: what sets out next is its own, though CEF says it is asked
    /// for as Althar's are.
    pub popped: AtomicBool,
    /// Its last load failed, until it sets out again: what Chrome shows in its place, which loads as a page does and is
    /// titled as one, is none, and is drawn as none.
    pub failed: AtomicBool,
    /// It makes no sound, whatever the others do.
    pub muted: AtomicBool,
    /// The address the page's last navigation set out for, before any redirect, and the one its document stands at.
    pub setting_out: Mutex<String>,
    pub stands_at: Mutex<String>,
    /// An agent is at work on it: it is left though it asks to stay.
    pub working: AtomicBool,
}

/// How long a page Althar sent on is taken to be going there (`workerTunnels.ts`'s `SENT_FOR`).
const SENT_FOR: Duration = Duration::from_secs(30);

/// A CEF object held across threads: CEF's ref-counted callbacks may be called from any thread.
pub struct Held<T>(pub T);
// SAFETY: CEF's ref-counted callbacks are thread-safe; one is only called, never shared mutably.
unsafe impl<T> Send for Held<T> {}

/// Every page makes no sound for now (`ToHelper::Silent`).
pub static SILENT: AtomicBool = AtomicBool::new(false);

impl Shared {
    /// Whether it is to make no sound: muted itself, or while every page is.
    pub fn quiet(&self) -> bool {
        self.muted.load(Ordering::SeqCst) || SILENT.load(Ordering::SeqCst)
    }

    /// Where Althar sent the page, or nowhere.
    pub fn send_to(&self, host: Option<String>) {
        *self
            .sent
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = host.map(|host| (host, Instant::now()));
    }

    /// The host Althar sent the page to, while it is going there: a load that never ends isn't for ever.
    pub fn sent_to(&self) -> Option<String> {
        let sent = (self.sent.lock()).unwrap_or_else(|poison| poison.into_inner());
        (sent.as_ref())
            .filter(|(_, since)| since.elapsed() < SENT_FOR)
            .map(|(host, _)| host.clone())
    }

    pub fn view(&self) -> std::sync::MutexGuard<'_, View> {
        self.view
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

/// The page's last frame drawn again with what lies over it now, and the window told.
pub fn redraw(shared: &Shared) {
    let drawn = shared.view().draw();
    if let Some((slot, width, height)) = drawn {
        say(&FromHelper::Painted {
            page: shared.page,
            slot,
            width,
            height,
        });
    }
}

fn string(value: Option<&CefString>) -> String {
    value.map(ToString::to_string).unwrap_or_default()
}

/// The URL a browser's main frame is at.
fn address_of(browser: &Browser) -> String {
    browser
        .main_frame()
        .map(|frame| CefString::from(&frame.url()).to_string())
        .unwrap_or_default()
}

/// A cursor's name in CSS, as the page asked for it.
fn css_cursor(kind: CursorType) -> &'static str {
    [
        (CursorType::HAND, "pointer"),
        (CursorType::IBEAM, "text"),
        (CursorType::VERTICALTEXT, "vertical-text"),
        (CursorType::WAIT, "wait"),
        (CursorType::PROGRESS, "progress"),
        (CursorType::CROSS, "crosshair"),
        (CursorType::HELP, "help"),
        (CursorType::EASTRESIZE, "e-resize"),
        (CursorType::WESTRESIZE, "w-resize"),
        (CursorType::NORTHRESIZE, "n-resize"),
        (CursorType::SOUTHRESIZE, "s-resize"),
        (CursorType::NORTHEASTRESIZE, "ne-resize"),
        (CursorType::NORTHWESTRESIZE, "nw-resize"),
        (CursorType::SOUTHEASTRESIZE, "se-resize"),
        (CursorType::SOUTHWESTRESIZE, "sw-resize"),
        (CursorType::NORTHSOUTHRESIZE, "ns-resize"),
        (CursorType::EASTWESTRESIZE, "ew-resize"),
        (CursorType::NORTHEASTSOUTHWESTRESIZE, "nesw-resize"),
        (CursorType::NORTHWESTSOUTHEASTRESIZE, "nwse-resize"),
        (CursorType::COLUMNRESIZE, "col-resize"),
        (CursorType::ROWRESIZE, "row-resize"),
        (CursorType::MOVE, "move"),
        (CursorType::CONTEXTMENU, "context-menu"),
        (CursorType::ALIAS, "alias"),
        (CursorType::COPY, "copy"),
        (CursorType::NODROP, "no-drop"),
        (CursorType::NOTALLOWED, "not-allowed"),
        (CursorType::GRAB, "grab"),
        (CursorType::GRABBING, "grabbing"),
        (CursorType::NONE, "none"),
    ]
    .into_iter()
    .find(|(one, _)| one.get_raw() == kind.get_raw())
    .map_or("default", |(_, name)| name)
}

wrap_accessibility_handler! {
    struct PageAccessibility {
        shared: Arc<Shared>,
    }

    impl AccessibilityHandler {
        fn on_accessibility_tree_change(&self, value: Option<&mut Value>) {
            say_accessible(self.shared.page, false, value);
        }

        fn on_accessibility_location_change(&self, value: Option<&mut Value>) {
            say_accessible(self.shared.page, true, value);
        }
    }
}

/// Passes on what Chromium says of a page for assistive technology.
fn say_accessible(page: PageId, places: bool, value: Option<&mut Value>) {
    let said = CefString::from(&write_json(value, JsonWriterOptions::default())).to_string();
    if !said.is_empty() {
        say(&FromHelper::Accessible { page, places, said });
    }
}

wrap_render_handler! {
    struct PageRender {
        shared: Arc<Shared>,
    }

    impl RenderHandler {
        fn accessibility_handler(&self) -> Option<AccessibilityHandler> {
            Some(PageAccessibility::new(self.shared.clone()))
        }

        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let view = self.shared.view();
                *rect = Rect { x: 0, y: 0, width: view.width.max(1) as i32, height: view.height.max(1) as i32 };
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, screen_info: Option<&mut ScreenInfo>) -> ::std::os::raw::c_int {
            let Some(info) = screen_info else { return 0 };
            let view = self.shared.view();
            let rect = Rect { x: 0, y: 0, width: view.width.max(1) as i32, height: view.height.max(1) as i32 };
            info.device_scale_factor = view.scale;
            info.depth = 24;
            info.depth_per_component = 8;
            info.rect = rect.clone();
            info.available_rect = rect;
            1
        }

        fn screen_point(
            &self,
            _browser: Option<&mut Browser>,
            view_x: ::std::os::raw::c_int,
            view_y: ::std::os::raw::c_int,
            screen_x: Option<&mut ::std::os::raw::c_int>,
            screen_y: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            if let (Some(x), Some(y)) = (screen_x, screen_y) {
                *x = view_x;
                *y = view_y;
                return 1;
            }
            0
        }

        fn start_dragging(
            &self,
            _browser: Option<&mut Browser>,
            drag_data: Option<&mut DragData>,
            allowed_ops: DragOperationsMask,
            _x: ::std::os::raw::c_int,
            _y: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            i32::from(dragging::start(&self.shared, drag_data, allowed_ops))
        }

        fn update_drag_cursor(&self, _browser: Option<&mut Browser>, operation: DragOperationsMask) {
            dragging::would(&self.shared, operation);
        }

        fn on_ime_composition_range_changed(
            &self,
            _browser: Option<&mut Browser>,
            _selected_range: Option<&Range>,
            character_bounds: Option<&[Rect]>,
        ) {
            // The composition's whole extent, so the input method puts its candidates beside it.
            let Some(bounds) = character_bounds.filter(|bounds| !bounds.is_empty()) else { return };
            let left = bounds.iter().map(|rect| rect.x).min().unwrap_or(0);
            let top = bounds.iter().map(|rect| rect.y).min().unwrap_or(0);
            let right = bounds.iter().map(|rect| rect.x + rect.width).max().unwrap_or(0);
            let bottom = bounds.iter().map(|rect| rect.y + rect.height).max().unwrap_or(0);
            say(&FromHelper::Caret { page: self.shared.page, x: left, y: top, width: right - left, height: bottom - top });
        }

        fn on_text_selection_changed(
            &self,
            _browser: Option<&mut Browser>,
            selected_text: Option<&CefString>,
            _selected_range: Option<&Range>,
        ) {
            let text = selected_text.map(ToString::to_string).unwrap_or_default();
            if cfg!(any(target_os = "linux", target_os = "macos")) {
                say(&FromHelper::Selected { page: self.shared.page, text });
            }
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: ::std::os::raw::c_int) {
            if crate::debugging() {
                eprintln!("althar-web-helper: page {} popup shown {show}", self.shared.page);
            }
            let mut view = self.shared.view();
            if show != 0 {
                view.popup.get_or_insert(Popup { rect: Rect::default(), pixels: None });
                return;
            }
            // Gone: the page drawn again without it.
            view.popup = None;
            if let Some((slot, width, height)) = view.draw() {
                drop(view);
                say(&FromHelper::Painted { page: self.shared.page, slot, width, height });
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let (true, Some(rect)) = (crate::debugging(), rect) {
                eprintln!("althar-web-helper: page {} popup at {},{} {}x{}", self.shared.page, rect.x, rect.y, rect.width, rect.height);
            }
            if let (Some(rect), Some(popup)) = (rect, self.shared.view().popup.as_mut()) {
                popup.rect = rect.clone();
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let (width, height) = (width as u32, height as u32);
            // SAFETY: CEF hands a BGRA buffer of `width * height` pixels, rows packed, valid for this call.
            let pixels = unsafe { std::slice::from_raw_parts(buffer, width as usize * height as usize * 4) }.to_vec();
            let mut view = self.shared.view();
            if type_.get_raw() == PaintElementType::POPUP.get_raw() {
                if crate::debugging() {
                    eprintln!("althar-web-helper: page {} popup painted {width}x{height}", self.shared.page);
                }
                match view.popup.as_mut() {
                    Some(popup) => popup.pixels = Some((width, height, pixels)),
                    None => return,
                }
            } else {
                let pixels = match self.shared.failed.load(Ordering::SeqCst) {
                    true => vec![u8::MAX; pixels.len()],
                    false => pixels,
                };
                view.last = Some((width, height, pixels));
            }
            if let Some((slot, width, height)) = view.draw() {
                drop(view);
                say(&FromHelper::Painted { page: self.shared.page, slot, width, height });
            }
        }
    }
}

wrap_display_handler! {
    struct PageDisplay {
        shared: Arc<Shared>,
    }

    impl DisplayHandler {
        /// The page's address changed: as it loads a document, and as its own script moves it within one
        /// (`history.pushState`, a `#`), which loads nothing and no navigation is asked for.
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let (Some(browser), Some(frame)) = (browser, frame) else { return };
            if frame.is_main() == 0 {
                return;
            }
            // A move come to with nothing asked for, as a page Chromium kept, is made.
            self.shared.moved.store(false, Ordering::SeqCst);
            let url = string(url);
            let before = std::mem::replace(
                &mut *self.shared.stands_at.lock().unwrap_or_else(|poison| poison.into_inner()),
                url.clone(),
            );
            let loading = browser.is_loading() != 0;
            // One that moved itself to a sign-in goes back, and the person's browser has it from where it was.
            if self.shared.purpose == Purpose::Beside && !loading && sign_in_of(&url).is_some() {
                if browser.can_go_back() != 0 {
                    browser.go_back();
                }
                let from = if before.is_empty() { url.clone() } else { before };
                say(&FromHelper::Outside { page: self.shared.page, url, from: Some(from) });
                return;
            }
            say(&FromHelper::Address {
                page: self.shared.page,
                url,
                can_back: browser.can_go_back() != 0,
                can_forward: browser.can_go_forward() != 0,
                loading,
            });
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            if self.shared.failed.load(Ordering::SeqCst) {
                return;
            }
            say(&FromHelper::Title { page: self.shared.page, title: string(title) });
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: CursorHandle,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> ::std::os::raw::c_int {
            let cursor = css_cursor(type_);
            say(&FromHelper::Cursor { page: self.shared.page, cursor: cursor.into() });
            1
        }
    }
}

wrap_load_handler! {
    struct PageLoad {
        shared: Arc<Shared>,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: ::std::os::raw::c_int,
            can_go_back: ::std::os::raw::c_int,
            can_go_forward: ::std::os::raw::c_int,
        ) {
            let Some(browser) = browser else { return };
            // Muted before it first loads, Chromium forgets it.
            if self.shared.quiet() && let Some(host) = browser.host() {
                host.set_audio_muted(1);
            }
            // Where Althar sent it has ended, however it did.
            if is_loading == 0 {
                self.shared.send_to(None);
            }
            let failed = self.shared.failed.load(Ordering::SeqCst);
            // Emptied for who reads it too, an agent or a screen reader: a page that didn't load has nothing in it.
            if failed && is_loading == 0 && let Some(frame) = browser.main_frame() {
                let empties = "document.documentElement.replaceChildren()";
                frame.execute_java_script(Some(&CefString::from(empties)), None, 0);
            }
            say(&FromHelper::Address {
                page: self.shared.page,
                url: address_of(browser),
                can_back: can_go_back != 0,
                can_forward: can_go_forward != 0,
                loading: is_loading != 0 && !failed,
            });
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let main = frame.map(|frame| frame.is_main() != 0).unwrap_or(false);
            let code = error_code.get_raw();
            // ERR_ABORTED: a load the page or the person stopped, never worth saying.
            if !main || code == -3 {
                return;
            }
            self.shared.failed.store(true, Ordering::SeqCst);
            say(&FromHelper::Failed {
                page: self.shared.page,
                url: string(failed_url),
                code,
                words: string(error_text),
            });
        }
    }
}

wrap_life_span_handler! {
    struct PageLife {
        shared: Arc<Shared>,
    }

    impl LifeSpanHandler {
        #[allow(clippy::too_many_arguments)]
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            // No page opens a window of its own (Electron's `setWindowOpenHandler` denied every one): beside a
            // conversation, a web page opens in the same view, a sign-in in the person's browser, and anything else
            // is refused (`guards.ts`'s `popUp`); a canvas's goes to the window, which sends an HTTP page outside.
            let url = string(target_url);
            match self.shared.purpose {
                Purpose::Beside => match althar_web::guards::pop_up(&url) {
                    althar_web::guards::Verdict::Go => {
                        if let Some(frame) = browser.and_then(|browser| browser.main_frame()) {
                            self.shared.popped.store(true, Ordering::SeqCst);
                            frame.load_url(Some(&CefString::from(url.as_str())));
                        }
                    }
                    althar_web::guards::Verdict::SignIn(_) => say(&FromHelper::Outside { page: self.shared.page, url, from: None }),
                    althar_web::guards::Verdict::Refuse(refusal) => {
                        say(&FromHelper::Refused { page: self.shared.page, url, why: refusal.as_str().into(), going: false })
                    }
                },
                Purpose::Canvas => say(&FromHelper::Popup { page: self.shared.page, url }),
                Purpose::Shot | Purpose::Preview => {}
            }
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            if let Some(frames) = self.shared.view().frames.take() {
                drop(frames);
            }
            pages::closed(self.shared.page);
        }
    }
}

wrap_jsdialog_handler! {
    struct PageDialogs {
        shared: Arc<Shared>,
    }

    impl JsdialogHandler {
        #[allow(clippy::too_many_arguments)]
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            // Windowless, CEF has no dialog of its own to show and dismisses it at once: held here instead until the
            // person answers it in the window or an agent does (`page_dialog`, over DevTools as Electron's did).
            let Some(callback) = callback else { return 0 };
            let raw = dialog_type.get_raw();
            let kind = if raw == JsdialogType::CONFIRM.get_raw() {
                "confirm"
            } else if raw == JsdialogType::PROMPT.get_raw() {
                "prompt"
            } else {
                "alert"
            };
            *self.shared.dialog.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(Held(callback.clone()));
            say(&FromHelper::Dialog {
                page: self.shared.page,
                kind: kind.into(),
                message: string(message_text),
                default: string(default_prompt_text),
            });
            1
        }

        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: ::std::os::raw::c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> ::std::os::raw::c_int {
            // A leave-page dialog never shows: a page an agent acts on is left, and the agent hears it; the person's own
            // leaving is the page's to stop, as in Electron's.
            let leaves = self.shared.purpose != Purpose::Beside || self.shared.working.load(Ordering::SeqCst);
            if leaves {
                say(&FromHelper::AskedToStay { page: self.shared.page });
            }
            if let Some(callback) = callback {
                callback.cont(i32::from(leaves), None);
            }
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            if self.shared.dialog.lock().unwrap_or_else(|poison| poison.into_inner()).take().is_some() {
                say(&FromHelper::DialogClosed { page: self.shared.page });
            }
        }

        fn on_dialog_closed(&self, _browser: Option<&mut Browser>) {
            if self.shared.dialog.lock().unwrap_or_else(|poison| poison.into_inner()).take().is_some() {
                say(&FromHelper::DialogClosed { page: self.shared.page });
            }
        }
    }
}

wrap_download_handler! {
    struct PageDownloads {
        shared: Arc<Shared>,
    }

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, url: Option<&CefString>, _request_method: Option<&CefString>) -> ::std::os::raw::c_int {
            // Let as far as its name, which its answer says (`on_before_download`).
            let _ = url;
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            _callback: Option<&mut BeforeDownloadCallback>,
        ) -> ::std::os::raw::c_int {
            // Never kept here: refused, and one from a web address offered to the person's browser (`guards.ts`). Not
            // handled, it is cancelled.
            let url = download_item.map(|item| CefString::from(&item.url()).to_string()).unwrap_or_default();
            let named = string(suggested_name);
            let name = if named.is_empty() { althar_web::guards::name_of(&url) } else { named };
            let offered = if self.shared.purpose == Purpose::Beside { althar_web::guards::download_offered(&url) } else { None };
            say(&FromHelper::Download { page: self.shared.page, name, offered });
            0
        }
    }
}

/// The host of the page or frame that asked for a permission, none where it has none.
fn host_asking(origin: Option<&CefString>) -> String {
    althar_web::beside::host_of(&string(origin))
}

// Forgets the refusals of what an origin asked for.
wrap_task! {
    struct Forgets {
        context: RequestContext,
        origin: String,
        asked: u32,
    }

    impl Task {
        fn execute(&self) {
            let origin = CefString::from(self.origin.as_str());
            for (kind, settings) in [
                (PermissionRequestTypes::GEOLOCATION, [ContentSettingTypes::GEOLOCATION; 2]),
                (PermissionRequestTypes::NOTIFICATIONS, [ContentSettingTypes::NOTIFICATIONS; 2]),
                (PermissionRequestTypes::CLIPBOARD, [ContentSettingTypes::CLIPBOARD_READ_WRITE; 2]),
                (PermissionRequestTypes::MIDI_SYSEX, [ContentSettingTypes::MIDI_SYSEX; 2]),
            ] {
                if self.asked & bit(kind.get_raw()) == 0 {
                    continue;
                }
                // Where Chromium keeps the location with how exact it may be, it is a value and not a plain setting.
                if kind == PermissionRequestTypes::GEOLOCATION {
                    self.context.set_website_setting(Some(&origin), Some(&origin), ContentSettingTypes::GEOLOCATION_WITH_OPTIONS, None);
                }
                for setting in settings {
                    self.context.set_content_setting(Some(&origin), Some(&origin), setting, ContentSettingValues::DEFAULT);
                }
            }
        }
    }
}

wrap_permission_handler! {
    struct PagePermissions {
        shared: Arc<Shared>,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> ::std::os::raw::c_int {
            // No page gets the camera, the microphone or the screen (guards.ts): refused, and said where it was asked.
            let has = |kind: MediaAccessPermissionTypes| requested_permissions & bit(kind.get_raw()) != 0;
            let mut types = Vec::new();
            if has(MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE) {
                types.push("video");
            }
            if has(MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE) {
                types.push("audio");
            }
            let asked = if types.is_empty() { althar_web::guards::asked_of("display-capture", &[]) } else { althar_web::guards::asked_of("media", &types) };
            if let Some(asked) = asked {
                say(&FromHelper::Asked { page: self.shared.page, what: asked.as_str().into(), host: host_asking(requesting_origin) });
            }
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self,
            browser: Option<&mut Browser>,
            _prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> ::std::os::raw::c_int {
            let has = |kind: PermissionRequestTypes| requested_permissions & bit(kind.get_raw()) != 0;
            let named = [
                (PermissionRequestTypes::GEOLOCATION, "geolocation"),
                (PermissionRequestTypes::NOTIFICATIONS, "notifications"),
                (PermissionRequestTypes::CLIPBOARD, "clipboard-read"),
                (PermissionRequestTypes::MIDI_SYSEX, "midiSysex"),
            ];
            for (kind, permission) in named {
                if has(kind)
                    && let Some(asked) = althar_web::guards::asked_of(permission, &[])
                {
                    say(&FromHelper::Asked { page: self.shared.page, what: asked.as_str().into(), host: host_asking(requesting_origin) });
                }
            }
            // A page beside a conversation, and a canvas and its frames, may read from a page this computer serves: Chromium
            // asks before one of the web reaches the computer itself or its network, where Electron doesn't. Althar's own
            // listeners are kept from a canvas all the same: nothing it connects to, a WebSocket or a worker's own among it,
            // goes past the gate (althar_web::gate).
            let near = bit(PermissionRequestTypes::LOCAL_NETWORK.get_raw())
                | bit(PermissionRequestTypes::LOOPBACK_NETWORK.get_raw());
            let near = matches!(self.shared.purpose, Purpose::Beside | Purpose::Canvas)
                && requested_permissions != 0
                && requested_permissions & !near == 0;
            if let Some(callback) = callback {
                callback.cont(if near { PermissionRequestResult::ACCEPT } else { PermissionRequestResult::DENY });
            }
            // Chromium keeps a refusal, and would refuse the next without a word: forgotten once it is made, so the
            // person hears of each.
            if !near && let Some(context) = browser.and_then(|browser| browser.host()).and_then(|host| host.request_context()) {
                let mut forgets = Forgets::new(context, string(requesting_origin), requested_permissions);
                post_task(ThreadId::UI, Some(&mut forgets));
            }
            1
        }
    }
}

wrap_dialog_handler! {
    struct PageFiles {
        shared: Arc<Shared>,
    }

    impl DialogHandler {
        #[allow(clippy::too_many_arguments)]
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> ::std::os::raw::c_int {
            // Windowless, CEF has no picker of its own: the window shows the system's, beside a conversation only.
            // CEF 158 never calls this for a windowless page (Chromium ends the request before the dialog CEF asks at
            // is made): the window hears a file input pressed over DevTools instead (`althar_web::web::Web::open`).
            let Some(callback) = callback else { return 0 };
            if self.shared.purpose != Purpose::Beside {
                callback.cancel();
                return 1;
            }
            let raw = mode.get_raw();
            let mode = if raw == FileDialogMode::OPEN_MULTIPLE.get_raw() {
                "openMultiple"
            } else if raw == FileDialogMode::OPEN_FOLDER.get_raw() {
                "folder"
            } else if raw == FileDialogMode::SAVE.get_raw() {
                "save"
            } else {
                "open"
            };
            *self.shared.choosing.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(Held(callback.clone()));
            say(&FromHelper::Choose {
                page: self.shared.page,
                mode: mode.into(),
                title: string(title),
                suggested: string(default_file_path),
                accept: String::new(),
            });
            1
        }
    }
}

wrap_client! {
    struct PageClient {
        shared: Arc<Shared>,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(PageRender::new(self.shared.clone()))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplay::new(self.shared.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoad::new(self.shared.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLife::new(self.shared.clone()))
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(PageFiles::new(self.shared.clone()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(PagePermissions::new(self.shared.clone()))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(PageDownloads::new(self.shared.clone()))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(PageDialogs::new(self.shared.clone()))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(crate::schemes::request_handler(self.shared.clone()))
        }
    }
}

/// A page's client: every handler the helper gives CEF for it.
pub fn client(shared: Arc<Shared>) -> Client {
    PageClient::new(shared)
}

wrap_dev_tools_message_observer! {
    struct PageDevtools {
        page: PageId,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> ::std::os::raw::c_int {
            if let Some(message) = message {
                say(&FromHelper::Devtools { page: self.page, message: String::from_utf8_lossy(message).into_owned() });
            }
            // Handled: CEF needn't parse it again for the other callbacks.
            1
        }
    }
}

/// What hears a page's DevTools answers and events and hands them to the window.
pub fn devtools_observer(page: PageId) -> DevToolsMessageObserver {
    PageDevtools::new(page)
}
