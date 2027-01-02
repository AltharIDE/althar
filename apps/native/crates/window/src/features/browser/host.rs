//! What opens a page, given by the app: its web content is a program of its own the window's screens don't know
//! (crates/app/src/pages.rs). Where none is given, as in a test, every address goes to the person's browser.

use std::rc::Rc;
use std::sync::Arc;

use althar_kit_reads::shell::{LinkNote, ThreadShell};
use gpui_kit::{AnyView, App, Global, SharedString, Task, Window};

use super::opener::{ConversationRuns, Goes, Links, PageRun, link_goes, link_note, run_goes};
use crate::features::canvases::actions::DownloadFormat;
use crate::features::canvases::model::{BoardPart, BoardsKey, Pin};
use crate::shared::cards::run_of::RunOpen;
use crate::shared::composer::chips_view::Reopens;
use crate::shared::composer::picked::{Picked, Rect};
use crate::shared::items::images::ReadImage;

/// The app's pages, as a conversation opens them.
pub trait PageHost {
    /// Where the person has links from a conversation open (Settings › Browser), as it is now.
    fn links(&self) -> Links;
    /// Shows the owner's page beside its conversation at `address`, with the run it is of, where it is one's. Whether it
    /// does: not where this computer can draw no page, or the owner gets none.
    fn beside(&self, owner: &str, address: &str, run: Option<&RunOpen>, cx: &mut App) -> bool;
    /// Runs a run of the conversation's again, which the page beside it shows starting at once, and goes on to where it
    /// was at `address` once it answers. Whether it does: not where nothing shows its page.
    fn again(&self, _: &str, _: &PageRun, _: &str, _: &mut App) -> bool {
        false
    }
    /// Opens a comment made on the owner's page again, on its element.
    fn reopen(&self, _: &str, _: &str, _: &mut App) {}
    /// Points at a page to comment on it, or stops: the one in `tab`'s tab where one is on show, else the one beside the
    /// conversation on show.
    fn comment(&self, _tab: Option<&str>, _: &mut Window, _: &mut App) {}
    /// The owner's page as its own tab draws it; none where the app has none.
    fn tab(&self, _: &str, _: &mut App) -> Option<AnyView> {
        None
    }
    /// What the owner's page is called: its title, or its address where it has none.
    fn title(&self, _: &str) -> Option<String> {
        None
    }
    /// Puts the owner's page beside its conversation, on show, or takes it away again, still there: whether it has one.
    fn toggle(&self, _: &str, _: &mut App) -> bool {
        false
    }
    /// Takes the owner's page away from beside its conversation, still there, as something else opens in its place.
    fn hide(&self, _: &str, _: &mut App) {}
    /// Closes the owner's page.
    fn close(&self, _: &str, _: &mut App) {}
    /// Opens a conversation's link in the person's browser: plain http to the web too, as a thread's link may.
    fn outside(&self, address: &str, cx: &mut App);
    /// Draws a version of a canvas, a page or boards; none where this computer can draw no page.
    fn canvas(
        &self,
        _: CanvasAt,
        _: ShownBefore,
        _: HearsCanvas,
        _: &mut App,
    ) -> Option<CanvasPlace> {
        None
    }
    /// Shows a file in the viewer, `drawn` told once it is there to be looked at; none where this computer can draw no
    /// page. One it can't show is offered in its own app, by `opens_app`, where its kind has one.
    fn viewer(
        &self,
        _: FileAt,
        _opens_app: Option<OpensApp>,
        _drawn: Rc<dyn Fn(&mut App)>,
        _: &mut App,
    ) -> Option<AnyView> {
        None
    }
    /// Clears what a deleted canvas's pages kept, by its project's id and its own.
    fn forget_canvas(&self, _: &str, _: &str, _: &mut App) {}
    /// Whether a version of a canvas can be downloaded here.
    fn downloads(&self) -> bool {
        false
    }
    /// Downloads a version of a canvas: asks where, at once, and makes it there; why it failed, where it did. Calling it
    /// off isn't failing.
    fn download(&self, _: CanvasDownload, _: &mut App) -> Task<Result<(), String>> {
        Task::ready(Ok(()))
    }
    /// A file of a version of a canvas, read from the artifact store where it is on this computer.
    fn canvas_file(&self, _: &str, _: &str, _: &mut App) -> Task<Option<Vec<u8>>> {
        Task::ready(None)
    }
}

/// A version of a canvas to download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasDownload {
    pub at: CanvasAt,
    /// What it is saved as.
    pub name: String,
    pub format: DownloadFormat,
    /// What a diagram says, for its drawing to be made from.
    pub diagram: Option<String>,
}

