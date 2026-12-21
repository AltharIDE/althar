//! The workspaces' menu, drawn (the renderer's `WorkspacesMenu` in `WorkspaceConnections.tsx`): the window's own
//! workspace first, then every other with how it stands, Reconnect where the window's connection dropped, and Connect a
//! workspace and Manage workspaces under them.
//!
//! Stood in for until they're ported: the chrome's `ChromeButton` that opens it (a quiet kit button with the
//! workspace's name), the violet dot before what waits on the person (the number alone), opening one apart, and the
//! workers' and phones' items.

use std::rc::Rc;

use althar_client::elsewhere::model::{Reach, RemoteWorkspace, WorkspacesOverview};
use althar_kit::foundations::{Icon, IconName};
use althar_kit::primitives::{
    Align, Button, ButtonSize, ButtonVariant, Menu, MenuGroup, MenuItem, MenuSeparator,
};
use althar_words::words;
use gpui_kit::{App, ParentElement, Window};

use super::manage::{opened_ago, where_of};
use super::menu::{AHome, Standing, goes_elsewhere, others_of, standing_of};

/// What a press in it does.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// Goes to a workspace by what the app opens it by.
pub type Go = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the menu is given: where the window is, what the app knows of every workspace, and what its items do.
pub struct WorkspacesMenu {
    /// The window's own workspace, where it isn't this computer's.
    pub remote: Option<RemoteWorkspace>,
    /// The window's connection dropped, and why where it says.
    pub dropped: Option<Option<String>>,
    pub overview: Option<WorkspacesOverview>,
    /// Now, in milliseconds since the epoch, for when each was last opened.
    pub now: i64,
    /// Goes to a workspace (`local`, or a saved one's id) in this window's place.
    pub go: Go,
    pub reconnect: Then,
    pub connect: Then,
    pub manage: Then,
}

fn glyph_of(workspace: &RemoteWorkspace) -> IconName {
    match workspace.reach {
        Reach::Wsl { .. } => IconName::Terminal,
        _ => IconName::Home,
    }
}

/// The menu, from its stand-in chip.
pub fn workspaces_menu(given: WorkspacesMenu) -> Menu {
    let text = words().app.connections.workspace_menu;
    let this = words().app.connections.manage_workspaces.this_computer;
    let own = given
        .remote
        .as_ref()
        .map_or_else(|| "local".to_owned(), |remote| remote.workspace_id.clone());
    let overview = given.overview.as_ref();
    let name = given
        .remote
        .as_ref()
        .map_or(this, |remote| remote.name.as_str());
    let state = given.dropped.is_some().then_some("disconnected");
    let chip = Button::new("workspaces-chip", name.to_owned())
        .size(ButtonSize::Small)
        .variant(ButtonVariant::Quiet)
        .aria_label(text.chip(name, state, text.label));
    let saved = overview
        .map(|overview| overview.workspaces.clone())
        .unwrap_or_default();
    let item = |workspace: AHome| {
        let now = given.now;
        let standing = standing_of(&workspace, overview, |at| opened_ago(at, now));
        let target = saved.iter().find(|one| one.id == workspace.id);
        let lead = match (workspace.local, target) {
            (true, _) => IconName::Computer,
            (false, Some(target)) => glyph_of(target),
            (false, None) => IconName::Home,
        };
        let go = given.go.clone();
        let id = workspace.id.clone();
        let mut item = MenuItem::new(workspace.name.clone())
            .lead(Icon::new(lead))
            .on_select(move |_, window, cx| go(&id, window, cx));
        item = match standing {
            Some(Standing::Yours(n)) => item.hint(n.to_string()),
            Some(Standing::Words(said)) => item.hint(said),
            None => item,
        };
        match target {
            Some(target) => item.description(where_of(target)),
            None => item,
        }
    };
    let mut here = MenuItem::new(name.to_owned())
        .lead(Icon::new(
            given.remote.as_ref().map_or(IconName::Computer, glyph_of),
        ))
        .hint(text.this_window);
    if let Some(remote) = &given.remote {
        here = here.description(where_of(remote));
    }
    let mut group = MenuGroup::new(text.workspaces).child(here);
    for one in others_of(&own, overview) {
        group = group.child(item(one));
    }
    let mut menu = Menu::new("workspaces-menu", chip, text.label)
        .width(300.)
        .align(if goes_elsewhere(&own, overview) {
            Align::Start
        } else {
            Align::End
        });
    if let (Some(_), Some(problem)) = (&given.remote, &given.dropped) {
        let reconnect = given.reconnect.clone();
        let mut again = MenuItem::new(text.reconnect)
            .icon(IconName::Reload)
            .on_select(move |_, window, cx| reconnect(window, cx));
        if let Some(problem) = problem {
            again = again.description(problem.clone());
        }
        menu = menu.child(again).child(MenuSeparator::new());
    }
    let connect = given.connect.clone();
    menu = menu.child(group).child(MenuSeparator::new()).child(
        MenuItem::new(text.connect_workspace)
            .icon(IconName::Plus)
            .on_select(move |_, window, cx| connect(window, cx)),
    );
    if !saved.is_empty() {
        let manage = given.manage.clone();
        menu = menu.child(
            MenuItem::new(text.manage_workspaces)
                .icon(IconName::Gear)
                .on_select(move |_, window, cx| manage(window, cx)),
        );
    }
    menu
}
