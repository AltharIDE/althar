//! A press on what isn't the store's (docs/decisions/foundations.md, "The UI is instant"; the renderer's `usePress`,
//! `data/press.ts`): a setting, what the reads hold, what a view model holds beside them. What it shows changes the
//! window as it is pressed, its call goes behind it, and where it fails what it showed is taken back, with a line.
//!
//! A press is made with what it shows ([`Pressed::show`] runs inside [`Presses::press`], before it returns), so there is no
//! way to send one that shows nothing first. Presses are numbered in the order they are made: where they all change one
//! thing, as a setting's do ([`Presses::latest`]), only the latest is taken back, since an older one failing after a
//! later one was made says nothing of what the person wants now. Where several of these make one screen's presses, they
//! share one order ([`PressOrder`]), so one made later is later whichever made it.
//!
//! A press on the store's objects (a card, an item) is the store's own: `Workspace::press`.

use std::cell::Cell;
use std::rc::Rc;

use futures_lite::future::{BoxedLocal, FutureExt};

use crate::errors::Failed;

/// One order a screen's presses are made in, where several `Presses` make them: the next press's place in it.
#[derive(Clone, Default)]
pub struct PressOrder(Rc<Cell<u64>>);

impl PressOrder {
    pub fn new() -> PressOrder {
        PressOrder::default()
    }

    /// The next press's place.
    pub fn next(&self) -> u64 {
        let at = self.0.get() + 1;
        self.0.set(at);
        at
    }
}

/// A press: what it shows, its call, and what it does with the answer, each given its place among the presses.
pub struct Pressed<A> {
    /// Changes what shows, before the call goes: what the reads hold, or what is held beside them.
    pub show: Box<dyn FnOnce(u64)>,
    /// The call. Made before the press, it isn't sent until after what it shows is shown: a future does nothing until
    /// it is polled.
    pub send: BoxedLocal<Result<A, Failed>>,
    /// Once the runtime has kept it.
    pub kept: Option<Box<dyn FnOnce(A, u64)>>,
    /// Where it failed, and still counts: takes back what it showed, as the runtime has it, and says why.
    pub back: Box<dyn FnOnce(Failed, u64)>,
}

impl<A: 'static> Pressed<A> {
    /// A press of `send`, showing `show`, and taking it back by `back` where it fails.
    pub fn new(
        show: impl FnOnce(u64) + 'static,
        send: BoxedLocal<Result<A, Failed>>,
        back: impl FnOnce(Failed, u64) + 'static,
    ) -> Pressed<A> {
        Pressed {
            show: Box::new(show),
            send,
            kept: None,
            back: Box::new(back),
        }
    }

    /// What it does once the runtime has kept it.
    pub fn kept(mut self, kept: impl FnOnce(A, u64) + 'static) -> Pressed<A> {
        self.kept = Some(Box::new(kept));
        self
    }
}

/// Presses, each shown at once and sent behind it. Clones share their order.
#[derive(Clone, Default)]
pub struct Presses {
    made: Rc<Cell<u64>>,
    latest: bool,
    order: Option<PressOrder>,
}

impl Presses {
    /// Presses each taken back where it fails.
    pub fn new() -> Presses {
        Presses::default()
    }

    /// Presses that all change one thing: of those that fail, only one with no press made after it is taken back.
    pub fn latest() -> Presses {
        Presses {
            latest: true,
            ..Presses::default()
        }
    }

    /// In the order `order` keeps, shared with a screen's other presses.
    pub fn in_order(mut self, order: PressOrder) -> Presses {
        self.order = Some(order);
        self
    }

    /// Shows a press now, and sends it on `spawn`, nothing waiting on it (`void press(…)`): what a view model's intent
    /// does.
    pub fn press<A: 'static>(&self, spawn: &dyn althar_store::sync::Spawn, pressed: Pressed<A>) {
        let sending = self.pressing(pressed);
        spawn.spawn(Box::pin(async move {
            sending.await;
        }));
    }

    /// Shows a press now, and gives what sends it: done with whether it was kept. What it shows is shown before this
    /// returns, whether or not what it gives is ever run; run it to send the call.
    pub fn pressing<A: 'static>(&self, pressed: Pressed<A>) -> BoxedLocal<bool> {
        let at = match &self.order {
            Some(order) => order.next(),
            None => self.made.get() + 1,
        };
        self.made.set(at);
        let Pressed {
            show,
            send,
            kept,
            back,
        } = pressed;
        show(at);
        let made = self.made.clone();
        let latest = self.latest;
        async move {
            match send.await {
                Ok(answer) => {
                    if let Some(kept) = kept {
                        kept(answer, at);
                    }
                    true
                }
                Err(failed) => {
                    if !latest || made.get() == at {
                        back(failed, at);
                    }
                    false
                }
            }
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use althar_contract::ApiError;
    use futures_lite::future::block_on;

    fn failed() -> Failed {
        Failed::of(ApiError::new("Refused", "Refused."))
    }

    #[test]
    fn shows_before_it_sends_and_takes_back_what_failed() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let presses = Presses::new();
        let (shown, backed) = (log.clone(), log.clone());
        let sent = log.clone();
        let sending = presses.pressing(Pressed::<()>::new(
            move |at| shown.borrow_mut().push(format!("show {at}")),
            async move {
                sent.borrow_mut().push("send".into());
                Err(failed())
            }
            .boxed_local(),
            move |_, at| backed.borrow_mut().push(format!("back {at}")),
        ));
        assert_eq!(
            *log.borrow(),
            ["show 1"],
            "shown as it is pressed, before anything is sent"
        );
        assert!(!block_on(sending));
        assert_eq!(*log.borrow(), ["show 1", "send", "back 1"]);
    }

    #[test]
    fn of_presses_on_one_thing_only_the_latest_is_taken_back() {
        let backs = Rc::new(RefCell::new(Vec::new()));
        let presses = Presses::latest();
        let press = |presses: &Presses| {
            let backs = backs.clone();
            presses.pressing(Pressed::<()>::new(
                |_| {},
                async { Err(failed()) }.boxed_local(),
                move |_, at| backs.borrow_mut().push(at),
            ))
        };
        let first = press(&presses);
        let second = press(&presses);
        block_on(first);
        assert!(backs.borrow().is_empty(), "a later one was made");
        block_on(second);
        assert_eq!(*backs.borrow(), [2]);
    }

    #[test]
    fn presses_sharing_an_order_are_numbered_together() {
        let order = PressOrder::new();
        let one = Presses::new().in_order(order.clone());
        let other = Presses::latest().in_order(order.clone());
        let ats = Rc::new(RefCell::new(Vec::new()));
        for presses in [&one, &other, &one] {
            let ats = ats.clone();
            let kept = ats.clone();
            let _ = block_on(
                presses.pressing(
                    Pressed::new(
                        move |at| ats.borrow_mut().push(at),
                        async { Ok(()) }.boxed_local(),
                        |_, _| {},
                    )
                    .kept(move |(), at| kept.borrow_mut().push(at * 10)),
                ),
            );
        }
        assert_eq!(*ats.borrow(), [1, 10, 2, 20, 3, 30]);
    }
}
