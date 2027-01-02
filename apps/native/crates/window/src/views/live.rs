//! A workspace as the window's views have it: an entity that says it changed each time its store moves, which every
//! screen observes; and the scope a view's models run on, whose changes notify it (`scope`).

use std::rc::Rc;
use std::time::Duration;

use althar_store::store::ListenerId;
use althar_store::sync::Runtime;
use gpui_kit::{App, AppContext, Context, Entity, Task, WeakEntity};

use althar_kit::foundations::loops;

use super::undisturbed;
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
                    #[cfg(feature = "test-hooks")]
                    crate::model::landed::say("the store moved");
                    undisturbed::until(cx).await;
                    while heard.try_recv().is_ok() {}
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                    #[cfg(feature = "test-hooks")]
                    super::settling::store_moved();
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

    /// The titles agents gave, for a view to hold: one that reads this entity as it draws is drawn again for every move of
    /// the store, whatever moved. What renames a task moves its thread too.
    pub fn renames(&self) -> AgentRenames {
        self.renames.clone()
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

/// Has a view drawn again now: told by what is pressed in it where what that changes is the view's alone
/// ([`Scope::apart`]), which it hears of a turn later.
pub type Redraws = Rc<dyn Fn(&mut App)>;

/// The scope a view's models run on: the workspace's runtime, and a change of any of them notifies the view, once for
/// however many came before it next draws. The task it gives runs while the view holds it.
pub fn scope<V: 'static>(workspace: &Workspace, cx: &mut Context<V>) -> (Scope, Task<()>) {
    hears(workspace.runtime().clone(), cx)
}

/// As [`scope`], on `runtime`: for what is drawn with no workspace open.
pub fn hears<V: 'static>(runtime: Runtime, cx: &mut Context<V>) -> (Scope, Task<()>) {
    let (telling, told) = once_drawn();
    let scope = Scope::new(runtime, telling).held_where(undisturbed::holds);
    let hearing = cx.spawn(async move |this, cx| {
        while told.next().await {
            undisturbed::until(cx).await;
            told.same();
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    });
    (scope, hearing)
}

/// `scope`, for the ticks of the view's own clock: the view is notified as ever, and `ticked` tells it first that it is only
/// for the time. The task it gives runs while the view holds it.
pub fn clocked<V: 'static>(
    scope: &Scope,
    cx: &mut Context<V>,
    ticked: fn(&mut V),
) -> (Scope, Task<()>) {
    let (telling, told) = once_drawn();
    let hearing = cx.spawn(async move |this, cx| {
        while told.next().await {
            let told = this.update(cx, |this, cx| {
                ticked(this);
                cx.notify();
            });
            if told.is_err() {
                break;
            }
        }
    });
    (scope.told_to(telling), hearing)
}

/// What streams on the thread a view shows, an agent's words and a command's output: a view that reads it as it draws is
/// drawn again as it moves, and those that only observe the view, its composer, the board beside it, are not.
pub struct Streams {
    moves: u64,
    _hearing: Task<()>,
}

impl Streams {
    /// `scope`, with what streams on it told to the streams this gives.
    pub fn of(scope: Scope, cx: &mut App) -> (Scope, Entity<Streams>) {
        let (telling, streams) = Streams::told(loops::words_wait, cx);
        (scope.streaming_to(telling), streams)
    }

    /// As `scope`, for what one part of its view alone draws, as what is read for a file beside a conversation: told to the
    /// streams this gives, which that part reads as it draws, so no other part of the view is drawn again. A press tells
    /// them for itself, at once.
    pub fn part_of(scope: &Scope, cx: &mut App) -> (Scope, Entity<Streams>) {
        let (telling, streams) = Streams::told(|| None, cx);
        (scope.told_to(telling), streams)
    }

    fn told(
        wait: fn() -> Option<Duration>,
        cx: &mut App,
    ) -> (impl Fn() + 'static, Entity<Streams>) {
        let (telling, told) = once_drawn();
        let streams = cx.new(|cx| Streams {
            moves: 0,
            _hearing: cx.spawn(async move |this: WeakEntity<Streams>, cx| {
                while told.next().await {
                    let moved = this.update(cx, |streams, cx| {
                        streams.moves += 1;
                        cx.notify();
                    });
                    if moved.is_err() {
                        break;
                    }
                    // What comes meanwhile is told with the next.
                    if let Some(wait) = wait() {
                        cx.background_executor().timer(wait).await;
                    }
                }
            }),
        });
        (telling, streams)
    }

    /// How many times it moved, for what is made of what streams.
    pub fn moves(&self) -> u64 {
        self.moves
    }
}

/// What tells of a change, and what is told: once for however many came before it is next asked.
pub(crate) fn once_drawn() -> (impl Fn() + 'static, Told) {
    let (telling, told) = async_channel::unbounded();
    (
        move || {
            let _ = telling.try_send(undisturbed::Waits::new());
        },
        Told(told),
    )
}

/// Each told waits as long as it isn't heard, or until nobody is left to hear it.
pub(crate) struct Told(async_channel::Receiver<undisturbed::Waits>);

impl Drop for Told {
    fn drop(&mut self) {
        // What tells it may outlive it.
        self.0.close();
        self.same();
    }
}

impl Told {
    /// What was told since is told with what is about to be.
    fn same(&self) {
        while self.0.try_recv().is_ok() {}
    }

    /// Once something changed; false as nothing is left to tell it.
    pub(crate) async fn next(&self) -> bool {
        let heard = self.0.recv().await.is_ok();
        self.same();
        heard
    }
}
