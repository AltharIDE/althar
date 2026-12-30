//! What follows from the person's words, the turn that carries them, each turn a step's agent ends and each session that goes
//! (`Runs.followUp`, packages/runtime/src/workflow/runs/runs.ts), one at a time in the order they came: the words close a
//! waiting lead's card, the turn they start carries its step on, and an end is looked into ([`super::ends`]).

use althar_kit::background::Scope;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps};

use super::service::Runs;

impl Runs {
    /// Hears what the runs follow, for as long as `scope` lasts.
    pub fn follow(&self, follow_ups: &FollowUps, scope: &Scope) {
        let called = self.called();
        let hears = [
            EndKind::PersonSaid,
            EndKind::TurnStarted,
            EndKind::TurnEnded,
            EndKind::SessionEnded,
        ];
        follow_ups.after("Runs.followUp", &hears, scope, move |end, given| {
            let runs = called.runs();
            async move {
                match (runs, &end) {
                    (None, _) => Ok(()),
                    (Some(runs), End::PersonSaid(_) | End::TurnStarted(_)) => {
                        runs.0.heard_person(&end, given.after_restart).await?;
                        Ok(())
                    }
                    (Some(runs), _) => runs.follows(&end, given.after_restart).await,
                }
            }
        });
    }
}
