//! Althar's AppImage on a Linux with no FUSE to mount it, which unpacks it to run it (`APPIMAGE_EXTRACT_AND_RUN`): in a folder
//! named by what is in it, so every start of the same one shares it, and removed as any of them ends. A second start, as a
//! link to Althar is, only hands itself to the one that is open, and took every file away from under it.

#[cfg(any(target_os = "linux", test))]
use std::path::{Path, PathBuf};

/// What the folder's name starts with (AppImageKit's runtime.c).
#[cfg(any(target_os = "linux", test))]
const FOLDER: &str = "appimage_extracted_";

/// The folder an AppImage was unpacked in, of a program in one.
#[cfg(any(target_os = "linux", test))]
fn unpacked_in(program: &Path) -> Option<&Path> {
    program.ancestors().skip(1).find(|folder| {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(FOLDER)
    })
}

/// A start that waited for the Althar quitting to go is left without its files, which went with that one: once they have gone
/// it has the AppImage unpack them again and start in its place, as this one ends. Whether it did.
#[cfg(target_os = "linux")]
pub fn starts_over() -> bool {
    use std::time::{Duration, Instant};
    let (Ok(program), Some(image)) = (std::env::current_exe(), std::env::var_os("APPIMAGE")) else {
        return false;
    };
    let Some(folder) = unpacked_in(&program) else {
        return false;
    };
    // They go a moment after it does; ones that stay are another start's, and this one's.
    let by = Instant::now() + Duration::from_secs(5);
    while folder.exists() {
        if Instant::now() > by {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let started = std::process::Command::new(image)
        .args(std::env::args_os().skip(1))
        .stdin(std::process::Stdio::null())
        .spawn();
    started.is_ok()
}

#[cfg(not(target_os = "linux"))]
pub fn starts_over() -> bool {
    false
}

/// The process that unpacked this one and waits for its end to clear up: among those that started it, the one that runs the
/// AppImage itself. `about` says what a process runs and which started it.
#[cfg(any(target_os = "linux", test))]
fn unpacker(
    image: &Path,
    start: u32,
    about: impl Fn(u32) -> Option<(PathBuf, u32)>,
) -> Option<u32> {
    let mut process = start;
    // The AppImage's own script may stand between.
    for _ in 0..4 {
        let (program, parent) = about(process)?;
        if program == image {
            return Some(process);
        }
        process = parent;
    }
    None
}

/// What a process runs, and which started it.
#[cfg(target_os = "linux")]
fn of(process: u32) -> Option<(PathBuf, u32)> {
    let program = std::fs::read_link(format!("/proc/{process}/exe")).ok()?;
    let status = std::fs::read_to_string(format!("/proc/{process}/status")).ok()?;
    let parent = (status.lines()).find_map(|line| line.strip_prefix("PPid:"))?;
    Some((program, parent.trim().parse().ok()?))
}

/// Leaves the folder to the Althar that is open: what would clear it up as this start ends is ended first.
#[cfg(target_os = "linux")]
pub fn leaves_the_files() {
    let here = std::env::current_exe().is_ok_and(|program| unpacked_in(&program).is_some());
    let image = std::env::var_os("APPIMAGE").and_then(|image| std::fs::canonicalize(image).ok());
    if let (true, Some(image)) = (here, image)
        && let Some(process) = unpacker(&image, std::os::unix::process::parent_id(), of)
    {
        let _ = crate::instance::end(process);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn leaves_the_files() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_unpacked_it_past_the_script_between() {
        let image = Path::new("/home/me/Althar.AppImage");
        let about = |process: u32| {
            let (program, parent) = match process {
                30 => ("/usr/bin/bash", 20),
                20 => ("/home/me/Althar.AppImage", 10),
                10 => ("/usr/bin/gnome-shell", 1),
                _ => return None,
            };
            Some((PathBuf::from(program), parent))
        };
        assert_eq!(unpacker(image, 30, about), Some(20));
        assert_eq!(unpacker(image, 20, about), Some(20));
        // Started another way: nothing of the person's is ended.
        assert_eq!(unpacker(image, 10, about), None);
        assert!(unpacked_in(Path::new("/tmp/appimage_extracted_b1eb/althar")).is_some());
        assert!(unpacked_in(Path::new("/tmp/.mount_Althar/althar")).is_none());
    }
}
