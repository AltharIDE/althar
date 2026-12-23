//! What a page may reach: `althar-canvas://`, an HTML canvas's own origin, answered by the window (the canvas's files
//! and the headers it gives them, `althar_web::canvases`); requests to Althar's own listeners refused for every page
//! (`blocked`); and a shot's frames held to the origins it may be of (`allowed`), as Electron's sessions held them
//! (`main/canvases/views.ts`, `main/browser/screenshotWindow.ts`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use althar_web::addresses::FrameKind;
use althar_web::guards::{self, Verdict};
use althar_web::protocol::{FromHelper, PageId, Purpose};
use althar_web::rules;
use althar_web::tunnels;
use base64::Engine;
use cef::*;

use crate::cef_page::Shared;
use crate::say;

/// The scheme a canvas is served at.
pub const CANVAS: &str = "althar-canvas";

/// Registers the canvas's scheme in every process: standard (it has hosts and paths), secure (as https), and able to
/// fetch and be fetched from.
pub fn register(registrar: &mut SchemeRegistrar) {
    let options = SchemeOptions::STANDARD.get_raw()
        | SchemeOptions::SECURE.get_raw()
        | SchemeOptions::CORS_ENABLED.get_raw()
        | SchemeOptions::FETCH_ENABLED.get_raw();
    // CEF's flags are unsigned on Linux and macOS; on Windows they are the integer the registrar takes already.
    #[cfg(not(windows))]
    let options = options as i32;
    registrar.add_custom_scheme(Some(&CefString::from(CANVAS)), options);
}

/// Which page each browser is, for requests CEF makes off the UI thread.
static BROWSERS: Mutex<Option<HashMap<i32, PageId>>> = Mutex::new(None);

pub fn page_is(browser: i32, page: Option<PageId>) {
    let mut browsers = BROWSERS.lock().unwrap_or_else(|poison| poison.into_inner());
    let map = browsers.get_or_insert_with(HashMap::new);
    match page {
        Some(page) => map.insert(browser, page),
        None => map.remove(&browser),
    };
}

fn page_of(browser: Option<&mut Browser>) -> Option<PageId> {
    let id = browser?.identifier();
    BROWSERS.lock().ok()?.as_ref()?.get(&id).copied()
}

/// What a canvas request is waiting on, or has.
#[derive(Default)]
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    at: usize,
    callback: Option<Held<Callback>>,
    /// The window answered before CEF was told to wait for it.
    answered: bool,
    /// The request, as the window is asked for the rest of it.
    request: u64,
    url: String,
    /// The first byte of the file after what the window gave, and the last the answer said it runs to: past the body
    /// here, the rest is asked for as it is taken.
    next: u64,
    last: u64,
    /// What CEF waits on for more of it.
    reading: Option<Reading>,
}

/// A read CEF waits on: where its bytes go, how many it takes, and what tells it they are there.
struct Reading {
    into: *mut u8,
    most: usize,
    callback: ResourceReadCallback,
}
// SAFETY: CEF keeps the buffer until the callback is called or the request cancelled, which takes this first; and its
// ref-counted callbacks are thread-safe.
unsafe impl Send for Reading {}

impl Answer {
    /// Whether the window has more of it to give.
    fn has_more(&self) -> bool {
        self.next <= self.last && self.next > 0
    }

    /// Copies as much as is here and fits into CEF's buffer.
    fn give(&mut self, into: *mut u8, most: usize) -> usize {
        let count = (self.body.len() - self.at).min(most);
        // SAFETY: the buffer is CEF's, of at least `most` bytes, and `count` is at most that and what is left here.
        unsafe { std::ptr::copy_nonoverlapping(self.body.as_ptr().add(self.at), into, count) };
        self.at += count;
        count
    }
}

/// The bytes an answer said it runs from and to, where it holds only the first of them: a long file's, whose
/// `content-length` is more than its body.
fn runs_to(status: u16, headers: &[(String, String)], body: usize) -> Option<(u64, u64)> {
    let said = |named: &str| {
        let found = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(named));
        found.map(|(_, value)| value.as_str())
    };
    let length: u64 = said("content-length")?.parse().ok()?;
    if body == 0 || length <= body as u64 {
        return None;
    }
    let from: u64 = match status {
        206 => said("content-range")?
            .strip_prefix("bytes ")?
            .split_once('-')?
            .0
            .parse()
            .ok()?,
        _ => 0,
    };
    Some((from, from + length - 1))
}

