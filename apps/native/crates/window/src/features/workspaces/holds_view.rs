//! A part of a screen as the window's workspace lets this window have it, drawn (the renderer's `WorkspaceHolds.tsx`)
//! from how it holds (`holds::holding`), by the renderer's `Workspaces.module.css`.
//!
//! Stood in for until the kit has them: the setup's `EmptyState` where the workspace doesn't show the part (its icon,
//! title and line, plainly), and the screens' `UpdateWorkspace` where an older workspace's update would be offered (its
//! title alone, without the update's own controls). A held part takes no press (a sheet over it catches each), but its
//! keys aren't kept from it yet, as the renderer's `Held` keeps all but Tab and Escape.

use std::rc::Rc;

use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, InteractiveElement as _, IntoElement, ParentElement, Styled, div};

use super::holds::Holding;

static STYLES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// What a part is, said where the workspace doesn't show it: what isn't shown, and what still holds there.
#[derive(Clone)]
pub struct Unshown {
    pub icon: IconName,
    pub title: Rc<dyn Fn(&str) -> String>,
    pub line: String,
}

/// The part `child`, as the workspace named `workspace` holds it.
pub fn workspace_holds(
    holding: Holding,
    workspace: &str,
    unshown: &Unshown,
    // What an older workspace's update brings, by what the part can't do there (`Behind`).
    behind: &dyn Fn(&str) -> String,
    child: AnyElement,
) -> AnyElement {
    let said = &words().app.connections;
    match holding {
        Holding::Itself => child,
        Holding::Behind => line(None, behind(workspace)).into_any_element(),
        Holding::Unshown => div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Icon::new(unshown.icon).size(18.))
            .child(div().child((unshown.title)(workspace)))
            .child(div().child(unshown.line.clone()))
            .into_any_element(),
        Holding::Held { behind } => {
            let above = match behind {
                true => line(None, said.workspace_behind.settings.update(workspace)),
                false => line(
                    Some(IconName::Lock),
                    said.workspace_holds.cant_change(workspace),
                ),
            };
            el(&STYLES, "holds")
                .child(above)
                .element(
                    div()
                        .relative()
                        .child(el(&STYLES, "held").element(child))
                        .child(div().id("held").absolute().inset_0().occlude())
                        .into_any_element(),
                )
                .into_any_element()
        }
    }
}

/// One quiet line over the part, with its icon where it has one.
fn line(icon: Option<IconName>, text: String) -> El {
    el(&STYLES, "holdsLine")
        .tag("p")
        .when_some(icon, |line, icon| {
            line.child(
                el(&STYLES, "holdsIcon")
                    .tag("svg")
                    .styling(Icon::new(icon).size(13.)),
            )
        })
        .text(text)
}
