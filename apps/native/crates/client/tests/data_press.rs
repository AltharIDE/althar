//! A press on what isn't the store's (`data/press.test.ts`): shown before its call goes, kept with the answer by its
//! place among the presses, taken back where it fails. The renderer's cases that stood on React (the same press across
//! renders) and on a call that throws as it is made (a future here is made, not run, until it is polled) have no
//! counterpart; the rest of the press's own cases are in `pressing.rs`.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use althar_client::{Failed, Pressed, Presses};
use althar_contract::ApiError;
use althar_store::testing::TestRuntime;
use futures_lite::future::{BoxedLocal, FutureExt};

type Slot<T> = Rc<RefCell<(Option<Result<T, Failed>>, Option<Waker>)>>;

/// A call the test answers when it likes.
struct Held<T> {
    slot: Slot<T>,
    polled: Rc<RefCell<usize>>,
}

struct Waiting<T> {
    slot: Slot<T>,
    polled: Rc<RefCell<usize>>,
}

impl<T> Future for Waiting<T> {
    type Output = Result<T, Failed>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        *self.polled.borrow_mut() += 1;
        let mut slot = self.slot.borrow_mut();
        match slot.0.take() {
            Some(answer) => Poll::Ready(answer),
            None => {
                slot.1 = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

fn held<T: 'static>() -> Held<T> {
    Held {
        slot: Rc::default(),
        polled: Rc::default(),
    }
}

impl<T: 'static> Held<T> {
    fn send(&self) -> BoxedLocal<Result<T, Failed>> {
        Waiting {
            slot: self.slot.clone(),
            polled: self.polled.clone(),
        }
        .boxed_local()
    }

    fn answer(&self, answer: Result<T, Failed>) {
        let mut slot = self.slot.borrow_mut();
        slot.0 = Some(answer);
        if let Some(waker) = slot.1.take() {
            waker.wake();
        }
    }
}

fn refused(words: &str) -> Failed {
    Failed::of(ApiError::new("Refused", words))
}

#[test]
fn shows_before_its_call_goes_and_is_kept_with_the_answer_by_its_place_among_the_presses() {
    let rt = TestRuntime::new();
    let done = Rc::new(RefCell::new(Vec::<String>::new()));
    let call = held::<&'static str>();
    let (shown, kept, polled) = (done.clone(), done.clone(), call.polled.clone());
    let going = rt.start(
        Presses::new().pressing(
            Pressed::new(
                move |at| {
                    shown
                        .borrow_mut()
                        .push(format!("show {at}, sent {}", polled.borrow()))
                },
                call.send(),
                |_, _| {},
            )
            .kept(move |answer, at| kept.borrow_mut().push(format!("kept {answer} {at}"))),
        ),
    );
    assert_eq!(*done.borrow(), ["show 1, sent 0"]);
    rt.run();
    call.answer(Ok("yes"));
    rt.run();
    assert!(going.take());
    assert_eq!(*done.borrow(), ["show 1, sent 0", "kept yes 1"]);
}

#[test]
fn takes_back_each_that_fails_an_older_one_after_a_later_was_made_too_where_each_is_its_own() {
    let rt = TestRuntime::new();
    let presses = Presses::new();
    let backs = Rc::new(RefCell::new(Vec::<(String, u64)>::new()));
    let (first, second) = (held::<&'static str>(), held::<&'static str>());
    let press = |call: &Held<&'static str>| {
        let backs = backs.clone();
        rt.start(presses.pressing(Pressed::new(
            |_| {},
            call.send(),
            move |failed, at| backs.borrow_mut().push((failed.words(), at)),
        )))
    };
    let older = press(&first);
    let later = press(&second);
    rt.run();
    second.answer(Ok("kept"));
    first.answer(Err(refused("disk full")));
    rt.run();
    assert_eq!((older.take(), later.take()), (false, true));
    assert_eq!(*backs.borrow(), [("disk full".to_owned(), 1)]);
}

#[test]
fn takes_back_only_the_latest_that_fails_of_presses_that_change_one_thing() {
    let rt = TestRuntime::new();
    let presses = Presses::latest();
    let backs = Rc::new(RefCell::new(Vec::<(String, u64)>::new()));
    let kepts = Rc::new(RefCell::new(Vec::<(&'static str, u64)>::new()));
    let press = |call: &Held<&'static str>| {
        let (backs, kepts) = (backs.clone(), kepts.clone());
        rt.start(
            presses.pressing(
                Pressed::new(
                    |_| {},
                    call.send(),
                    move |failed, at| backs.borrow_mut().push((failed.words(), at)),
                )
                .kept(move |answer, at| kepts.borrow_mut().push((answer, at))),
            ),
        )
    };
    let (first, second) = (held(), held());
    let older = press(&first);
    let later = press(&second);
    rt.run();
    first.answer(Err(refused("older refused")));
    rt.run();
    assert!(!older.take());
    assert!(backs.borrow().is_empty());
    second.answer(Err(refused("latest refused")));
    rt.run();
    assert!(!later.take());
    assert_eq!(*backs.borrow(), [("latest refused".to_owned(), 2)]);
    // One kept after a later one was made still says so: what it was is the caller's to weigh.
    let (third, fourth) = (held(), held());
    let going = [press(&third), press(&fourth)];
    rt.run();
    fourth.answer(Ok("newer"));
    rt.run();
    third.answer(Ok("older"));
    rt.run();
    assert_eq!(going.map(|one| one.take()), [true, true]);
    assert_eq!(*kepts.borrow(), [("newer", 4), ("older", 3)]);
}
