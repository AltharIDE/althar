//! A workspace's window before it first connects (the renderer's `features/workspaces/WorkspaceOpening.tsx`): the
//! workspace's name and where it is, and how it is going; where it couldn't connect, why, with Try again, or Go back to
//! the window it took the place of. Laid out by the renderer's own `Workspaces.module.css`.
//!
//! Stood in for until the kit's chrome is ported: the title bar with the workspace's chip leading it.

use althar_client::elsewhere::model::{Reach, RemoteWorkspace};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{Button, ButtonVariant, Problem, Spinner};
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::manage::where_of;

static STYLES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");

/// What closes a dialog of the workspaces'.
pub type Close = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// What the person asks of a workspace that didn't open.
pub type Asked = Box<dyn Fn(&mut Window, &mut App)>;

/// What's under way, said beside a spinner (`ConnectWorkspace`'s `Working`).
fn working(said: String) -> El {
    el(&STYLES, "working")
        .tag("output")
        .element(Spinner::new("opening-spinner").into_any_element())
        .text(said)
}

/// The window of a workspace elsewhere while it opens, or why it didn't.
pub fn workspace_opening(
    workspace: &RemoteWorkspace,
    problem: Option<String>,
    go_back: Asked,
    try_again: Asked,
) -> AnyElement {
    let text = words().app.connections.workspace_opening;
    let glyph = match (&problem, &workspace.reach) {
        (Some(_), _) => IconName::Unlinked,
        (None, Reach::Wsl { .. }) => IconName::Terminal,
        (None, _) => IconName::Home,
    };
    let going = match &workspace.reach {
        Reach::Wsl { wsl } => words().app.connections.wsl.connecting(&wsl.distro),
        Reach::Https { .. } => text.securely.to_owned(),
        Reach::Ssh { .. } => text.over_ssh.to_owned(),
    };
    let state = match problem {
        None => el(&STYLES, "openingState").child(working(going)),
        Some(problem) => el(&STYLES, "openingState")
            .element(Problem::new("opening-problem", problem).into_any_element())
            .child(
                el(&STYLES, "openingActions")
                    .tag("span")
                    .element(
                        Button::new("go-back", text.go_back)
                            .on_click(move |_, window, cx| go_back(window, cx))
                            .into_any_element(),
                    )
                    .element(
                        Button::new("try-again", text.try_again)
                            .variant(ButtonVariant::Signal)
                            .on_click(move |_, window, cx| try_again(window, cx))
                            .into_any_element(),
                    ),
            ),
    };
    el(&STYLES, "opening")
        .child(
            el(&STYLES, "openingBody")
                .tag("main")
                .child(
                    el(&STYLES, "openingGlyph")
                        .tag("svg")
                        .styling(Icon::new(glyph).size(28.)),
                )
                .child(
                    el(&STYLES, "openingName")
                        .tag("h1")
                        .text(workspace.name.clone()),
                )
                .child(
                    el(&STYLES, "target")
                        .tag("span")
                        .when(workspace.wsl().is_some(), |target| {
                            target.attr("data-words", "true")
                        })
                        .text(where_of(workspace)),
                )
                .child(state),
        )
        .into_any_element()
}
