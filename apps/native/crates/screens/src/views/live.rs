//! A workspace as the window's views have it: an entity that says it changed each time its store moves, which every
//! screen observes, and what a screen holds of its store while it shows (`Holds`).

use std::rc::Rc;

use althar_store::store::ListenerId;
use althar_store::wire::CollectionKey;
use gpui_kit::{App, AppContext, Context, Entity, Task};

use crate::workspace::Workspace;

/// A connected workspace, said changed once for each batch of moves of its store, after they land.
pub struct Live {
    workspace: Rc<Workspace>,
    listener: ListenerId,
    _hearing: Task<()>,
}

impl Live {
    pub fn new(workspace: Rc<Workspace>, cx: &mut App) -> Entity<Live> {
        cx.new(|cx: &mut Context<Live>| {
            // The store says it moved from inside its update, on this thread: a signal, heard once it is over, and
            // once for however many moves came meanwhile.
            let (moved, heard) = async_channel::unbounded::<()>();
            let listener = workspace.synced().subscribe(Box::new(move |_| {
                let _ = moved.try_send(());
            }));
            let hearing = cx.spawn(async move |this, cx| {
                while heard.recv().await.is_ok() {
                    while heard.try_recv().is_ok() {}
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            });
            Live {
                workspace,
                listener,
                _hearing: hearing,
            }
        })
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.workspace.synced().unsubscribe(self.listener);
    }
}

/// The collections a screen holds while it shows: what it holds no more is let go, and all of it as it goes.
pub struct Holds {
    workspace: Rc<Workspace>,
    held: Vec<CollectionKey>,
}

impl Holds {
    pub fn new(workspace: Rc<Workspace>) -> Holds {
        Holds {
            workspace,
            held: Vec::new(),
        }
    }

    /// Holds these and no others: what the store kept of each shows now, and what it lacks is read.
    pub fn set(&mut self, wanted: Vec<CollectionKey>, cx: &mut App) {
        if wanted == self.held {
            return;
        }
        let synced = self.workspace.synced();
        for key in &wanted {
            if !self.held.contains(key) {
                cx.foreground_executor()
                    .spawn(synced.hold(key.clone()))
                    .detach();
            }
        }
        for key in &self.held {
            if !wanted.contains(key) {
                synced.release(key);
            }
        }
        self.held = wanted;
    }

    pub fn held(&self) -> &[CollectionKey] {
        &self.held
    }
}

impl Drop for Holds {
    fn drop(&mut self) {
        let synced = self.workspace.synced();
        for key in &self.held {
            synced.release(key);
        }
    }
}
