//! What an agent asks of the page beside its conversation, carried out (`main/browser/pages.ts`'s `drive`): what is open,
//! going somewhere, back and forward, the viewport, the logs and the page's dialogs here; reading it and acting on it by
//! [`crate::acting`]. Whatever can't be done is said in words.
//!
//! Calls on one page go one at a time: two made together would press over each other. One that waited behind an action the
//! person's own input stopped isn't done, nor is one the runtime gave up on before its turn; an action under way as it
//! does stops at its next step.
//!
//! Blocking: each call is carried out on a thread of the shell's own.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::acting::{Acting, Around, DIALOG_OPEN, Now, lines, named_in, settled};
use crate::addresses::{self, FrameKind, refusal_of, sign_in_of, typed_address};
use crate::agent::{Agent, Answer, Cdp};
use crate::beside::{Asleep, BLANK, Beside, LOAD, Line, PageMove, Standing, arrived, locked};
use crate::bridge::{LogKind as AskedLogs, PageCall, PageMoveWord, PageTarget, PageViewport};
use crate::cookies::{Owner, OwnerKind};
use crate::devices::Viewport;
use crate::drive::PACE;
use crate::drive::logs::{Logs, MOST_READ, Which, log_words, read_logs, trouble_since};
use crate::drive::words::{
    self, Cause, GAVE_UP, LEFT_UNSAVED, NO_DIALOG, NO_TUNNEL, NOT_AN_ADDRESS, POINTING, PageFacts,
    PageLine, Place, QUITTING, STILL_LOADING, Whose, YIELDED_QUEUED, answered_words, dialog_words,
    line_words, no_window, nothing_open, place_words, refusal_words, shown, sign_in_words,
    stale_ref, state_words, viewport_words,
};
use crate::protocol::{PageId, ToHelper};
use crate::web::Devtools;

type Done = Result<Answer, String>;

/// Where the calls on one page stand.
#[derive(Default)]
pub(crate) struct Desk {
    /// Held by the call that is carried out.
    turn: Mutex<()>,
    /// How many times the person's input stopped one.
    yields: AtomicU64,
    /// The documents it has shown, counted.
    pub(crate) documents: AtomicU64,
    /// The document its last snapshot's references are of; `Some(None)` where it went while it was read.
    refs: Mutex<Option<Option<u64>>>,
    /// It asked to stay, as an agent's action left it.
    pub(crate) left_unsaved: AtomicBool,
    /// The sites its owner's pages and their frames have shown, whose storage goes as it is cleared; kept in the profile's
    /// own folder, so those of an earlier launch are known.
    pub(crate) origins: Mutex<HashSet<String>>,
    pub(crate) kept_in: Option<PathBuf>,
}

impl Desk {
    /// Its page slept: the refs an agent holds are of the page as it was before.
    pub(crate) fn sleeps(&self) {
        *locked(&self.refs) = Some(None);
    }

    /// The desk of a page whose profile is in `folder`.
    pub(crate) fn of(folder: Option<String>) -> Desk {
        let kept_in = folder.map(|folder| PathBuf::from(folder).join(SITES));
        let kept = (kept_in.as_ref()).and_then(|path| std::fs::read(path).ok());
        let origins = kept.and_then(|kept| serde_json::from_slice(&kept).ok());
        Desk {
            origins: Mutex::new(origins.unwrap_or_default()),
            kept_in,
            ..Desk::default()
        }
    }

    /// Keeps the site of an address a page showed.
    pub(crate) fn shows(&self, address: &str) {
        let origin = url::Url::parse(address).map(|url| url.origin());
        let Ok(origin @ url::Origin::Tuple(..)) = origin else {
            return;
        };
        let mut origins = locked(&self.origins);
        if !origins.insert(origin.ascii_serialization()) {
            return;
        }
        if let Some(path) = &self.kept_in
            && let Ok(said) = serde_json::to_vec(&*origins)
        {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(path, said);
        }
    }
}

/// The file in a profile's folder that says which sites its pages have shown.
const SITES: &str = "althar-sites.json";