/// A file's bytes, read as they are wanted.
#[derive(Clone)]
pub struct FilePieces {
    pub size: u64,
    /// The bytes from a place, at most so many; fewer where a piece ends sooner, and none only past the end. It blocks
    /// until they come.
    pub read: ReadPiece,
}

/// Reads so many bytes of a file from a place in it.
pub type ReadPiece = Arc<dyn Fn(u64, u64) -> std::io::Result<Vec<u8>> + Send + Sync>;

/// Opens a file in the app its kind has.
pub type OpensApp = Rc<dyn Fn(&mut App)>;

/// A file for the viewer.
#[derive(Clone)]
pub enum FileAt {
    /// A version's of an artifact, in the artifact store: the file its manifest has at a path.
    Artifact { manifest: String, path: String },
    /// A thread's, from its workspace, by its name, which says what it is shown as.
    Pieces { name: String, pieces: FilePieces },
}

/// A version of a canvas to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasAt {
    pub project_id: String,
    pub canvas_id: String,
    pub version: u32,
    pub manifest: String,
    /// A canvas of boards, laid out on Althar's ground.
    pub boards: bool,
    /// What its chip on that ground says: none in the artifact's own room, whose head says it.
    pub chip: Option<Chip>,
}

/// How a canvas of boards last showed, for its ground to start by: empty where it never did.
pub type ShownBefore = serde_json::Map<String, serde_json::Value>;

/// What a canvas's chip says beside a conversation, where the canvas's own view draws it: its title, and whether it
/// takes a comment on all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chip {
    pub title: String,
    pub comment: bool,
}

/// What a canvas's view says.
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasNews {
    /// There to be looked at.
    Drawn,
    /// A part of a board pointed at, for a comment on it.
    Pointed(Box<CanvasPointed>),
    /// A comment's pin pressed.
    Pin(u32),
    /// A key the window acts on: `escape`, `older`, `newer`, or its chip's `open`, `close` and `comment`.
    Key(String),
    /// How a canvas of boards shows now, as its ground has it.
    Shown(serde_json::Value),
}

/// A part of a board the person pointed at.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasPointed {
    pub part: BoardPart,
    pub picked: Picked,
    /// Where it shows in the view, in points.
    pub at: Rect,
    /// A picture of it.
    pub crop: Option<ReadImage>,
}

pub type HearsCanvas = Rc<dyn Fn(CanvasNews, &mut App)>;

/// A canvas as the app draws it: it goes as this is dropped.
#[derive(Clone)]
pub struct CanvasPlace {
    pub view: AnyView,
    pub hand: Rc<dyn CanvasHand>,
}

/// What the window does to a canvas drawn.
pub trait CanvasHand {
    /// Loads it again.
    fn reload(&self, cx: &mut App);
    /// On a canvas of boards: the pins on its parts.
    fn pins(&self, pins: &[Pin], cx: &mut App);
    /// Brings a part into view, and points at it again; nothing where it isn't there.
    fn find(&self, part: &BoardPart, cx: &mut App) -> Task<Option<Box<CanvasPointed>>>;
    /// Takes away the outline of what was pointed at.
    fn clear(&self, cx: &mut App);
    /// On a canvas of boards: what a key pressed beside it asks of it.
    fn asked(&self, asked: BoardsKey, cx: &mut App);
}

struct Host(Rc<dyn PageHost>);

impl Global for Host {}

/// Gives the window the app's pages, once as it starts.
pub fn set_page_host(host: Rc<dyn PageHost>, cx: &mut App) {
    cx.set_global(Host(host));
}

pub(crate) fn host(cx: &App) -> Option<Rc<dyn PageHost>> {
    cx.try_global::<Host>().map(|host| host.0.clone())
}

/// Where the owner's links open: in the person's browser where it has no page.
pub fn links(owner: Option<&str>, cx: &App) -> Links {
    match (owner, host(cx)) {
        (Some(_), Some(host)) => host.links(),
        _ => Links::Outside,
    }
}

/// Has the web links a conversation's thread holds go through `opens`, each saying where it goes: beside the conversation
/// or to the person's browser, as they have links open. Without it, every link goes to their browser.
pub fn opens_links(
    shell: &mut ThreadShell,
    owner: Option<&str>,
    opens: impl Fn(SharedString, &mut App) + 'static,
    cx: &App,
) {
    let links = links(owner, cx);
    shell.open_link = Some(Rc::new(move |url, _, cx| opens(url, cx)));
    if links != Links::Outside {
        shell.link_note = Some(LinkNote::By(Rc::new(move |address| {
            link_note(links, address).unwrap_or_default().into()
        })));
    }
}

/// Runs a run again in its conversation, where the page beside it doesn't.
pub type RunsAgain = Box<dyn FnOnce(PageRun, &mut App)>;

