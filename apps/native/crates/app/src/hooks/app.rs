//! The commands that act on the app rather than on what one of its windows shows: its windows, quitting, its menu, its
//! runtime, and what reaches the person outside it.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_shell::caught;
use althar_shell::windows::menu::{MenuFor, app_menu};
use althar_window::views::chrome::buttons;
use gpui_kit::AsyncApp;
use serde_json::{Value, json};

use super::hold;
use crate::Shell;

/// Where the save dialog puts what it is asked for, once a spec has said (`choose save`).
static SAVES: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Whether a spec put Althar's windows away, and the app hasn't brought itself forward since.
static PUT_AWAY: AtomicBool = AtomicBool::new(false);

/// The app brings its window forward.
pub fn came_forward() {
    PUT_AWAY.store(false, Ordering::SeqCst);
}

/// What the save dialog answers in a test build, where a spec has said (`choose save`): in the folder it said, under the
/// name offered; or the file it said.
pub fn chosen_save(offered: &str) -> Option<PathBuf> {
    let at = SAVES.lock().ok()?.clone()?;
    Some(saved_at(&at, offered))
}

fn saved_at(at: &Path, offered: &str) -> PathBuf {
    if at.is_dir() {
        at.join(offered)
    } else {
        at.to_owned()
    }
}

/// Answers a line that is one of the app's own commands; none where it isn't.
pub fn answer(line: &str, shell: &Rc<Shell>, cx: &mut AsyncApp) -> Option<Result<Value, String>> {
    let done = || Ok(json!({}));
    if let Some(path) = line.trim().strip_prefix("choose save ") {
        if let Ok(mut saves) = SAVES.lock() {
            *saves = Some(PathBuf::from(path));
        }
        return Some(done());
    }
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
                .flat_map(|(window, frame)| {
                    let frame = frame.read(cx);
                    let shown = frame.shown_id().to_owned();
                    let window = window.window_id().as_u64();
                    frame.ids().into_iter().map(move |workspace| {
                        json!({
                            "id": super::name_of(window, &workspace),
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
            Ok(
                json!({ "menus": labels, "bar": cx.update(|cx| cx.get_menus().is_some_and(|menus| !menus.is_empty())) }),
            )
        }
        ["menu", "workspaces"] => {
            cx.update(|cx| cx.dispatch_action(&crate::menus::Workspaces));
            done()
        }
        ["computers"] => Ok(json!({ "states": crate::computer::sessions() })),
        ["runtime"] => Ok(json!({ "pid": shell.here.runtime().pid() })),
        ["runtime", "hold"] => {
            hold::hold();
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
        ["attention", "click"] => match caught::click_notification() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_goes_into_the_folder_said_under_its_own_name_or_to_the_file_said() {
        let folder = std::env::temp_dir();
        assert_eq!(saved_at(&folder, "a.pdf"), folder.join("a.pdf"));
        let file = folder.join("no-such-folder").join("b.pdf");
        assert_eq!(saved_at(&file, "a.pdf"), file);
    }
}
