//! The app's end of web content: pages opened in the helper, which is started as the first opens and stopped a little
//! after the last closes ([`Lifetime`]); each page's frames read out of its mapping off the thread that draws, and its
//! lines handed to whoever opened it; and DevTools calls to a page, answered as Electron's `webContents.debugger`
//! answered them ([`Devtools`]).
//!
//! Blocking where it waits (a DevTools call), so it is called from a thread of the shell's own, never one that answers
//! the person; opening, input and closing never wait.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::frames::{self, Frames};
use crate::gate::{self, Kept, Onward};
use crate::install::{Installer, State};
use crate::lifetime::{Act, Lifetime};
use crate::process::{GRACE, Launch, Process};
use crate::protocol::{FromHelper, PageId, Purpose, ToHelper};
use crate::tunnels::Way;

/// What a page's opener hears of it.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    /// A frame, BGRA, `width` by `height` pixels.
    Frame {
        width: u32,
        height: u32,
        pixels: Arc<Vec<u8>>,
    },
    /// Anything else the helper said of the page.
    Said(FromHelper),
    /// The helper went (crashed or stopped) with the page open.
    Gone,
    /// What its keeper says of it changed (its viewport, its line, who is at work on it), with nothing from the
    /// helper to say so.
    Changed,
}

impl PageEvent {
    /// Tells `tell` of all but the frames, for who waits on what a page says and pictures it over DevTools: what isn't read yet
    /// is held, and each frame is a picture of the page whole.
    pub(crate) fn but_frames(self, tell: &std::sync::mpsc::Sender<PageEvent>) {
        if !matches!(self, PageEvent::Frame { .. }) {
            let _ = tell.send(self);
        }
    }
}

/// How a page opens.
#[derive(Clone, Debug)]
pub struct Opening {
    pub url: String,
    /// In points.
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub purpose: Purpose,
    /// For a page beside a conversation, its owner's profile folder name (a task's or a project's id).
    pub profile: Option<String>,
    pub listening: Vec<u16>,
    pub allowed: Vec<String>,
}

/// Why a page couldn't open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// CEF hasn't been downloaded yet ([`crate::install`]).
    NoCef,
    /// The helper couldn't be started, and why.
    NotStarted(String),
    /// Its frames couldn't be made.
    NoFrames(String),
}

impl OpenError {
    /// Why, as the person reads it; what the system said of it goes to the log.
    pub fn words(&self) -> &'static str {
        eprintln!("althar-web: a page didn't open: {self:?}");
        althar_words::words().app.projects.page_view.engine.start
    }
}

type Listener = Arc<dyn Fn(PageEvent) + Send + Sync>;
/// Hears how a helper exited, or why one didn't start.
type Exits = Box<dyn Fn(io::Result<ExitStatus>) + Send + Sync>;
/// Who is told how CEF's download stands.
type Told = Box<dyn Fn(State) + Send>;

struct Page {
    frames: Arc<Frames>,
    hear: Listener,
    devtools: Arc<DevtoolsState>,
    /// Bumped with each new mapping, so a stale one is never left on disk.
    generation: u32,
    /// The size it was last given, in points, and the dots to each.
    size: (u32, u32, f32),
    /// How many hold what the person does in it back, and what they did meanwhile, in order.
    holds: usize,
    held: Vec<ToHelper>,
}

/// Every page silent, until it is dropped: while the person dictates, so the microphone doesn't hear what Althar plays
/// ([`Web::hush`]).
#[must_use]
pub struct Hushed {
    web: Web,
}

impl Drop for Hushed {
    fn drop(&mut self) {
        let mut hushed = locked(&self.web.inner.hushed);
        *hushed -= 1;
        self.web.says_silent(*hushed);
    }
}

/// Holds back what the person does in a page, by the mouse and the keys, until it is dropped: it reaches the page then,
/// in order. What is asked of a page over DevTools goes a longer way than a press, so a press made after it could come
/// first.
#[must_use]
pub struct Holding {
    web: Web,
    page: PageId,
}

impl Drop for Holding {
    fn drop(&mut self) {
        self.web.lets_go(self.page);
    }
}

struct Inner {
    program: PathBuf,
    cache: PathBuf,
    run: String,
    cef: Mutex<Option<PathBuf>>,
    installing: Mutex<Option<Vec<Told>>>,
    process: Mutex<Option<Arc<Process>>>,
    /// Held while a helper is started, so pages opened at once have one between them.
    starting: Mutex<()>,
    life: Mutex<Lifetime>,
    pages: Mutex<HashMap<PageId, Page>>,
    next: AtomicU32,
    /// The profiles a page was opened with since Althar started.
    opened: Mutex<HashSet<String>>,
    /// Counts helpers started, so a late end of one isn't taken for the next's.
    started: AtomicU64,
    /// Whether the helper running said it was ready.
    ready: AtomicBool,
    /// A helper that ended before it was ready on the session's own platform: the next starts headless.
    headless: AtomicBool,
    /// Whether Althar is dark, which pages' `prefers-color-scheme` answers.
    dark: AtomicBool,
    /// How many hold every page silent ([`Hushed`]).
    hushed: Mutex<usize>,
    /// What a canvas's pages never reach, and the way out they have: its port, once one opened, or why none did.
    kept: Kept,
    onward: OnceLock<Onward>,
    gate: OnceLock<Result<u16, String>>,
    /// Who hears how each helper exited, or why one didn't start.
    exits: OnceLock<Exits>,
    /// The folder of its pages' frames, held from its first page on.
    held: OnceLock<Option<std::fs::File>>,
}

/// Has a page's `prefers-color-scheme` say what Althar is. Over DevTools, as CEF's own colour scheme of a profile never
/// reaches a windowless page.
fn shows_scheme(page: PageId, dark: bool) -> ToHelper {
    let value = if dark { "dark" } else { "light" };
    let params = json!({ "features": [{ "name": "prefers-color-scheme", "value": value }] });
    let message =
        json!({ "id": unheard(), "method": "Emulation.setEmulatedMedia", "params": params });
    ToHelper::Devtools {
        page,
        message: message.to_string(),
    }
}

