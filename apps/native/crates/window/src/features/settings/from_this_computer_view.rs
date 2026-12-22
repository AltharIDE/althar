//! What this computer has that the workspace hasn't, drawn (`Line` in `FromThisComputer.tsx`): how many, each by its
//! name, and the press that adds them there.

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{Button, ButtonSize};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, Role, StatefulInteractiveElement as _,
    div,
};

use super::from_this_computer::Line;

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// The line, at the head of its section; `add` adds those it names.
pub fn line(line: Line, add: impl Fn(&mut App) + 'static) -> AnyElement {
    let mut names = el(&STYLES, "fromHereNames")
        .tag("ul")
        .on(div().id("from-here-names").role(Role::List))
        .observed();
    for name in line.names {
        let item = div()
            .id(format!("from-here-{name}"))
            .role(Role::ListItem)
            .aria_label(name.clone());
        names = names.child(El::new().tag("li").on(item).observed().text(name));
    }
    names = names.when_some(line.more, |names, more| {
        names.child(el(&STYLES, "fromHereMore").tag("li").text(more))
    });
    let note = match line.failed {
        true => "fromHereFailed",
        false => "fromHereNote",
    };
    let words = el(&STYLES, "fromHereWords")
        .child(el(&STYLES, "fromHereTitle").tag("p").text(line.title))
        .child(names)
        .when_some(line.note, |words, said| {
            words.child(el(&STYLES, note).tag("p").text(said))
        });
    el(&STYLES, "fromHere")
        .on(div()
            .id("from-here")
            .role(Role::Note)
            .aria_label(line.label))
        .observed()
        .child(
            el(&STYLES, "fromHereGlyph")
                .tag("span")
                .element(Icon::new(IconName::Computer).size(16.)),
        )
        .child(words)
        .when_some(line.add, |drawn, said| {
            drawn.child(
                el(&STYLES, "fromHereAdd").element(
                    Button::new("from-here-add", said)
                        .size(ButtonSize::Small)
                        .on_click(move |_, _, cx| add(cx)),
                ),
            )
        })
        .into_any_element()
}
