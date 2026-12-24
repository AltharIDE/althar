//! A tab that slides past others as the rest close up.

use std::{collections::HashMap, time::Instant};

use gpui_kit::SharedString;

use super::ProjectTab;

/// A tab on its way to its place: whether it was see-through as it set off, and when it was first drawn there.
struct Slide {
    see_through: bool,
    there: Option<Instant>,
}

/// The tabs on their way to their places, and the tab that had the window as they were last drawn.
#[derive(Default)]
pub(super) struct Slid {
    filled: HashMap<SharedString, Slide>,
    current: Option<SharedString>,
}

impl Slid {
    /// Drawn with `tabs`, `current` having the window: answers which had it before.
    pub(super) fn drawn(
        &mut self,
        tabs: &[ProjectTab],
        current: Option<SharedString>,
    ) -> Option<SharedString> {
        self.filled
            .retain(|key, _| tabs.iter().any(|tab| tab.id == *key));
        std::mem::replace(&mut self.current, current)
    }

    /// Whether the tab has the bar's ground under it this frame: where it was see-through as it set off, until it is
    /// told it has finished, in the frame after it is there, as an animation's `finish` is.
    pub(super) fn filled(
        &mut self,
        tab: &SharedString,
        slides: bool,
        see_through: bool,
        now: Instant,
    ) -> bool {
        if slides {
            let slide = self.filled.entry(tab.clone()).or_insert(Slide {
                see_through,
                there: None,
            });
            slide.there = None;
            return slide.see_through;
        }
        match self.filled.get_mut(tab) {
            Some(slide) if slide.there.is_none_or(|there| there == now) => {
                slide.there = Some(now);
                slide.see_through
            }
            _ => {
                self.filled.remove(tab);
                false
            }
        }
    }
}