/// Opens a link pressed in the thread of `owner`'s conversation (a task's or a project's id). `again` is given the run to
/// start again, where the link is to one that has stopped and its page doesn't start it.
pub fn open_link(
    owner: Option<&str>,
    address: &str,
    runs: Option<&ConversationRuns<'_>>,
    again: RunsAgain,
    cx: &mut App,
) {
    let goes = match owner {
        Some(_) => link_goes(address, links(owner, cx), runs),
        None => Goes::Outside,
    };
    go(owner, address, goes, again, cx);
}

/// Opens a run's address: beside its conversation, wherever the person has links open.
pub fn open_run(
    owner: Option<&str>,
    address: &str,
    known: Option<RunOpen>,
    runs: Option<&ConversationRuns<'_>>,
    cx: &mut App,
) {
    let goes = match owner {
        Some(_) => run_goes(address, known, runs),
        None => Goes::Outside,
    };
    go(owner, address, goes, Box::new(|_, _| {}), cx);
}

/// Opens an address pressed in a conversation: `run`'s own, or a link's.
pub fn opens(
    owner: Option<&str>,
    address: &str,
    run: Option<RunOpen>,
    runs: Option<&ConversationRuns<'_>>,
    again: RunsAgain,
    cx: &mut App,
) {
    match run {
        Some(run) => open_run(owner, address, Some(run), runs, cx),
        None => open_link(owner, address, runs, again, cx),
    }
}

/// What a key that puts the owner's page beside its conversation, and takes it away again, does once its press is over;
/// `first` where it has none yet.
pub(crate) fn toggle(owner: &str, first: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let owner = owner.to_owned();
    cx.defer(move |cx| {
        if !host(cx).is_some_and(|host| host.toggle(&owner, cx)) {
            first(cx);
        }
    });
}

/// Takes the owner's page away from beside its conversation, still there, once what is drawing is drawn.
pub(crate) fn hide(owner: &str, cx: &mut App) {
    let owner = owner.to_owned();
    cx.defer(move |cx| {
        if let Some(host) = host(cx) {
            host.hide(&owner, cx);
        }
    });
}

/// What opens a comment on `owner`'s page again, from its chip in the composer.
pub fn reopens(owner: String) -> Reopens {
    Rc::new(move |comment, _, cx| reopen(&owner, &comment.id, cx))
}

/// Points at the page on show to comment on it, or stops, once the key that says so is over. Whether pages show here.
pub(crate) fn comment(tab: Option<&str>, window: &mut Window, cx: &mut App) -> bool {
    let (Some(host), tab) = (host(cx), tab.map(str::to_owned)) else {
        return false;
    };
    window.defer(cx, move |window, cx| {
        host.comment(tab.as_deref(), window, cx);
    });
    true
}

/// Opens a comment on `owner`'s page again.
pub fn reopen(owner: &str, id: &str, cx: &mut App) {
    let (owner, id) = (owner.to_owned(), id.to_owned());
    cx.defer(move |cx| {
        if let Some(host) = host(cx) {
            host.reopen(&owner, &id, cx);
        }
    });
}

/// Goes there once the press is over: the conversation pressed in is held until then, and its page shows beside it.
fn go(owner: Option<&str>, address: &str, goes: Goes, again: RunsAgain, cx: &mut App) {
    let (owner, address) = (owner.map(str::to_owned), address.to_owned());
    cx.defer(move |cx| {
        if let Some(run) = gone(owner.as_deref(), &address, goes, cx) {
            again(run, cx);
        }
    });
}

/// Shows it where it goes. The run to start again, where its page doesn't.
fn gone(owner: Option<&str>, address: &str, goes: Goes, cx: &mut App) -> Option<PageRun> {
    let host = host(cx);
    let (run, again) = match goes {
        Goes::Beside(run) => (run, None),
        Goes::Again(run) => (Some(run.opened.clone()), Some(run)),
        Goes::Outside => {
            outside(host, address, cx);
            return None;
        }
    };
    let shown = match (&host, owner) {
        (Some(host), Some(owner)) => host.beside(owner, address, run.as_ref(), cx),
        _ => false,
    };
    if !shown {
        outside(host, address, cx);
        return None;
    }
    // Its page says it, where there is one; else the conversation runs it.
    again.filter(|run| match (&host, owner) {
        (Some(host), Some(owner)) => !host.again(owner, run, address, cx),
        _ => true,
    })
}

fn outside(host: Option<Rc<dyn PageHost>>, address: &str, cx: &mut App) {
    match host {
        Some(host) => host.outside(address, cx),
        None => althar_kit::links::open(address, cx),
    }
}
