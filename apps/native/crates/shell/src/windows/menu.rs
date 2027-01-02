//! The app's menu, as Electron's main sets it (apps/desktop/src/main/windows/menu.ts, `appMenu` in windowOptions.ts):
//! on a Mac, the menu bar Electron gives an app, with Check for Updates… under About where the app updates, and Help
//! holding Report a Problem…, which opens the dialog in the window the person is in; elsewhere no bar at all, only a
//! trimmed menu kept for its shortcuts: Computers (Ctrl+Shift+H) and Quit, the edit keys, text zoom and full screen,
//! with reload and the developer tools while developing.
//!
//! The menu is data here, platform's words and shortcuts and all, so its tests read it as Electron's read the template it
//! was built from; the app turns it into GPUI's menus (which only a Mac draws) and key bindings (which every platform
//! keeps), each item's [`Does`] an action of its own.
//!
//! What a role does in Electron, the app does natively where GPUI can: reload and the developer tools have no page to
//! act on in a native window, so they are kept as items (for a build from source) that do nothing yet; text zoom waits
//! for the window to scale its text.

use althar_words::words;

/// What a menu item does: one of Electron's roles, as it does it, or one of Althar's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    About,
    CheckForUpdates,
    Services,
    Hide,
    HideOthers,
    Unhide,
    Quit,
    /// Opens Computers, the workspaces Althar is connected to.
    Workspaces,
    Close,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    /// Pastes the text alone, on a Mac.
    PasteAndMatchStyle,
    /// Takes out what is selected, on a Mac.
    Delete,
    SelectAll,
    /// The system's panel of what it puts for what is typed, on a Mac, and each kind of it on or off.
    ShowSubstitutions,
    SmartQuotes,
    SmartDashes,
    TextReplacement,
    /// Reads aloud what is selected, on a Mac.
    StartSpeaking,
    StopSpeaking,
    ResetZoom,
    ZoomIn,
    ZoomOut,
    ToggleFullScreen,
    Reload,
    ToggleDevTools,
    Minimize,
    Zoom,
    Front,
    /// Opens Report a problem in the window the person is in.
    Report,
}

/// An item of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Separator,
    /// The system's own submenu (macOS's Services).
    Services,
    Command {
        label: String,
        does: Does,
        /// Its shortcut, as Electron writes one (`CommandOrControl+Shift+H`).
        accelerator: Option<&'static str>,
    },
    Submenu {
        label: String,
        items: Vec<Item>,
    },
}

/// One of the menu bar's menus, as Electron names it: by its role where it has one, else its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub label: String,
    /// The role Electron would build it from (`fileMenu`, `help`), where the template gave one.
    pub role: Option<&'static str>,
    pub items: Vec<Item>,
}

/// What the app's menu is built for.
#[derive(Clone, Copy, Debug)]
pub struct MenuFor<'a> {
    /// `darwin`, `win32` or `linux`, as Node names the platform.
    pub platform: &'a str,
    /// The app's name, the Mac's first menu.
    pub name: &'a str,
    /// A build from source: its menu keeps reload and the developer tools.
    pub dev: bool,
    /// Whether this app updates itself, so a Mac's menu checks for updates.
    pub updates: bool,
    /// Whether Computers is in the File menu.
    pub workspaces: bool,
}

/// The app's menu, as main shows it once the app is ready (`showMenu`): a Mac's full menu bar, or elsewhere the trimmed
/// menu kept for its shortcuts.
pub fn app_menu(asked: MenuFor) -> Vec<Menu> {
    if asked.platform == "darwin" {
        mac_menu(asked)
    } else {
        trimmed_menu(asked)
    }
}

fn command(label: impl Into<String>, does: Does, accelerator: Option<&'static str>) -> Item {
    Item::Command {
        label: label.into(),
        does,
        accelerator,
    }
}

