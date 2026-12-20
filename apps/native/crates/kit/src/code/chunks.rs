//! A long run of lines, as a file or a diff shows it, drawn in chunks (`lib/code/chunks.ts`). On the web each chunk is
//! laid out and painted only once it comes near the screen (`content-visibility: auto`), held until then at the height
//! its lines will take; every line is still in the page, so it is found, selected and copied as ever. A chunk takes its
//! lines' colours once it comes near too, so a long file's colours cost the window what is seen, not the whole file.
//!
//! GPUI draws only what's inside a scroller's content mask, so a chunk off screen costs its layout alone; what this
//! keeps is the web's chunking ([`CHUNK`], [`chunk_of`]) and when a chunk counts as near ([`near`], [`Near`]), which
//! decides when its colours are asked for.

use gpui_kit::{App, Bounds, ElementId, Entity, Pixels, Window};

/// Lines to a chunk; a run no longer than this is drawn whole.
pub const CHUNK: usize = 200;

/// Which chunk a line is in, by its place in the run: chunks start at whole multiples, so lines shown later join
/// their own.
pub fn chunk_of(at: usize) -> usize {
    at / CHUNK
}

/// How wide a line is, in characters as monospace draws them: a tab as two, the kit's tab size. In UTF-16 units, as
/// the web counts a string.
pub fn width_of(line: &str) -> usize {
    line.chars().map(char::len_utf16).sum::<usize>() + line.matches('\t').count()
}

/// Whether a chunk drawn at `chunk` is near a view showing `view`: within a screen's height of it, above or below
/// (`rootMargin: 100% 0px`).
pub fn near(chunk: Bounds<Pixels>, view: Bounds<Pixels>) -> bool {
    let reach = view.size.height;
    chunk.top() <= view.bottom() + reach
        && chunk.bottom() >= view.top() - reach
        && chunk.left() <= view.right()
        && chunk.right() >= view.left()
}

/// Whether a chunk is near the screen, or has been: once near, it stays so (`useNear`). One that shows as it is first
/// drawn is near from the start (`initially`), so it is in its colours from the first frame.
pub struct Near {
    near: Entity<bool>,
}

impl Near {
    /// The chunk `id`'s latch, kept while it is drawn.
    pub fn new(
        id: impl Into<ElementId>,
        initially: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Near {
        let near = window.use_keyed_state(id.into(), cx, |_, _| initially);
        Near { near }
    }

    /// Whether it is near, or has been.
    pub fn is_near(&self, cx: &App) -> bool {
        *self.near.read(cx)
    }

    /// Tells it where it was drawn, against the view it is seen in: once near, it stays near, and the window draws
    /// again to give it its colours.
    pub fn saw(
        &self,
        chunk: Bounds<Pixels>,
        view: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !*self.near.read(cx) && near(chunk, view) {
            self.near.update(cx, |near, _| *near = true);
            window.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};

    use super::*;

    #[test]
    fn chunks_start_at_whole_multiples() {
        assert_eq!(chunk_of(0), 0);
        assert_eq!(chunk_of(199), 0);
        assert_eq!(chunk_of(200), 1);
        assert_eq!(width_of("a\tb"), 4);
        assert_eq!(width_of("😀"), 2);
    }

    #[test]
    fn a_chunk_is_near_within_a_screen_of_the_view() {
        let view = Bounds::new(point(px(0.), px(1000.)), size(px(400.), px(500.)));
        let at = |top: f32| Bounds::new(point(px(0.), px(top)), size(px(400.), px(100.)));
        assert!(near(at(1200.), view));
        assert!(near(at(1900.), view));
        assert!(!near(at(2001.), view));
        assert!(near(at(400.), view));
        assert!(!near(at(399.), view));
    }
}
