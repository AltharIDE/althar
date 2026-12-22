//! Workspaces are still experimental (`features/workspaces/experimental.tsx`): said at the head of Connect a workspace or
//! of Manage workspaces, whichever opens first in any window, once for the computer, and kept while that dialog is open.
//! The app claims it for the whole profile, so two dialogs opening together never both say it.

use std::cell::Cell;
use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::Notice;
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::{Context, Task};

/// Whether the dialog that claimed it says it.
#[derive(Default)]
pub struct Experimental {
    shown: Rc<Cell<bool>>,
    _claiming: Option<Task<()>>,
}

impl Experimental {
    /// `claiming` is true for the one ask that says it.
    pub fn claim<V: 'static>(claiming: BoxedLocal<bool>, cx: &mut Context<V>) -> Experimental {
        let shown = Rc::new(Cell::new(false));
        let claimed = shown.clone();
        let _claiming = Some(cx.spawn(async move |view, cx| {
            if claiming.await {
                claimed.set(true);
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        }));
        Experimental { shown, _claiming }
    }

    /// The notice, by the `.experimental` of the dialog's own module; none for every other dialog, and while it is asked.
    pub fn notice(&self, styles: &'static Module) -> Option<El> {
        let t = &words().app.connections.experimental;
        self.shown.get().then(|| {
            el(styles, "experimental").element(
                Notice::new("workspaces-experimental", t.title)
                    .icon(IconName::Flask)
                    .body(t.body),
            )
        })
    }
}
