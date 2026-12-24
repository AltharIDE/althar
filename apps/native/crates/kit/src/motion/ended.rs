//! What waits for a transition to end. The web hears `transitionend`; here a timer as long as the transition says it.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use gpui_kit::{App, Window};

type Then = Box<dyn FnOnce(&mut Window, &mut App)>;
/// What is still to be done, until the timer or [`end_all`] has it done.
type Waiting = RefCell<Option<Then>>;

thread_local! {
    static WAITING: RefCell<Vec<Weak<Waiting>>> = const { RefCell::new(Vec::new()) };
}

fn done(waiting: &Waiting, window: &mut Window, cx: &mut App) {
    // Taken first: what it does may wait for another end.
    let then = waiting.borrow_mut().take();
    if let Some(then) = then {
        then(window, cx);
    }
}

/// Does `then` once a transition that takes `after`, begun now, has ended.
pub fn once_ended(
    after: Duration,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let waiting: Rc<Waiting> = Rc::new(RefCell::new(Some(Box::new(then))));
    if crate::observe::READS {
        WAITING.with_borrow_mut(|all| {
            all.retain(|one| one.strong_count() > 0);
            all.push(Rc::downgrade(&waiting));
        });
    }
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(after).await;
            cx.update(|window, cx| done(&waiting, window, cx)).ok();
        })
        .detach();
}

/// Has every transition waited for end now, for a story's play that fires a `transitionend` by hand.
pub fn end_all(window: &mut Window, cx: &mut App) {
    let all = WAITING.with_borrow_mut(std::mem::take);
    for waiting in all.iter().filter_map(Weak::upgrade) {
        done(&waiting, window, cx);
    }
}
