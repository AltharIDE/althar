//! Pictures worked out here (a gradient, the light's grain, an SVG at its size) and kept to be drawn again, no more of
//! them than the window has use for: the last drawn go last. One let go is freed with its texture once no frame paints
//! it, and is worked out again where it is drawn again.

use std::{collections::HashMap, hash::Hash, sync::Arc};

use gpui_kit::{Pixels, RenderImage, Window};

/// Pictures by what they are, and when each was last drawn, each with what else its drawer keeps of it (`T`).
pub(crate) struct Pictures<K, T = ()> {
    pictures: HashMap<K, (Arc<RenderImage>, T, usize, u64)>,
    bytes: usize,
    turn: u64,
}

impl<K, T> Default for Pictures<K, T> {
    fn default() -> Pictures<K, T> {
        Pictures {
            pictures: HashMap::new(),
            bytes: 0,
            turn: 0,
        }
    }
}

/// How many bytes of one kind of picture `window` has kept: two of its own size, and some for the small ones. What it
/// shows fits in that, and a window resized lets the sizes it passed go.
pub(crate) fn most(window: &Window) -> usize {
    const SMALL: usize = 4 << 20;
    let scale = window.scale_factor();
    let side = |length: Pixels| (f32::from(length) * scale).ceil() as usize;
    let room = window.viewport_size();
    SMALL + 2 * 4 * side(room.width) * side(room.height)
}

impl<K: Clone + Eq + Hash> Pictures<K> {
    /// The picture for `key`, where it is kept.
    pub(crate) fn drawn(&mut self, key: &K) -> Option<Arc<RenderImage>> {
        Some(self.drawn_with(key)?.0)
    }

    /// Keeps `picture`, as [`Self::keep_with`] does.
    pub(crate) fn keep(&mut self, key: K, picture: Arc<RenderImage>, most: usize) {
        self.keep_with(key, picture, (), most);
    }
}

impl<K: Clone + Eq + Hash, T: Clone> Pictures<K, T> {
    /// The picture for `key` and what is kept with it, where it is kept.
    pub(crate) fn drawn_with(&mut self, key: &K) -> Option<(Arc<RenderImage>, T)> {
        self.turn += 1;
        let (picture, with, _, last) = self.pictures.get_mut(key)?;
        *last = self.turn;
        Some((picture.clone(), with.clone()))
    }

    /// Keeps `picture`, and lets those drawn longest ago go until they hold `most` bytes; this one stays, however large.
    pub(crate) fn keep_with(&mut self, key: K, picture: Arc<RenderImage>, with: T, most: usize) {
        let size = picture.size(0);
        let bytes = 4 * size.width.0.max(0) as usize * size.height.0.max(0) as usize;
        self.turn += 1;
        self.bytes += bytes;
        let kept = (picture, with, bytes, self.turn);
        if let Some((_, _, was, _)) = self.pictures.insert(key, kept) {
            self.bytes -= was;
        }
        while self.bytes > most && self.pictures.len() > 1 {
            let last = |(_, (.., last)): &(&K, &(_, _, _, u64))| *last;
            let Some(oldest) = self.pictures.iter().min_by_key(last) else {
                return;
            };
            let oldest = oldest.0.clone();
            if let Some((_, _, bytes, _)) = self.pictures.remove(&oldest) {
                self.bytes -= bytes;
            }
        }
    }

    /// Lets those `goes` says go, wanted no more.
    pub(crate) fn let_go(&mut self, goes: impl Fn(&K) -> bool) {
        self.pictures.retain(|key, (_, _, bytes, _)| {
            let stays = !goes(key);
            if !stays {
                self.bytes -= *bytes;
            }
            stays
        });
    }

    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn len(&self) -> usize {
        self.pictures.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(side: u32) -> Arc<RenderImage> {
        let buffer = image::RgbaImage::new(side, side);
        Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
    }

    #[test]
    fn lets_go_of_what_is_wanted_no_more_and_of_its_room() {
        let mut kept = Pictures::default();
        kept.keep("light", picture(10), 800);
        kept.keep("icon", picture(10), 800);
        kept.let_go(|key| *key == "light");
        assert!(kept.drawn(&"light").is_none());
        assert!(kept.drawn(&"icon").is_some());
        kept.keep("another", picture(10), 800);
        assert!(kept.drawn(&"icon").is_some());
    }

    /// The one drawn longest ago goes first, and nothing else holds what went.
    #[test]
    fn lets_go_of_what_was_drawn_longest_ago() {
        let mut kept = Pictures::default();
        let first = picture(10);
        let gone = Arc::downgrade(&first);
        kept.keep("first", first, 800);
        kept.keep("second", picture(10), 800);
        assert!(kept.drawn(&"first").is_some());
        kept.keep("third", picture(10), 800);
        assert!(kept.drawn(&"second").is_none());
        assert!(kept.drawn(&"first").is_some());
        // One larger than all there is room for is kept alone.
        kept.keep("large", picture(100), 800);
        assert!(gone.upgrade().is_none());
        assert_eq!(kept.pictures.len(), 1);
        kept.keep("small", picture(1), 800);
        assert_eq!(kept.bytes, 4);
    }
}
