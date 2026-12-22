//! Removing an account, with a moment to take it back (`features/accounts/useAccountRemoval.ts`). It leaves the list in the
//! frame it is pressed, Undo in its place; only once that moment passes, or the screen goes, is it removed in the runtime,
//! since removing signs out and deletes a folder Althar made, which no Undo could bring back. Another removed meanwhile
//! sends the first on at once.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::features::start::model::StartModel;
use crate::model::{Scope, State, Task};

/// How long a removed account waits, Undo in its place, before it goes.
pub const UNDO_FOR: u64 = 6_000;

/// An account being removed: which, whose, its name, and where it stood in its agent's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removing {
    pub account_id: String,
    pub agent_id: String,
    pub name: String,
    pub at: usize,
}

pub struct AccountRemoval {
    start: Rc<StartModel>,
    removing: State<Option<Removing>>,
    timer: RefCell<Option<Task>>,
    me: Weak<AccountRemoval>,
}

impl AccountRemoval {
    pub fn new(start: Rc<StartModel>, scope: &Scope) -> Rc<AccountRemoval> {
        Rc::new_cyclic(|me| AccountRemoval {
            start,
            removing: State::new(None, scope),
            timer: RefCell::new(None),
            me: me.clone(),
        })
    }

    /// The one being removed, until its moment passes or it is taken back.
    pub fn removing(&self) -> Option<Removing> {
        self.removing.cloned()
    }

    pub fn remove(&self, next: Removing) {
        self.send();
        self.removing.set(Some(next));
        let (scope, me) = (self.removing.scope().clone(), self.me.clone());
        let waiting = scope.sleep(UNDO_FOR);
        *self.timer.borrow_mut() = Some(scope.spawn(async move {
            waiting.await;
            if let Some(me) = me.upgrade() {
                me.send();
            }
        }));
    }

    pub fn undo(&self) {
        self.timer.borrow_mut().take();
        self.removing.set(None);
    }

    /// Sends the one waiting on to the runtime, now.
    fn send(&self) {
        let now = self.removing.update(Option::take);
        if let Some(now) = now {
            self.start.remove_account(&now.account_id);
        }
    }
}

impl Drop for AccountRemoval {
    /// Leaving the screen, the one waiting goes: Undo was there to be pressed while it showed.
    fn drop(&mut self) {
        self.send();
    }
}