/// The app's web content, shared by every window.
#[derive(Clone)]
pub struct Web {
    inner: Arc<Inner>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Web {
    /// `program` is the helper; `cache` the root of its profiles; `run` names this run's frames folder.
    pub fn new(program: PathBuf, cache: PathBuf, run: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(Inner {
                program,
                cache,
                run: run.into(),
                cef: Mutex::new(None),
                installing: Mutex::new(None),
                process: Mutex::new(None),
                life: Mutex::new(Lifetime::new()),
                pages: Mutex::new(HashMap::new()),
                next: AtomicU32::new(1),
                opened: Mutex::default(),
                starting: Mutex::default(),
                started: AtomicU64::new(0),
                ready: AtomicBool::new(false),
                dark: AtomicBool::new(false),
                hushed: Mutex::default(),
                headless: AtomicBool::new(false),
                kept: Kept::default(),
                onward: OnceLock::new(),
                gate: OnceLock::new(),
                exits: OnceLock::new(),
                held: OnceLock::new(),
            }),
        }
    }

    /// Keeps every canvas, those open already too, from these ports of Althar's own listeners.
    pub fn keep_from_canvases(&self, ports: impl IntoIterator<Item = u16>) {
        self.inner.kept.keep(ports);
    }

    /// The proxies a canvas's connections go on through, as the person's system says them, and what speaks TLS to one that
    /// is spoken to so; said before one opens.
    pub fn through(
        &self,
        upstream: impl Fn(&str) -> Vec<String> + Send + Sync + 'static,
        secures: impl Fn(TcpStream, &str) -> io::Result<TcpStream> + Send + Sync + 'static,
    ) {
        let _ = self.inner.onward.set(Onward {
            upstream: Arc::new(upstream),
            secures: Some(Arc::new(secures)),
        });
    }

    /// Hears how each helper exits from here on, or why one didn't start: said before one opens.
    pub fn on_exit(&self, hears: impl Fn(io::Result<ExitStatus>) + Send + Sync + 'static) {
        let _ = self.inner.exits.set(Box::new(hears));
    }

    /// The way out of a canvas's pages, opened with the first.
    fn gate(&self) -> Result<u16, OpenError> {
        let opened = self.inner.gate.get_or_init(|| {
            let direct = || Onward {
                upstream: Arc::new(|_: &str| Vec::new()),
                secures: None,
            };
            let onward = self.inner.onward.get_or_init(direct).clone();
            gate::open(self.inner.kept.clone(), onward).map_err(|why| why.to_string())
        });
        opened.clone().map_err(OpenError::NotStarted)
    }

    /// Where CEF is, once installed.
    pub fn set_cef(&self, dir: PathBuf) {
        *locked(&self.inner.cef) = Some(dir);
    }

    pub fn has_cef(&self) -> bool {
        locked(&self.inner.cef).is_some()
    }

    /// Fetches CEF where it isn't there yet, on a thread of its own, telling `told` how it stands; CEF is the Web's once
    /// it is ready. A second ask while one is under way is told from then on, and nothing is fetched twice.
    pub fn install(&self, installer: Installer, told: impl Fn(State) + Send + 'static) {
        if let Some(dir) = installer.installed() {
            self.set_cef(dir.clone());
            told(State::Ready { dir });
            return;
        }
        {
            let mut installing = locked(&self.inner.installing);
            if let Some(listeners) = installing.as_mut() {
                listeners.push(Box::new(told));
                return;
            }
            *installing = Some(vec![Box::new(told)]);
        }
        let web = self.clone();
        let _ = thread::Builder::new()
            .name("web-install".into())
            .spawn(move || {
                let done = installer.install(&mut |state| {
                    if let Some(listeners) = locked(&web.inner.installing).as_ref() {
                        for listener in listeners {
                            listener(state.clone());
                        }
                    }
                });
                if let Ok(dir) = done {
                    web.set_cef(dir);
                }
                locked(&web.inner.installing).take();
            });
    }

    /// Whether the helper is running, for tests and the memory budget.
    pub fn running(&self) -> bool {
        locked(&self.inner.process).is_some()
    }

    /// Whether the next helper starts on Chromium's headless platform, the session's own having failed to start.
    pub fn headless(&self) -> bool {
        self.inner.headless.load(Ordering::SeqCst)
    }

    /// The helper's process id, while it runs.
    pub fn helper_id(&self) -> Option<u32> {
        locked(&self.inner.process)
            .as_ref()
            .map(|process| process.id())
    }

    /// The pointer is over something that opens a page: start the helper early.
    pub fn warm(&self) {
        let act = locked(&self.inner.life).warm(Instant::now());
        if act == Act::Start {
            let _ = self.start();
        }
    }

    /// The folder a profile named `name` is kept in: directly in the cache, as CEF keeps a profile only in a folder of
    /// its root's own (Chrome's user-data folder); none for a name that isn't one.
    pub fn profile_dir(&self, name: &str) -> Option<String> {
        let clean = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && !name.is_empty();
        clean.then(|| self.inner.cache.join(name).to_string_lossy().into_owned())
    }

    /// Althar shows itself light or dark, as the person chose or the system is: every page's `prefers-color-scheme` says the
    /// same, those open and those opened after (Electron's `nativeTheme.themeSource`).
    pub fn set_dark(&self, dark: bool) {
        if self.inner.dark.swap(dark, Ordering::SeqCst) != dark {
            let pages: Vec<PageId> = locked(&self.inner.pages).keys().copied().collect();
            for page in pages {
                self.send(shows_scheme(page, dark));
            }
        }
    }

    /// Has every page make no sound, those opened meanwhile too, and in a helper started anew, until what it gives is
    /// dropped.
    pub fn hush(&self) -> Hushed {
        let mut hushed = locked(&self.inner.hushed);
        *hushed += 1;
        if *hushed == 1 {
            self.says_silent(*hushed);
        }
        Hushed { web: self.clone() }
    }

    /// Tells the helper running whether its pages are silent. Said with the count held, so what it hears last is so.
    fn says_silent(&self, hushed: usize) {
        if let Some(process) = self.process() {
            process.send(&ToHelper::Silent { silent: hushed > 0 });
        }
    }

