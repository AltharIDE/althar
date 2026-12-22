//! A part of a screen as the window's workspace lets this window have it, drawn (the renderer's `WorkspaceHolds.tsx`)
//! from how it holds (`holds::holding`), by the renderer's `Workspaces.module.css`.
//!
//! Stood in for until the kit has it: the screens' `UpdateWorkspace`, where an older workspace's update would be offered
//! (its title alone, without the update's own controls).

use althar_client::{HERE, Workspace};
use althar_contract::{Client, ConnectionInfo};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit_setup::{EmptyState, EmptyStateVariant};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement, Styled, div,
};

use super::holds::{Holding, can_call, holding};

static STYLES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// What a part is, said where the workspace doesn't show it: what isn't shown, and what still holds there.
pub struct Unshown {
    pub icon: IconName,
    pub title: String,
    pub line: String,
}

/// A part of a screen on another computer's workspace: the calls it reads what it shows with, without any of which it
/// isn't shown; those its changes make, without any of which it is shown as it stands; and what is said for it.
pub struct Part {
    pub id: &'static str,
    pub reads: &'static [&'static str],
    pub changes: &'static [&'static str],
    pub unshown: Unshown,
    /// What its update brings, where an older workspace doesn't show it.
    pub behind: String,
}

/// How the window's workspace holds the parts of its screens; every part is itself in this computer's own.
pub struct Holds {
    client: Option<Client>,
    /// The workspace, by name.
    name: String,
}

impl Holds {
    pub fn of(workspace: &Workspace, name: String) -> Holds {
        let client = (workspace.id != HERE).then(|| workspace.calls().client());
        Holds {
            client: client.flatten(),
            name,
        }
    }

    /// The workspace, by name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether this window may make `tag` there.
    pub fn can(&self, tag: &str) -> bool {
        can_call(self.info(), tag)
    }

    fn info(&self) -> Option<&ConnectionInfo> {
        self.client.as_ref()?.info()
    }

    /// What the workspace's update brings, in place of what it can't do for this window yet.
    pub fn update(&self, line: String) -> AnyElement {
        line_of(None, line).into_any_element()
    }

    /// The part `drawn`, as the workspace holds it.
    pub fn part(&self, part: Part, drawn: impl FnOnce() -> Vec<AnyElement>) -> Vec<AnyElement> {
        let said = &words().app.connections;
        let held_behind = match holding(self.info(), part.reads, part.changes) {
            Holding::Itself => return drawn(),
            Holding::Behind => return vec![self.update(part.behind)],
            Holding::Unshown => {
                return vec![
                    EmptyState::new(part.id, part.unshown.title, part.unshown.line)
                        .icon(part.unshown.icon)
                        .variant(EmptyStateVariant::Flush)
                        .into_any_element(),
                ];
            }
            Holding::Held { behind } => behind,
        };
        let above = if held_behind {
            line_of(None, said.workspace_behind.settings.update(&self.name))
        } else {
            let line = said.workspace_holds.cant_change(&self.name);
            line_of(Some(IconName::Lock), line)
        };
        let holds = el(&STYLES, "holds").child(above);
        vec![holds.element(held(part.id, drawn())).into_any_element()]
    }
}

/// Parts shown as they stand, with nothing in them to change: a sheet over them catches every press, and each key that
/// would reach a control of theirs is kept from it, but those that move between controls.
pub fn held(id: &'static str, parts: Vec<AnyElement>) -> AnyElement {
    let body = parts.into_iter().fold(el(&STYLES, "held"), El::element);
    div()
        .relative()
        .capture_key_down(|event: &KeyDownEvent, _, cx| {
            if !matches!(event.keystroke.key.as_str(), "tab" | "escape") {
                cx.stop_propagation();
            }
        })
        .child(body)
        .child(div().id(id).absolute().inset_0().occlude())
        .into_any_element()
}

/// One quiet line over the part, with its icon where it has one.
fn line_of(icon: Option<IconName>, text: String) -> El {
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
