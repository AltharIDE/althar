//! Cmd/Ctrl+Shift+Esc, from anywhere on the computer: what stops an agent using the computer, as Electron's main
//! registers it once the app is ready (apps/desktop/src/main/computer/main.ts, `globalShortcut`). Through
//! `global-hotkey`: an X11 grab on Linux, a Carbon hot key on a Mac and `RegisterHotKey` on Windows (both unverified, no
//! runner). On Wayland a grab hears nothing from anywhere, and Electron has none: the desktop's portal is asked for one
//! as an agent first uses the computer (`ask_the_desktop`).

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

/// The shortcut, as Electron writes it.
#[cfg(test)]
pub const STOP_COMPUTER_USE: &str = "CommandOrControl+Shift+Escape";

/// The shortcut held for the app: Cmd+Shift+Esc on a Mac, Ctrl+Shift+Esc elsewhere.
pub fn stop_key(mac: bool) -> HotKey {
    let command = if mac {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    HotKey::new(Some(command | Modifiers::SHIFT), Code::Escape)
}

/// The shortcut, held while it lives.
pub struct Held {
    _manager: GlobalHotKeyManager,
}

/// Holds the shortcut, each press sent on `pressed`; none where the system won't give it, said in `refused`.
pub fn hold(pressed: async_channel::Sender<()>, refused: impl FnOnce(String)) -> Option<Held> {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(error) => {
            refused(error.to_string());
            return None;
        }
    };
    let key = stop_key(cfg!(target_os = "macos"));
    if let Err(error) = manager.register(key) {
        refused(error.to_string());
        return None;
    }
    let id = key.id();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id == id && event.state == HotKeyState::Pressed {
            let _ = pressed.try_send(());
        }
    }));
    Some(Held { _manager: manager })
}

/// Asks a Wayland desktop for the shortcut, once, as an agent first uses the computer: the desktop may put a question of
/// its own to the person, which no one should meet as Althar opens.
#[cfg(target_os = "linux")]
pub fn ask_the_desktop(log: &althar_shell::diagnostics::logs::MainLog) {
    use althar_shell::computer::stop_key;
    use althar_words::words;

    static ASKED: std::sync::Once = std::sync::Once::new();
    if !stop_key::is_the_desktops() {
        return;
    }
    let log = log.clone();
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("althar-stop-key".into())
            .spawn(move || {
                let said = &words().main.processes.computer;
                let why = stop_key::hold(said.stop_key, || {
                    if crate::computer::stop(said.stopped_by_you) {
                        log.info("Computer use stopped with the desktop's shortcut", &[]);
                    }
                });
                log.warn(
                    &format!("The desktop holds no shortcut to stop computer use: {why}"),
                    &[],
                );
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_command_shift_escape_on_a_mac_and_control_shift_escape_elsewhere() {
        assert_eq!(
            stop_key(true),
            HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::Escape)
        );
        assert_eq!(
            stop_key(false),
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Escape)
        );
        assert_eq!(
            althar_shell::windows::menu::keystroke(STOP_COMPUTER_USE, false).as_deref(),
            Some("ctrl-shift-escape")
        );
    }
}