    /// Every profile's folder on disk, with its name.
    pub fn profiles(&self) -> Vec<(PathBuf, String)> {
        let folders = std::fs::read_dir(&self.inner.cache);
        let folders = folders.into_iter().flatten().flatten();
        folders
            .filter_map(|folder| Some((folder.path(), folder.file_name().into_string().ok()?)))
            .collect()
    }

    fn frames_path(&self, page: PageId, generation: u32) -> PathBuf {
        frames::folder(&self.inner.run).join(format!("page-{page}-{generation}"))
    }

    /// Opens a page; `hear` gets its frames and lines, on a thread of the helper's.
    pub fn open(
        &self,
        opening: Opening,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        self.open_through(opening, Vec::new(), hear)
    }

    /// Opens a page whose requests to these tunnels carry their secrets, its first among them.
    pub fn open_through(
        &self,
        opening: Opening,
        ways: Vec<Way>,
        hear: impl Fn(PageEvent) + Send + Sync + 'static,
    ) -> Result<PageId, OpenError> {
        if !self.has_cef() {
            return Err(OpenError::NoCef);
        }
        // Never opened without the gate: a canvas would reach Althar's own listeners.
        let gate = match opening.purpose {
            Purpose::Canvas => {
                self.keep_from_canvases(opening.listening.iter().copied());
                Some(self.gate()?)
            }
            _ => None,
        };
        let page = self.inner.next.fetch_add(1, Ordering::Relaxed);
        let capacity = frames::bytes_for(
            (opening.width as f32 * opening.scale).ceil() as u32,
            (opening.height as f32 * opening.scale).ceil() as u32,
        );
        self.inner.held.get_or_init(|| {
            let folder = frames::folder(&self.inner.run);
            let held = frames::hold(&folder);
            if let Err(why) = &held {
                eprintln!("althar-web: the folder of its pages' frames isn't held: {why}");
            }
            // What earlier runs left goes on a thread of its own: no page waits for it.
            thread::spawn(move || frames::sweep(&folder));
            held.ok()
        });
        let path = self.frames_path(page, 0);
        let made = Frames::create(&path, capacity.max(4))
            .map_err(|why| OpenError::NoFrames(why.to_string()))?;
        let profile = opening
            .profile
            .as_deref()
            .and_then(|name| self.profile_dir(name));
        locked(&self.inner.pages).insert(
            page,
            Page {
                frames: Arc::new(made),
                hear: Arc::new(hear),
                devtools: Arc::default(),
                generation: 0,
                size: (opening.width, opening.height, opening.scale),
                holds: 0,
                held: Vec::new(),
            },
        );
        locked(&self.inner.life).opened();
        let starting = locked(&self.inner.starting);
        let process = match self.process() {
            Some(process) => process,
            None => match self.start() {
                Ok(process) => process,
                Err(why) => {
                    locked(&self.inner.pages).remove(&page);
                    locked(&self.inner.life).gone();
                    return Err(OpenError::NotStarted(why));
                }
            },
        };
        drop(starting);
        let fresh = profile
            .as_ref()
            .is_some_and(|one| locked(&self.inner.opened).insert(one.clone()));
        process.send(&ToHelper::Open {
            page,
            url: opening.url,
            width: opening.width,
            height: opening.height,
            scale: opening.scale,
            purpose: opening.purpose,
            frames: path.to_string_lossy().into_owned(),
            profile,
            fresh,
            listening: opening.listening,
            allowed: opening.allowed,
            ways,
            gate,
        });
        process.send(&shows_scheme(page, self.inner.dark.load(Ordering::SeqCst)));
        // A page beside a conversation asks the window for its file pickers: a file input pressed is said over
        // DevTools (`Page.fileChooserOpened`), where the window shows the system's picker and answers the input
        // (`DOM.setFileInputFiles`), as Puppeteer and Playwright take one. CEF's own dialog handler never hears of
        // it for a windowless page on Chromium 158: `FileSelectHelper::RunFileChooserOnUIThread` now ends a request
        // whose page isn't visible in a window of a least size before it makes the dialog, and CEF asks the handler
        // only as the dialog is made.
        // A canvas's page and a worker's run in a window of its own ask the same way.
        let choosers = [
            ("Page.enable", json!({})),
            (
                "Page.setInterceptFileChooserDialog",
                json!({ "enabled": true }),
            ),
        ];
        let asks = |(method, params): (&str, Value)| {
            process.send(&ToHelper::Devtools {
                page,
                message: json!({ "id": unheard(), "method": method, "params": params }).to_string(),
            });
        };
        if matches!(
            opening.purpose,
            Purpose::Beside | Purpose::Canvas | Purpose::Preview
        ) {
            choosers.into_iter().for_each(&asks);
        }
        if opening.purpose == Purpose::Beside {
            asks(
                // A site that asks for a name and password (HTTP authentication) shows its own answer, as in Electron,
                // where nothing gives one: left to Chrome's own code, the load ends for a prompt no windowless page has.
                // Heard so only of what is held on its way: documents, each let on at once ([`lets_on`]).
                (
                    "Fetch.enable",
                    json!({
                        "patterns": [{
                            "urlPattern": "http*",
                            "resourceType": "Document",
                            "requestStage": "Response",
                        }],
                        "handleAuthRequests": true,
                    }),
                ),
            );
        }
        Ok(page)
    }

    /// Dismisses what a page no one sees asks (an alert as it loads), which would hold it: no one is there to answer.
    /// Whether that is what was heard.
    pub(crate) fn dismisses(&self, event: &PageEvent) -> bool {
        let PageEvent::Said(FromHelper::Dialog { page, .. }) = event else {
            return false;
        };
        self.send(ToHelper::Answer {
            page: *page,
            accept: false,
            text: None,
        });
        true
    }

    fn process(&self) -> Option<Arc<Process>> {
        locked(&self.inner.process).clone()
    }

