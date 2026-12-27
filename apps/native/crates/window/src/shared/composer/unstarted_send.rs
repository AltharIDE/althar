//! Lets an accepted send wait for a session to appear, or for the turn that runs to have taken it; if neither comes, puts
//! it back in the queue (the renderer's `shared/composer/useUnstartedSend.ts`).

use std::rc::Rc;

use althar_contract::ThreadItem;
use futures_lite::future::BoxedLocal;

use crate::model::{Scope, Task};
use crate::shared::items::model::Sendings;

/// How long a send waits to be read before it is put back, in ms.
pub const WAIT: u64 = 2000;

pub struct UnstartedSend {
    scope: Scope,
    refresh: Rc<dyn Fn() -> BoxedLocal<()>>,
    release: Rc<dyn Fn(Vec<String>)>,
    /// What the timer waits on: whether nothing says who reads it, and the moves of the messages read locally.
    waiting: Option<(bool, Vec<String>)>,
    timer: Option<Task>,
}

impl UnstartedSend {
    pub fn new(
        scope: &Scope,
        refresh: impl Fn() -> BoxedLocal<()> + 'static,
        release: impl Fn(Vec<String>) + 'static,
    ) -> UnstartedSend {
        UnstartedSend {
            scope: scope.clone(),
            refresh: Rc::new(refresh),
            release: Rc::new(release),
            waiting: None,
            timer: None,
        }
    }

    /// The thread as it stands: no session, or a turn that hasn't taken what waits (`untaken`), and these items. Called as either changes (the renderer's effect).
    pub fn see(&mut self, untaken: bool, items: &[ThreadItem], sendings: &Sendings) {
        let moves: Vec<String> = items
            .iter()
            .filter(|item| sendings.locally_reading(item))
            .map(|item| sendings.message_move(item))
            .collect();
        let now = (untaken, moves);
        if self.waiting.as_ref() == Some(&now) {
            return;
        }
        // Whatever it waited on is let go: its timer with it.
        self.timer = None;
        if now.0 && !now.1.is_empty() {
            let (scope, refresh, release, moves) = (
                self.scope.clone(),
                self.refresh.clone(),
                self.release.clone(),
                now.1.clone(),
            );
            self.timer = Some(self.scope.spawn(async move {
                scope.sleep(WAIT).await;
                refresh().await;
                release(moves);
            }));
        }
        self.waiting = Some(now);
    }
}
