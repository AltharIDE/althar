//! A cancel that whoever does the work hears (Electron's `AbortSignal`): set once, by whoever started the work or by the
//! app as it closes, and awaited, or looked at once the work answers.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

#[derive(Default)]
struct Shared {
    cancelled: bool,
    waiting: Vec<Waker>,
}

/// One cancel, shared by its clones.
#[derive(Clone, Default)]
pub struct Cancel(Rc<RefCell<Shared>>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// Calls the work off: whoever waits on it hears.
    pub fn cancel(&self) {
        let waiting = {
            let mut shared = self.0.borrow_mut();
            shared.cancelled = true;
            std::mem::take(&mut shared.waiting)
        };
        for waker in waiting {
            waker.wake();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.borrow().cancelled
    }

    /// Done once the work is called off.
    pub fn cancelled(&self) -> Cancelled {
        Cancelled(self.clone())
    }

    /// Whether two are the same cancel.
    pub fn same(&self, other: &Cancel) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Waits for a cancel.
pub struct Cancelled(Cancel);

impl Future for Cancelled {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        let mut shared = (self.0).0.borrow_mut();
        if shared.cancelled {
            return Poll::Ready(());
        }
        shared.waiting.push(context.waker().clone());
        Poll::Pending
    }
}