    fn start(&self) -> Result<Arc<Process>, String> {
        let cef = locked(&self.inner.cef)
            .clone()
            .ok_or_else(|| "CEF isn't installed".to_owned())?;
        let launch = Launch {
            program: self.inner.program.clone(),
            cef,
            cache: self.inner.cache.clone(),
            headless: self.inner.headless.load(Ordering::SeqCst),
        };
        self.inner.ready.store(false, Ordering::SeqCst);
        let which = self.inner.started.fetch_add(1, Ordering::SeqCst) + 1;
        let heard: Weak<Inner> = Arc::downgrade(&self.inner);
        let ended: Weak<Inner> = Arc::downgrade(&self.inner);
        let process = Process::start(
            &launch,
            move |line| {
                if let Some(inner) = heard.upgrade() {
                    Web { inner }.heard(line);
                }
            },
            move |status| {
                if let Some(inner) = ended.upgrade() {
                    let web = Web { inner };
                    web.ended(which);
                    if let (Some(hears), Some(status)) = (web.inner.exits.get(), status) {
                        hears(Ok(status));
                    }
                }
            },
        )
        .map_err(|why| {
            let said = why.to_string();
            if let Some(hears) = self.inner.exits.get() {
                hears(Err(why));
            }
            said
        })?;
        let process = Arc::new(process);
        *locked(&self.inner.process) = Some(process.clone());
        let hushed = locked(&self.inner.hushed);
        if *hushed > 0 {
            self.says_silent(*hushed);
        }
        drop(hushed);
        self.keep();
        Ok(process)
    }

    /// Looks now and then whether the helper has outlived its pages.
    fn keep(&self) {
        let weak = Arc::downgrade(&self.inner);
        let _ = thread::Builder::new()
            .name("web-helper-keeper".into())
            .spawn(move || {
                loop {
                    thread::sleep(Duration::from_millis(500));
                    let Some(inner) = weak.upgrade() else { return };
                    let web = Web { inner };
                    let act = locked(&web.inner.life).tick(Instant::now());
                    if act == Act::Stop {
                        web.stop();
                        return;
                    }
                    if !web.running() {
                        return;
                    }
                }
            });
    }

    /// Stops the helper now, with every page it has.
    pub fn stop(&self) {
        let process = locked(&self.inner.process).take();
        if let Some(process) = process {
            thread::spawn(move || process.stop(GRACE));
        }
    }

    /// Stops the helper, and waits until it has.
    pub fn stop_now(&self) {
        let process = locked(&self.inner.process).take();
        if let Some(process) = process {
            process.stop(GRACE);
        }
    }

    fn ended(&self, which: u64) {
        if self.inner.started.load(Ordering::SeqCst) != which {
            return;
        }
        locked(&self.inner.process).take();
        locked(&self.inner.life).gone();
        // Gone before it was ready: on Linux, the session's own platform (its display) may not have started; the next
        // helper starts headless, with a clipboard of its own, rather than not at all.
        if !self.inner.ready.load(Ordering::SeqCst) && cfg!(target_os = "linux") {
            self.inner.headless.store(true, Ordering::SeqCst);
        }
        let pages: Vec<(PageId, Page)> = locked(&self.inner.pages).drain().collect();
        for (_, page) in pages {
            page.frames.remove();
            page.devtools.fail_all("the page's helper stopped");
            (page.hear)(PageEvent::Gone);
        }
    }

    fn heard(&self, line: FromHelper) {
        let page_id = match &line {
            FromHelper::Ready { .. } => {
                self.inner.ready.store(true, Ordering::SeqCst);
                return;
            }
            FromHelper::Painted { page, .. }
            | FromHelper::Address { page, .. }
            | FromHelper::Title { page, .. }
            | FromHelper::Cursor { page, .. }
            | FromHelper::Selected { page, .. }
            | FromHelper::Dragging { page, .. }
            | FromHelper::Failed { page, .. }
            | FromHelper::Devtools { page, .. }
            | FromHelper::Popup { page, .. }
            | FromHelper::Request { page, .. }
            | FromHelper::More { page, .. }
            | FromHelper::Accessible { page, .. }
            | FromHelper::Refused { page, .. }
            | FromHelper::Fetched { page, .. }
            | FromHelper::Caret { page, .. }
            | FromHelper::Choose { page, .. }
            | FromHelper::Asked { page, .. }
            | FromHelper::Download { page, .. }
            | FromHelper::Dialog { page, .. }
            | FromHelper::AskedToStay { page }
            | FromHelper::DialogClosed { page }
            | FromHelper::Outside { page, .. }
            | FromHelper::Closed { page }
            | FromHelper::Crashed { page, .. } => *page,
        };
        let found = locked(&self.inner.pages).get(&page_id).map(|page| {
            (
                page.frames.clone(),
                page.hear.clone(),
                page.devtools.clone(),
            )
        });
        let Some((frames, hear, devtools)) = found else {
            return;
        };
        match line {
            FromHelper::Painted { slot, .. } => {
                if let Some((width, height, pixels)) = frames.read(slot) {
                    hear(PageEvent::Frame {
                        width,
                        height,
                        pixels: Arc::new(pixels),
                    });
                }
            }
            FromHelper::Devtools { message, .. } => {
                if message.contains("\"Fetch.")
                    && let Ok(event) = serde_json::from_str::<Value>(&message)
                    && let Some(devtools) = self.devtools(page_id)
                    && lets_on(devtools, &event)
                {
                    return;
                }
                // A file input pressed in the page: the window is asked, as the helper's own handler would ask it.
                if message.contains("Page.fileChooserOpened")
                    && let Ok(event) = serde_json::from_str::<Value>(&message)
                    && event["method"] == "Page.fileChooserOpened"
                    && let Some(input) = event["params"]["backendNodeId"].as_i64()
                {
                    let many = event["params"]["mode"] == "selectMultiple";
                    *locked(&devtools.choosing) = Some(Chooser {
                        input,
                        many,
                        folder: false,
                    });
                    // Whether it takes a folder isn't said: its element is asked, and the window as that is answered.
                    self.send(ToHelper::Devtools {
                        page: page_id,
                        message: json!({
                            "id": CHOOSER,
                            "method": "DOM.describeNode",
                            "params": { "backendNodeId": input },
                        })
                        .to_string(),
                    });
                }
                if message.contains(&CHOOSER.to_string())
                    && let Ok(answer) = serde_json::from_str::<Value>(&message)
                    && answer["id"].as_u64() == Some(CHOOSER)
                    && let Some(chooser) = locked(&devtools.choosing).as_mut()
                {
                    let mode = chooses(&answer["result"]["node"], chooser.many);
                    chooser.folder = mode == "folder";
                    hear(PageEvent::Said(FromHelper::Choose {
                        page: page_id,
                        mode: mode.into(),
                        title: String::new(),
                        suggested: String::new(),
                        accept: attribute(&answer["result"]["node"], "accept")
                            .unwrap_or_default()
                            .to_owned(),
                    }));
                }
                devtools.heard(&message)
            }
            // Its renderer went, and with it whatever was asked of the page.
            FromHelper::Crashed { page, why } => {
                devtools.fail("the page stopped");
                hear(FromHelper::Crashed { page, why }.into());
            }
            FromHelper::Closed { page } => {
                // Said twice of a page closed twice, it is one fewer once.
                if let Some(gone) = locked(&self.inner.pages).remove(&page) {
                    gone.frames.remove();
                    gone.devtools.fail_all("the page closed");
                    locked(&self.inner.life).closed(Instant::now());
                }
                hear(FromHelper::Closed { page }.into());
            }
            // A site that asked for a name and password before the page's DevTools were listening, as its very first load
            // may be: loaded once more, they hear it ask.
            FromHelper::Failed { page, code, .. }
                if code == ASKED_WHO && !devtools.asked_who.swap(true, Ordering::SeqCst) =>
            {
                self.send(ToHelper::Move {
                    page,
                    to: "reload".into(),
                });
            }
            other => hear(other.into()),
        }
    }

