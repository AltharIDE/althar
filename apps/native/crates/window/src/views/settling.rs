//! The window drawn whole once the person's hand rests.
//!
//! Frames take what they can from the one before (`views::parts`), and a part whose change nobody said would stay as it was.
//! None should: but a stale screen is worse than a slow one, so a moment after the last press or key, when no one waits on a
//! frame, one is drawn with nothing taken from the last. What was missed is then late rather than wrong. The specs' build says
//! what it was where `ALTHAR_STALE` is set (`stale in the window: …`, in its log), for its cause to be fixed: a change to
//! say, or a key to add.

use std::time::Duration;

use gpui_kit::{App, Context, Task, Window};

/// How long the hand rests before the frame: past the click after a press, the next letter, and a pause between two words,
/// since a letter typed as it is drawn waits for the whole of it.
const RESTS: Duration = Duration::from_secs(3);

/// Draws the window whole once nothing has been pressed in it for [`RESTS`], unless what it gives is dropped: by the next
/// press, which waits anew.
pub fn once_at_rest<V: 'static>(window: &Window, cx: &mut Context<V>) -> Task<()> {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(RESTS).await;
        let _ = cx.update(whole);
    })
}

fn whole(window: &mut Window, cx: &mut App) {
    #[cfg(feature = "test-hooks")]
    if checked() {
        // A countdown's second that turned between the frames compared would be taken for something stale.
        let stale = althar_kit::clock::still(|| window.stale_in_frame(cx));
        if let Some(stale) = stale {
            eprintln!("stale in the window: {stale}");
        }
        return;
    }
    let _ = cx;
    window.refresh_whole();
}

/// Whether what was stale is said: asked for by `ALTHAR_STALE`, as looking for it takes several frames, which a press timed
/// meanwhile would wait for.
#[cfg(feature = "test-hooks")]
fn checked() -> bool {
    static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| std::env::var_os("ALTHAR_STALE").is_some())
}
