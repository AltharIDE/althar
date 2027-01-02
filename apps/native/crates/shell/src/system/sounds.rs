//! The Mac's own alert sounds, which a notification can play by name (apps/desktop/src/main/system/sounds.ts): the ones
//! in System Settings › Sound, read from where macOS keeps them. Settings offers them and plays one when it is chosen.
//! Windows and Linux have no named sounds a notification can play; there, a notification plays the system's own sound
//! or none, and the system's beep stands in for hearing it.

use std::path::Path;
use std::process::Command;

pub const SOUNDS: &str = "/System/Library/Sounds";

/// The alert sounds in `folder`, by name, in order; none off a Mac or where they can't be read.
pub fn alert_sounds(folder: &Path, mac: bool) -> Vec<String> {
    if !mac {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()?
                .strip_suffix(".aiff")
                .map(str::to_owned)
        })
        .collect();
    names.sort_by_key(|name| (name.to_lowercase(), name.clone()));
    names
}

/// Why a sound wasn't played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoSuchSound(pub String);

/// Plays one once, as a notification would; the system's own sound by its beep; anything else is refused.
pub fn play_sound(name: &str, folder: &Path, mac: bool) -> Result<(), NoSuchSound> {
    if name == "default" {
        beep();
        return Ok(());
    }
    if !alert_sounds(folder, mac).iter().any(|known| known == name) {
        return Err(NoSuchSound(name.to_owned()));
    }
    // Played to its end off the caller's thread, as afplay waits for it.
    let file = folder.join(format!("{name}.aiff"));
    let _ = std::thread::Builder::new()
        .name("althar-sound".into())
        .spawn(move || Command::new("afplay").arg(file).status());
    Ok(())
}

/// The system's beep, as Electron's `shell.beep()`: on Linux a bell written to the console or the terminal; on a Mac
/// and Windows the system's alert (unverified: no runner).
pub fn beep() {
    #[cfg(target_os = "linux")]
    {
        use std::io::Write as _;
        let console = std::fs::OpenOptions::new()
            .append(true)
            .open("/dev/console")
            .or_else(|_| std::fs::OpenOptions::new().append(true).open("/dev/tty"));
        if let Ok(mut console) = console {
            let _ = console.write_all(b"\x07");
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("osascript").args(["-e", "beep"]).spawn();
    }
    #[cfg(windows)]
    {
        // SAFETY: takes a number alone: the default beep, played on a thread of the system's.
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(
                windows_sys::Win32::UI::WindowsAndMessaging::MB_OK,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn are_the_sounds_in_its_folder_by_name_in_order_and_none_off_a_mac_or_where_the_folder_is_missing()
     {
        let dir = tempfile::tempdir().unwrap();
        for file in ["Ping.aiff", "Glass.aiff", "basso.aiff", "notes.txt"] {
            std::fs::write(dir.path().join(file), b"").unwrap();
        }
        assert_eq!(alert_sounds(dir.path(), true), ["basso", "Glass", "Ping"]);
        assert!(alert_sounds(dir.path(), false).is_empty());
        assert!(alert_sounds(&dir.path().join("missing"), true).is_empty());
        assert_eq!(
            play_sound("Sosumi", dir.path(), true),
            Err(NoSuchSound("Sosumi".into()))
        );
        assert_eq!(
            play_sound("Glass", dir.path(), false),
            Err(NoSuchSound("Glass".into()))
        );
    }
}
