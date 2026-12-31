//! A conflict whose lead waits for a place among the agents at work on this computer: asked once one is free, after a restart
//! too, and once.

use althar_rt_workflow::changes::lead_stopped::{Stopped, StoppedOf};

use crate::conflicting::opened;
use crate::ends::over;
use crate::opening::Ready;
use crate::resolving::rounds;
use crate::stage::TASK;

const WAITS: &str =
    "SELECT waiting IS NOT NULL FROM conflict_resolutions ORDER BY rowid DESC LIMIT 1";

/// A conflict found with every place taken.
async fn waiting() -> Ready {
    let (on, says) = opened().await;
    on.stage.one_place_taken();
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    on.stage.look().await;
    assert!(on.stage.told().is_empty());
    assert_eq!(rounds(&on.stage), ["resolving 1"]);
    assert!(on.stage.one::<bool>(WAITS));
    on
}

impl Ready {
    async fn places_free(&self) {
        self.stage.others.work(0);
        self.stage.busy.wake();
        over(&self.stage).await;
    }
}

#[tokio::test]
async fn it_is_asked_once_a_place_is_free_after_a_restart_too() {
    for restarts in [false, true] {
        let mut on = waiting().await;
        if restarts {
            on.stage.starts_again().await;
            assert!(on.stage.told().is_empty());
        }
        on.places_free().await;
        let told = on.stage.told();
        assert_eq!(told.len(), 1, "{told:?}");
        let begins = "main has moved on, and PR #2 conflicts with it in b.txt.";
        assert!(told[0].0.starts_with(begins), "{told:?}");
        assert!(!on.stage.one::<bool>(WAITS));
        on.places_free().await;
        assert!(on.stage.told().is_empty());
        assert_eq!(rounds(&on.stage), ["resolving 1"]);
    }
}

#[tokio::test]
async fn stopped_by_the_person_as_it_waits_nobody_is_asked() {
    let on = waiting().await;
    let changes = &on.stage.changes;
    let of = StoppedOf::Task(TASK);
    changes.lead_stopped(of, Stopped::Stopped).await;
    over(&on.stage).await;
    on.places_free().await;
    assert!(on.stage.told().is_empty());
    assert!(rounds(&on.stage)[0].starts_with("failed 1 "));
}

#[tokio::test]
async fn one_whose_ask_doesn_t_read_is_left_out() {
    let on = waiting().await;
    on.stage
        .run("UPDATE conflict_resolutions SET waiting = '{\"attempt\":\"one\"}'");
    on.places_free().await;
    assert!(on.stage.told().is_empty());
}
