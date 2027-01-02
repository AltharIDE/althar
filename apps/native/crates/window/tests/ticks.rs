//! What makes a screen say how long ago again (`shared/ticks.rs`): how often it is told, and that a hidden one isn't.

mod support;

use althar_window::shared::ticks::Ticks;
use support::opened;

#[test]
fn a_screen_ticks_each_second_while_something_moves_each_minute_while_nothing_does_and_never_hidden()
 {
    let opened = opened();
    let ticks = Ticks::new(&opened.scope);
    let told = |ms: u64| {
        let before = opened.told.get();
        for _ in 0..ms / 1_000 {
            opened.runtime.adjust(1_000);
        }
        opened.told.get() - before
    };
    assert_eq!(told(60_000), 0, "it doesn't show yet");
    ticks.shown(true, true);
    opened.runtime.run();
    assert_eq!(told(5_000), 5);
    ticks.shown(true, false);
    opened.runtime.run();
    assert_eq!(told(120_000), 2);
    // Hidden mid-turn, however long the window keeps it.
    ticks.shown(true, true);
    opened.runtime.run();
    ticks.shown(false, true);
    assert_eq!(told(120_000), 0);
}