/// A page's DevTools for an agent: a call stops where the page opens a dialog, which holds everything in it.
struct Watched {
    devtools: Devtools,
    standing: Arc<Mutex<Standing>>,
}

impl Cdp for Watched {
    fn call(&self, method: &str, params: Value, within: Duration) -> Result<Value, String> {
        let open = || locked(&self.standing).dialog.is_some();
        if open() {
            return Err(DIALOG_OPEN.to_owned());
        }
        let started = Instant::now();
        match self.devtools.call_unless(method, params, within, &open) {
            None => Err(DIALOG_OPEN.to_owned()),
            Some(Err(_)) if started.elapsed() >= within => {
                let what = match method {
                    "Page.captureScreenshot" => "for a picture of it",
                    "Runtime.evaluate" => "Althar’s reading of it",
                    _ if method.starts_with("Input.") => "the input sent to it",
                    _ => method,
                };
                Err(format!(
                    "it didn’t answer {what} within {} seconds",
                    within.as_secs()
                ))
            }
            Some(answer) => answer,
        }
    }
}

/// An owner's page, open, with an agent at it.
struct Desked<'a> {
    beside: &'a Beside,
    owner: &'a str,
    page: PageId,
    standing: Arc<Mutex<Standing>>,
    logs: Arc<Mutex<Logs>>,
    desk: Arc<Desk>,
    gave_up: &'a AtomicBool,
}

impl Around for Desked<'_> {
    fn now(&self) -> Now {
        let shown = self.beside.shows(self.owner).is_some();
        let standing = locked(&self.standing);
        Now {
            address: if standing.url == BLANK {
                String::new()
            } else {
                standing.url.clone()
            },
            title: standing.title.clone(),
            loading: standing.loading,
            line: standing.line.as_ref().map(line_of),
            viewport: standing.viewport,
            scale: if standing.viewport == Viewport::Fit {
                1.0
            } else {
                standing.scale
            },
            mobile: standing.mobile,
            pointing: standing.pointing,
            dialog: standing.dialog.clone(),
            left_unsaved: self.desk.left_unsaved.load(Ordering::SeqCst),
            shown,
            document: self.desk.documents.load(Ordering::SeqCst),
        }
    }

    fn mark(&self) -> u64 {
        locked(&self.logs).mark()
    }

    fn trouble(&self, since: u64) -> String {
        trouble_since(&locked(&self.logs), since)
    }

    fn gone(&self) -> bool {
        self.beside.page_of(self.owner) != Some(self.page)
    }

    fn gave_up(&self) -> bool {
        self.gave_up.load(Ordering::SeqCst)
    }

    fn stands(&self) {
        self.beside.stood(self.owner);
    }

    fn yields(&self) {
        self.desk.yields.fetch_add(1, Ordering::SeqCst);
        self.beside.stood(self.owner);
    }

    fn read(&self, document: Option<u64>) {
        *locked(&self.desk.refs) = Some(document);
    }
}

fn said(text: impl Into<String>) -> Done {
    Ok(Answer {
        text: text.into(),
        picture: None,
    })
}

pub(crate) fn whose(owner: &Owner) -> Whose {
    match owner.kind {
        OwnerKind::Task => Whose::Task,
        OwnerKind::Project => Whose::Project,
    }
}

fn refusal_said(refusal: addresses::Refusal) -> words::Refusal {
    match refusal {
        addresses::Refusal::File => words::Refusal::File,
        addresses::Refusal::Scheme => words::Refusal::Scheme,
        addresses::Refusal::Address => words::Refusal::Address,
    }
}

fn service_said(service: addresses::SignInService) -> words::SignInService {
    match service {
        addresses::SignInService::Claude => words::SignInService::Claude,
        addresses::SignInService::GitHub => words::SignInService::GitHub,
        addresses::SignInService::GitLab => words::SignInService::GitLab,
        addresses::SignInService::Linear => words::SignInService::Linear,
    }
}

