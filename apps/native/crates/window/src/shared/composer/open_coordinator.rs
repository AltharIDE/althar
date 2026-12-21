//! A project's coordinator asked for, words having been put in its composer, or words said to it from elsewhere (the
//! workspace's ask, a chat made a task) (the renderer's `shared/composer/openCoordinator.ts`): its view goes to its
//! conversation, the coordinator's own over any aside, even where the address already asks for that conversation and so
//! changes nothing, and says the words there as its own composer would, so they show at once and the coordinator starts
//! for them where it isn't running. Kept until that project's view takes it, a cold load included.
//!
//! Words said so are answered once the view has sent them: whether the coordinator took them. Or, where no view of the
//! project took them, they are given back unsaid and never go later: asked for again first, the project's screen left
//! or its conversation not read before it took them, or no screen of it shown in time to.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::task::{Context, Poll, Waker};

use futures_lite::future::BoxedLocal;

use crate::model::Scope;

/// What became of words said to a coordinator: taken, refused by it, or given back unsaid, no view of its project having
/// taken them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Taken,
    Refused,
    Unclaimed,
}

/// How long words wait for a screen of their project to be shown at all, before they are given back, in ms.
pub const UNSHOWN: u64 = 10_000;

#[derive(Default)]
struct Slot {
    value: Option<Said>,
    waker: Option<Waker>,
}

/// What became of words: ready once the view has answered.
pub struct Answer(Rc<RefCell<Slot>>);

