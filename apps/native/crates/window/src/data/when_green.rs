//! Merge when checks pass, kept by the window rather than by the screen it was pressed on, as Merge is (the renderer's
//! `data/whenGreen.ts`): pressed on the board, its task and Needs you show it waiting at once, in the frame it was
//! pressed, and Don't merge takes it out as fast. The runtime's merge line keeps it from then on (`whenGreen` on the
//! pull request): what a read says rules once it has said the press is there, or once a while has gone by without it
//! saying so. A press the runtime refused comes back, saying why, and so does one the line sent back.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use althar_client::{Calls, Failed, command_id};
use althar_contract::{
    ChangeSummary, ChangeSummaryState, ChangeSummaryWhenGreenState, LeaveMergeLinePayload,
    MergeWhenGreenPayload, calls,
};
use althar_store::sync::Runtime;
use futures_lite::future::FutureExt;

/// How long a press shows as it was pressed while the pull request still reads otherwise, in milliseconds: the runtime
/// reads it back well within this.
pub const HOLDS_FOR: u64 = 60_000;

#[derive(Clone, Debug, PartialEq)]
enum Status {
    Pending,
    Success,
    Error,
}

/// A press of Merge when checks pass or of Don't merge, as the window made it.
#[derive(Clone)]
struct Pressed {
    url: String,
    /// The others of the same merge, which Don't merge on this one calls off with it.
    also: Vec<String>,
    leave: bool,
    /// The merge Don't merge calls off, as the card read it: another kept for the same pull request goes on.
    errand: Option<String>,
    /// The press's own id, which a read that answers it names.
    press: Option<String>,
    status: Status,
    at: u64,
    /// Which press it is, in the order they were made.
    number: usize,
    error: Option<Failed>,
}

struct Inner {
    calls: Calls,
    runtime: Runtime,
    pressed: RefCell<Vec<Pressed>>,
    /// The presses a read has since agreed with: from then on the reads say where it stands.
    agreed: RefCell<HashSet<String>>,
    changed: Rc<dyn Fn()>,
}

/// The window's record of Merge when checks pass. Clones are the same.
#[derive(Clone)]
pub struct WhenGreen {
    inner: Rc<Inner>,
}

fn key_of(one: &Pressed, url: &str) -> String {
    format!("{url} {}", one.number)
}

/// A pull request as a read gives it.
type Read<'a> = Option<&'a ChangeSummary>;

fn read(change: &ChangeSummary) -> bool {
    change.state == ChangeSummaryState::Open
        && change
            .when_green
            .as_ref()
            .is_some_and(|green| green.state == ChangeSummaryWhenGreenState::Waiting)
}

impl WhenGreen {
    /// `changed` is called each time what it says moves: a press made, answered, or no longer held.
    pub fn new(calls: Calls, runtime: Runtime, changed: impl Fn() + 'static) -> WhenGreen {
        WhenGreen {
            inner: Rc::new(Inner {
                calls,
                runtime,
                pressed: RefCell::new(Vec::new()),
                agreed: RefCell::new(HashSet::new()),
                changed: Rc::new(changed),
            }),
        }
    }

    /// Merge when checks pass, at the head the person saw.
    pub fn press(&self, task_id: &str, url: &str, head: &str) {
        let press = format!("press_{}", command_id());
        let payload = MergeWhenGreenPayload {
            command_id: command_id(),
            head: head.to_owned(),
            press: press.clone(),
            task_id: task_id.to_owned(),
            url: url.to_owned(),
            ..Default::default()
        };
        let sent = self.inner.calls.call::<calls::MergeWhenGreen>(payload);
        self.send(
            url,
            Vec::new(),
            false,
            None,
            press,
            async move { sent.await.map(|_| ()) }.boxed_local(),
        );
    }

    /// Don't merge: this one, and those of its task's (`changes`) that wait as part of the same merge, which go with it.
    pub fn leave(&self, task_id: &str, url: &str, changes: &[ChangeSummary]) {
        let errand = changes
            .iter()
            .find(|one| one.url == url)
            .and_then(|one| one.when_green.as_ref())
            .and_then(|green| green.errand.clone());
        let also: Vec<String> = match &errand {
            None => Vec::new(),
            Some(errand) => changes
                .iter()
                .filter(|one| {
                    one.url != url
                        && one
                            .when_green
                            .as_ref()
                            .and_then(|green| green.errand.as_ref())
                            == Some(errand)
                })
                .map(|one| one.url.clone())
                .collect(),
        };
        let press = format!("press_{}", command_id());
        let payload = LeaveMergeLinePayload {
            command_id: command_id(),
            errand: errand.clone(),
            press: press.clone(),
            task_id: task_id.to_owned(),
            url: url.to_owned(),
            ..Default::default()
        };
        let sent = self.inner.calls.call::<calls::LeaveMergeLine>(payload);
        self.send(
            url,
            also,
            true,
            errand,
            press,
            async move { sent.await.map(|_| ()) }.boxed_local(),
        );
    }