    /// Sends a line about a page, where the helper runs.
    pub fn send(&self, message: ToHelper) {
        // What the person chose for a file input DevTools said was pressed goes to that input; nothing chosen leaves
        // it as it was.
        if let ToHelper::Chosen { page, paths } = &message {
            let input = locked(&self.inner.pages)
                .get(page)
                .and_then(|found| locked(&found.devtools.choosing).take());
            if let Some(Chooser { input, folder, .. }) = input {
                if folder {
                    // Its calls are waited for, and the window's thread isn't theirs.
                    if let (Some(devtools), Some(chosen)) = (self.devtools(*page), paths.first()) {
                        let chosen = PathBuf::from(chosen);
                        std::thread::spawn(move || gives_folder(&devtools, input, &chosen));
                    }
                    return;
                }
                if !paths.is_empty() {
                    self.send(ToHelper::Devtools {
                        page: *page,
                        message: json!({
                            "id": unheard(),
                            "method": "DOM.setFileInputFiles",
                            "params": { "files": paths, "backendNodeId": input },
                        })
                        .to_string(),
                    });
                }
                return;
            }
        }
        if let ToHelper::Mouse { page, .. }
        | ToHelper::Wheel { page, .. }
        | ToHelper::Key { page, .. }
        | ToHelper::Compose { page, .. }
        | ToHelper::Text { page, .. } = &message
            && let Some(found) = locked(&self.inner.pages).get_mut(page)
            && found.holds > 0
        {
            found.held.push(message);
            return;
        }
        if let Some(process) = self.process() {
            process.send(&message);
        }
    }

    /// A page's new size, with a larger mapping where its frames outgrew the one it has.
    pub fn resize(&self, page: PageId, width: u32, height: u32, scale: f32) {
        let needed = frames::bytes_for(
            (width as f32 * scale).ceil() as u32,
            (height as f32 * scale).ceil() as u32,
        );
        let mut grown = None;
        {
            let mut pages = locked(&self.inner.pages);
            let Some(found) = pages.get_mut(&page) else {
                return;
            };
            found.size = (width, height, scale);
            if needed > found.frames.capacity() {
                let generation = found.generation + 1;
                let path = self.frames_path(page, generation);
                if let Ok(made) = Frames::create(&path, needed) {
                    found.frames.remove();
                    found.frames = Arc::new(made);
                    found.generation = generation;
                    grown = Some(path.to_string_lossy().into_owned());
                }
            }
        }
        self.send(ToHelper::Resize {
            page,
            width,
            height,
            scale,
            frames: grown,
        });
    }

    /// Holds back what the person does in a page while what it gives lives.
    pub fn holds(&self, page: PageId) -> Holding {
        if let Some(found) = locked(&self.inner.pages).get_mut(&page) {
            found.holds += 1;
        }
        Holding {
            web: self.clone(),
            page,
        }
    }

    fn lets_go(&self, page: PageId) {
        let mut pages = locked(&self.inner.pages);
        let Some(found) = pages.get_mut(&page) else {
            return;
        };
        found.holds = found.holds.saturating_sub(1);
        if found.holds > 0 {
            return;
        }
        // Sent before anything done next is, which waits on the pages.
        let held = std::mem::take(&mut found.held);
        if let Some(process) = self.process() {
            for message in held {
                process.send(&message);
            }
        }
    }

    /// The size a page was last given.
    pub(crate) fn size_of(&self, page: PageId) -> Option<(u32, u32, f32)> {
        locked(&self.inner.pages).get(&page).map(|found| found.size)
    }

    /// Closes a page; its opener hears [`FromHelper::Closed`].
    pub fn close(&self, page: PageId) {
        self.send(ToHelper::Close { page });
    }

    /// The page's DevTools, while it is open.
    pub fn devtools(&self, page: PageId) -> Option<Devtools> {
        let state = locked(&self.inner.pages).get(&page)?.devtools.clone();
        Some(Devtools {
            web: self.clone(),
            page,
            state,
        })
    }

    /// How many pages are open.
    pub fn pages(&self) -> usize {
        locked(&self.inner.pages).len()
    }
}

impl From<FromHelper> for PageEvent {
    fn from(line: FromHelper) -> Self {
        PageEvent::Said(line)
    }
}

#[derive(Default)]
struct DevtoolsState {
    /// A load that ended for a name and password was loaded once more.
    asked_who: AtomicBool,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, Sender<Result<Value, String>>>>,
    listeners: Mutex<Vec<Sender<Value>>>,
    /// The file input a press on was said (`Page.fileChooserOpened`), until the window answers what was chosen.
    choosing: Mutex<Option<Chooser>>,
}