/// An item made from one of Electron's roles: its label and shortcut, as Electron gives them on `platform`.
pub fn role(does: Does, platform: &str) -> Item {
    let mac = platform == "darwin";
    let windows = platform == "win32";
    let (label, accelerator): (&str, Option<&'static str>) = match does {
        Does::About => ("About Althar", None),
        Does::Services => return Item::Services,
        Does::Hide => ("Hide Althar", Some("Command+H")),
        Does::HideOthers => ("Hide Others", Some("Command+Alt+H")),
        Does::Unhide => ("Show All", None),
        Does::Quit if mac => ("Quit Althar", Some("CommandOrControl+Q")),
        // Electron gives Windows' Quit no shortcut: Alt+F4 closes the window.
        Does::Quit if windows => ("Exit", None),
        Does::Quit => ("Quit", Some("CommandOrControl+Q")),
        Does::Close => (
            if mac { "Close Window" } else { "Close" },
            Some("CommandOrControl+W"),
        ),
        Does::Undo => ("Undo", Some("CommandOrControl+Z")),
        Does::Redo if windows => ("Redo", Some("Control+Y")),
        Does::Redo => ("Redo", Some("Shift+CommandOrControl+Z")),
        Does::Cut => ("Cut", Some("CommandOrControl+X")),
        Does::Copy => ("Copy", Some("CommandOrControl+C")),
        Does::Paste => ("Paste", Some("CommandOrControl+V")),
        Does::PasteAndMatchStyle => ("Paste and Match Style", Some("Command+Alt+Shift+V")),
        Does::Delete => ("Delete", None),
        Does::SelectAll => ("Select All", Some("CommandOrControl+A")),
        Does::ShowSubstitutions => ("Show Substitutions", None),
        Does::SmartQuotes => ("Smart Quotes", None),
        Does::SmartDashes => ("Smart Dashes", None),
        Does::TextReplacement => ("Text Replacement", None),
        Does::StartSpeaking => ("Start Speaking", None),
        Does::StopSpeaking => ("Stop Speaking", None),
        Does::ResetZoom => ("Actual Size", Some("CommandOrControl+0")),
        Does::ZoomIn => ("Zoom In", Some("CommandOrControl+Plus")),
        Does::ZoomOut => ("Zoom Out", Some("CommandOrControl+-")),
        Does::ToggleFullScreen if mac => ("Toggle Full Screen", Some("Control+Command+F")),
        Does::ToggleFullScreen => ("Toggle Full Screen", Some("F11")),
        Does::Reload => ("Reload", Some("CommandOrControl+R")),
        Does::ToggleDevTools if mac => ("Toggle Developer Tools", Some("Alt+Command+I")),
        Does::ToggleDevTools => ("Toggle Developer Tools", Some("Control+Shift+I")),
        Does::Minimize => ("Minimize", Some("CommandOrControl+M")),
        Does::Zoom => ("Zoom", None),
        Does::Front => ("Bring All to Front", None),
        Does::CheckForUpdates | Does::Workspaces | Does::Report => {
            unreachable!("not one of Electron's roles: {does:?}")
        }
    };
    command(label, does, accelerator)
}

/// A Mac's menu bar (`setAppMenu`): Electron's own, as it was before Althar set one, with Check for Updates… under
/// About where the app updates, Computers in File, and Help holding Report a Problem…. Its menus are Electron's roles, whose
/// names it doesn't take from Althar's words, whatever language the app is in.
fn mac_menu(asked: MenuFor) -> Vec<Menu> {
    let said = &words().main.app.menu;
    let p = asked.platform;
    let roles = |all: &[Does]| all.iter().map(|&does| role(does, p)).collect::<Vec<_>>();
    let mut app = vec![role(Does::About, p)];
    if asked.updates {
        app.push(command(said.check_for_updates, Does::CheckForUpdates, None));
    }
    app.extend([
        Item::Separator,
        Item::Services,
        Item::Separator,
        role(Does::Hide, p),
        role(Does::HideOthers, p),
        role(Does::Unhide, p),
        Item::Separator,
        role(Does::Quit, p),
    ]);
    let file = if asked.workspaces {
        vec![
            command(
                said.computers,
                Does::Workspaces,
                Some("CommandOrControl+Shift+H"),
            ),
            Item::Separator,
            role(Does::Close, p),
        ]
    } else {
        roles(&[Does::Close])
    };
    // Electron's editMenu, viewMenu and windowMenu roles on a Mac.
    let mut edit = roles(&[Does::Undo, Does::Redo]);
    edit.push(Item::Separator);
    edit.extend(roles(&[
        Does::Cut,
        Does::Copy,
        Does::Paste,
        Does::PasteAndMatchStyle,
        Does::Delete,
        Does::SelectAll,
    ]));
    let mut substitutions = roles(&[Does::ShowSubstitutions]);
    substitutions.push(Item::Separator);
    substitutions.extend(roles(&[
        Does::SmartQuotes,
        Does::SmartDashes,
        Does::TextReplacement,
    ]));
    edit.extend([
        Item::Separator,
        Item::Submenu {
            label: "Substitutions".to_owned(),
            items: substitutions,
        },
        Item::Submenu {
            label: "Speech".to_owned(),
            items: roles(&[Does::StartSpeaking, Does::StopSpeaking]),
        },
    ]);
    // The system's own menus go by the system's names, as Electron's roles do, whatever language Althar is in.
    vec![
        Menu {
            label: asked.name.to_owned(),
            role: None,
            items: app,
        },
        Menu {
            label: "File".to_owned(),
            role: Some("fileMenu"),
            items: file,
        },
        Menu {
            label: "Edit".to_owned(),
            role: Some("editMenu"),
            items: edit,
        },
        Menu {
            label: "View".to_owned(),
            role: Some("viewMenu"),
            items: view_items(asked, true),
        },
        Menu {
            label: "Window".to_owned(),
            role: Some("windowMenu"),
            items: {
                let mut items = roles(&[Does::Minimize, Does::Zoom]);
                items.extend([Item::Separator, role(Does::Front, p)]);
                items
            },
        },
        Menu {
            label: "Help".to_owned(),
            role: Some("help"),
            items: vec![command(said.report(true), Does::Report, None)],
        },
    ]
}

