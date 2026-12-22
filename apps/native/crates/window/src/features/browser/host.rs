//! What opens a page, given by the app: its web content is a program of its own the window's screens don't know
//! (crates/app/src/pages.rs). Where none is given, as in a test, every address goes to the person's browser.

use std::rc::Rc;

use gpui_kit::{App, Global};

use super::opener::{ConversationRuns, Goes, Links, PageRun, link_goes, run_goes};
use crate::shared::cards::run_of::RunOpen;

/// The app's pages, as a conversation opens them.
pub trait PageHost {
    /// Where the person has links from a conversation open (Settings › Browser), as it is now.
    fn links(&self) -> Links;
    /// Shows the owner's page beside its conversation at `address`, with the run it is of, where it is one's. Whether it
    /// does: not where this computer can draw no page, or the owner gets none.
    fn beside(&self, owner: &str, address: &str, run: Option<&RunOpen>, cx: &mut App) -> bool;
    /// Opens a conversation's link in the person's browser: plain http to the web too, as a thread's link may.
    fn outside(&self, address: &str, cx: &mut App);
}

struct Host(Rc<dyn PageHost>);

impl Global for Host {}

/// Gives the window the app's pages, once as it starts.
pub fn set_page_host(host: Rc<dyn PageHost>, cx: &mut App) {
    cx.set_global(Host(host));
}

fn host(cx: &App) -> Option<Rc<dyn PageHost>> {
    cx.try_global::<Host>().map(|host| host.0.clone())
}

/// Where the owner's links open: in the person's browser where it has no page.
pub fn links(owner: Option<&str>, cx: &App) -> Links {
    match (owner, host(cx)) {
        (Some(_), Some(host)) => host.links(),
        _ => Links::Outside,
    }
}

/// Opens a link pressed in the thread of `owner`'s conversation (a task's or a project's id). The run to start again,
/// where the link is to one that has stopped: the page shows already, and the conversation runs it.
pub fn open_link(
    owner: Option<&str>,
    address: &str,
    runs: Option<&ConversationRuns<'_>>,
    cx: &mut App,
) -> Option<PageRun> {
    let goes = match owner {
        Some(_) => link_goes(address, links(owner, cx), runs),
        None => Goes::Outside,
    };
    go(owner, address, goes, cx)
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
    go(owner, address, goes, cx);
}

fn go(owner: Option<&str>, address: &str, goes: Goes, cx: &mut App) -> Option<PageRun> {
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
    again
}

fn outside(host: Option<Rc<dyn PageHost>>, address: &str, cx: &mut App) {
    match host {
        Some(host) => host.outside(address, cx),
        None => cx.open_url(address),
    }
}
