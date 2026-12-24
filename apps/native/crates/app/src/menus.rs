//! The app's menu and its shortcuts (althar_shell::windows::menu, as Electron's main sets them): a Mac's menu bar, which
//! GPUI draws there; elsewhere no bar, as Electron hides it, only the shortcuts, bound for every window.
//!
//! Each item is an action of its own, handled for the whole app ([`install`]); the window in front is the one it acts on.
//! The edit roles are the kit's text field's own actions (copy, paste…), which a Mac's Edit menu sends to the field with
//! the focus and which the field binds its keys for everywhere, so they are not bound again here.
//!
//! Not as Electron's: reload and the developer tools, kept for a build from source, have no page to act on in a native
//! window.

use althar_shell::windows::menu::{Does, Item, MenuFor, app_menu, keystroke, shortcuts};
use gpui_kit::component::input;

use crate::zoom::Zoom;
use gpui_kit::{App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, actions};

actions!(
    althar,
    [
        About,
        CheckForUpdates,
        HideApp,
        HideOthers,
        ShowAll,
        Quit,
        Workspaces,
        CloseWindow,
        ResetZoom,
        ZoomIn,
        ZoomOut,
        ToggleFullScreen,
        Reload,
        ToggleDevTools,
        Minimize,
        ZoomWindow,
        BringAllToFront,
        Report,
        ShowSubstitutions,
        SmartQuotes,
        SmartDashes,
        TextReplacement,
        StartSpeaking,
        StopSpeaking,
    ]
);

/// What the app does for the items that need more than the window in front: the shell's own.
pub trait MenuDoes: 'static {
    /// Opens the workspaces' menu in Althar's window, brought forward.
    fn workspaces(&self, cx: &mut App);
    fn quit(&self, cx: &mut App);
    fn check_for_updates(&self, cx: &mut App);
    /// Report a problem, in Althar's window, brought forward.
    fn report(&self, cx: &mut App);
    /// The window an item acts on: the one in front, else Althar's own (a desktop with no window manager, as a test's
    /// display, makes none active).
    fn in_front(&self, cx: &App) -> Option<gpui_kit::AnyWindowHandle>;
    /// Zooms the workspace on show in the window in front (zoom.rs).
    fn zoom(&self, change: Zoom, cx: &mut App);
}

/// The item's action, by what it does; none for the edit roles, which are the text field's.
fn action(does: Does) -> Option<Box<dyn gpui_kit::Action>> {
    Some(match does {
        Does::About => Box::new(About),
        Does::CheckForUpdates => Box::new(CheckForUpdates),
        Does::Hide => Box::new(HideApp),
        Does::HideOthers => Box::new(HideOthers),
        Does::Unhide => Box::new(ShowAll),
        Does::Quit => Box::new(Quit),
        Does::Workspaces => Box::new(Workspaces),
        Does::Close => Box::new(CloseWindow),
        // The field binds no keys for it: this does, for every window.
        Does::PasteAndMatchStyle => Box::new(input::PasteAsText),
        Does::ResetZoom => Box::new(ResetZoom),
        Does::ZoomIn => Box::new(ZoomIn),
        Does::ZoomOut => Box::new(ZoomOut),
        Does::ToggleFullScreen => Box::new(ToggleFullScreen),
        Does::Reload => Box::new(Reload),
        Does::ToggleDevTools => Box::new(ToggleDevTools),
        Does::Minimize => Box::new(Minimize),
        Does::Zoom => Box::new(ZoomWindow),
        Does::Front => Box::new(BringAllToFront),
        Does::Report => Box::new(Report),
        Does::ShowSubstitutions => Box::new(ShowSubstitutions),
        Does::SmartQuotes => Box::new(SmartQuotes),
        Does::SmartDashes => Box::new(SmartDashes),
        Does::TextReplacement => Box::new(TextReplacement),
        Does::StartSpeaking => Box::new(StartSpeaking),
        Does::StopSpeaking => Box::new(StopSpeaking),
        Does::Services
        | Does::Undo
        | Does::Redo
        | Does::Cut
        | Does::Copy
        | Does::Paste
        | Does::Delete
        | Does::SelectAll => return None,
    })
}

