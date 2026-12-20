//! The window's views, on plain GPUI elements, the tokens' colours and the words' words, until the kit's components
//! take their place: the window, which keeps the screens and moves between them (`window`), and each screen, which
//! reads its model from the store as it moves and draws it (`home`, `board`, `thread`).

pub mod board;
pub mod home;
pub mod live;
pub mod style;
pub mod thread;
pub mod window;

use std::rc::Rc;

use gpui_kit::App;

use crate::navigation::Place;

pub use board::BoardScreen;
pub use home::HomeScreen;
pub use live::{Holds, Live};
pub use thread::ThreadScreen;
pub use window::{Stage, WindowView};

/// Where a screen asks the window to go, or which place the pointer rests on, for its read ahead.
#[derive(Clone, Debug, PartialEq)]
pub enum Going {
    To(Place),
    Toward(Option<Place>),
}

/// The window's way, as its screens have it: asked from inside a screen's own update, it moves once that is over.
#[derive(Clone)]
pub struct Goes(Rc<Way>);

/// The window going where it is asked.
type Way = dyn Fn(Going, &mut App);

impl Goes {
    pub fn new(goes: impl Fn(Going, &mut App) + 'static) -> Goes {
        Goes(Rc::new(goes))
    }

    pub fn go(&self, place: Place, cx: &mut App) {
        let goes = self.0.clone();
        cx.defer(move |cx| goes(Going::To(place), cx));
    }

    /// The pointer comes to rest on a place, or leaves it.
    pub fn toward(&self, place: Option<Place>, cx: &mut App) {
        let goes = self.0.clone();
        cx.defer(move |cx| goes(Going::Toward(place), cx));
    }
}
