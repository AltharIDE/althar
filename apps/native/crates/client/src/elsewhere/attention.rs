//! What a workspace elsewhere says needs the person, heard on this computer as its own runtime's is (Electron's
//! `main/workspaces/attention.ts`): the shell makes a notification of each kind the person wants told, and counts what
//! waits for the Dock, the taskbar or the launcher. One connection a workspace, of its own, opened as a connected window of
//! it would open one while a window on it is open, and closed with the workspace's last window. One that drops takes the
//! workspace's count with it (`gone`), and is opened again when a window on the workspace next connects.
//!
//! Not ported: `watchRuntimeAttention` (`runtimeProcess/runtimeAttention.ts`) is the stream of `WatchAttention` over a
//! connection it makes itself. Here the connection is the [`AttentionPort`]'s, which the shell opens through the contract's
//! transports and a test fakes; [`from_client`] makes the stream from a [`Client`]. An event of a kind this client doesn't
//! know (`isKnownAttention`) is passed over, as there. The shell's own `Attention` (which `workspace_heard` and
//! `workspace_gone` feed) lives in the shell crate, which the client can't depend on: [`HomeAttentionEvents`] is the
//! small port the shell implements with them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};

use althar_contract::{Client, HeardAttention};
use althar_store::sync::Runtime;
use futures_lite::future::{self, BoxedLocal};
use futures_lite::{Stream, StreamExt};

use super::cancel::Cancel;
use crate::errors::Failed;

/// What a workspace said, as its runtime said it, each or the words of why it stopped.
pub type Heard = Pin<Box<dyn Stream<Item = Result<HeardAttention, String>>>>;

/// How a workspace is heard: a connection of its own, opened as a window's would be. Dropping what it gives closes it.
pub trait AttentionPort {
    /// Opens a connection to the workspace and watches what it says needs the person; given up when `cancel` is.
    fn open(&self, workspace_id: &str, cancel: Cancel) -> BoxedLocal<Result<Heard, String>>;
}

/// Where a workspace's attention is told.
pub trait HomeAttentionEvents {
    /// What the workspace said, as its runtime said it.
    fn heard(&self, workspace_id: &str, event: &HeardAttention);
    /// The workspace isn't heard any more: what it said waits is no longer known.
    fn gone(&self, workspace_id: &str);
    fn failed(&self, workspace_id: &str, reason: &str);
}

/// What a workspace says, from its client: each event of a kind known, and the words of what failed.
pub fn from_client(client: &Client) -> Heard {
    let mut chunks = client.watch_attention();
    let mut waiting: VecDeque<HeardAttention> = VecDeque::new();
    Box::pin(futures_lite::stream::poll_fn(
        move |context: &mut Context<'_>| {
            loop {
                if let Some(next) = waiting.pop_front() {
                    if matches!(next, HeardAttention::Unknown(_)) {
                        continue;
                    }
                    return Poll::Ready(Some(Ok(next)));
                }
                match Pin::new(&mut chunks).poll_next(context) {
                    Poll::Ready(Some(Ok(more))) => waiting.extend(more),
                    Poll::Ready(Some(Err(error))) => {
                        return Poll::Ready(Some(Err(Failed::of(error).words())));
                    }
                    Poll::Ready(None) => return Poll::Ready(None),
                    Poll::Pending => return Poll::Pending,
                }
            }
        },
    ))
}

struct Watching {
    cancel: Cancel,
}

/// The workspaces heard, one connection each.
pub struct WorkspaceAttention {
    port: Rc<dyn AttentionPort>,
    events: Rc<dyn HomeAttentionEvents>,
    runtime: Runtime,
    watching: RefCell<HashMap<String, Rc<Watching>>>,
}

impl WorkspaceAttention {
    pub fn new(
        port: Rc<dyn AttentionPort>,
        events: Rc<dyn HomeAttentionEvents>,
        runtime: Runtime,
    ) -> Rc<WorkspaceAttention> {
        Rc::new(WorkspaceAttention {
            port,
            events,
            runtime,
            watching: RefCell::new(HashMap::new()),
        })
    }

    fn is(&self, workspace_id: &str, one: &Rc<Watching>) -> bool {
        self.watching
            .borrow()
            .get(workspace_id)
            .is_some_and(|now| Rc::ptr_eq(now, one))
    }

    fn end(&self, workspace_id: &str, one: &Rc<Watching>) {
        if !self.is(workspace_id, one) {
            return;
        }
        self.watching.borrow_mut().remove(workspace_id);
        one.cancel.cancel();
        self.events.gone(workspace_id);
    }

    /// Hears the workspace, unless it is heard already: as a window on it connects.
    pub fn watch(self: &Rc<Self>, workspace_id: &str) {
        if self.watching.borrow().contains_key(workspace_id) {
            return;
        }
        let one = Rc::new(Watching {
            cancel: Cancel::new(),
        });
        self.watching
            .borrow_mut()
            .insert(workspace_id.to_owned(), one.clone());
        let this = self.clone();
        let id = workspace_id.to_owned();
        self.runtime.spawn.spawn(Box::pin(async move {
            let opened = this.port.open(&id, one.cancel.clone()).await;
            // Forgotten while it opened: what opened is closed, by dropping it.
            if !this.is(&id, &one) {
                return;
            }
            let mut heard = match opened {
                Ok(heard) => heard,
                Err(reason) => {
                    this.end(&id, &one);
                    this.events.failed(&id, &reason);
                    return;
                }
            };
            loop {
                let next = future::or(async { Some(heard.next().await) }, async {
                    one.cancel.cancelled().await;
                    None
                })
                .await;
                match next {
                    // Called off: the connection is closed by dropping it.
                    None => return,
                    // It ended on its own: nothing more is said, nor said gone, as Electron's does.
                    Some(None) => return,
                    Some(Some(Ok(event))) => {
                        if this.is(&id, &one) {
                            this.events.heard(&id, &event);
                        }
                    }
                    Some(Some(Err(reason))) => {
                        if this.is(&id, &one) {
                            this.end(&id, &one);
                            this.events.failed(&id, &reason);
                        }
                        return;
                    }
                }
            }
        }));
    }

    /// Stops hearing the workspace, as its last window closes.
    pub fn forget(&self, workspace_id: &str) {
        let one = self.watching.borrow().get(workspace_id).cloned();
        if let Some(one) = one {
            self.end(workspace_id, &one);
        }
    }

    pub fn stop(&self) {
        let ids: Vec<String> = self.watching.borrow().keys().cloned().collect();
        for id in ids {
            self.forget(&id);
        }
    }
}
