//! Althar's AppImage on a Linux with no FUSE to mount it, which unpacks it to run it (`APPIMAGE_EXTRACT_AND_RUN`): in a folder
//! named by what is in it, so every start of the same one shares it, and removed as any of them ends. A second start, as a
//! link to Althar is, only hands itself to the one that is open, and took every file away from under it.

#[cfg(any(target_os = "linux", test))]
use std::path::{Path, PathBuf};

/// What the folder's name starts with (AppImageKit's runtime.c).
#[cfg(any(target_os = "linux", test))]
const FOLDER: &str = "appimage_extracted_";

/// Whether a program is in a folder an AppImage was unpacked in.
#[cfg(any(target_os = "linux", test))]
fn unpacked(program: &Path) -> bool {
    program.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        name.starts_with(FOLDER)
    })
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
    let here = std::env::current_exe().is_ok_and(|program| unpacked(&program));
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
        assert!(unpacked(Path::new("/tmp/appimage_extracted_b1eb/althar")));
        assert!(!unpacked(Path::new("/tmp/.mount_Althar/althar")));
    }
}
