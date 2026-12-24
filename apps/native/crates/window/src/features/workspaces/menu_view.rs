//! The workspaces' menu, drawn (the renderer's `WorkspacesMenu` in `WorkspaceConnections.tsx`): the window's own
//! workspace first, then every other with how it stands, Reconnect where the window's connection dropped, and Connect a
//! workspace and Manage workspaces under them.
//!
//! What opens it is a plug at the bar's end while there is no other workspace to go to, else the renderer's own chip
//! leading the bar, by its `Workspaces.module.css`: the workspace's glyph, name and how its connection stands, with a dot
//! where another needs the person. A workspace opens in the window's place at once, so the chip has no spinner for one on
//! its way. A setup going on with its dialog closed has a chip beside it.
//! Picked with ⌘, Ctrl or Shift held, it opens apart, in a window of its own.

use std::rc::Rc;

use althar_client::elsewhere::model::{Reach, RemoteWorkspace, WorkspaceSetup, WorkspacesOverview};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{Icon, IconName, chord, keys};
use althar_kit::primitives::{
    Align, Button, ButtonSize, Menu, MenuGroup, MenuItem, MenuSeparator, Spinner, SpinnerSize,
};
use althar_kit_chrome::chrome_button::ChromeButton;
use althar_words::words;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement, Role,
    StatefulInteractiveElement as _, Window, div,
};

use super::manage::{opened_ago, where_of};
use super::manage_view::reached;
use super::menu::{AHome, Standing, goes_elsewhere, others_of, standing_of};
use super::setup::{ChipIcon, ChipTone, chip_of};

static STYLES: Module = Module::new("renderer/features/workspaces/Workspaces.module.css");
static SET_UP: Module = Module::new("renderer/features/workspaces/SetUp.module.css");

/// What a press in it does.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// Goes to a workspace by what the app opens it by, in this window's place or (`true`) apart; why it couldn't, where it
/// can't be gone to.
pub type Go = Rc<dyn Fn(&str, bool, &mut Window, &mut App) -> Result<(), String>>;

/// What the menu is given: where the window is, what the app knows of every workspace, and what its items do.
pub struct WorkspacesMenu {
    /// The window's own workspace, where it isn't this computer's.
    pub remote: Option<RemoteWorkspace>,
    /// The window's connection dropped, and why where it says.
    pub dropped: Option<Option<String>>,
    /// The window's connection is coming back.
    pub connecting: bool,
    pub overview: Option<WorkspacesOverview>,
    /// Now, in milliseconds since the epoch, for when each was last opened.
    pub now: i64,
    /// Goes to a workspace (`local`, or a saved one's id) in this window's place.
    pub go: Go,
    /// Hears why it couldn't.
    pub on_problem: Option<Says>,
    pub reconnect: Then,
    pub connect: Then,
    pub manage: Then,
    /// Adds a worker to the window's workspace, in Settings › Computers.
    pub add_worker: Option<Then>,
    /// Its workers, in Settings › Computers, where it has any.
    pub manage_workers: Option<Then>,
    /// Pairs a phone with the window's workspace, where the window may.
    pub pair: Option<Then>,
    /// A setup going on, and what brings its dialog back.
    pub setup: Option<(WorkspaceSetup, Then)>,
    /// Why the window couldn't go to a workspace, at its top.
    pub problem: Option<String>,
}

/// Hears why something couldn't be done.
pub type Says = Rc<dyn Fn(String, &mut App)>;
/// Hears the menu opened or shut.
pub type Opens = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// The menu with what opens it, and whether that leads the bar, before the tabs, or stands at its end.
pub struct Placed {
    pub leads: bool,
    pub drawn: El,
}

fn glyph_of(workspace: &RemoteWorkspace) -> IconName {
    match workspace.reach {
        Reach::Wsl { .. } => IconName::Terminal,
        _ => IconName::Home,
    }
}