/// The View menu: text zoom and full screen, with reload and the developer tools while developing. Electron's viewMenu
/// role on a Mac puts reload first; the trimmed menu puts it last.
fn view_items(asked: MenuFor, mac: bool) -> Vec<Item> {
    let p = asked.platform;
    let mut items = Vec::new();
    if mac && asked.dev {
        items.extend([
            role(Does::Reload, p),
            role(Does::ToggleDevTools, p),
            Item::Separator,
        ]);
    }
    items.extend([
        role(Does::ResetZoom, p),
        role(Does::ZoomIn, p),
        role(Does::ZoomOut, p),
        Item::Separator,
        role(Does::ToggleFullScreen, p),
    ]);
    if !mac && asked.dev {
        items.extend([
            Item::Separator,
            role(Does::Reload, p),
            role(Does::ToggleDevTools, p),
        ]);
    }
    items
}

/// The menu off a Mac (`appMenu`): no bar, only its shortcuts.
fn trimmed_menu(asked: MenuFor) -> Vec<Menu> {
    let said = &words().main.app.menu;
    let p = asked.platform;
    let mut file = Vec::new();
    if asked.workspaces {
        file.extend([
            command(
                said.computers,
                Does::Workspaces,
                Some("CommandOrControl+Shift+H"),
            ),
            Item::Separator,
        ]);
    }
    file.push(role(Does::Quit, p));
    let mut edit = vec![role(Does::Undo, p), role(Does::Redo, p), Item::Separator];
    edit.extend([Does::Cut, Does::Copy, Does::Paste, Does::SelectAll].map(|does| role(does, p)));
    vec![
        Menu {
            label: said.file.to_owned(),
            role: None,
            items: file,
        },
        Menu {
            label: said.edit.to_owned(),
            role: None,
            items: edit,
        },
        Menu {
            label: said.view.to_owned(),
            role: None,
            items: view_items(asked, false),
        },
    ]
}

/// Every item with a shortcut, in the menu's order: what the app binds its keys from.
pub fn shortcuts(menus: &[Menu]) -> Vec<(&'static str, Does)> {
    menus
        .iter()
        .flat_map(|menu| &menu.items)
        .filter_map(|item| match item {
            Item::Command {
                does,
                accelerator: Some(accelerator),
                ..
            } => Some((*accelerator, *does)),
            _ => None,
        })
        .collect()
}

