//! A phone's HEIC photo as a JPEG, made by macOS' own converter (`sips`), the one reader of them every Mac has: Chromium
//! draws none, and a library for them would come under the LGPL (apps/desktop/src/main/files/heic.ts). Elsewhere there is
//! none, and the photo opens in its own app.

use std::fs::DirBuilder;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::workspaces::run::{Cancel, RunOptions, run_program};

const SIPS: &str = "/usr/bin/sips";
/// How long a photo may take, and the most it may be.
const WITHIN: Duration = Duration::from_secs(20);
const LARGEST: u64 = 64 * 1024 * 1024;

/// A photo made a JPEG, in a folder of its own that only this person reads, which goes with it.
#[derive(Debug, PartialEq, Eq)]
pub struct Jpeg {
    folder: PathBuf,
}

impl Jpeg {
    pub fn path(&self) -> PathBuf {
        self.folder.join("photo.jpg")
    }
}

impl Drop for Jpeg {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Whether a file is a phone's photo, by its name.
pub fn is_photo(name: &str) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| {
        extension.eq_ignore_ascii_case("heic") || extension.eq_ignore_ascii_case("heif")
    })
}

/// The photo at `photo` as a JPEG; none off a Mac, or where it isn't one `sips` reads. Blocking.
pub fn to_jpeg(photo: &Path) -> Option<Jpeg> {
    cfg!(target_os = "macos")
        .then(|| made_by(Path::new(SIPS), photo))
        .flatten()
}

/// A photo elsewhere as a JPEG, `size` bytes read whole by `read` from a place on, so many at most; none as
/// [`to_jpeg`]'s. Blocking.
pub fn to_jpeg_of(size: u64, read: &dyn Fn(u64, u64) -> std::io::Result<Vec<u8>>) -> Option<Jpeg> {
    cfg!(target_os = "macos")
        .then(|| made_of(Path::new(SIPS), size, read))
        .flatten()
}

fn made_of(
    sips: &Path,
    size: u64,
    read: &dyn Fn(u64, u64) -> std::io::Result<Vec<u8>>,
) -> Option<Jpeg> {
    if size > LARGEST {
        return None;
    }
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < size {
        let had = bytes.len() as u64;
        let piece = read(had, size - had)
            .ok()
            .filter(|piece| !piece.is_empty())?;
        bytes.extend(piece);
    }
    // Beside the JPEG, in the folder that goes with it.
    let jpeg = folder_for_one()?;
    let photo = jpeg.folder.join("photo.heic");
    std::fs::write(&photo, bytes).ok()?;
    converted(sips, &photo, jpeg)
}

fn made_by(sips: &Path, photo: &Path) -> Option<Jpeg> {
    if std::fs::metadata(photo).ok()?.len() > LARGEST {
        return None;
    }
    converted(sips, photo, folder_for_one()?)
}

/// A folder only this person reads, for a JPEG to be made in.
fn folder_for_one() -> Option<Jpeg> {
    let folder =
        std::env::temp_dir().join(format!("althar-photo-{}", uuid::Uuid::new_v4().simple()));
    #[allow(unused_mut, reason = "Unix alone says who reads it")]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder).ok()?;
    Some(Jpeg { folder })
}

fn converted(sips: &Path, photo: &Path, jpeg: Jpeg) -> Option<Jpeg> {
    let mut arguments: Vec<String> = ["-s", "format", "jpeg", "-s", "formatOptions", "90"]
        .map(str::to_owned)
        .into();
    arguments.push(photo.to_str()?.to_owned());
    arguments.push("--out".to_owned());
    arguments.push(jpeg.path().to_str()?.to_owned());
    let ran = run_program(sips, &arguments, RunOptions::new(Cancel::new(), WITHIN));
    // Not a photo it reads: the viewer says it can't be drawn.
    (ran.code == Some(0) && jpeg.path().is_file()).then_some(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_phones_photo_by_its_name() {
        assert!(is_photo("IMG_0412.HEIC") && is_photo("a.b.heif"));
        assert!(!is_photo("heic") && !is_photo("photo.jpg"));
    }

    #[cfg(unix)]
    #[test]
    fn makes_a_photo_a_jpeg_in_a_folder_that_goes_with_it_and_nothing_of_what_isnt_one() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let photo = folder.path().join("IMG 1.heic");
        std::fs::write(&photo, "a photo").unwrap();
        let program = |name: &str, script: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        // As sips is asked: the settings, the photo, `--out` and where it goes.
        let made = made_by(&program("sips", r#"cp "$7" "$9""#), &photo).unwrap();
        let path = made.path();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a photo");
        drop(made);
        assert!(!path.parent().unwrap().exists());
        assert_eq!(made_by(&program("unread", "exit 1"), &photo), None);
        assert_eq!(made_by(&program("silent", "exit 0"), &photo), None);
    }

    /// The real `sips`, on a photo it makes itself first.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_own_converter_reads_a_heic_photo() {
        let folder = tempfile::tempdir().unwrap();
        let (png, heic) = (
            folder.path().join("one.png"),
            folder.path().join("one.heic"),
        );
        image::RgbaImage::from_pixel(64, 48, image::Rgba([200, 40, 40, 255]))
            .save(&png)
            .unwrap();
        let made = std::process::Command::new(SIPS)
            .args(["-s", "format", "heic"])
            .arg(&png)
            .arg("--out")
            .arg(&heic)
            .status()
            .unwrap();
        assert!(made.success() && heic.is_file());
        let jpeg = to_jpeg(&heic).unwrap();
        let read = image::open(jpeg.path()).unwrap();
        assert_eq!((read.width(), read.height()), (64, 48));
    }
}