/// A file input pressed: its element, and whether it takes several files or a folder's.
#[derive(Clone, Copy)]
struct Chooser {
    input: i64,
    many: bool,
    folder: bool,
}

/// The files of a folder and of those in it, in order, each with where it is from the folder's own name on
/// (`album/one.txt`), as a page reads it (`webkitRelativePath`). A link to a folder isn't followed.
fn files_of(folder: &Path) -> Vec<(String, String)> {
    let under = folder.parent().unwrap_or(folder);
    let (mut files, mut folders) = (Vec::new(), vec![folder.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if path.is_file() {
                let from = path.strip_prefix(under).unwrap_or(&path);
                let from = from.to_string_lossy().replace('\\', "/");
                files.push((path.to_string_lossy().into_owned(), from));
            }
        }
    }
    files.sort();
    files
}

/// Gives a file input that takes a folder the files of one. CEF lists no folder for a windowless page, so the input
/// takes them as files, and each says where it is in the folder before the page hears of any.
fn gives_folder(devtools: &Devtools, input: i64, folder: &Path) {
    const WITHIN: Duration = Duration::from_secs(10);
    let (files, from): (Vec<_>, Vec<_>) = files_of(folder).into_iter().unzip();
    let given = (|| -> Result<(), String> {
        let node = json!({ "backendNodeId": input });
        let element = devtools.call("DOM.resolveNode", node, WITHIN)?;
        let on = element["object"]["objectId"].clone();
        let says = |script: &str, given: Value| {
            let params = json!({ "objectId": on, "functionDeclaration": script, "arguments": [{ "value": given }] });
            devtools.call("Runtime.callFunctionOn", params, WITHIN)
        };
        says(
            "function (from) {
                const [folder, many] = [this.getAttribute('webkitdirectory'), this.multiple]
                this.takesFolder = () => {
                    delete this.takesFolder
                    this.multiple = many
                    this.setAttribute('webkitdirectory', folder ?? '')
                }
                this.multiple = true
                this.removeAttribute('webkitdirectory')
                window.addEventListener('input', (event) => {
                    if (event.target !== this) return
                    Array.from(this.files, (file, at) => Object.defineProperty(file, 'webkitRelativePath', { value: from[at] }))
                    this.takesFolder?.()
                }, { capture: true, once: true })
            }",
            json!(from),
        )?;
        let params = json!({ "files": files, "backendNodeId": input });
        let set = devtools.call("DOM.setFileInputFiles", params, WITHIN);
        says("function () { this.takesFolder?.() }", Value::Null)?;
        set.map(|_| ())
    })();
    if let Err(why) = given {
        eprintln!("althar-web: a page wasn't given its folder: {why}");
    }
}

/// How often a call still waited for is asked whether to stop.
const LOOKS: Duration = Duration::from_millis(25);
/// Chromium's ERR_INVALID_AUTH_CREDENTIALS: how a load ends that Chrome's own code would have asked the person about.
const ASKED_WHO: i32 = -338;
/// The id of the call that asks what a pressed file input takes.
const CHOOSER: u64 = i32::MAX as u64;

/// The id of a DevTools call nothing waits on: its answer is dropped. Each its own, as Chromium refuses a call whose id one
/// still under way has, and past any a waited-for call reaches.
fn unheard() -> u64 {
    const FIRST: u32 = 1 << 30;
    static NEXT: AtomicU32 = AtomicU32::new(0);
    u64::from(FIRST + NEXT.fetch_add(1, Ordering::Relaxed) % (FIRST - 1))
}

/// Answers a site's ask for a name and password with the page it sent with it, less the ask: Chrome's own code ends a
/// load whose answer asks, to put a prompt over it that no windowless page has.
fn shows_answer(devtools: &Devtools, held: &Value) {
    const WITHIN: Duration = Duration::from_secs(10);
    let request = &held["requestId"];
    let asks = |header: &&Value| {
        let name = header["name"].as_str().unwrap_or_default();
        // The body is given whole and plain, whatever it came as.
        [
            "www-authenticate",
            "content-encoding",
            "content-length",
            "transfer-encoding",
        ]
        .iter()
        .all(|one| !name.eq_ignore_ascii_case(one))
    };
    let headers = held["responseHeaders"].as_array();
    let headers: Vec<&Value> = headers.into_iter().flatten().filter(asks).collect();
    let shown = devtools
        .call(
            "Fetch.getResponseBody",
            json!({ "requestId": request }),
            WITHIN,
        )
        .and_then(|sent| {
            let body = sent["body"].as_str().unwrap_or_default();
            let body = match sent["base64Encoded"].as_bool() {
                Some(true) => body.to_owned(),
                _ => STANDARD.encode(body),
            };
            let answer = json!({
                "requestId": request,
                "responseCode": held["responseStatusCode"],
                "responseHeaders": headers,
                "body": body,
            });
            devtools.call("Fetch.fulfillRequest", answer, WITHIN)
        });
    if shown.is_err() {
        // Said as a load that failed, then, rather than held for good.
        let _ = devtools.call(
            "Fetch.continueRequest",
            json!({ "requestId": request }),
            WITHIN,
        );
    }
}

/// Whether a document held on its way is a site's ask for a name and password.
fn asks_who(held: &Value) -> bool {
    let headers = held["responseHeaders"].as_array();
    held["responseStatusCode"] == 401
        && headers.into_iter().flatten().any(|header| {
            let name = header["name"].as_str().unwrap_or_default();
            name.eq_ignore_ascii_case("www-authenticate")
        })
}