/// A Mac's menu item for one of the shell's.
fn menu_item(item: &Item) -> MenuItem {
    match item {
        Item::Separator => MenuItem::separator(),
        Item::Services => MenuItem::os_submenu("Services", SystemMenuType::Services),
        Item::Submenu { label, items } => MenuItem::submenu(Menu {
            name: label.clone().into(),
            items: items.iter().map(menu_item).collect(),
            disabled: false,
        }),
        Item::Command { label, does, .. } => match does {
            Does::Undo => MenuItem::os_action(label.clone(), input::Undo, OsAction::Undo),
            Does::Redo => MenuItem::os_action(label.clone(), input::Redo, OsAction::Redo),
            Does::Cut => MenuItem::os_action(label.clone(), input::Cut, OsAction::Cut),
            Does::Copy => MenuItem::os_action(label.clone(), input::Copy, OsAction::Copy),
            Does::Paste => MenuItem::os_action(label.clone(), input::Paste, OsAction::Paste),
            Does::PasteAndMatchStyle => MenuItem::os_action(
                label.clone(),
                input::PasteAsText,
                OsAction::PasteAndMatchStyle,
            ),
            Does::Delete => {
                MenuItem::os_action(label.clone(), input::DeleteSelection, OsAction::Delete)
            }
            Does::SelectAll => {
                MenuItem::os_action(label.clone(), input::SelectAll, OsAction::SelectAll)
            }
            does => match action(*does) {
                Some(action) => MenuItem::Action {
                    name: label.clone().into(),
                    action,
                    os_action: None,
                    checked: false,
                    disabled: false,
                },
                None => MenuItem::separator(),
            },
        },
    }
}

/// The app's menu, in the language in use; `dev`, a build from source, keeps reload and the developer tools.
fn menus(updates: bool, dev: bool) -> (Vec<althar_shell::windows::menu::Menu>, bool) {
    let platform = althar_shell::attention::notify::platform();
    let menus = app_menu(MenuFor {
        platform,
        name: "Althar",
        dev,
        updates,
        workspaces: true,
    });
    (menus, platform == "darwin")
}

/// Says the app's menu, on a Mac the system's own to draw: again as the language changes. Elsewhere it isn't shown.
pub fn say(updates: bool, dev: bool, cx: &mut App) {
    let (menus, mac) = menus(updates, dev);
    if mac {
        cx.set_menus(menus.iter().map(|menu| Menu {
            name: menu.label.clone().into(),
            items: menu.items.iter().map(menu_item).collect(),
            disabled: false,
        }));
    }
}

/// Sets the app's menu and binds its shortcuts, each item's action handled by `does` or the window in front; `dev`, a
/// build from source, keeps reload and the developer tools.
pub fn install(updates: bool, dev: bool, does: std::rc::Rc<dyn MenuDoes>, cx: &mut App) {
    say(updates, dev, cx);
    let (menus, mac) = menus(updates, dev);
    let bindings = shortcuts(&menus)
        .into_iter()
        .filter_map(|(accelerator, does)| {
            let keys = keystroke(accelerator, mac)?;
            KeyBinding::load(&keys, action(does)?, None, false, None, cx).ok()
        })
        .collect::<Vec<_>>();
    cx.bind_keys(bindings);

    cx.on_action(told::<Quit>(&does, |does, cx| does.quit(cx)));
    cx.on_action(told::<CheckForUpdates>(&does, |does, cx| {
        does.check_for_updates(cx)
    }));
    cx.on_action(told::<Workspaces>(&does, |does, cx| does.workspaces(cx)));
    cx.on_action(told::<Report>(&does, |does, cx| does.report(cx)));
    cx.on_action(|_: &HideApp, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &About, _| crate::dock::about());
    cx.on_action(|_: &BringAllToFront, cx| cx.activate(true));
    cx.on_action(told::<CloseWindow>(&does, |does, cx| {
        in_front(does, cx, |window| window.remove_window())
    }));
    cx.on_action(told::<ToggleFullScreen>(&does, |does, cx| {
        in_front(does, cx, |window| window.toggle_fullscreen())
    }));
    cx.on_action(told::<Minimize>(&does, |does, cx| {
        in_front(does, cx, |window| window.minimize_window())
    }));
    cx.on_action(told::<ZoomWindow>(&does, |does, cx| {
        in_front(does, cx, |window| window.zoom_window())
    }));
    cx.on_action(told::<ResetZoom>(&does, |does, cx| {
        does.zoom(Zoom::Reset, cx)
    }));
    cx.on_action(told::<ZoomIn>(&does, |does, cx| does.zoom(Zoom::In, cx)));
    cx.on_action(told::<ZoomOut>(&does, |does, cx| does.zoom(Zoom::Out, cx)));
    #[cfg(target_os = "macos")]
    crate::words::install(does.clone(), cx);
    // Nothing yet: see the module's doc.
    cx.on_action(|_: &Reload, _| {});
    cx.on_action(|_: &ToggleDevTools, _| {});
}

/// What an action has the app do, once the press is over: a shortcut's action is heard from inside its window's own
/// update, where that window can't be reached, and reads as closed.
fn told<A: gpui_kit::Action>(
    does: &std::rc::Rc<dyn MenuDoes>,
    what: fn(&dyn MenuDoes, &mut App),
) -> impl Fn(&A, &mut App) + 'static {
    let does = does.clone();
    move |_, cx| {
        let does = does.clone();
        cx.defer(move |cx| what(&*does, cx));
    }
}

/// Does `what` to the window in front, where one of Althar's is.
fn in_front(does: &dyn MenuDoes, cx: &mut App, what: impl FnOnce(&mut gpui_kit::Window)) {
    if let Some(window) = does.in_front(cx) {
        let _ = window.update(cx, |_, window, _| what(window));
    }
}
