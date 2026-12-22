//! A workspace as the window's views have it: an entity that says it changed each time its store moves, which every
//! screen observes; and the scope a view's models run on, whose changes notify it (`scope`).

use std::rc::Rc;

use althar_store::store::ListenerId;
use althar_store::sync::Runtime;
use gpui_kit::{App, AppContext, Context, Entity, Task};

use crate::model::Scope;

use althar_client::Workspace;

/// A connected workspace, said changed once for each batch of moves of its store, after they land.
pub struct Live {
    workspace: Rc<Workspace>,
    listener: ListenerId,
    /// The titles agents gave the workspace's tasks, which type themselves in.
    renames: AgentRenames,
    following: u64,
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
            let renames = AgentRenames::new();
            let following = renames.follow(workspace.feed());
            Live {
                workspace,
                renames,
                following,
                listener,
                _hearing: hearing,
            }
        })
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    /// The title an agent last gave a task, while it is still its title.
    pub fn agent_rename(&self, task_id: &str) -> Option<String> {
        self.renames.of(Some(task_id))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.workspace.synced().unsubscribe(self.listener);
        self.workspace.feed().unlisten(self.following);
    }
}

pub use crate::data::Holds;
use crate::data::agent_renames::AgentRenames;

/// The scope a view's models run on: the workspace's runtime, and a change of any of them notifies the view, once for
/// however many came before it next draws. The task it gives runs while the view holds it.
pub fn scope<V: 'static>(workspace: &Workspace, cx: &mut Context<V>) -> (Scope, Task<()>) {
    hears(workspace.runtime().clone(), cx)
}

/// As [`scope`], on `runtime`: for what is drawn with no workspace open.
pub fn hears<V: 'static>(runtime: Runtime, cx: &mut Context<V>) -> (Scope, Task<()>) {
    let (changed, heard) = async_channel::unbounded::<()>();
    let scope = Scope::new(runtime, move || {
        let _ = changed.try_send(());
    });
    let hearing = cx.spawn(async move |this, cx| {
        while heard.recv().await.is_ok() {
            while heard.try_recv().is_ok() {}
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    });
    (scope, hearing)
}
