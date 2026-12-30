//! What stands around the turns of tasks' agents here (`AroundTurns`): their places among the agents at work, and
//! what is kept as a lead's turn begins, for what it commits to wait for Ship.

use althar_rt_sessions::sessions::ports::{AroundTurns, PersonsTurn, Place, PlaceAsked};
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::runs::TurnsBegin;
use futures_util::future::BoxFuture;

/// The turns' places, and what is kept as they begin.
pub struct Around {
    pub busy: Busy,
    pub begins: TurnsBegin,
}

impl AroundTurns for Around {
    fn place(&self, asked: PlaceAsked) -> BoxFuture<'_, Option<Place>> {
        Box::pin(async move { Some(Box::new(self.busy.turn(asked).await?) as Place) })
    }

    fn asks_no_more(&self, thread_id: &str) {
        self.busy.asks_no_more(thread_id);
    }

    fn lead_turn<'a>(&'a self, task_id: &'a str, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(self.begins.lead_turn(task_id))
    }

    fn persons_turn(&self, turn: PersonsTurn) -> BoxFuture<'_, ()> {
        Box::pin(self.begins.persons_turn(turn))
    }
}
