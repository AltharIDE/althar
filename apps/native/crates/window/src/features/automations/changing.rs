//! A change to an automation on its way: what runs it waits for it, as leaving a filter's field changes the automation in
//! the press that turns it on (`useAutomations.ts`, `changing`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::Failed;
use althar_contract::HeardAutomationDefinition;

/// A change by its number, and what says why it couldn't be made.
type Waited = (u64, async_channel::Receiver<Failed>);

/// The last change on its way, if one is.
#[derive(Clone, Default)]
pub struct Changing {
    last: Rc<RefCell<Option<Waited>>>,
    sent: Rc<Cell<u64>>,
}

/// A change being sent, told how it went.
pub struct Sent {
    changing: Changing,
    id: u64,
    told: async_channel::Sender<Failed>,
}

impl Changing {
    /// A change is sent: from now until [`Sent::over`], it is the one waited for.
    pub fn sends(&self) -> Sent {
        let (told, heard) = async_channel::bounded(1);
        let id = self.sent.get() + 1;
        self.sent.set(id);
        *self.last.borrow_mut() = Some((id, heard));
        Sent {
            changing: self.clone(),
            id,
            told,
        }
    }

    /// Once the change on its way, as this is asked, is made; why, where it couldn't be. Nothing to wait for where none is.
    pub fn over(&self) -> impl Future<Output = Result<(), Failed>> + 'static {
        let last = self.last.borrow().as_ref().map(|(_, heard)| heard.clone());
        async move {
            match last {
                Some(heard) => heard.recv().await.map_or(Ok(()), Err),
                None => Ok(()),
            }
        }
    }
}

impl Sent {
    pub fn over<T>(self, answer: &Result<T, Failed>) {
        if let Err(failed) = answer {
            let _ = self.told.try_send(failed.clone());
        }
        let mut last = self.changing.last.borrow_mut();
        if last.as_ref().is_some_and(|(id, _)| *id == self.id) {
            *last = None;
        }
    }
}

/// What changing one shows of it at once: the definition, and the number the runtime gives it, which a press after it is by.
pub fn define(
    definition: &mut HeardAutomationDefinition,
    revision: &mut Option<i64>,
    changed: HeardAutomationDefinition,
) {
    *definition = changed;
    *revision = revision.map(|revision| revision + 1);
}

#[cfg(test)]
mod tests {
    use futures_lite::future::{block_on, poll_once};

    use super::*;

    #[test]
    fn what_runs_it_waits_for_the_change_on_its_way_alone() {
        let changing = Changing::default();
        assert_eq!(block_on(changing.over()), Ok(()));
        let first = changing.sends();
        let waits = changing.over();
        let mut waits = Box::pin(waits);
        assert_eq!(block_on(poll_once(&mut waits)), None);
        // One sent since is the one waited for then; the first, over, leaves it so.
        let second = changing.sends();
        first.over(&Ok(()));
        assert_eq!(block_on(waits), Ok(()));
        assert_eq!(block_on(poll_once(changing.over())), None);
        second.over(&Ok(()));
        assert_eq!(block_on(changing.over()), Ok(()));
    }
}
