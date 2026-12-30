//! What follows from the person's words, the turn that carries them, each turn a step's agent ends and each session that goes
//! (`Runs.followUp`, packages/runtime/src/workflow/runs/runs.ts), one at a time in the order they came: the words close a
//! waiting lead's card, and the turn they start carries its step on. What a step's end leads to comes next.

use althar_kit::background::Scope;
use althar_rt_store::ActError;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps};

use super::service::Runs;

impl Runs {
    /// Hears what the runs follow, for as long as `scope` lasts.
    pub fn follow(&self, follow_ups: &FollowUps, scope: &Scope) {
        self.hears_limits_end(follow_ups, scope);
        let called = self.called();
        let hears = [EndKind::PersonSaid, EndKind::TurnStarted];
        follow_ups.after("Runs.followUp", &hears, scope, move |end, given| {
            let runs = called.runs();
            async move {
                match runs {
                    None => Ok(()),
                    Some(runs) => runs.0.heard_person(&end, given.after_restart).await,
                }
            }
        });
    }

    /// A turn that went through may have ended an account's having nothing left: what waits for its reset looks again.
    fn hears_limits_end(&self, follow_ups: &FollowUps, scope: &Scope) {
        let called = self.called();
        let ended = [EndKind::TurnEnded];
        follow_ups.after("Runs.followUp", &ended, scope, move |end, _| {
            let went = matches!(end, End::TurnEnded(turn) if turn.state == "completed" && turn.error_class.is_none());
            if let Some(runs) = called.runs().filter(|_| went) {
                runs.0.holds_changed.offer(());
            }
            async { Ok::<_, ActError>(()) }
        });
    }
}
