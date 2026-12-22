//! Updates as the person meets them outside the window's own line: Check for Updates… in a Mac's menu and About's, whose
//! dialog says what the check found (apps/desktop/src/main/updates/updater.ts, `checkNow`), and the restart into one in
//! place, which quits Althar as any quit does; the update goes in, and opens, as it goes (`althar_shell::updates`).

use std::rc::Rc;

use althar_shell::updates::CheckSaid;
use gpui_kit::{App, AsyncApp, PromptButton, PromptLevel};

use crate::Shell;

impl Shell {
    /// Checks for an update now, off the window's thread, and says what it found in the window in front; Restart, where
    /// it is offered, restarts into it. What it gives closes once the check is over.
    pub(crate) fn check_for_updates(self: &Rc<Shell>, cx: &mut App) -> async_channel::Receiver<()> {
        let (checked, checking) = async_channel::bounded(1);
        let services = self.services.clone();
        let (found, finding) = async_channel::bounded(1);
        let asked = std::thread::Builder::new()
            .name("althar-update-check".into())
            .spawn(move || {
                let _ = found.send_blocking(services.updates().check_now(althar_shell::VERSION));
            });
        if asked.is_err() {
            return checking;
        }
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            if let Ok(Some(said)) = finding.recv().await {
                cx.update(|cx| shell.say_check(&said, cx));
            }
            drop(checked);
        })
        .detach();
        checking
    }

    fn say_check(self: &Rc<Shell>, said: &CheckSaid, cx: &mut App) {
        let Some(window) = cx
            .active_window()
            .or_else(|| self.window.borrow().as_ref().map(|(window, _)| *window))
        else {
            return;
        };
        let level = if said.warning {
            PromptLevel::Warning
        } else {
            PromptLevel::Info
        };
        // The last button is the dialog's cancel, which Escape takes: Later, or OK alone.
        let last = said.buttons.len().saturating_sub(1);
        let buttons = said
            .buttons
            .iter()
            .enumerate()
            .map(|(at, label)| {
                if at == last {
                    PromptButton::cancel(label.clone())
                } else {
                    PromptButton::new(label.clone())
                }
            })
            .collect::<Vec<_>>();
        let Ok(prompt) = window.update(cx, |_, window, cx| {
            window.prompt(level, &said.message, Some(&said.detail), &buttons, cx)
        }) else {
            return;
        };
        if !said.offers_restart {
            return;
        }
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            if prompt.await == Ok(0) {
                cx.update(|cx| shell.restart_into_update(cx));
            }
        })
        .detach();
    }

    /// Restarts into the update in place, while no work runs: Althar quits, unasked, as nothing it would stop runs.
    pub(crate) fn restart_into_update(self: &Rc<Shell>, cx: &mut App) {
        let services = self.services.clone();
        let (began, beginning) = async_channel::bounded(1);
        let asked = std::thread::Builder::new()
            .name("althar-update-restart".into())
            .spawn(move || {
                let _ = began.send_blocking(services.updates().restart());
            });
        if asked.is_err() {
            return;
        }
        let shell = self.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            if beginning.recv().await == Ok(true) {
                cx.update(|cx| shell.quit(cx));
            }
        })
        .detach();
    }
}