/// A CEF object held across threads: CEF's ref-counted objects may be used from any thread.
struct Held<T>(T);
// SAFETY: CEF's ref-counted callbacks are thread-safe; they are only called, never shared mutably.
unsafe impl<T> Send for Held<T> {}

static NEXT: AtomicU64 = AtomicU64::new(1);
static WAITING: Mutex<Option<HashMap<u64, Arc<Mutex<Answer>>>>> = Mutex::new(None);

fn waiting() -> std::sync::MutexGuard<'static, Option<HashMap<u64, Arc<Mutex<Answer>>>>> {
    WAITING.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// The window's answer to a canvas request.
pub fn respond(request: u64, status: u16, headers: Vec<(String, String)>, body: String) {
    let Some(held) = waiting().as_mut().and_then(|map| map.remove(&request)) else {
        return;
    };
    let body = base64::engine::general_purpose::STANDARD
        .decode(body)
        .unwrap_or_default();
    let mut answer = held.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(reading) = answer.reading.take() {
        // More of one it answered: none, or anything but what was asked for, ends it there as failed.
        let given = if status == 206 && !body.is_empty() {
            answer.next += body.len() as u64;
            answer.body = body;
            answer.at = 0;
            answer.give(reading.into, reading.most) as i32
        } else {
            -2
        };
        drop(answer);
        reading.callback.cont(given);
        return;
    }
    if let Some((from, last)) = runs_to(status, &headers, body.len()) {
        answer.next = from + body.len() as u64;
        answer.last = last;
    }
    answer.status = status;
    answer.headers = headers;
    answer.body = body;
    match answer.callback.take() {
        Some(Held(callback)) => callback.cont(),
        None => answer.answered = true,
    }
}

wrap_resource_handler! {
    struct CanvasResource {
        page: Option<PageId>,
        answer: Arc<Mutex<Answer>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            request: Option<&mut Request>,
            handle_request: Option<&mut ::std::os::raw::c_int>,
            callback: Option<&mut Callback>,
        ) -> ::std::os::raw::c_int {
            let (Some(page), Some(request), Some(handle_request), Some(callback)) = (self.page, request, handle_request, callback)
            else {
                return 0;
            };
            let url = CefString::from(&request.url()).to_string();
            let range = CefString::from(&request.header_by_name(Some(&CefString::from("Range")))).to_string();
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            // Held while the request is asked and the wait set up: an answer that comes at once waits for this, and
            // is then read here, at once, rather than continuing a wait CEF hasn't started.
            let mut answer = self.answer.lock().unwrap_or_else(|poison| poison.into_inner());
            answer.request = id;
            answer.url.clone_from(&url);
            waiting().get_or_insert_with(HashMap::new).insert(id, self.answer.clone());
            say(&FromHelper::Request { page, request: id, url, range: Some(range).filter(|range| !range.is_empty()) });
            if answer.answered {
                *handle_request = 1;
            } else {
                answer.callback = Some(Held(callback.clone()));
                *handle_request = 0;
            }
            1
        }

        fn response_headers(&self, response: Option<&mut Response>, response_length: Option<&mut i64>, _redirect_url: Option<&mut CefString>) {
            let answer = self.answer.lock().unwrap_or_else(|poison| poison.into_inner());
            if let Some(response) = response {
                response.set_status(i32::from(answer.status));
                for (name, value) in &answer.headers {
                    if name.eq_ignore_ascii_case("content-type") {
                        let mime = value.split(';').next().unwrap_or("").trim();
                        response.set_mime_type(Some(&CefString::from(mime)));
                    }
                    response.set_header_by_name(Some(&CefString::from(name.as_str())), Some(&CefString::from(value.as_str())), 1);
                }
            }
            if let Some(length) = response_length {
                let more = if answer.has_more() { answer.last + 1 - answer.next } else { 0 };
                *length = answer.body.len() as i64 + more as i64;
            }
        }

        /// CEF skips to where the range asked for starts, whatever is answered: a part (206) starts there already.
        fn skip(
            &self,
            bytes_to_skip: i64,
            bytes_skipped: Option<&mut i64>,
            _callback: Option<&mut ResourceSkipCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(skipped) = bytes_skipped else { return 0 };
            let mut answer = self.answer.lock().unwrap_or_else(|poison| poison.into_inner());
            if answer.status != 206 {
                let at = usize::try_from(bytes_to_skip).ok().and_then(|skip| answer.at.checked_add(skip));
                let Some(at) = at.filter(|at| *at <= answer.body.len()) else {
                    *skipped = -2;
                    return 0;
                };
                answer.at = at;
            }
            *skipped = bytes_to_skip;
            1
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: ::std::os::raw::c_int,
            bytes_read: Option<&mut ::std::os::raw::c_int>,
            callback: Option<&mut ResourceReadCallback>,
        ) -> ::std::os::raw::c_int {
            let Some(bytes_read) = bytes_read else { return 0 };
            *bytes_read = 0;
            let most = bytes_to_read.max(0) as usize;
            if most == 0 || data_out.is_null() {
                return 0;
            }
            let mut answer = self.answer.lock().unwrap_or_else(|poison| poison.into_inner());
            let count = answer.give(data_out, most);
            if count > 0 {
                *bytes_read = count as i32;
                return 1;
            }
            let (Some(page), Some(callback), true) = (self.page, callback, answer.has_more()) else {
                return 0;
            };
            // The rest is asked for as it is taken, a part at a time: a long film is never read whole.
            answer.reading = Some(Reading { into: data_out, most, callback: callback.clone() });
            waiting().get_or_insert_with(HashMap::new).insert(answer.request, self.answer.clone());
            say(&FromHelper::Request {
                page,
                request: answer.request,
                url: answer.url.clone(),
                range: Some(format!("bytes={}-{}", answer.next, answer.last)),
            });
            1
        }

        fn cancel(&self) {
            let request = {
                let mut answer = self.answer.lock().unwrap_or_else(|poison| poison.into_inner());
                answer.callback = None;
                answer.reading = None;
                answer.request
            };
            if let Some(map) = waiting().as_mut() {
                map.remove(&request);
            }
        }
    }
}

