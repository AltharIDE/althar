//! A thread drawn in part (`VirtualBlocks`), as the thread navigator reads it (`virtual.ts`): the messages it holds, drawn
//! or not, and a way to bring one into view. Drawing it in part is GPUI's `list` (`ListState`): it lays out only what
//! shows, measures what it has drawn, and scrolls to an item by its index.

use gpui_kit::{App, SharedString};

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
