//! What a part says of itself that GPUI's divs can't (`aria-readonly`, `aria-live`, `aria-invalid`), written on the
//! node of the host an element is drawn on.

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::El,
    observe::Observe as _,
};
use gpui_kit::{Div, FocusHandle, IntoElement as _, Stateful};

/// `el` drawn on `host`, saying `aria` of it.
pub fn said(el: El, host: Stateful<Div>, aria: Aria) -> El {
    el.on(host)
        .finish(move |host| host.aria(aria).observe().into_any_element())
}

/// [`said`], of a field round the input that `focus` is of.
pub fn said_field(el: El, host: Stateful<Div>, aria: Aria, focus: FocusHandle) -> El {
    el.on(host).finish(move |host| {
        let host = host.aria(aria).focused_by(&focus);
        host.observe().into_any_element()
    })
}
