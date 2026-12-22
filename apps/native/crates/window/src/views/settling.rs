//! The window drawn whole once the person's hand rests.
//!
//! Frames take what they can from the one before (`views::parts`), and a part whose change nobody said would stay as it was.
//! None should: but a stale screen is worse than a slow one, so a moment after the last press or key, when no one waits on a
//! frame, one is drawn with nothing taken from the last. What was missed is then late rather than wrong. The specs' build says
//! what it was (`stale in the window: …`, in its log), for its cause to be fixed: a change to say, or a key to add.

use std::time::Duration;

use gpui_kit::{App, Context, Task, Window};

/// How long the hand rests before the frame: past the click after a press, and the next letter of a word.
const RESTS: Duration = Duration::from_millis(400);

/// Draws the window whole once nothing has been pressed in it for [`RESTS`], unless what it gives is dropped: by the next
/// press, which waits anew.
pub fn once_at_rest<V: 'static>(window: &Window, cx: &mut Context<V>) -> Task<()> {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(RESTS).await;
        let _ = cx.update(whole);
    })
}

#[cfg(feature = "test-hooks")]
fn whole(window: &mut Window, cx: &mut App) {
    if let Some(stale) = window.stale_in_frame(cx) {
        eprintln!("stale in the window: {stale}");
    }
}

#[cfg(not(feature = "test-hooks"))]
fn whole(window: &mut Window, _: &mut App) {
    window.refresh_whole();
}