wrap_scheme_handler_factory! {
    struct CanvasFactory;

    impl SchemeHandlerFactory {
        fn create(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme_name: Option<&CefString>,
            _request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            Some(CanvasResource::new(page_of(browser), Arc::new(Mutex::new(Answer::default()))))
        }
    }
}

/// Serves the canvas's scheme in every request context, once CEF has started.
pub fn serve() {
    let mut factory = CanvasFactory::new();
    register_scheme_handler_factory(Some(&CefString::from(CANVAS)), None, Some(&mut factory));
}

/// Serves the canvas's scheme in a page's own request context: a context made apart from the global one has none of
/// its factories.
pub fn serve_in(context: &RequestContext) {
    let mut factory = CanvasFactory::new();
    context.register_scheme_handler_factory(
        Some(&CefString::from(CANVAS)),
        None,
        Some(&mut factory),
    );
}

wrap_resource_request_handler! {
    struct PageRequests {
        shared: Arc<Shared>,
        navigation: bool,
    }

    impl ResourceRequestHandler {
        fn resource_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            // A canvas's file, answered by the window: here, where the request's page is known, rather than by a
            // factory registered on each page's context, which CEF doesn't always have in place for its first load.
            let url = CefString::from(&request?.url()).to_string();
            url.starts_with("althar-canvas:")
                .then(|| CanvasResource::new(Some(self.shared.page), Arc::new(Mutex::new(Answer::default()))))
        }

        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else { return ReturnValue::CONTINUE };
            let url = CefString::from(&request.url()).to_string();
            let why = if rules::reaches_althar(&url, &self.shared.listening) {
                Some("it would reach one of Althar's own listeners")
            } else if self.navigation && self.shared.purpose == Purpose::Shot && !rules::may_draw(&url, &self.shared.allowed) {
                Some("a screenshot's page stays where it was asked to be")
            } else if self.shared.purpose == Purpose::Preview && !rules::may_draw(&url, &self.shared.allowed) {
                Some("a preview reaches its own run alone")
            } else {
                None
            };
            match why {
                Some(why) => {
                    let going = request.resource_type() == ResourceType::MAIN_FRAME;
                    say(&FromHelper::Refused { page: self.shared.page, url, why: why.into(), going });
                    ReturnValue::CANCEL
                }
                None => {
                    self.carry(&url, frame, request);
                    ReturnValue::CONTINUE
                }
            }
        }

        fn on_resource_load_complete(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            response: Option<&mut Response>,
            status: UrlrequestStatus,
            _received_content_length: i64,
        ) {
            let Some(request) = request else { return };
            if self.shared.purpose != Purpose::Beside {
                return;
            }
            let (answered, error) = response.as_ref().map_or((0, Errorcode::NONE), |response| {
                (response.status(), response.error())
            });
            // A load called off isn't a failure, unless it was for its answer: Chromium may let go of the rest of a
            // script's 404 as soon as it has read that it is one.
            let off = status == UrlrequestStatus::CANCELED || error == Errorcode::ABORTED;
            if off && answered < 400 {
                return;
            }
            let kind = request.resource_type();
            let failed = failure_of(status, response);
            // A page that didn't load at all is said as itself (`FromHelper::Failed`).
            if kind == ResourceType::MAIN_FRAME && status != UrlrequestStatus::SUCCESS && answered < 400 {
                return;
            }
            let url = CefString::from(&request.url()).to_string();
            let run = {
                let ways = (self.shared.ways.lock()).unwrap_or_else(|poison| poison.into_inner());
                !ways.is_empty()
                    && tunnels::host_of(&url).is_some_and(|host| ways.iter().any(|way| way.host == host))
            };
            if failed.is_none() && !run {
                return;
            }
            say(&FromHelper::Fetched {
                page: self.shared.page,
                method: CefString::from(&request.method()).to_string(),
                url,
                failed,
                needed: matches!(kind, ResourceType::SCRIPT | ResourceType::STYLESHEET),
                run,
            });
        }
    }
}