/// The line under the page's bar, as an agent hears it.
fn line_of(line: &Line) -> PageLine {
    match line.clone() {
        Line::Refused(refusal) => PageLine::Refused {
            refusal: refusal_said(refusal),
        },
        Line::SignIn(service) => PageLine::SignIn {
            service: service_said(service),
        },
        Line::Asked { asked, host } => PageLine::Asked { asked, host },
        Line::Download { name, offered } => PageLine::Download { name, offered },
        Line::Failed { host } => PageLine::Failed { host },
        Line::Preview => PageLine::Preview,
        Line::Gone => PageLine::Gone,
    }
}

/// An address's scheme, with its colon; empty where it is none.
fn scheme_of(address: &str) -> String {
    url::Url::parse(address).map_or_else(|_| String::new(), |url| format!("{}:", url.scheme()))
}

/// Whether going from one address to another stays on its page: the same but for what is after `#`.
fn within_page(from: &str, to: &str) -> bool {
    let bare = |address: &str| address.split('#').next().unwrap_or("").to_owned();
    to.contains('#') && from != to && bare(from) == bare(to)
}

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

impl Desked<'_> {
    fn devtools(&self) -> Result<Watched, String> {
        Ok(Watched {
            devtools: self
                .beside
                .web()
                .devtools(self.page)
                .ok_or_else(|| words::could_not("it closed"))?,
            standing: self.standing.clone(),
        })
    }

    fn acts<R>(&self, does: impl FnOnce(&Acting<'_, Watched>) -> R) -> Result<R, String> {
        let devtools = self.devtools()?;
        let agent = Agent::new(&devtools, self.beside.overlay(), self.beside.mac());
        Ok(does(&Acting {
            agent,
            around: self,
        }))
    }

    /// Why a call can't go on the page now: the person pointing at it, a dialog it holds for, a ref from a document it no
    /// longer shows. Asked as a call is made, and again as its turn comes.
    fn held_up(&self, call: &PageCall) -> Result<(), String> {
        let reads = matches!(
            call,
            PageCall::Snapshot { .. } | PageCall::Screenshot { .. } | PageCall::Wait { .. }
        );
        let now = self.now();
        if now.pointing && !reads {
            return Err(POINTING.to_owned());
        }
        if let Some(dialog) = &now.dialog
            && !matches!(call, PageCall::Dialog { .. })
        {
            return Err(dialog_words(dialog, false));
        }
        if let Some(PageTarget::Ref(named)) = named_in(call)
            && locked(&self.desk.refs).is_some_and(|of| of != Some(now.document))
        {
            return Err(stale_ref(named));
        }
        Ok(())
    }

    /// Carries out a call once those before it are done.
    fn alone(&self, call: &PageCall, work: impl FnOnce() -> Done) -> Done {
        let yields = self.desk.yields.load(Ordering::SeqCst);
        let _turn = locked(&self.desk.turn);
        if self.gave_up() {
            return Err(GAVE_UP.to_owned());
        }
        if self.desk.yields.load(Ordering::SeqCst) != yields {
            return Err(YIELDED_QUEUED.to_owned());
        }
        self.held_up(call)?;
        work()
    }

    /// Carries out what acts on the page, which says so meanwhile, and for a moment after.
    fn busy(&self, work: impl FnOnce() -> Done) -> Done {
        self.beside.busy(self.owner);
        self.desk.left_unsaved.store(false, Ordering::SeqCst);
        let done = work();
        self.beside.fade(self.owner);
        done
    }

    /// What a page that went somewhere says after where: what the guards did and went wrong meanwhile.
    fn went(&self, first: String, line: Option<&PageLine>, mark: u64, loading: bool) -> Done {
        let now = self.now();
        let guard = (now.line.as_ref()).filter(|now| Some(*now) != line);
        said(lines(vec![
            first,
            if loading && now.loading {
                STILL_LOADING.to_owned()
            } else {
                String::new()
            },
            if now.left_unsaved {
                LEFT_UNSAVED.to_owned()
            } else {
                String::new()
            },
            line_words(guard).unwrap_or_default(),
            self.trouble(mark),
            (now.dialog.as_ref()).map_or_else(String::new, |dialog| dialog_words(dialog, true)),
            format!("Log mark: {}.", self.mark()),
        ]))
    }

    /// Goes to an address, and waits for it as long as a load may take.
    fn opening(&self, typed: &str, just_opened: bool) -> Done {
        self.busy(|| {
            let (from, before) = {
                let mut standing = locked(&self.standing);
                standing.line = None;
                (standing.url.clone(), standing.loads)
            };
            // A page opened for it is on its way there already: any load it has ended since is that one.
            let before = if just_opened { 0 } else { before };
            let mark = if just_opened { 0 } else { self.mark() };
            if !just_opened {
                self.beside.go(self.owner, self.page, typed);
            }
            let stays = !just_opened && within_page(&from, typed);
            let started = Instant::now();
            while started.elapsed() < LOAD {
                std::thread::sleep(ms(30));
                let standing = locked(&self.standing);
                let loaded = standing.loads > before && !standing.loading;
                let there = stays && !standing.loading && started.elapsed() > ms(PACE.settle);
                if loaded || there || standing.dialog.is_some() {
                    break;
                }
            }
            // What the page loads after its document is waited for as long as a load is.
            settled(self);
            self.beside.offer(self.owner, self.page);
            let now = self.now();
            match &now.line {
                Some(line @ (PageLine::Failed { .. } | PageLine::Gone)) => {
                    return Err(format!(
                        "{} Check that it is running (run_project starts the project), then open it again.",
                        line_words(Some(line)).unwrap_or_default()
                    ));
                }
                Some(line @ (PageLine::Refused { .. } | PageLine::SignIn { .. })) => {
                    return Err(line_words(Some(line)).unwrap_or_default());
                }
                _ => {}
            }
            let place = place_words(self.beside.place(self.owner));
            let opened = format!("Opened {}, {place}.", shown(&now.address, &now.title));
            self.went(opened, None, mark, true)
        })
    }

    fn moving(&self, to: PageMoveWord) -> Done {
        let (back, forward) = {
            let standing = locked(&self.standing);
            (standing.back, standing.forward)
        };
        let (goes, went) = match to {
            PageMoveWord::Back if !back => {
                return Err("There is no earlier page to go back to.".into());
            }
            PageMoveWord::Forward if !forward => {
                return Err("There is no later page to go forward to.".into());
            }
            PageMoveWord::Back => (PageMove::Back, "Went back to"),
            PageMoveWord::Forward => (PageMove::Forward, "Went forward to"),
            PageMoveWord::Reload => (PageMove::Reload, "Reloaded"),
            PageMoveWord::Stop => (PageMove::Stop, "Stopped loading"),
        };
        self.busy(|| {
            let (line, mark) = (self.now().line, self.mark());
            self.beside.person_move(self.owner, goes);
            std::thread::sleep(ms(PACE.settle));
            settled(self);
            let now = self.now();
            let went = format!("{went} {}.", shown(&now.address, &now.title));
            self.went(went, line.as_ref(), mark, false)
        })
    }

    fn viewing(&self, viewport: PageViewport) -> Done {
        let viewport = match viewport {
            PageViewport::Fit => Viewport::Fit,
            PageViewport::Desktop => Viewport::Desktop,
            PageViewport::Laptop => Viewport::Laptop,
            PageViewport::Tablet => Viewport::Tablet,
            PageViewport::Phone => Viewport::Phone,
        };
        self.busy(|| {
            locked(&self.standing).viewport = viewport;
            self.beside
                .emulate(self.page, &self.standing)
                .map_err(|why| words::could_not(&why))?;
            // The window draws it at the scale its place has for it.
            self.beside.changed(self.owner);
            std::thread::sleep(ms(PACE.settle));
            settled(self);
            said(format!(
                "The page is laid out as {}.",
                viewport_words(viewport)
            ))
        })
    }

    /// Answers the dialog the page shows, as its buttons would, and says what that set going.
    fn answering(&self, accept: bool, text: Option<&str>) -> Done {
        let now = self.now();
        let Some(dialog) = now.dialog else {
            return Err(NO_DIALOG.to_owned());
        };
        self.busy(|| {
            let mark = self.mark();
            self.beside.web().send(ToHelper::Answer {
                page: self.page,
                accept,
                text: text.map(str::to_owned),
            });
            locked(&self.standing).dialog = None;
            let after = self.acts(|acting| {
                // The action that opened the dialog left its focus on, which a page a dialog holds can't be told.
                acting.relax();
                acting.after(&now.address, now.line.as_ref(), mark)
            })?;
            let mut told = vec![answered_words(&dialog, accept, text)];
            told.extend(after);
            told.push(format!("Log mark: {}.", self.mark()));
            said(lines(told))
        })
    }

    fn logging(&self, since: u64, kind: AskedLogs) -> Done {
        let which = match kind {
            AskedLogs::All => Which::All,
            AskedLogs::Console => Which::Console,
            AskedLogs::Network => Which::Network,
        };
        let read = read_logs(&locked(&self.logs), since, which, MOST_READ);
        said(log_words(&read, since, which))
    }

    fn run(&self, call: &PageCall) -> Done {
        if let PageCall::Logs { since, kind } = call {
            return self.logging(*since, *kind);
        }
        self.held_up(call)?;
        let done = match call {
            PageCall::Wait { .. } => self.acts(|acting| acting.run(call))?,
            PageCall::Move { r#move } => self.alone(call, || self.moving(*r#move)),
            PageCall::Viewport { viewport } => self.alone(call, || self.viewing(*viewport)),
            PageCall::Dialog { accept, text } => {
                self.alone(call, || self.answering(*accept, text.as_deref()))
            }
            PageCall::Snapshot { .. } | PageCall::Screenshot { .. } => {
                self.alone(call, || self.acts(|acting| acting.run(call))?)
            }
            _ => self.alone(call, || {
                self.busy(|| self.acts(|acting| acting.run(call))?)
            }),
        };
        // A dialog the page opened while it was read, or before this could act.
        match (done, self.now().dialog) {
            (Err(why), Some(dialog)) if why == DIALOG_OPEN => Err(dialog_words(&dialog, false)),
            (Err(why), None) if why == DIALOG_OPEN => {
                Err(words::could_not("a dialog it showed has gone"))
            }
            (done, _) => done,
        }
    }
}

impl Beside {
    fn desked<'a>(&'a self, owner: &'a str, gave_up: &'a AtomicBool) -> Option<Desked<'a>> {
        let pages = locked(&self.pages);
        let held = pages.get(owner)?;
        Some(Desked {
            beside: self,
            owner,
            page: held.page,
            standing: held.standing.clone(),
            logs: held.logs.clone(),
            desk: held.desk.clone(),
            gave_up,
        })
    }

    /// Lays a page that woke out at the viewport it slept at, and waits where a phone's has it load again.
    fn laid_out(&self, page: PageId, standing: &Arc<Mutex<Standing>>) {
        let (viewport, loads) = {
            let standing = locked(standing);
            (standing.viewport, standing.loads)
        };
        if viewport != Viewport::Fit
            && self.emulate(page, standing).is_ok()
            && locked(standing).mobile
        {
            arrived(standing, loads);
        }
    }

    /// Where an owner's page is, for an agent.
    fn place(&self, owner: &str) -> Place {
        self.shows(owner).unwrap_or(Place::Waiting)
    }

    /// What is open beside a conversation, without waking or opening anything.
    fn facts(&self, owner: &Owner) -> PageFacts {
        let going = AtomicBool::new(false);
        let none = PageFacts {
            whose: whose(owner),
            window: self.has_window(),
            open: false,
            address: String::new(),
            title: String::new(),
            viewport: Viewport::Fit,
            place: Place::Waiting,
            loading: false,
            back: false,
            forward: false,
            line: None,
            mark: 0,
            dialog: None,
        };
        if let Some(desked) = self.desked(&owner.id, &going) {
            let now = desked.now();
            let (back, forward) = {
                let standing = locked(&desked.standing);
                (standing.back, standing.forward)
            };
            return PageFacts {
                open: true,
                address: now.address,
                title: now.title,
                viewport: now.viewport,
                place: self.place(&owner.id),
                loading: now.loading,
                back,
                forward,
                line: now.line,
                mark: desked.mark(),
                dialog: now.dialog,
                ..none
            };
        }
        match locked(&self.asleep).get(&owner.id) {
            Some(asleep) => PageFacts {
                open: true,
                address: asleep.url.clone(),
                title: asleep.title.clone(),
                viewport: asleep.viewport,
                mark: asleep.mark,
                place: Place::Asleep,
                ..none
            },
            None => none,
        }
    }

    /// Tells the window of a page an agent opened or woke that it doesn't show, so it is put beside its conversation, and
    /// gives it a moment to: where its conversation isn't on screen, it stays out of sight.
    fn offer(&self, owner: &str, page: PageId) {
        if self.shows(owner).is_some() {
            return;
        }
        self.tell(owner, Some(page));
        let by = Instant::now() + ms(PACE.settle * 6);
        while self.shows(owner).is_none() && Instant::now() < by {
            std::thread::sleep(ms(30));
        }
    }

    fn opens(&self, owner: &Owner, call: &PageCall, url: &str, gave_up: &AtomicBool) -> Done {
        if let Some(desked) = self.desked(&owner.id, gave_up) {
            desked.held_up(call)?;
        }
        // A run on a worker opens through its tunnel, at the tunnel's own address.
        let url = self.through(&owner.id, url).ok_or(NO_TUNNEL)?;
        let typed = typed_address(&url).ok_or(NOT_AN_ADDRESS)?;
        if let Some(refusal) = refusal_of(&typed, FrameKind::Top) {
            return Err(refusal_words(
                refusal_said(refusal),
                Cause::Open,
                &scheme_of(&typed),
            ));
        }
        if let Some(service) = sign_in_of(&typed) {
            // It goes to the person's browser, as it does from the page's own bar; one asleep wakes to say so.
            let asleep = locked(&self.asleep).get(&owner.id).cloned();
            if let (Some(asleep), None) = (asleep, self.page_of(&owner.id)) {
                let (page, standing) = self.wake(owner, &asleep)?;
                self.laid_out(page, &standing);
            }
            self.say(&owner.id, Some(Line::SignIn(service)));
            self.goes_outside(&typed);
            return Err(sign_in_words(service_said(service), Cause::Open));
        }
        let opened = self.page_of(&owner.id).is_none();
        if opened {
            // One asleep keeps its viewport and its log where it is sent.
            let asleep = locked(&self.asleep).get(&owner.id).cloned();
            match asleep {
                Some(asleep) => self.wake(
                    owner,
                    &Asleep {
                        url: typed.clone(),
                        ..asleep
                    },
                )?,
                None => self.open(owner, &typed)?,
            };
            if let Some((page, standing)) = self.held(&owner.id) {
                self.laid_out(page, &standing);
            }
        }
        let desked = self
            .desked(&owner.id, gave_up)
            .ok_or_else(|| words::could_not("it closed"))?;
        desked.alone(call, || desked.opening(&typed, opened))
    }

    /// Carries out a call on its owner's page, one asleep woken first where it was.
    pub(crate) fn driven(&self, owner: &Owner, call: &PageCall, gave_up: &AtomicBool) -> Done {
        if self.is_quitting() {
            return Err(QUITTING.to_owned());
        }
        if matches!(call, PageCall::State) {
            return said(state_words(&self.facts(owner)));
        }
        if !self.has_window() {
            return Err(no_window(whose(owner)));
        }
        if let PageCall::Open { url } = call {
            return self.opens(owner, call, url, gave_up);
        }
        let asleep = locked(&self.asleep).get(&owner.id).cloned();
        if let (Some(asleep), None) = (asleep, self.page_of(&owner.id)) {
            // Its profile as it was, before the call is carried out.
            let (page, standing) = self.wake(owner, &asleep)?;
            arrived(&standing, 0);
            self.laid_out(page, &standing);
            self.offer(&owner.id, page);
        }
        let desked = self
            .desked(&owner.id, gave_up)
            .ok_or_else(|| nothing_open(whose(owner)))?;
        self.drawing(&owner.id, || desked.run(call))
    }
}
