//! How the parts of a thread's flow stand in what holds them. The thread's spacing is CSS that reads each part's own
//! root: its class and its rhythm, against the part before it (`.thread > [data-rhythm='you'] + [data-rhythm='you']`,
//! `.tool + .tool`, `.turn > .head + *`). The kit's CSS sees an element another component draws only as a place
//! (`El::element`), so a part of the flow is made as an element of the kit's CSS ([`IntoEl`]) and given to what holds
//! it as one ([`Held::El`]): a child of its tree, which every selector reads. Anything else is held as GPUI draws it.

use althar_kit::css::El;
use gpui_kit::{AnyElement, App, IntoElement, Window};

/// A part made as an element of the kit's CSS, its root the element selectors read.
pub trait IntoEl {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El;
}

impl IntoEl for El {
    fn into_el(self, _: &mut Window, _: &mut App) -> El {
        self
    }
}

/// What a part of the flow holds: another part, or anything else GPUI draws.
pub enum Held {
    El(El),
    Any(AnyElement),
}

impl Held {
    /// A part of the flow, made now.
    pub fn part(part: impl IntoEl, window: &mut Window, cx: &mut App) -> Held {
        Held::El(part.into_el(window, cx))
    }

    pub fn any(element: impl IntoElement) -> Held {
        Held::Any(element.into_any_element())
    }

    /// Adds it to `el` as its next child.
    pub fn into(self, el: El) -> El {
        match self {
            Held::El(part) => el.child(part),
            Held::Any(element) => el.element(element),
        }
    }
}

/// `el` holding each of `held`, in order.
pub fn holding(el: El, held: impl IntoIterator<Item = Held>) -> El {
    held.into_iter().fold(el, |el, held| held.into(el))
}

/// An element made when it is laid out, in its place in the tree, rather than when what holds it is made: so a part
/// that asks what a story forces on it (`althar_kit::forced::take`) asks in the order the parts are drawn, as the
/// kit's own parts do from their `render`.
pub fn lazy<E: IntoElement>(
    make: impl FnOnce(&mut Window, &mut App) -> E + 'static,
) -> impl IntoElement {
    Lazy(Box::new(move |window, cx| make(window, cx).into_any_element()))
}

type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

#[derive(IntoElement)]
struct Lazy(Make);

impl gpui_kit::RenderOnce for Lazy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}