/// The menu, from its chip or its plug; `open`, as the window holds it, since ⌘⇧H opens it too.
pub fn workspaces_menu(
    given: WorkspacesMenu,
    open: bool,
    opens: Opens,
    window: &mut Window,
    cx: &mut App,
) -> Placed {
    let text = words().app.connections.workspace_menu;
    let this = words().app.connections.manage_workspaces.this_computer;
    let own = given
        .remote
        .as_ref()
        .map_or_else(|| "local".to_owned(), |remote| remote.workspace_id.clone());
    let overview = given.overview.as_ref();
    let leads = goes_elsewhere(&own, overview);
    let others = others_of(&own, overview);
    let elsewhere = others.iter().any(|one| one.yours > 0);
    let name = given
        .remote
        .as_ref()
        .map_or(this, |remote| remote.name.as_str());
    // How its connection stands, after its name, for a screen reader.
    let state = given.remote.as_ref().map(|remote| match &remote.reach {
        _ if given.dropped.is_some() => "disconnected",
        _ if given.connecting => "reconnecting",
        Reach::Wsl { .. } => "wsl",
        Reach::Ssh { .. } => "ssh",
        Reach::Https { .. } => "connected",
    });
    let down = given.dropped.is_some();
    let glyph = match &given.remote {
        _ if down => IconName::Unlinked,
        None => IconName::Computer,
        Some(remote) => glyph_of(remote),
    };
    let connecting = given.connecting && !down;
    let chip = el(&STYLES, "chip leading")
        .tag("button")
        .when_some(given.remote.as_ref(), |chip, remote| {
            chip.attr("title", where_of(remote))
        })
        .on(div()
            .id("workspaces-chip")
            .role(Role::Button)
            .aria_label(text.chip(name, state, text.label))
            .when(elsewhere, |chip| chip.aria_description(text.elsewhere)))
        .id("workspaces-chip")
        .observed()
        .when(down, |chip| chip.attr("data-down", "true"))
        .map(|chip| match connecting {
            true => chip.element(
                Spinner::new("workspaces-chip-spinner")
                    .size(SpinnerSize::Small)
                    .into_any_element(),
            ),
            false => chip.child(El::new().tag("svg").styling(Icon::new(glyph).size(15.))),
        })
        .child(el(&STYLES, "chipName").tag("span").text(name.to_owned()))
        .when(down, |chip| {
            chip.child(el(&STYLES, "chipDown").tag("span").text(text.disconnected))
        })
        .when(connecting, |chip| {
            chip.child(el(&STYLES, "chipQuiet").tag("span").text(text.reconnecting))
        })
        .child(
            el(&STYLES, "chev")
                .tag("svg")
                .styling(Icon::new(IconName::ChevronD).size(12.)),
        )
        .when(elsewhere, |chip| {
            chip.child(el(&STYLES, "elsewhere").tag("span"))
        });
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
        let (id, problem) = (workspace.id.clone(), given.on_problem.clone());
        let mut item = MenuItem::new(workspace.name.clone())
            .lead(Icon::new(lead))
            .on_select(move |pick, window, cx| {
                if let (Err(why), Some(says)) = (go(&id, pick.apart, window, cx), &problem) {
                    says(why, cx);
                }
            });
        item = match standing {
            Some(Standing::Yours(n)) => {
                let yours = el(&STYLES, "yours")
                    .tag("span")
                    .child(el(&STYLES, "dot").tag("span"))
                    .text(n.to_string());
                item.hint_as(yours, format!("{n}{}", text.need_you(n.into())))
            }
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
    for one in others {
        group = group.child(item(one));
    }
    let menu = match leads {
        true => {
            Menu::new("workspaces-menu", chip.into_any_element(), text.label).align(Align::Start)
        }
        false => Menu::new(
            "workspaces-menu",
            ChromeButton::new("workspaces-plug", IconName::Plug, text.label)
                .kbd(chord(&[keys().r#mod, keys().shift, "H"]))
                .compact(true),
            text.label,
        )
        .align(Align::End),
    };
    let mut menu = (menu.width(300.).open(open))
        .on_open_change(move |open, window, cx| opens(open, window, cx));
    if let Some(problem) = &given.problem {
        let said = el(&STYLES, "menuProblem")
            .tag("p")
            .on(div().id("workspaces-problem").role(Role::Alert))
            .text(problem.clone());
        menu = menu.child(said).child(MenuSeparator::new());
    }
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
    if let Some(add) = given.add_worker.clone() {
        menu = menu.child(MenuSeparator::new()).child(
            MenuItem::new(text.add_worker)
                .icon(IconName::Plus)
                .on_select(move |_, window, cx| add(window, cx)),
        );
        if let Some(manage) = given.manage_workers.clone() {
            menu = menu.child(
                MenuItem::new(text.manage_workers)
                    .icon(IconName::Worker)
                    .on_select(move |_, window, cx| manage(window, cx)),
            );
        }
    }
    if let Some(pair) = given.pair.clone() {
        menu = menu.child(MenuSeparator::new()).child(
            MenuItem::new(text.pair_phone)
                .icon(IconName::Phone)
                .on_select(move |_, window, cx| pair(window, cx)),
        );
    }
    let setting = (given.setup.clone()).map(|(setup, show)| setup_chip(&setup, show, window, cx));
    // Where the window's connection dropped, Reconnect beside the chip.
    let again = given
        .remote
        .is_some()
        .then_some(())
        .and(given.dropped.as_ref())
        .map(|_| {
            let reconnect = given.reconnect.clone();
            Button::new("workspaces-reconnect", text.reconnect)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| reconnect(window, cx))
                .into_any_element()
        });
    let row = el(&STYLES, "chipRow").tag("span");
    let drawn = if leads {
        row.element(menu.into_any_element())
            .when_some(again, |row, again| row.element(again))
            .when_some(setting, El::child)
    } else {
        row.when_some(setting, El::child)
            .element(menu.into_any_element())
    };
    Placed { leads, drawn }
}

/// A setup going on with its dialog closed: where it's got to, and a press brings the dialog back as it is. It's the
/// person's to answer where it waits (its key), red where it stopped on a trouble.
fn setup_chip(setup: &WorkspaceSetup, show: Then, window: &mut Window, cx: &mut App) -> El {
    let chip = chip_of(setup);
    let icon = match chip.icon {
        ChipIcon::Spin => None,
        ChipIcon::Check => Some(IconName::Check),
        ChipIcon::Problem => Some(IconName::Problem),
        ChipIcon::Answer => Some(IconName::Answer),
        ChipIcon::Pause => Some(IconName::Pause),
    };
    let said = match chip.tone {
        ChipTone::Quiet => el(&STYLES, "chipQuiet"),
        ChipTone::Down => el(&STYLES, "chipDown"),
        ChipTone::Ask => el(&SET_UP, "chipAsk"),
    };
    let (button, host) = reached(el(&STYLES, "chip"), "setup-chip", window, cx);
    let mut button = button
        .id("setup-chip")
        .on(host
            .aria_label(chip.label)
            .on_click(move |_, window, cx| show(window, cx)))
        .observed()
        .attr("data-setup", "");
    match chip.tone {
        ChipTone::Down => button = button.attr("data-down", "true"),
        ChipTone::Ask => button = button.attr("data-ask", "true"),
        ChipTone::Quiet => {}
    }
    button = match icon {
        None => button.element(Spinner::new("setup-chip-spinner").size(SpinnerSize::Small)),
        Some(icon) if chip.tone == ChipTone::Ask => button.child(
            el(&SET_UP, "askIcon")
                .tag("svg")
                .styling(Icon::new(icon).size(13.)),
        ),
        Some(icon) => button.glyph(Icon::new(icon).size(13.)),
    };
    button
        .child(el(&STYLES, "chipName").tag("span").text(chip.name))
        .child(said.tag("span").text(chip.said))
}
