//! What the chrome's sheets (the dialogs that ask before something is removed, abandoned, attached or quit) share and
//! the web writes out in each one's CSS module: a handler called with nothing, and the body (`.body`) and the bulleted list of
//! what stays and what goes (`.list`, a `ul` of `li`s with their discs), each drawn from the sheet's own module.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Window, div,
};

/// Called with nothing: a close, a press, a step back.
pub(crate) type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// `<div className={s.body}>`: what stays, then why it didn't go, one under another.
pub(crate) fn body(module: &'static Module) -> El {
    el(module, "body").tag("div")
}

/// `<ul className={s.list}>` with an `<li>` for each of `items`: the engine hangs each item's disc before its words.
pub(crate) fn bulleted(
    module: &'static Module,
    id: impl Into<ElementId>,
    items: impl IntoIterator<Item = SharedString>,
) -> El {
    let id: ElementId = id.into();
    items.into_iter().enumerate().fold(
        el(module, "list")
            .tag("ul")
            .on(div().id(id.clone()).role(Role::List))
            .observed(),
        |list, (at, item)| {
            list.child(
                El::new()
                    .tag("li")
                    .on(div()
                        .id(ElementId::NamedInteger("item".into(), at as u64))
                        .role(Role::ListItem))
                    .observed()
                    .text(item),
            )
        },
    )
}
