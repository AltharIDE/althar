//! The commands that act on the app rather than on what one of its windows shows: its windows, quitting, its menu, its
//! runtime, and what reaches the person outside it.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_shell::caught;
use althar_shell::windows::menu::{Item, MenuFor, app_menu};
use althar_window::views::chrome::{buttons, tell_full_screen};
use gpui_kit::{AsyncApp, OwnedMenuItem};
use serde_json::{Value, json};

use super::hold;
use crate::Shell;

/// Whether a spec put Althar's windows away, and the app hasn't brought itself forward since.
static PUT_AWAY: AtomicBool = AtomicBool::new(false);

/// The app brings its window forward.
pub fn came_forward() {
    PUT_AWAY.store(false, Ordering::SeqCst);
}

/// Answers a line that is one of the app's own commands; none where it isn't.
pub fn answer(line: &str, shell: &Rc<Shell>, cx: &mut AsyncApp) -> Option<Result<Value, String>> {
    let done = || Ok(json!({}));
    let words: Vec<&str> = line.split_whitespace().collect();
    Some(match words.as_slice() {
        ["put", "away"] => {
            PUT_AWAY.store(true, Ordering::SeqCst);
            done()
        }
        ["windows"] => Ok(cx.update(|cx| {
            let windows: Vec<Value> = shell
                .os_windows()
                .iter()
                .flat_map(|window| {
                    let shown = window.frame.read(cx).shown_id().to_owned();
                    window.views(cx).into_iter().map(move |(workspace, view)| {
                        json!({
                            "id": super::name_of(&view),
                            "shown": workspace == shown && !PUT_AWAY.load(Ordering::SeqCst),
                            "workspace": workspace,
                        })
                    })
                })
                .collect();
            json!({ "windows": windows })
        })),
        ["quit"] => {
            // Asked once this line is answered: the app may be gone before another is read.
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.update(|cx| cx.dispatch_action(&crate::menus::Quit));
            })
            .detach();
            done()
        }
        ["reopen"] => {
            cx.update(|cx| shell.reopened(cx));
            done()
        }
        ["menu"] => {
            let menus = app_menu(MenuFor {
                platform: althar_shell::attention::notify::platform(),
                name: "Althar",
                dev: true,
                updates: false,
                workspaces: true,
            });
            let labels: Vec<_> = menus.iter().map(|menu| menu.label.clone()).collect();
            // Each menu's label and its items', as the system has them where it draws the menu.
            let drawn = cx.update(|cx| cx.get_menus()).unwrap_or_default();
            let mut items = Vec::new();
            for menu in &drawn {
                items.push(menu.name.to_string());
                items.extend(menu.items.iter().filter_map(|item| match item {
                    OwnedMenuItem::Action { name, .. } => Some(name.clone()),
                    OwnedMenuItem::Submenu(menu) => Some(menu.name.to_string()),
                    _ => None,
                }));
            }
            if drawn.is_empty() {
                for menu in &menus {
                    items.push(menu.label.clone());
                    items.extend(menu.items.iter().filter_map(|item| match item {
                        Item::Command { label, .. } | Item::Submenu { label, .. } => {
                            Some(label.clone())
                        }
                        _ => None,
                    }));
                }
            }
            Ok(json!({ "menus": labels, "items": items, "bar": !drawn.is_empty() }))
        }
        ["full", "screen", on @ ("in" | "out")] => {
            cx.update(|cx| tell_full_screen(*on == "in", cx));
            done()
        }
        ["menu", "workspaces"] => {
            cx.update(|cx| cx.dispatch_action(&crate::menus::Workspaces));
            done()
        }
        ["menu", "fill"] => {
            cx.update(|cx| cx.dispatch_action(&crate::menus::ToggleFullScreen));
            done()
        }
        ["tray", "said"] => Ok(json!({ "said": super::said_so_far() })),
        ["computers"] => Ok(json!({ "states": crate::computer::under_way() })),
        ["runtime"] => Ok(json!({ "pid": shell.here.runtime().pid() })),
        ["runtime", "hold"] => {
            hold::hold(None);
            done()
        }
        ["runtime", "hold", only] => {
            hold::hold(Some((*only).to_owned()));
            done()
        }
        ["runtime", "release"] => hold::let_go()
            .map(|()| json!({}))
            .map_err(|error| error.to_string()),
        ["attention", "catch"] => {
            caught::catch_attention();
            done()
        }
        ["attention", "away"] => {
            caught::go_away(true);
            done()
        }
        ["attention", "back"] => {
            caught::go_away(false);
            done()
        }
        ["attention", "click", ..] => match caught::click_notification(
            line.trim().strip_prefix("attention click ").map(str::trim),
        ) {
            true => done(),
            false => Err("no notification was shown".to_owned()),
        },
        ["attention"] => {
            let shown: Vec<Value> = caught::notifications()
                .iter()
                .map(|one| json!({ "title": one.title, "body": one.body, "silent": one.silent }))
                .collect();
            Ok(
                json!({ "notifications": shown, "count": caught::count(), "holds": caught::holds() }),
            )
        }
        ["online", is] => {
            caught::go_offline(*is == "false");
            done()
        }
        ["power", source] => {
            caught::power(*source == "battery");
            shell.services.attention().power_changed();
            done()
        }
        ["outside", "catch"] => {
            caught::catch_opened();
            done()
        }
        ["outside"] => Ok(json!({ "opened": caught::opened() })),
        ["buttons", "catch"] => {
            buttons::catch();
            done()
        }
        ["buttons"] => Ok(json!({ "asked": buttons::asked() })),
        _ => return None,
    })
}
