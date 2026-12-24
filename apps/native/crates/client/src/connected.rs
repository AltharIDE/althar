//! A workspace's connection, as its calls reach it: the client of the connection open, while one is. A connection is
//! made for one launch of what serves the workspace (this computer's runtime, started again after a crash, or a
//! connection elsewhere made again), and taken only while that launch is the one running: one opened on a launch that
//! has gone since is never taken, so a call never goes to a runtime that is no longer there.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use althar_contract::{AnswerPayload, ApiError, Client, ConnectionInfo};
use futures_lite::future::BoxedLocal;

use crate::errors::Failed;

/// The client of a workspace's connection, shared by its calls, its commands and whoever connects it.
#[derive(Clone, Default)]
pub struct Connected(Rc<RefCell<Link>>);

/// Answers a permission where the workspace takes it another way than its call: a paired one, confirmed in the browser.
pub type Answers = Rc<dyn Fn(&AnswerPayload) -> BoxedLocal<Result<(), Failed>>>;

/// Whether the disk a workspace keeps everything on has no room left.
pub type DiskFull = Rc<dyn Fn() -> bool>;

#[derive(Default)]
struct Link {
    /// The launch running, as whoever connects it last said.
    launch: Option<u32>,
    /// The client held, and its number: each one taken has a number of its own.
    client: Option<(u64, Client)>,
    taken: u64,
    /// What the workspace said as the client last held connected: it stands until the next, though that one has gone.
    info: Option<Arc<ConnectionInfo>>,
    answers: Option<Answers>,
    full: Option<DiskFull>,
}

impl Link {
    /// Lets the client held go, its connection closed: a watch under way holds the connection too, and would keep it, its
    /// `ssh` or a relay among what it goes through, for as long as the workspace answers.
    fn let_go(&mut self) {
        if let Some((_, client)) = self.client.take() {
            client.connection().close();
        }
    }
}

impl Connected {
    /// The client of the connection open, while one is.
    pub fn client(&self) -> Option<Client> {
        self.0
            .borrow()
            .client
            .as_ref()
            .map(|(_, client)| client.clone())
    }

    /// What the workspace last said it has and this connection may call; none for this computer's own runtime.
    pub fn info(&self) -> Option<Arc<ConnectionInfo>> {
        self.0.borrow().info.clone()
    }

    /// How a permission is answered there, where not by its call.
    pub fn answers(&self) -> Option<Answers> {
        self.0.borrow().answers.clone()
    }

    pub fn set_answers(&self, answers: Option<Answers>) {
        self.0.borrow_mut().answers = answers;
    }

    /// Has `full` asked as a call fails, for a workspace whose disk is this computer's.
    pub fn set_disk_full(&self, full: DiskFull) {
        self.0.borrow_mut().full = Some(full);
    }

    /// A call's failure, as its client gave it, and whether it was for want of room.
    pub fn failed(&self, error: Box<ApiError>) -> Failed {
        let full = self.0.borrow().full.clone();
        Failed::of(error).on_a_disk(|| full.is_some_and(|full| full()))
    }

    /// Whether a connection is open.
    pub fn is_open(&self) -> bool {
        self.0.borrow().client.is_some()
    }

    /// The launch running, as last said.
    pub fn launch(&self) -> Option<u32> {
        self.0.borrow().launch
    }

    /// A launch began: a client of any other launch goes, and only one opened on this one is taken from now.
    pub fn launched(&self, launch: u32) {
        let mut link = self.0.borrow_mut();
        link.launch = Some(launch);
        link.let_go();
    }

    /// A launch ended: its client goes with it.
    pub fn exited(&self, launch: u32) {
        let mut link = self.0.borrow_mut();
        if link.launch == Some(launch) {
            link.launch = None;
            link.let_go();
        }
    }

    /// No launch will run again, as the app quits: whatever is held goes.
    pub fn close(&self) {
        let mut link = self.0.borrow_mut();
        link.launch = None;
        link.let_go();
    }

    /// A client opened on `launch`: taken where that launch is still the one running, with the number it is held by;
    /// none where another launch runs now, or none does, and the client is dropped, closing its connection.
    pub fn take(&self, launch: u32, client: Client) -> Option<u64> {
        let mut link = self.0.borrow_mut();
        if link.launch != Some(launch) {
            return None;
        }
        link.taken += 1;
        let number = link.taken;
        link.info = client.shared_info();
        link.client = Some((number, client));
        Some(number)
    }

    /// The connection held by `number` ended: let go, unless another has been taken since. Whether it was the one held.
    pub fn ended(&self, number: u64) -> bool {
        let mut link = self.0.borrow_mut();
        if link
            .client
            .as_ref()
            .is_some_and(|(held, _)| *held == number)
        {
            link.client = None;
            return true;
        }
        false
    }
}
