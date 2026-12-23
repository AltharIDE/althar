//! A HEIC photo as a JPEG, made by macOS' own converter (`sips`), the one reader of them every Mac has (Electron's
//! `main/files/heic.ts`). Elsewhere there is none, and the photo opens in its own app. The photo goes through a folder of
//! its own that only this person can read, removed after.

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::kept::Kept;

const SIPS: &str = "/usr/bin/sips";
/// How long a photo may take: one that takes longer is none the window waits for.
const WITHIN: Duration = Duration::from_secs(20);
/// How often it is asked whether it has ended.
const LOOKS: Duration = Duration::from_millis(20);

/// The photo as a JPEG; none where it isn't one the system reads. It blocks, so it is called off the window's thread.
pub fn to_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    converted(Path::new(SIPS), bytes, WITHIN).ok()
}

fn converted(program: &Path, bytes: &[u8], within: Duration) -> io::Result<Vec<u8>> {
    let (from, mut file) = Kept::new("photo.heic")?;
    file.write_all(bytes)?;
    drop(file);
    let to = from.beside("photo.jpg");
    let mut child = Command::new(program)
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "90"])
        .arg(&from.path)
        .arg("--out")
        .arg(&to)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if began.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(LOOKS);
    };
    if !status.success() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::read(&to)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    /// A converter of the test's own: `sips`' arguments, and `does` of the photo, `$7`, and where the JPEG goes, `$9`.
    fn converter(does: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("sips");
        fs::write(&program, format!("#!/bin/sh\n{does}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        (folder, program)
    }

    #[test]
    fn makes_a_jpeg_of_a_photo_and_leaves_nothing_behind() {
        let (folder, program) = converter(
            "[ \"$1 $2 $3 $4 $5 $6 $8\" = '-s format jpeg -s formatOptions 90 --out' ] || exit 2\n\
             dirname \"$7\" > \"$(dirname \"$0\")/where\"\n(printf 'JPEG of '; cat \"$7\") > \"$9\"",
        );
        let made = converted(&program, b"a photo", WITHIN).unwrap();
        assert_eq!(made, b"JPEG of a photo");
        let was = fs::read_to_string(folder.path().join("where")).unwrap();
        assert!(!Path::new(was.trim()).exists(), "{was}");
    }

    #[test]
    fn makes_none_of_what_the_system_doesnt_read_or_takes_too_long_over() {
        let (_folder, refuses) = converter("exit 1");
        assert!(converted(&refuses, b"not one", WITHIN).is_err());
        let (_folder, hangs) = converter("exec sleep 30");
        let began = Instant::now();
        assert!(converted(&hangs, b"slow", Duration::from_millis(100)).is_err());
        assert!(began.elapsed() < Duration::from_secs(5));
    }
}