/// Lets a document held on its way go on, where the event says one is: as it came, but for a site's ask for a name and
/// password, which is given none and shows what the site says to that. Whether the event was one.
fn lets_on(devtools: Devtools, event: &Value) -> bool {
    let held = &event["params"];
    let request = &held["requestId"];
    let (method, params) = match event["method"].as_str() {
        Some("Fetch.authRequired") => (
            "Fetch.continueWithAuth",
            json!({ "requestId": request, "authChallengeResponse": { "response": "CancelAuth" } }),
        ),
        Some("Fetch.requestPaused") if asks_who(held) => {
            let held = held.clone();
            std::thread::spawn(move || shows_answer(&devtools, &held));
            return true;
        }
        Some("Fetch.requestPaused") => ("Fetch.continueRequest", json!({ "requestId": request })),
        _ => return false,
    };
    let message = json!({ "id": unheard(), "method": method, "params": params });
    devtools.web.send(ToHelper::Devtools {
        page: devtools.page,
        message: message.to_string(),
    });
    true
}

/// What an element says for an attribute, none where it hasn't it.
fn attribute<'a>(element: &'a Value, named: &str) -> Option<&'a str> {
    // Each attribute's name, then its value.
    let all = element["attributes"].as_array()?;
    let (names, values) = (all.iter().step_by(2), all.iter().skip(1).step_by(2));
    let found = names
        .zip(values)
        .find(|(name, _)| name.as_str() == Some(named));
    found?.1.as_str()
}

/// What a file input takes, by its element and whether it takes several: a folder where it says `webkitdirectory`.
fn chooses(input: &Value, many: bool) -> &'static str {
    match attribute(input, "webkitdirectory") {
        Some(_) => "folder",
        None if many => "openMultiple",
        None => "open",
    }
}

impl DevtoolsState {
    fn heard(&self, message: &str) {
        let Ok(value) = serde_json::from_str::<Value>(message) else {
            return;
        };
        if let Some(id) = value.get("id").and_then(Value::as_u64) {
            if let Some(waiting) = locked(&self.waiting).remove(&id) {
                let answer = match value.get("error") {
                    Some(error) => Err(error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("failed")
                        .to_owned()),
                    None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                };
                let _ = waiting.send(answer);
            }
            return;
        }
        locked(&self.listeners).retain(|listener| listener.send(value.clone()).is_ok());
    }

    /// Answers each call that waits with why it never will be; who listens still does, as a page that crashed may load again.
    fn fail(&self, why: &str) {
        for (_, waiting) in locked(&self.waiting).drain() {
            let _ = waiting.send(Err(why.to_owned()));
        }
    }

    fn fail_all(&self, why: &str) {
        self.fail(why);
        locked(&self.listeners).clear();
    }
}

/// A page's DevTools protocol, as Electron's `webContents.debugger`: calls answered by their id, events heard by
/// whoever listens. Reached through CEF's own DevTools API, never a port any local process could open.
#[derive(Clone)]
pub struct Devtools {
    web: Web,
    page: PageId,
    state: Arc<DevtoolsState>,
}

impl Devtools {
    /// Sends a call and waits for its answer, up to `within`.
    pub fn call(&self, method: &str, params: Value, within: Duration) -> Result<Value, String> {
        self.call_in(None, method, params, within)
    }

    /// [`Self::call`], to a session under the page's own (a frame in a process of its own) where one is named.
    pub(crate) fn call_in(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        within: Duration,
    ) -> Result<Value, String> {
        self.asked(session, method, params, within, &|| false)
            .unwrap_or_else(|| Err(format!("{method} was stopped")))
    }

    /// Calls a method, unless `stops` says to stop waiting for its answer, asked every little while: none then.
    pub fn call_unless(
        &self,
        method: &str,
        params: Value,
        within: Duration,
        stops: &dyn Fn() -> bool,
    ) -> Option<Result<Value, String>> {
        self.asked(None, method, params, within, stops)
    }

    fn asked(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        within: Duration,
        stops: &dyn Fn() -> bool,
    ) -> Option<Result<Value, String>> {
        let id = self.state.next.fetch_add(1, Ordering::Relaxed) + 1;
        let (tell, answer) = mpsc::channel();
        locked(&self.state.waiting).insert(id, tell);
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        self.web.send(ToHelper::Devtools {
            page: self.page,
            message: message.to_string(),
        });
        let by = Instant::now() + within;
        let answered = loop {
            let left = by.saturating_duration_since(Instant::now());
            match answer.recv_timeout(left.min(LOOKS)) {
                Ok(answered) => break Some(answered),
                Err(mpsc::RecvTimeoutError::Timeout) if stops() => break None,
                Err(mpsc::RecvTimeoutError::Timeout) if !left.is_zero() => {}
                Err(_) => break Some(Err(format!("{method} wasn't answered in time"))),
            }
        };
        locked(&self.state.waiting).remove(&id);
        answered
    }

    /// Every event the page sends from now (`{"method":…,"params":…}`).
    pub fn events(&self) -> Receiver<Value> {
        let (tell, heard) = mpsc::channel();
        locked(&self.state.listeners).push(tell);
        heard
    }