/// An Electron accelerator (`CommandOrControl+Shift+H`) as GPUI writes a keystroke (`ctrl-shift-h`, `cmd-shift-h` on a
/// Mac); None for a key GPUI doesn't name.
pub fn keystroke(accelerator: &str, mac: bool) -> Option<String> {
    let mut parts = Vec::new();
    for part in accelerator.split('+') {
        let part = match part {
            "CommandOrControl" | "CmdOrCtrl" if mac => "cmd",
            "CommandOrControl" | "CmdOrCtrl" => "ctrl",
            "Command" | "Cmd" => "cmd",
            "Control" | "Ctrl" => "ctrl",
            "Alt" | "Option" => "alt",
            "Shift" => "shift",
            "Plus" => "+",
            "-" => "-",
            "Escape" | "Esc" => "escape",
            key if key.len() == 1 => {
                parts.push(key.to_lowercase());
                continue;
            }
            key if key.starts_with('F') && key[1..].parse::<u8>().is_ok() => {
                parts.push(key.to_lowercase());
                continue;
            }
            _ => return None,
        };
        parts.push(part.to_owned());
    }
    // GPUI writes a "+" key as itself, and needs no Shift for it on the layouts that type it shifted.
    Some(parts.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(menu: &Menu) -> Vec<String> {
        menu.items
            .iter()
            .map(|item| match item {
                Item::Command { label, .. } => label.clone(),
                Item::Separator => "-".into(),
                Item::Services => "Services".into(),
                Item::Submenu { label, .. } => label.clone(),
            })
            .collect()
    }

    fn mac(updates: bool) -> MenuFor<'static> {
        MenuFor {
            platform: "darwin",
            name: "Althar",
            dev: false,
            updates,
            workspaces: true,
        }
    }

    #[test]
    fn holds_check_for_updates_under_about_on_a_mac_and_report_a_problem_alone_in_help() {
        let menu = app_menu(mac(true));
        assert_eq!(menu[0].label, "Althar");
        assert_eq!(menu[0].items[0], role(Does::About, "darwin"));
        assert!(matches!(
            &menu[0].items[1],
            Item::Command { label, does: Does::CheckForUpdates, .. } if label == "Check for Updates…"
        ));
        let help = menu.iter().find(|one| one.role == Some("help")).unwrap();
        assert_eq!(labels(help), ["Report a Problem…"]);
        assert!(matches!(
            help.items[0],
            Item::Command {
                does: Does::Report,
                ..
            }
        ));
    }

    #[test]
    fn edits_as_a_macs_apps_do_by_the_systems_names() {
        let menu = app_menu(mac(false));
        let edit = (menu.iter().find(|one| one.role == Some("editMenu"))).unwrap();
        assert_eq!(
            labels(edit),
            [
                "Undo",
                "Redo",
                "-",
                "Cut",
                "Copy",
                "Paste",
                "Paste and Match Style",
                "Delete",
                "Select All",
                "-",
                "Substitutions",
                "Speech"
            ]
        );
        assert_eq!(
            keystroke("Command+Alt+Shift+V", true).as_deref(),
            Some("cmd-alt-shift-v")
        );
    }

    #[test]
    fn has_no_check_for_updates_where_the_app_doesnt_update_and_off_a_mac_no_app_menu() {
        let menu = app_menu(mac(false));
        assert!(
            !labels(&menu[0])
                .iter()
                .any(|label| label == "Check for Updates…")
        );
        let linux = app_menu(MenuFor {
            platform: "linux",
            ..mac(false)
        });
        assert_eq!(
            linux
                .iter()
                .map(|one| one.label.as_str())
                .collect::<Vec<_>>(),
            ["File", "Edit", "View"]
        );
        assert!(!linux.iter().any(|one| one.label == "Althar"));
    }

    #[test]
    fn keeps_a_trimmed_menu_off_a_mac_for_its_accelerators() {
        let linux = app_menu(MenuFor {
            platform: "linux",
            dev: false,
            ..mac(false)
        });
        assert_eq!(labels(&linux[0]), ["Computers…", "-", "Quit"]);
        assert_eq!(
            labels(&linux[2]),
            [
                "Actual Size",
                "Zoom In",
                "Zoom Out",
                "-",
                "Toggle Full Screen"
            ]
        );
        let windows = app_menu(MenuFor {
            platform: "win32",
            dev: true,
            ..mac(false)
        });
        assert_eq!(
            labels(&windows[2]).last().map(String::as_str),
            Some("Toggle Developer Tools")
        );
        let keys = shortcuts(&windows);
        assert!(keys.contains(&("CommandOrControl+Shift+H", Does::Workspaces)));
        assert!(keys.contains(&("F11", Does::ToggleFullScreen)));
        assert!(keys.contains(&("Control+Y", Does::Redo)));
        // Windows' Exit has no shortcut, as Electron gives it none.
        assert!(!keys.iter().any(|(_, does)| *does == Does::Quit));
    }

    #[test]
    fn reads_electrons_accelerators_as_gpui_keystrokes() {
        assert_eq!(
            keystroke("CommandOrControl+Shift+H", false).as_deref(),
            Some("ctrl-shift-h")
        );
        assert_eq!(
            keystroke("CommandOrControl+Shift+H", true).as_deref(),
            Some("cmd-shift-h")
        );
        assert_eq!(
            keystroke("Control+Command+F", true).as_deref(),
            Some("ctrl-cmd-f")
        );
        assert_eq!(keystroke("F11", false).as_deref(), Some("f11"));
        assert_eq!(
            keystroke("CommandOrControl+Plus", false).as_deref(),
            Some("ctrl-+")
        );
        assert_eq!(
            keystroke("CommandOrControl+-", false).as_deref(),
            Some("ctrl--")
        );
        assert_eq!(keystroke("Super+Space", false), None);
    }
}
