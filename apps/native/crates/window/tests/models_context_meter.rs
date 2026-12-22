//! The composer's context ring (`shared/models/contextMeter.tsx`): its tokens to a tenth, and Compact off from the press
//! until the agent says how full it is again.

mod support;

use althar_window::shared::models::context_meter::{COMPACTING_AT_MOST, Compacting, thousands};
use futures_lite::future::FutureExt;
use support::opened;

#[test]
fn counts_tokens_in_thousands_to_a_tenth() {
    assert_eq!(thousands(12_340.), 12.3);
    assert_eq!(thousands(200_000.), 200.);
}

#[test]
fn is_compacting_until_the_agent_says_how_full_it_is_or_for_two_minutes_at_most() {
    let opened = opened();
    let compacting = Compacting::new(&opened.scope);
    assert!(!compacting.under_way(120_000.));
    compacting.ask(120_000., async { true }.boxed_local());
    opened.runtime.run();
    assert!(compacting.under_way(120_000.));
    assert!(!compacting.under_way(20_000.), "it said how full it is");
    opened.runtime.adjust(COMPACTING_AT_MOST);
    assert!(!compacting.under_way(120_000.));
}

#[test]
fn a_compaction_that_did_not_go_through_can_be_asked_again() {
    let opened = opened();
    let compacting = Compacting::new(&opened.scope);
    compacting.ask(120_000., async { false }.boxed_local());
    assert!(compacting.under_way(120_000.));
    opened.runtime.run();
    assert!(!compacting.under_way(120_000.));
}