/// An error as Chromium names it, `net::ERR_CONNECTION_REFUSED`.
fn error_name(error: Errorcode) -> String {
    let code: sys::cef_errorcode_t = error.into();
    format!("net::{code:?}")
}

/// Why a request failed, as the lead reads it in the page's logs: how it ended, or a status of 400 or more, with
/// the server's words for it where CEF has them.
fn failure_of(status: UrlrequestStatus, response: Option<&mut Response>) -> Option<String> {
    let (code, text, error) = response.map_or((0, String::new(), Errorcode::NONE), |response| {
        (
            response.status(),
            CefString::from(&response.status_text()).to_string(),
            response.error(),
        )
    });
    if status != UrlrequestStatus::SUCCESS && code < 400 {
        return Some(format!("failed: {}", error_name(error)));
    }
    let said = if text.trim().is_empty() {
        code.to_string()
    } else {
        format!("{code} {}", text.trim())
    };
    (code >= 400).then(|| format!("answered {said}"))
}

impl PageRequests {
    /// A request to a tunnel the page opened carries its secret, where it is the tunnel's own page that asks or Althar
    /// that sent it there.
    fn carry(&self, url: &str, frame: Option<&mut Frame>, request: &mut Request) {
        let ways = (self.shared.ways.lock()).unwrap_or_else(|poison| poison.into_inner());
        if ways.is_empty() {
            return;
        }
        let main = frame.as_ref().is_none_or(|frame| frame.is_main() != 0);
        let frame = frame.map(|frame| CefString::from(&frame.url()).to_string());
        let referrer = CefString::from(&request.referrer_url()).to_string();
        // A preview goes nowhere but its own run, which each of its pages is sent to.
        let own = (self.shared.purpose == Purpose::Preview)
            .then(|| tunnels::host_of(url))
            .flatten();
        let sent = self.shared.sent_to();
        let asked = tunnels::Asked {
            url,
            main_frame: self.navigation && main,
            frame: frame.as_deref().filter(|url| !url.is_empty()),
            referrer: Some(referrer.as_str()).filter(|url| !url.is_empty()),
            sent: own.as_deref().or(sent.as_deref()),
        };
        if let Some(secret) = tunnels::carries(&ways, &asked) {
            request.set_header_by_name(
                Some(&CefString::from(tunnels::loopback::PREVIEW_HEADER)),
                Some(&CefString::from(secret)),
                1,
            );
        }
    }
}