    pub fn page(&self) -> PageId {
        self.page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_s_files_say_where_they_are_from_its_name_on() {
        let folder = std::env::temp_dir().join(format!("althar-folder-{}", std::process::id()));
        let album = folder.join("album");
        std::fs::create_dir_all(album.join("sea")).unwrap();
        std::fs::write(album.join("one.txt"), "1").unwrap();
        std::fs::write(album.join("sea").join("two.txt"), "2").unwrap();
        let from: Vec<String> = files_of(&album).into_iter().map(|(_, from)| from).collect();
        assert_eq!(from, ["album/one.txt", "album/sea/two.txt"]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_file_input_takes_a_folder_where_it_says_so() {
        let folder = json!({ "attributes": ["type", "file", "webkitdirectory", ""] });
        assert_eq!(chooses(&folder, true), "folder");
        let named = json!({ "attributes": ["name", "webkitdirectory"] });
        assert_eq!(chooses(&named, true), "openMultiple");
        assert_eq!(chooses(&Value::Null, false), "open");
    }

    #[test]
    fn a_call_is_answered_by_its_id_and_an_event_reaches_every_listener() {
        let state = Arc::new(DevtoolsState::default());
        let (tell, answer) = mpsc::channel();
        locked(&state.waiting).insert(7, tell);
        let (listen, events) = mpsc::channel();
        locked(&state.listeners).push(listen);
        state.heard(r#"{"method":"Page.loadEventFired","params":{"timestamp":1}}"#);
        state.heard(r#"{"id":7,"result":{"data":"x"}}"#);
        assert_eq!(answer.recv().unwrap(), Ok(json!({ "data": "x" })));
        assert_eq!(events.recv().unwrap()["method"], "Page.loadEventFired");
        let (tell, answer) = mpsc::channel();
        locked(&state.waiting).insert(8, tell);
        state.heard(r#"{"id":8,"error":{"code":-32000,"message":"No node"}}"#);
        assert_eq!(answer.recv().unwrap(), Err("No node".into()));
        state.heard("not json");
    }

    #[test]
    fn a_page_that_crashed_answers_who_waits_and_is_listened_to_still() {
        let state = DevtoolsState::default();
        let ((tell, answer), (listen, events)) = (mpsc::channel(), mpsc::channel());
        locked(&state.waiting).insert(7, tell);
        locked(&state.listeners).push(listen);
        state.fail("the page stopped");
        assert_eq!(answer.recv().unwrap(), Err("the page stopped".into()));
        state.heard(r#"{"method":"Page.loadEventFired","params":{}}"#);
        assert!(events.try_recv().is_ok());
    }

    #[test]
    fn who_waits_on_what_a_page_says_holds_none_of_its_frames() {
        let (tell, heard) = mpsc::channel();
        let frame = PageEvent::Frame {
            width: 1,
            height: 1,
            pixels: Arc::new(vec![0; 4]),
        };
        frame.but_frames(&tell);
        PageEvent::Gone.but_frames(&tell);
        assert!(matches!(heard.try_recv(), Ok(PageEvent::Gone)));
        assert!(heard.try_recv().is_err());
    }

    #[test]
    fn a_page_cannot_open_before_cef_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let web = Web::new("nowhere".into(), dir.path().into(), "t");
        let opening = Opening {
            url: "about:blank".into(),
            width: 10,
            height: 10,
            scale: 1.0,
            purpose: Purpose::Beside,
            profile: None,
            listening: vec![],
            allowed: vec![],
        };
        assert_eq!(web.open(opening.clone(), |_| ()), Err(OpenError::NoCef));
        web.set_cef(dir.path().into());
        assert!(matches!(
            web.open(opening, |_| ()),
            Err(OpenError::NotStarted(_))
        ));
        assert_eq!(web.pages(), 0);
        assert!(!web.running());
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_ends_before_it_is_ready_is_started_headless_next() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let helper = dir.path().join("helper");
        std::fs::write(&helper, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let web = Web::new(
            helper,
            dir.path().into(),
            format!("headless-{}", std::process::id()),
        );
        web.set_cef(dir.path().into());
        let opening = Opening {
            url: "about:blank".into(),
            width: 10,
            height: 10,
            scale: 1.0,
            purpose: Purpose::Beside,
            profile: None,
            listening: vec![],
            allowed: vec![],
        };
        let (tell, heard) = mpsc::channel();
        web.open(opening, move |event| {
            let _ = tell.send(event);
        })
        .unwrap();
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(10)).unwrap(),
            PageEvent::Gone
        );
        assert!(!web.running());
        assert_eq!(web.headless(), cfg!(target_os = "linux"));
    }

    /// A stand-in for the helper that writes down what it is told, and ends when told to go to a page called `end`.
    #[cfg(unix)]
    #[test]
    fn pages_are_silent_while_hushed_in_a_helper_started_anew_too() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (helper, told) = (dir.path().join("helper"), dir.path().join("told"));
        let script = format!(
            "#!/bin/sh\necho '{{\"is\":\"ready\",\"version\":\"x\"}}'\necho started >> {0}\n\
             while read -r line; do echo \"$line\" >> {0}; case \"$line\" in *about:end*) exit 1;; esac; done\n",
            told.display()
        );
        std::fs::write(&helper, script).unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = format!("hushed-{}", std::process::id());
        let web = Web::new(helper, dir.path().into(), run);
        web.set_cef(dir.path().into());
        let open = |url: &str| {
            let (tell, heard) = mpsc::channel();
            let opening = Opening {
                url: url.into(),
                width: 10,
                height: 10,
                scale: 1.0,
                purpose: Purpose::Shot,
                profile: None,
                listening: vec![],
                allowed: vec![],
            };
            let hear = move |event| drop(tell.send(event));
            (web.open(opening, hear).unwrap(), heard)
        };
        // What each helper heard of silence, in order, once it is as long as expected.
        let heard = |expected: &[&str]| {
            let by = Instant::now() + Duration::from_secs(10);
            loop {
                let all = std::fs::read_to_string(&told).unwrap_or_default();
                let said: Vec<&str> = (all.lines())
                    .filter_map(|line| match line {
                        "started" => Some("started"),
                        _ if !line.contains("silent") => None,
                        _ if line.contains("true") => Some("silent"),
                        _ => Some("sounds"),
                    })
                    .collect();
                if said == expected {
                    return;
                }
                assert!(Instant::now() < by, "{said:?}");
                thread::sleep(Duration::from_millis(20));
            }
        };
        // Before any helper runs, nothing is told, and the one that starts is told first.
        let first = web.hush();
        let _page = open("about:blank");
        heard(&["started", "silent"]);
        // Held twice, it sounds again once both let go.
        let second = web.hush();
        drop(first);
        let (_, ends) = open("about:end");
        while ends.recv_timeout(Duration::from_secs(10)).unwrap() != PageEvent::Gone {}
        let _page = open("about:blank");
        heard(&["started", "silent", "silent", "started", "silent"]);
        drop(second);
        heard(&["started", "silent", "silent", "started", "silent", "sounds"]);
        web.stop_now();
    }

    #[test]
    fn a_profile_is_a_folder_under_the_cache_and_never_a_path_out_of_it() {
        let web = Web::new("x".into(), "/cache".into(), "t");
        // Joined as the platform joins a path: with a backslash on Windows.
        let under = std::path::Path::new("/cache").join("task-1");
        assert_eq!(web.profile_dir("task-1").map(PathBuf::from), Some(under));
        assert_eq!(web.profile_dir("../etc"), None);
        assert_eq!(web.profile_dir(""), None);
    }
}
