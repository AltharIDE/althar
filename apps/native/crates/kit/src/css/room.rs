//! How large a box was when it was last on screen, for what goes by it: gone and come to again, as a page's, it is drawn by
//! that size at once. A size only known as it is drawn has its frame drawn twice, whatever it holds with it.

use std::collections::HashMap;

use gpui_kit::{App, ElementId, GlobalElementId, Window};

use crate::noted::noted;

/// How many are kept: a few pages' of each screen gone to. Past it all are let go of, to be measured again.
const MOST: usize = 512;

#[derive(Default)]
struct Rooms(HashMap<GlobalElementId, (f32, f32)>);

/// A box by where it is in the window, whether or not it is drawn now.
#[derive(Clone)]
pub struct Room(GlobalElementId);

impl Room {
    /// That of the element `id` of what is being drawn.
    pub fn of(id: impl Into<ElementId>, window: &mut Window) -> Room {
        window.with_global_id(id.into(), |id, _| Room(id.clone()))
    }

    /// Its size as it was last told, in px.
    pub fn was(&self, cx: &mut App) -> Option<(f32, f32)> {
        noted::<Rooms, _>(cx, |rooms| rooms.0.get(&self.0).copied())
    }

    pub fn tell(&self, size: (f32, f32), cx: &mut App) {
        noted::<Rooms, _>(cx, |rooms| {
            if rooms.0.len() >= MOST {
                rooms.0.clear();
            }
            rooms.0.insert(self.0.clone(), size);
        });
    }
}