impl Future for Answer {
    type Output = Said;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Said> {
        let mut slot = self.0.borrow_mut();
        match slot.value {
            Some(said) => Poll::Ready(said),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

struct Wanted {
    project_id: String,
    words: Option<String>,
    /// Told what became of the words; none where there are none.
    answer: Option<Rc<RefCell<Slot>>>,
}

fn answer(slot: &Rc<RefCell<Slot>>, said: Said) {
    let mut slot = slot.borrow_mut();
    if slot.value.is_none() {
        slot.value = Some(said);
    }
    if let Some(waker) = slot.waker.take() {
        waker.wake();
    }
}

type Listener = Rc<dyn Fn()>;

struct Inner {
    scope: Scope,
    wanted: RefCell<Option<Rc<Wanted>>>,
    /// The projects whose screen is shown now, each by how many say so.
    showing: RefCell<BTreeMap<String, usize>>,
    listeners: RefCell<Vec<(u64, Listener)>>,
    next: Cell<u64>,
}

/// Which project's coordinator is asked for, window-wide. Clones are the same.
#[derive(Clone)]
pub struct Coordinators {
    inner: Rc<Inner>,
}

/// A hearing of the ask, until it is dropped.
pub struct Asking {
    inner: Weak<Inner>,
    id: u64,
}

impl Drop for Asking {
    fn drop(&mut self) {
        if let Some(inner) = self.inner.upgrade() {
            inner
                .listeners
                .borrow_mut()
                .retain(|(id, _)| *id != self.id);
        }
    }
}

/// A project's screen, while it is shown (a kept screen hidden runs no effects): drop it as it is hidden or left.
pub struct Showing {
    coordinators: Coordinators,
    project_id: String,
}

impl Drop for Showing {
    fn drop(&mut self) {
        let inner = &self.coordinators.inner;
        {
            let mut showing = inner.showing.borrow_mut();
            let left = showing.get(&self.project_id).copied().unwrap_or(1) - 1;
            if left == 0 {
                showing.remove(&self.project_id);
            } else {
                showing.insert(self.project_id.clone(), left);
            }
        }
        // Shown again at once (the same screen's effects run again, or another of it takes its place), they still wait
        // for it.
        let (coordinators, project_id) = (self.coordinators.clone(), self.project_id.clone());
        inner.scope.detach(async move {
            coordinators.inner.scope.sleep(0).await;
            if !coordinators.shown(&project_id) {
                coordinators.withdraw(&project_id);
            }
        });
    }
}

impl Coordinators {
    pub fn new(scope: &Scope) -> Coordinators {
        Coordinators {
            inner: Rc::new(Inner {
                scope: scope.clone(),
                wanted: RefCell::new(None),
                showing: RefCell::default(),
                listeners: RefCell::default(),
                next: Cell::new(0),
            }),
        }
    }

    fn changed(&self) {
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

    fn shown(&self, project_id: &str) -> bool {
        self.inner
            .showing
            .borrow()
            .get(project_id)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// Words still waiting for `project_id`'s view are given back unsaid, and the ask goes.
    fn withdraw(&self, project_id: &str) {
        let ask = self.inner.wanted.borrow().clone();
        let Some(ask) = ask else { return };
        let Some(slot) = &ask.answer else { return };
        if ask.project_id != project_id {
            return;
        }
        *self.inner.wanted.borrow_mut() = None;
        self.changed();
        answer(slot, Said::Unclaimed);
    }

    fn give_back_earlier(&self) {
        let earlier = self.inner.wanted.borrow().clone();
        if let Some(slot) = earlier.and_then(|earlier| earlier.answer.clone()) {
            answer(&slot, Said::Unclaimed);
        }
    }

    /// The project asked for, and the words to say to it, where there are any.
    pub fn wanted(&self) -> Option<(String, Option<String>)> {
        self.inner
            .wanted
            .borrow()
            .as_ref()
            .map(|ask| (ask.project_id.clone(), ask.words.clone()))
    }

    /// Hears the ask change, until the hearing is dropped.
    pub fn subscribe(&self, listener: impl Fn() + 'static) -> Asking {
        let id = self.inner.next.get() + 1;
        self.inner.next.set(id);
        self.inner
            .listeners
            .borrow_mut()
            .push((id, Rc::new(listener)));
        Asking {
            inner: Rc::downgrade(&self.inner),
            id,
        }
    }

    /// Asks a project's view for its coordinator's conversation.
    pub fn open_coordinator(&self, project_id: &str) {
        self.give_back_earlier();
        *self.inner.wanted.borrow_mut() = Some(Rc::new(Wanted {
            project_id: project_id.to_owned(),
            words: None,
            answer: None,
        }));
        self.changed();
    }

    /// Asks a project's view for its coordinator's conversation, and to say `words` to it there: what became of them.
    pub fn say_to_coordinator(&self, project_id: &str, words: &str) -> Answer {
        let slot = Rc::new(RefCell::new(Slot::default()));
        self.give_back_earlier();
        let ask = Rc::new(Wanted {
            project_id: project_id.to_owned(),
            words: Some(words.to_owned()),
            answer: Some(slot.clone()),
        });
        *self.inner.wanted.borrow_mut() = Some(ask.clone());
        self.changed();
        // Its screen not shown yet, it has a while to be: a project that never opens, its address failing, doesn't keep
        // them.
        if !self.shown(project_id) {
            let (coordinators, project_id) = (self.clone(), project_id.to_owned());
            self.inner.scope.detach(async move {
                coordinators.inner.scope.sleep(UNSHOWN).await;
                let still = coordinators
                    .inner
                    .wanted
                    .borrow()
                    .as_ref()
                    .is_some_and(|wanted| Rc::ptr_eq(wanted, &ask));
                if still && !coordinators.shown(&project_id) {
                    coordinators.withdraw(&project_id);
                }
            });
        }
        Answer(slot)
    }

    /// A project's view takes the ask for its coordinator, once: with the words to say to it, or none where there are
    /// none. Where it says them, it gives back whether the coordinator took them. Called by the view whenever the ask
    /// changes and its conversation is read (`project_id` is none until it is).
    pub fn claim(
        &self,
        project_id: Option<&str>,
        show: impl FnOnce(Option<String>) -> Option<BoxedLocal<bool>>,
    ) {
        let Some(project_id) = project_id else { return };
        let ask = self.inner.wanted.borrow().clone();
        let Some(ask) = ask.filter(|ask| ask.project_id == project_id) else {
            return;
        };
        *self.inner.wanted.borrow_mut() = None;
        self.changed();
        let said = show(ask.words.clone());
        if let Some(slot) = ask.answer.clone() {
            self.inner.scope.detach(async move {
                let taken = match said {
                    Some(said) => said.await,
                    None => false,
                };
                answer(&slot, if taken { Said::Taken } else { Said::Refused });
            });
        }
    }

    /// A project's screen, while it is shown: words said to its coordinator it can't take, its conversation not read
    /// (`failed`), are given back unsaid; none is held then.
    pub fn shown_screen(&self, project_id: &str, failed: bool) -> Option<Showing> {
        if failed {
            self.withdraw(project_id);
            return None;
        }
        *self
            .inner
            .showing
            .borrow_mut()
            .entry(project_id.to_owned())
            .or_insert(0) += 1;
        Some(Showing {
            coordinators: self.clone(),
            project_id: project_id.to_owned(),
        })
    }
}
