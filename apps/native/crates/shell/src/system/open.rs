//! What the app opens with the system, as Electron's `shell` does: a link (a mail, the system's settings) in the app the
//! system gives it, a file shown in the file manager, and where Downloads is (`app.getPath('downloads')`).

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Runs an opener and waits for it on a thread of its own, so it leaves nothing behind.
fn opened(mut command: Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::Builder::new()
        .name("althar-open".into())
        .spawn(move || child.wait())
        .map(drop)
}

/// The system's own opener of `target`, on a Mac and on Linux.
fn opener(target: &str) -> Command {
    let mut open = Command::new(match cfg!(target_os = "macos") {
        true => "open",
        false => "xdg-open",
    });
    open.arg(target);
    open
}

/// [`open_external`], once the system has handed the link over, or says it couldn't: for links that go one after another, as
/// Electron's `openExternal` is awaited. Blocking: never on the window's thread.
pub fn open_external_and_wait(url: &str) -> io::Result<()> {
    #[cfg(feature = "test-hooks")]
    if crate::caught::keep_opened(url) {
        return Ok(());
    }
    if cfg!(windows) {
        return by_the_shell(url);
    }
    handed_over(opener(url))
}

/// Runs an opener to its end, whose failing is why nothing opened.
fn handed_over(mut command: Command) -> io::Result<()> {
    let ended = command.status()?;
    match ended.success() {
        true => Ok(()),
        false => Err(io::Error::other(format!("the opener ended with {ended}"))),
    }
}

/// Opens a link with the app the system gives it.
pub fn open_external(url: &str) -> io::Result<()> {
    #[cfg(feature = "test-hooks")]
    if crate::caught::keep_opened(url) {
        return Ok(());
    }
    if cfg!(windows) {
        let url = url.to_owned();
        // On a thread of its own, as the app that takes it may be long to answer.
        return std::thread::Builder::new()
            .name("althar-open".into())
            .spawn(move || {
                if let Err(error) = by_the_shell(&url) {
                    eprintln!("the system opened nothing: {error}");
                }
            })
            .map(drop);
    }
    opened(opener(url))
}

