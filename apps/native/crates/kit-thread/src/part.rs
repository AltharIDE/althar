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
#[allow(
    clippy::large_enum_variant,
    reason = "a part is what it holds nearly always, and one is made and put in its place at once"
)]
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
    Lazy(Box::new(move |window, cx| {
        make(window, cx).into_any_element()
    }))
}

type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

#[derive(IntoElement)]
struct Lazy(Make);

impl gpui_kit::RenderOnce for Lazy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.0)(window, cx)
    }
}

/// The most a bubble, or the row of what was sent with it, is wide in px, where its share of the column is more:
/// `max-width: min(78%, 540px)`, as `You` and `Relayed` say it.
const BUBBLE: &str = "540px";
const MOST: f32 = 540.;
/// Its share of the column.
const SHARE: f32 = 0.78;

/// `el` no wider than `min(78%, 540px)`, as its module says. The engine reads a `min()` of a share and px as the
/// share alone, and GPUI's lengths are one or the other, so the two are said on two boxes: the px on the element,
/// and the share on a box drawn round it, which stands where it does at the column's end (`end`) or its start.
/// `part` names it for the motion capture. One that `fills` is as wide as that whatever it holds (`width: min(78%, 540px)`).
pub fn within_share(
    el: El,
    id: impl Into<gpui_kit::ElementId>,
    part: Option<&'static str>,
    fills: bool,
) -> El {
    use althar_kit::observe::ObservePart as _;
    use gpui_kit::{
        InteractiveElement as _, ParentElement as _, Styled as _, prelude::FluentBuilder as _,
    };
    el.style("max-width", BUBBLE)
        .when(fills, |el| el.style("width", "100%"))
        .on(gpui_kit::div().id(id))
        .finish(move |host| {
            let host = match part {
                Some(part) => host.part(part).into_any_element(),
                None => host.into_any_element(),
            };
            gpui_kit::div()
                .map(|share| match fills {
                    true => share.w(gpui_kit::relative(SHARE)).max_w(gpui_kit::px(MOST)),
                    false => share.max_w(gpui_kit::relative(SHARE)),
                })
                .min_w_0()
                .flex()
                .flex_col()
                .items_end()
                .child(host)
                .into_any_element()
        })
}
