//! What stands around the turns of tasks' agents here (`AroundTurns`): their places among the agents at work. What a lead's
//! turn holds for Ship comes with the runs.

use althar_rt_sessions::sessions::ports::{AroundTurns, PersonsTurn, Place, PlaceAsked};
use althar_rt_workflow::busy::Busy;
use futures_util::future::BoxFuture;

/// The turns' places.
pub struct Around(pub Busy);

impl AroundTurns for Around {
    fn place(&self, asked: PlaceAsked) -> BoxFuture<'_, Option<Place>> {
        Box::pin(async move { Some(Box::new(self.0.turn(asked).await?) as Place) })
    }

    fn asks_no_more(&self, thread_id: &str) {
        self.0.asks_no_more(thread_id);
    }

    fn lead_turn<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn persons_turn(&self, _: PersonsTurn) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}