/// Opens a link or a folder as Windows' shell does (`ShellExecuteW`), as Electron's `openExternal` and `openPath` do:
/// `explorer <link>` opens a folder in place of a link with a query. Blocking, on a thread with no COM of another kind.
#[cfg(windows)]
fn by_the_shell(target: &str) -> io::Result<()> {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::core::{HSTRING, w};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let target = HSTRING::from(target);
    // SAFETY: COM is started and ended here, as what the shell opens with may need it; the words are NUL-terminated and
    // outlive the call.
    let said = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let said = ShellExecuteW(
            std::ptr::null_mut(),
            w!("open").as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if com.is_ok() {
            CoUninitialize();
        }
        said as usize
    };
    // Up to 32 is why it didn't.
    match said {
        0..=32 => Err(io::Error::other(format!("ShellExecute said {said}"))),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
fn by_the_shell(_target: &str) -> io::Result<()> {
    unreachable!("Windows' own")
}

/// Shows a file selected in its folder, as Electron's `showItemInFolder` does: Windows' shell is asked, which selects it in a
/// window it opens or already has on the folder; `explorer /select,` is a program of its own, whose window opens behind the
/// app's. Its folder is opened where the shell didn't. On a thread of its own, as Explorer may be long to answer.
#[cfg(windows)]
fn show_selected(path: &Path) -> io::Result<()> {
    let path = path.to_owned();
    std::thread::Builder::new()
        .name("althar-open".into())
        .spawn(move || {
            let opened = selected_by_the_shell(&path).or_else(|_| {
                let folder = path.parent().unwrap_or(&path);
                by_the_shell(&folder.to_string_lossy())
            });
            if let Err(error) = opened {
                eprintln!("the file manager didn't open: {error}");
            }
        })
        .map(drop)
}

#[cfg(windows)]
fn selected_by_the_shell(path: &Path) -> io::Result<()> {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::core::HSTRING;
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

    let folder = path.parent().ok_or(io::ErrorKind::NotFound)?;
    let (folder, name) = (HSTRING::from(folder), HSTRING::from(path));
    // SAFETY: COM is started and ended here, as the shell asks; the paths are NUL-terminated and outlive the call, and the
    // items made of them are freed once it is shown.
    let said = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let (within, item) = (
            ILCreateFromPathW(folder.as_ptr()),
            ILCreateFromPathW(name.as_ptr()),
        );
        let there = !within.is_null() && !item.is_null();
        let chosen = [item.cast_const()];
        let said = there.then(|| SHOpenFolderAndSelectItems(within, 1, chosen.as_ptr(), 0));
        for made in [within, item] {
            if !made.is_null() {
                ILFree(made);
            }
        }
        if com.is_ok() {
            CoUninitialize();
        }
        said
    };
    match said {
        None => Err(io::ErrorKind::NotFound.into()),
        Some(said) if said < 0 => Err(io::Error::from_raw_os_error(said)),
        Some(_) => Ok(()),
    }
}

#[cfg(not(windows))]
fn show_selected(_path: &Path) -> io::Result<()> {
    unreachable!("Windows' own")
}

/// Opens a folder in the file manager; one that isn't there, or that the system didn't open, says so as Electron's
/// `openPath` does. Blocking until the system has said, but on Linux, whose opener may be the file manager itself, open for
/// as long as the person has it: there Electron hears only that it started, too.
pub fn open_folder(path: &Path) -> io::Result<()> {
    let folder = path.to_string_lossy();
    let opened = match path.is_dir() {
        false => Err(io::ErrorKind::NotFound.into()),
        true if cfg!(target_os = "linux") => open_external(&folder),
        true => open_external_and_wait(&folder),
    };
    opened.map_err(|why| {
        eprintln!("{} didn't open: {why}", path.display());
        io::Error::new(why.kind(), "Failed to open path")
    })
}

/// Shows a file in the file manager: selected in Finder on a Mac and in Explorer on Windows; on Linux, selected by the
/// file manager the session bus has (org.freedesktop.FileManager1), as Electron's `showItemInFolder`, else its folder
/// opened.
pub fn show_in_folder(path: &Path) {
    let shown = if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        open.arg("-R").arg(path);
        opened(open)
    } else if cfg!(windows) {
        show_selected(path)
    } else {
        #[cfg(target_os = "linux")]
        if shown_by_file_manager(path) {
            return;
        }
        let mut open = Command::new("xdg-open");
        open.arg(path.parent().unwrap_or(path));
        opened(open)
    };
    if let Err(error) = shown {
        eprintln!("the file manager didn't open: {error}");
    }
}

#[cfg(target_os = "linux")]
fn shown_by_file_manager(path: &Path) -> bool {
    let uri = file_uri(path);
    zbus::block_on(async {
        let Ok(connection) = zbus::Connection::session().await else {
            return false;
        };
        connection
            .call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(vec![uri], ""),
            )
            .await
            .is_ok()
    })
}

#[cfg(target_os = "linux")]
/// A file's address, as a file manager takes it: every byte but a path's letters, digits and `-._~/` escaped.
fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(byte) {
            uri.push(char::from(*byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// The person's Downloads folder: on Linux, the one their desktop names (XDG_DOWNLOAD_DIR in user-dirs.dirs), else
/// Downloads in their home folder.
pub fn downloads() -> PathBuf {
    #[cfg(windows)]
    if let Some(folder) = known_downloads() {
        return folder;
    }
    let home = std::env::home_dir().unwrap_or_default();
    if cfg!(all(unix, not(target_os = "macos"))) {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        if let Some(named) = std::fs::read_to_string(config.join("user-dirs.dirs"))
            .ok()
            .and_then(|dirs| download_dir_in(&dirs, &home))
        {
            return named;
        }
    }
    home.join("Downloads")
}

/// Where Windows keeps Downloads, which the person may have moved to another drive or to OneDrive.
#[cfg(windows)]
fn known_downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    let mut path = std::ptr::null_mut();
    // SAFETY: the shell gives a string that ends, its own memory, which is copied and let go.
    unsafe {
        let got = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut path);
        let folder = (got == 0 && !path.is_null()).then(|| {
            let long = (0..).take_while(|at| *path.add(*at) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, long)).into()
        });
        CoTaskMemFree(path.cast());
        folder
    }
}

