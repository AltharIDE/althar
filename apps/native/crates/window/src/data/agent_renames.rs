//! The title an agent (a lead, or the coordinator) last gave each task, as the change feed says it, from the rename's
//! own record (the renderer's `data/agentRenames.ts`): the person's own rename, here or in another window, clears it. A
//! surface types a title in only while the title it is given is this one.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::{Feed, Heard};

type Listener = Rc<dyn Fn()>;

/// The agents' renames, kept for the window. Clones are the same.
#[derive(Clone, Default)]
pub struct AgentRenames {
    inner: Rc<Inner>,
}

#[derive(Default)]
struct Inner {
    renames: RefCell<Rc<HashMap<String, String>>>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: RefCell<u64>,
}

impl AgentRenames {
    pub fn new() -> AgentRenames {
        AgentRenames::default()
    }

    /// Hears the renames a workspace's feed says, until the feed stops.
    pub fn follow(&self, feed: &Feed) -> u64 {
        let renames = self.clone();
        feed.listen(move |event| {
            if let Heard::Changed {
                touching,
                renamed: Some(renamed),
            } = event
            {
                renames.heard(&touching.aggregate_id, &renamed.to, renamed.by_agent);
            }
        })
    }

    /// A task was renamed: by an agent to `title`, or (`by_agent` false) by the person.
    pub fn heard(&self, task_id: &str, title: &str, by_agent: bool) {
        let next = by_agent.then_some(title);
        {
            let mut renames = self.inner.renames.borrow_mut();
            if renames.get(task_id).map(String::as_str) == next {
                return;
            }
            // Replaced, not changed, so what reads the whole map sees it differ.
            let mut copy = (**renames).clone();
            match next {
                Some(title) => copy.insert(task_id.to_owned(), title.to_owned()),
                None => copy.remove(task_id),
            };
            *renames = Rc::new(copy);
        }
        let listeners: Vec<Listener> = self
            .inner
            .listeners
            .borrow()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// What an agent last renamed the task to, while that is still its title (`useAgentRename`).
    pub fn of(&self, task_id: Option<&str>) -> Option<String> {
        self.inner.renames.borrow().get(task_id?).cloned()
    }

    /// Every task's last agent title, for a list of tasks: a new map each time one changes (`useAgentRenames`).
    pub fn all(&self) -> Rc<HashMap<String, String>> {
        self.inner.renames.borrow().clone()
    }

    /// Hears each change, until the id given is let go.
    pub fn listen(&self, listener: impl Fn() + 'static) -> u64 {
        let id = {
            let mut next = self.inner.next.borrow_mut();
            *next += 1;
            *next
        };
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener)));
        id
    }

    pub fn unlisten(&self, id: u64) {
        self.inner
            .listeners
            .borrow_mut()
            .retain(|(one, _)| *one != id);
    }
}
