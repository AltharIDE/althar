//! What a thread drawn in part (VirtualBlocks) tells the rest of the window (`virtual.ts`): the messages it holds, for
//! the navigator's stops, and a way to bring any of its blocks into view, for a search or a link that takes the person
//! to an item drawn nowhere yet. Each such thread registers by its scroller while it shows. Drawing it in part is
//! GPUI's `list` (`ListState`): it lays out only what shows, measures what it has drawn, and scrolls to an item by its
//! index (`ListState::scroll_to`), which is what [`VirtualThread::bring`] stands on.

use std::{collections::HashMap, rc::Rc};

use gpui_kit::{App, ElementId, Global, SharedString};

/// A message of the person's in a thread drawn in part: where the navigator stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualStop {
    /// Its block's key.
    pub key: SharedString,
    /// What the person said, for the stop's preview.
    pub prompt: SharedString,
    /// The start of what answered it.
    pub reply: SharedString,
}

/// A thread drawn in part, as the rest of the window reaches it.
pub trait VirtualThread {
    /// Every stop it holds, drawn or not, in order.
    fn stops(&self, cx: &App) -> Vec<VirtualStop>;
    /// Where a block's top is, from the top of the scroller's content, in px, as measured or estimated.
    fn top_of(&self, key: &str, cx: &App) -> Option<f32>;
    /// Draws a block and scrolls to it, its top `offset` px under the scroller's top.
    fn bring(&self, key: &str, offset: f32, cx: &mut App);
    /// Draws the block that holds an item, by the item's id, and scrolls to it; whether one does.
    fn bring_item(&self, item: &str, cx: &mut App) -> bool;
}

/// The threads drawn in part on show, by their scroller.
#[derive(Default)]
struct Threads(HashMap<ElementId, Rc<dyn VirtualThread>>);

impl Global for Threads {}

/// Registers a thread drawn in part under its scroller, while it shows; [`unregister_virtual_thread`] once it doesn't.
pub fn register_virtual_thread(scroller: ElementId, thread: Rc<dyn VirtualThread>, cx: &mut App) {
    cx.default_global::<Threads>().0.insert(scroller, thread);
}

/// Unregisters the thread under `scroller`, where it is still `thread`.
pub fn unregister_virtual_thread(
    scroller: &ElementId,
    thread: &Rc<dyn VirtualThread>,
    cx: &mut App,
) {
    let threads = &mut cx.default_global::<Threads>().0;
    if threads
        .get(scroller)
        .is_some_and(|one| Rc::ptr_eq(one, thread))
    {
        threads.remove(scroller);
    }
}

/// The thread drawn in part in a scroller, if one is.
pub fn virtual_thread_in(scroller: &ElementId, cx: &App) -> Option<Rc<dyn VirtualThread>> {
    cx.try_global::<Threads>()?.0.get(scroller).cloned()
}

/// Draws the block holding an item, in whichever thread on show holds it, so a search or a link can bring the person
/// to it as to one drawn already. Whether one held it.
pub fn bring_item_into_view(item: &str, cx: &mut App) -> bool {
    let threads: Vec<Rc<dyn VirtualThread>> = match cx.try_global::<Threads>() {
        Some(threads) => threads.0.values().cloned().collect(),
        None => return false,
    };
    threads.iter().any(|thread| thread.bring_item(item, cx))
}
