//! Althar's window couldn't open, as where the computer has no driver to draw one with: Althar would go on unseen, its
//! runtime at work. The system says so for it, by what it has to say a thing with, and where the last version that draws
//! another way is, the Electron app's; and Althar quits.

#[cfg(target_os = "linux")]
use std::os::unix::net::UnixStream;
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(unix)]
use std::process::Command;

use althar_words::words;

/// Says it, and returns once the person has read it, or at once where nothing can say it. Never on the app's own thread.
pub fn say() {
    let said = &words().main.app.unopened;
    let body = match cfg!(target_os = "linux") {
        true => said.body_on_linux,
        false => said.body,
    };
    tell(said.title, &format!("{body}\n\n{}", earlier(LAST_ELECTRON)));
}

/// Why no window can open on this computer's display, in words, where none can: there is none, as over ssh, and Althar
/// would run on in windows nobody sees; or the one named doesn't answer.
#[cfg(target_os = "linux")]
pub fn no_display() -> Option<String> {
    let named = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let said = &words().main.app.unopened;
    let silent = |name: &str, value: &std::ffi::OsStr| {
        Some(said.display_silent(&format!("{name}={}", value.to_string_lossy())))
    };
    // As GPUI picks them: Wayland's where both are named.
    if let Some(wayland) = named("WAYLAND_DISPLAY") {
        let socket = Path::new(&named("XDG_RUNTIME_DIR").unwrap_or_default()).join(&wayland);
        return match UnixStream::connect(socket) {
            Ok(_) => None,
            Err(_) => silent("WAYLAND_DISPLAY", &wayland),
        };
    }
    let Some(x) = named("DISPLAY") else {
        return Some(said.no_display.to_owned());
    };
    match x11rb::connect(x.to_str()) {
        Ok(_) => None,
        Err(_) => silent("DISPLAY", &x),
    }
}

/// The last Electron version, which a release is built with (scripts/package/package.ts).
const LAST_ELECTRON: Option<&str> = option_env!("ALTHAR_LAST_ELECTRON");
const RELEASES: &str = "https://github.com/AltharIDE/althar/releases";

/// Where the version before this app is.
fn earlier(version: Option<&str>) -> String {
    let said = &words().main.app.unopened;
    match version {
        Some(version) => said.earlier(version, &format!("{RELEASES}/tag/v{version}")),
        None => said.earlier_ones(RELEASES),
    }
}

/// The boxes a Linux desktop may have, and last a notification, each with what it is asked.
#[cfg(target_os = "linux")]
fn boxes<'a>(title: &'a str, body: &'a str) -> [(&'static str, Vec<&'a str>); 4] {
    [
        (
            "zenity",
            vec!["--error", "--no-markup", "--title", title, "--text", body],
        ),
        ("kdialog", vec!["--title", title, "--error", body]),
        ("xmessage", vec!["-center", "-title", title, body]),
        ("notify-send", vec!["--urgency=critical", title, body]),
    ]
}

#[cfg(target_os = "linux")]
fn tell(title: &str, body: &str) {
    // In the terminal too, which is all there is where no program can show a box.
    eprintln!("{title}\n{body}");
    for (program, asked) in boxes(title, body) {
        // One that isn't there is passed over; one that ran has said it, whatever button closed it.
        if Command::new(program).args(asked).status().is_ok() {
            return;
        }
    }
}

#[cfg(target_os = "macos")]
fn tell(title: &str, body: &str) {
    let script = [
        "on run said",
        "display alert (item 1 of said) message (item 2 of said) as critical",
        "end run",
    ];
    let mut osascript = Command::new("osascript");
    for line in script {
        osascript.arg("-e").arg(line);
    }
    let _ = osascript.args([title, body]).status();
}

#[cfg(windows)]
fn tell(title: &str, body: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
    };
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, body) = (wide(title), wide(body));
    // SAFETY: both are NUL-terminated and outlive the call, which returns once the box is closed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_where_the_last_electron_version_is() {
        assert_eq!(
            super::earlier(Some("0.13.2")),
            "Althar 0.13.2 may still open here: https://github.com/AltharIDE/althar/releases/tag/v0.13.2"
        );
        assert!(super::earlier(None).ends_with("https://github.com/AltharIDE/althar/releases"));
    }
}