/// XDG_DOWNLOAD_DIR as user-dirs.dirs names it: `"$HOME/Downloads"` or an absolute path.
fn download_dir_in(dirs: &str, home: &Path) -> Option<PathBuf> {
    let line = dirs
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line
        .trim_start_matches("XDG_DOWNLOAD_DIR=")
        .trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if value.starts_with('/') => PathBuf::from(value),
        None => return None,
    };
    // The home folder itself is what the desktop says where it has no Downloads.
    (path != home).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link goes whole to the app Windows has for it, with its query: a scheme of the test's own, whose app writes down what
    /// it is given.
    #[cfg(windows)]
    #[test]
    fn opens_a_link_with_a_query_in_the_app_windows_has_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let (script, heard) = (folder.path().join("take.cmd"), folder.path().join("heard"));
        let takes = format!("@echo off\r\n>\"{}\" echo \"%~1\"\r\n", heard.display());
        std::fs::write(&script, takes).unwrap();
        let scheme = format!("althar-test-{}", std::process::id());
        let class = format!(r"Software\Classes\{scheme}");
        let user = windows_registry::CURRENT_USER;
        let key = user.create(&class).unwrap();
        key.set_string("URL Protocol", "").unwrap();
        let command = user.create(format!(r"{class}\shell\open\command")).unwrap();
        let runs = format!("cmd.exe /d /c \"\"{}\" \"%1\"\"", script.display());
        command.set_string("", &runs).unwrap();
        let link = format!("{scheme}://open/?of=kestrel");
        open_external(&link).unwrap();
        let mut said = String::new();
        for _ in 0..200 {
            said = std::fs::read_to_string(&heard).unwrap_or_default();
            if said.contains('?') {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = user.remove_tree(&class);
        assert!(said.contains(&link), "{said:?}");
    }

    #[cfg(unix)]
    #[test]
    fn waits_for_the_opener_and_says_whether_it_did() {
        let folder = tempfile::tempdir().unwrap();
        let done = folder.path().join("done");
        let mut slow = Command::new("sh");
        slow.arg("-c").arg("sleep 0.2; : > \"$0\"").arg(&done);
        handed_over(slow).unwrap();
        assert!(done.exists());
        assert!(handed_over(Command::new("false")).is_err());
    }

    #[test]
    fn says_a_folder_that_isnt_there_doesnt_open() {
        let folder = tempfile::tempdir().unwrap();
        let gone = folder.path().join("gone");
        let said = open_folder(&gone).unwrap_err().to_string();
        assert_eq!(said, "Failed to open path");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_a_file_as_a_file_manager_takes_it() {
        assert_eq!(
            file_uri(Path::new("/home/a b/r\u{e9}port.zip")),
            "file:///home/a%20b/r%C3%A9port.zip"
        );
    }

    #[test]
    fn finds_downloads_as_the_desktop_names_it() {
        let home = Path::new("/home/someone");
        assert_eq!(
            download_dir_in(
                "# a comment\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n",
                home
            ),
            Some(home.join("Téléchargements"))
        );
        assert_eq!(
            download_dir_in("XDG_DOWNLOAD_DIR=\"/data/dl\"", home),
            Some(PathBuf::from("/data/dl"))
        );
        assert_eq!(download_dir_in("XDG_DOWNLOAD_DIR=\"$HOME/\"", home), None);
        assert_eq!(download_dir_in("XDG_MUSIC_DIR=\"$HOME/Music\"", home), None);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens windows of Explorer on the screen"]
    fn a_file_is_shown_selected_in_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        for (name, held) in [("one.txt", "one"), ("two.zip", "PK")] {
            let within = folder.path().join(name.replace('.', "-"));
            std::fs::create_dir(&within).unwrap();
            let file = within.join(name);
            std::fs::write(&file, held).unwrap();
            super::show_in_folder(&file);
            let chosen = "@((New-Object -ComObject Shell.Application).Windows() | Where-Object { $_.Document -and $_.Document.Folder } | ForEach-Object { $_.Document.Folder.Self.Path; $_.Document.SelectedItems() | ForEach-Object { 'chosen ' + $_.Path } }) -join \"`n\"";
            let mut said = String::new();
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let asked = Command::new("powershell")
                    .args(["-NoProfile", "-Command", chosen])
                    .output()
                    .unwrap();
                said = String::from_utf8_lossy(&asked.stdout).into_owned();
                if said
                    .lines()
                    .any(|line| line.starts_with("chosen ") && line.ends_with(name))
                {
                    break;
                }
            }
            println!("Explorer shows:\n{said}");
            assert!(
                said.lines()
                    .any(|line| line.starts_with("chosen ") && line.ends_with(name)),
                "{said}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens windows of Explorer on the screen"]
    fn tries_each_way_to_select() {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx,
        };
        use windows::core::HSTRING;
        use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, SHOpenFolderAndSelectItems};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };
        let root = tempfile::tempdir().unwrap();
        let asks = |label: &str| {
            let ask = "@((New-Object -ComObject Shell.Application).Windows() | ForEach-Object { 'window ' + $_.HWND + ' ' + $_.LocationURL + ' view ' + $_.Document.CurrentViewMode + ' items ' + $_.Document.Folder.Items().Count + ' focused ' + $_.Document.FocusedItem.Path + ' chosen ' + (@($_.Document.SelectedItems() | ForEach-Object { $_.Path }) -join ',') }) -join \"`n\"";
            let asked = Command::new("powershell")
                .args(["-NoProfile", "-Command", ask])
                .output()
                .unwrap();
            println!(
                "== {label}\n{}{}",
                String::from_utf8_lossy(&asked.stdout),
                String::from_utf8_lossy(&asked.stderr)
            );
        };
        let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
        let made = |name: &str| {
            let folder = root.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("a.txt"), "a").unwrap();
            let file = folder.join("b.txt");
            std::fs::write(&file, "b").unwrap();
            file
        };
        let shell = |file: std::path::PathBuf, multi: bool, whole: bool, pumps: u64| {
            std::thread::spawn(move || unsafe {
                let com = CoInitializeEx(
                    None,
                    if multi {
                        COINIT_MULTITHREADED
                    } else {
                        COINIT_APARTMENTTHREADED
                    },
                );
                let folder = HSTRING::from(file.parent().unwrap());
                let name = HSTRING::from(file.as_path());
                let (within, item) = (
                    ILCreateFromPathW(folder.as_ptr()),
                    ILCreateFromPathW(name.as_ptr()),
                );
                let chosen = [item.cast_const()];
                let began = std::time::Instant::now();
                let said = if whole {
                    SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0)
                } else {
                    SHOpenFolderAndSelectItems(within, 1, chosen.as_ptr(), 0)
                };
                println!("com {com:?} said {said:#x} in {:?}", began.elapsed());
                let until = std::time::Instant::now() + std::time::Duration::from_millis(pumps);
                while std::time::Instant::now() < until {
                    let mut message: MSG = std::mem::zeroed();
                    while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        DispatchMessageW(&message);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            })
        };
        shell(made("pumped"), false, false, 4000).join().unwrap();
        asks("pumped 4 s");
        shell(made("whole"), false, true, 4000).join().unwrap();
        asks("whole item, pumped 4 s");
        shell(made("multi"), true, false, 4000).join().unwrap();
        asks("multithreaded");
        let twice = made("twice");
        shell(twice.clone(), false, false, 3000).join().unwrap();
        shell(twice, false, false, 3000).join().unwrap();
        asks("asked twice");
        let file = made("explorer");
        {
            use std::os::windows::process::CommandExt as _;
            let _ = Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", file.display()))
                .status();
        }
        wait(5000);
        asks("explorer /select");
    }
}
