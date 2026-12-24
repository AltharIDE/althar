//! How an owner's page stands: as its calls see it, as its bar shows it, and where one asleep was.

use std::{
    sync::mpsc::Sender,
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::{
    addresses::{Refusal, SignInService},
    devices::Viewport,
    drive::logs::Logs,
    drive::words::PageDialog,
    driven::Desk,
    protocol::PageId,
    web::PageEvent,
};

/// How a page stands, as its owner's calls see it.
#[derive(Default)]
pub(crate) struct Standing {
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) loading: bool,
    /// Bumped each time a load ends, so a call can wait for the one it started.
    pub(crate) loads: u64,
    /// The dialog the page shows, which holds it.
    pub(crate) dialog: Option<PageDialog>,
    pub(crate) back: bool,
    pub(crate) forward: bool,
    /// The size it is laid out at, and how much smaller than that the window draws it.
    pub(crate) viewport: Viewport,
    pub(crate) scale: f64,
    /// The person is pointing at it, to comment on it.
    pub(crate) pointing: bool,
    /// Its comments' pins are drawn on it.
    pub(crate) pinned: bool,
    /// What it is emulated as now (`emulate`), so the same isn't asked twice.
    pub(super) emulating: Option<String>,
    pub(crate) mobile: bool,
    pub(crate) line: Option<Line>,
    /// The files that came from a run on a worker during this load.
    pub(super) preview_files: usize,
    /// What a download refused was of, where it has a web address the person's browser can fetch.
    pub(super) download: Option<String>,
}

/// The one quiet line under the page's bar, where something was refused, sent out, asked for or went wrong
/// (page.ts's `PageLine`).
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// An address that isn't a web page: the page stays where it was.
    Refused(Refusal),
    /// A sign-in to one of Althar's services, opened in the person's browser instead.
    SignIn(SignInService),
    /// A permission the page asked for, which pages here never get.
    Asked { asked: String, host: String },
    /// A download, never kept here: offered to the person's browser where it has a web address.
    Download { name: String, offered: bool },
    /// The address didn't answer.
    Failed { host: String },
    /// A script or a stylesheet the page of a run on a worker needs failed.
    Preview,
    /// The page's process stopped.
    Gone,
}

/// A page beside a conversation as the window sees it (page.ts's `PageState`).
#[derive(Clone, Debug, PartialEq)]
pub struct PageState {
    /// What it shows now; empty before anything loaded.
    pub address: String,
    pub title: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub viewport: Viewport,
    pub line: Option<Line>,
    /// The lead (or the coordinator, beside its conversation) is acting on it now.
    pub working: bool,
    /// The person is pointing at it, to comment on it.
    pub pointing: bool,
    /// Of the page of a run on a worker, the files that came during its load, for progress before the app draws.
    pub preview_files: Option<usize>,
}

pub(crate) struct Held {
    pub(crate) page: PageId,
    pub(crate) standing: Arc<Mutex<Standing>>,
    pub(super) watchers: Arc<Mutex<Vec<Sender<PageEvent>>>>,
    pub(super) newest: Arc<Mutex<Option<PageEvent>>>,
    pub(crate) logs: Arc<Mutex<Logs>>,
    /// Where the calls on it stand.
    pub(crate) desk: Arc<Desk>,
    /// Whether the window draws it, and since when it hasn't.
    pub(super) shown: bool,
    pub(super) hidden_since: Instant,
    /// How it was laid out as it was hidden, while it is laid out as hidden ones are.
    pub(super) fitted: Option<Fitted>,
    /// Calls under way on it: a page an agent is at work on stays awake.
    pub(super) calls: usize,
    /// An agent is acting on it, or was a moment ago, as the window says; and how many times that was said anew.
    pub(super) working: bool,
    pub(super) works: u64,
}

/// How a page was laid out where it was shown: the size its view gave it, and its viewport's scale there; and the size it
/// has hidden.
#[derive(Clone, Copy)]
pub(super) struct Fitted {
    pub(super) size: (u32, u32, f32),
    pub(super) scale: (Viewport, f64),
    pub(super) hidden: (u32, u32, f32),
}

/// Where a page that went to sleep was, to open there again.
#[derive(Clone, Debug)]
pub(crate) struct Asleep {
    pub(crate) url: String,
    pub(crate) title: String,
    /// The size it was laid out at, and where its log stood: a mark an agent holds goes on from there.
    pub(crate) viewport: Viewport,
    pub(crate) mark: u64,
    /// It didn't go to sleep: what drew it stopped, which its bar says until it is loaded again.
    pub(crate) stopped: bool,
}

impl Asleep {
    pub(super) fn of(standing: &Standing, mark: u64) -> Asleep {
        Asleep {
            url: standing.url.clone(),
            title: standing.title.clone(),
            viewport: standing.viewport,
            mark,
            stopped: false,
        }
    }
}
