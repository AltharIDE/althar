//! Whether the person has a chat on no project on this computer (`useChatsKept`), as the window asks it with no project:
//! their chats still have the home then, and the first screen isn't shown.

use althar_client::Workspace;
use althar_client::reads::Watch;
use althar_contract::Machine;
use althar_store::wire::CollectionKey;
use gpui_kit::{App, AppContext as _, Context, Entity, Subscription, Task};

use crate::shared::computers::chat_place::{chat_place, chats_kept, watch_machine};
use crate::views::live::{Holds, Live, scope};

pub struct KeptChats {
    live: Entity<Live>,
    machine: Option<Watch<Machine>>,
    holds: Holds,
    /// What it last said, so a move of the store that leaves it so is no one's to draw again for.
    said: Option<bool>,
    _telling: Task<()>,
    _observing: Subscription,
}

impl KeptChats {
    pub fn new(live: Entity<Live>, cx: &mut App) -> Entity<KeptChats> {
        cx.new(|cx: &mut Context<KeptChats>| {
            let workspace = live.read(cx).workspace().clone();
            let (scope, telling) = scope(&workspace, cx);
            let mut kept = KeptChats {
                machine: watch_machine(&workspace, true, move || scope.changed()),
                holds: Holds::new(workspace.clone()),
                _telling: telling,
                said: None,
                _observing: cx.observe(&live, |this: &mut KeptChats, _, cx| {
                    let now = this.kept(cx);
                    if std::mem::replace(&mut this.said, now) != now {
                        cx.notify();
                    }
                }),
                live,
            };
            kept.follow(&workspace);
            kept.said = kept.kept(cx);
            kept
        })
    }

    /// Holds the place's board, once it is known where the place is.
    fn follow(&mut self, workspace: &Workspace) {
        let machine = self.machine.as_ref().and_then(Watch::data);
        self.holds.set(
            chat_place(workspace, machine.as_deref())
                .map(|place| {
                    vec![
                        CollectionKey::Projects,
                        CollectionKey::open(place.project_id.clone()),
                        CollectionKey::settled(place.project_id),
                    ]
                })
                .unwrap_or_default(),
        );
    }

    /// Whether there is one; none until that is read. Where the workspace can't say, or its read failed, there is none.
    pub fn kept(&mut self, cx: &App) -> Option<bool> {
        let workspace = self.live.read(cx).workspace().clone();
        self.follow(&workspace);
        let Some(machine) = &self.machine else {
            return Some(false);
        };
        if machine.failed().is_some() {
            return Some(false);
        }
        let read = machine.data()?;
        match chat_place(&workspace, Some(&read)) {
            None => Some(false),
            Some(place) => chats_kept(&workspace, &place),
        }
    }
}