wrap_request_handler! {
    struct PageRequestHandler {
        shared: Arc<Shared>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            // 1 cancels.
            let main = frame.map(|frame| frame.is_main() != 0).unwrap_or(true);
            let Some(request) = request else { return 0 };
            let url = CefString::from(&request.url()).to_string();
            if self.shared.purpose == Purpose::Beside {
                // What the app asked for itself (an agent's `page_open`, the address bar) loads as asked; what the page
                // does, a link, a form, a script or a redirect, goes through the guards (`guards.ts`'s `navigation`).
                let transition = request.transition_type().get_raw();
                let source = transition & TransitionType::SOURCE_MASK.get_raw();
                if main && is_redirect == 0 {
                    // An address asked for or typed, or a move of the bar's; what a document starts itself never goes
                    // as Althar's.
                    let sent = source == TransitionType::EXPLICIT.get_raw()
                        || self.shared.moved.swap(false, Ordering::SeqCst)
                            && (source == TransitionType::RELOAD.get_raw()
                                || transition & TransitionType::FORWARD_BACK_FLAG.get_raw() != 0);
                    self.shared.send_to(sent.then(|| tunnels::host_of(&url)).flatten());
                    *self.shared.setting_out.lock().unwrap_or_else(|poison| poison.into_inner()) = url.clone();
                }
                if is_redirect == 0 && source == TransitionType::EXPLICIT.get_raw() {
                    return 0;
                }
                let at = if main { FrameKind::Top } else { FrameKind::Frame };
                return match guards::navigation(&url, at) {
                    _ if crate::dragging::fell_here(&self.shared, &url) => 1,
                    Verdict::Go => 0,
                    Verdict::SignIn(_) => {
                        // One a redirect came to starts again from what was asked for: a sign-in's own address may
                        // hold what only that visit made.
                        let from = (main && is_redirect != 0)
                            .then(|| self.shared.setting_out.lock().unwrap_or_else(|poison| poison.into_inner()).clone())
                            .filter(|from| !from.is_empty());
                        say(&FromHelper::Outside { page: self.shared.page, url, from });
                        1
                    }
                    Verdict::Refuse(refusal) => {
                        say(&FromHelper::Refused { page: self.shared.page, url, why: refusal.as_str().into(), going: main });
                        1
                    }
                };
            }
            // A canvas's page goes on within its version alone (`canvasNavigation`): an HTTP page goes to the person's
            // browser instead, through the window; anything else nowhere.
            // A frame of it may be a page of the web, or one it writes itself.
            if self.shared.purpose != Purpose::Canvas || self.shared.allowed.is_empty() {
                return 0;
            }
            match rules::steer_canvas(&url, &self.shared.allowed) {
                rules::Steer::Go => 0,
                rules::Steer::Outside if !main => 0,
                rules::Steer::Refuse if !main && url.starts_with("about:") => 0,
                rules::Steer::Outside => {
                    say(&FromHelper::Popup { page: self.shared.page, url });
                    1
                }
                rules::Steer::Refuse => {
                    say(&FromHelper::Refused { page: self.shared.page, url, why: "a canvas stays within its own version".into(), going: main });
                    1
                }
            }
        }

        /// The page's renderer went (a crash, out of memory, killed): it says so, with Reload.
        fn on_render_process_terminated(
            &self,
            _browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: ::std::os::raw::c_int,
            _error_string: Option<&CefString>,
        ) {
            say(&FromHelper::Crashed {
                page: self.shared.page,
                why: format!("its renderer ended ({}, code {error_code})", status.get_raw()),
            });
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            is_navigation: ::std::os::raw::c_int,
            _is_download: ::std::os::raw::c_int,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut ::std::os::raw::c_int>,
        ) -> Option<ResourceRequestHandler> {
            Some(PageRequests::new(self.shared.clone(), is_navigation != 0))
        }
    }
}

/// What a page's requests go through.
pub fn request_handler(shared: Arc<Shared>) -> RequestHandler {
    PageRequestHandler::new(shared)
}