    fn send(
        &self,
        url: &str,
        also: Vec<String>,
        leave: bool,
        errand: Option<String>,
        press: String,
        sent: futures_lite::future::BoxedLocal<Result<(), Failed>>,
    ) {
        let at = self.inner.runtime.clock.now();
        let index = {
            let mut pressed = self.inner.pressed.borrow_mut();
            let number = pressed.len();
            pressed.push(Pressed {
                url: url.to_owned(),
                also,
                leave,
                errand,
                press: Some(press),
                status: Status::Pending,
                at,
                number,
                error: None,
            });
            pressed.len() - 1
        };
        (self.inner.changed)();
        let me = self.clone();
        self.inner.runtime.spawn.spawn(
            async move {
                let answer = sent.await;
                let ok = answer.is_ok();
                {
                    let mut pressed = me.inner.pressed.borrow_mut();
                    pressed[index].status = if ok { Status::Success } else { Status::Error };
                    pressed[index].error = answer.err();
                }
                (me.inner.changed)();
                if ok {
                    // Read again as the press stops holding its place by itself.
                    me.inner.runtime.clock.sleep(HOLDS_FOR).await;
                    (me.inner.changed)();
                }
            }
            .boxed_local(),
        );
    }

    /// The latest press of each pull request, by its url or one it was pressed along with.
    fn last(&self, url: &str) -> Option<Pressed> {
        self.inner
            .pressed
            .borrow()
            .iter()
            .rev()
            .find(|one| one.url == url || one.also.iter().any(|also| also == url))
            .cloned()
    }

    /// Whether it waits to merge when its checks pass, as pressed here or as the runtime reads it.
    pub fn waiting(&self, change: Read) -> bool {
        let Some(change) = change else { return false };
        if change.state != ChangeSummaryState::Open {
            return false;
        }
        let Some(one) = self.last(&change.url) else {
            return read(change);
        };
        match one.status {
            Status::Pending => return !one.leave,
            Status::Error => return read(change),
            Status::Success => {}
        }
        // Gone through: as pressed until a read answers it (this very press, waiting or sent back already; for Don't
        // merge, no longer waiting, or waiting in another merge kept for it, which goes on), or a while has gone by. An
        // older read, of before the press, never takes it back.
        let reads = change
            .when_green
            .as_ref()
            .and_then(|green| green.errand.as_deref());
        let another = one.errand.is_some() && reads.is_some() && reads != one.errand.as_deref();
        let answered = one.press.is_some()
            && change
                .when_green
                .as_ref()
                .and_then(|green| green.press.as_ref())
                == one.press.as_ref();
        if (one.leave && (!read(change) || another)) || answered {
            self.inner
                .agreed
                .borrow_mut()
                .insert(key_of(&one, &change.url));
        }
        let now = self.inner.runtime.clock.now();
        if self
            .inner
            .agreed
            .borrow()
            .contains(&key_of(&one, &change.url))
            || one.at + HOLDS_FOR <= now
        {
            return read(change);
        }
        !one.leave
    }

    /// Why it isn't waiting any more, where it came back without merging, or the press was refused: until it is pressed
    /// again.
    pub fn back(&self, change: Read) -> Option<String> {
        let change = change?;
        if change.state != ChangeSummaryState::Open || self.waiting(Some(change)) {
            return None;
        }
        let pressed = self.last(&change.url);
        // Let go of with another of its merge: what went wrong there is said on that one, and this one says only its own.
        let one = pressed.filter(|one| one.url == change.url || one.status == Status::Pending);
        if let Some(one) = &one {
            match one.status {
                Status::Error => {
                    return Some(one.error.as_ref().map(Failed::words).unwrap_or_default());
                }
                Status::Pending => return None,
                Status::Success => {}
            }
        }
        let green = change.when_green.as_ref();
        let said = green
            .filter(|green| green.state == ChangeSummaryWhenGreenState::SentBack)
            .and_then(|green| green.reason.clone());
        // After Don't merge, only what is said to it: the host didn't let go, and it may still merge. An older reason is
        // past.
        if let Some(one) = &one
            && one.status == Status::Success
            && one.leave
        {
            return (one.press.is_some()
                && green.and_then(|green| green.press.as_ref()) == one.press.as_ref())
            .then_some(said)
            .flatten();
        }
        said
    }
}
