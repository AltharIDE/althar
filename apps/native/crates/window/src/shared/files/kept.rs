//! A file kept on this computer for a moment, for a program of the system's to read.

use std::fs::{self, DirBuilder, File};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// A file kept a moment for another program to read, in a folder of its own that only this person can read; gone with all
/// in it as this is dropped.
pub(super) struct Kept {
    folder: PathBuf,
    pub path: PathBuf,
}

impl Kept {
    pub fn new(name: &str) -> io::Result<(Kept, File)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // One left by an app that ended early may have this process's number: the next is tried, and none is ever shared.
        for _ in 0..1_000 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder =
                std::env::temp_dir().join(format!("althar-file-{}-{n}", std::process::id()));
            match alone().create(&folder) {
                Ok(()) => {
                    let path = folder.join(plain(name));
                    let kept = Kept { folder, path };
                    let file = File::create_new(&kept.path)?;
                    return Ok((kept, file));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// A place in the same folder, for what is made of the file.
    pub fn beside(&self, name: &str) -> PathBuf {
        self.folder.join(plain(name))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Makes a folder only this person can read.
fn alone() -> DirBuilder {
    #[allow(
        unused_mut,
        reason = "Unix alone says who can read it: Windows' own is under the person's profile"
    )]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// A name with nothing in it that is a way to another folder.
fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    match kept.trim_matches(['.', ' ']) {
        "" => "file".to_owned(),
        _ => kept,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn a_files_name_leads_to_no_other_folder() {
        assert_eq!(plain("report.pdf"), "report.pdf");
        assert_eq!(plain("../../.ssh/id"), "id");
        assert_eq!(plain("a\\b\\deck.pptx"), "deck.pptx");
        assert_eq!(plain("c:evil?.pdf"), "cevil.pdf");
        assert_eq!(plain(".."), "file");
        assert_eq!(plain(""), "file");
    }

    #[test]
    fn a_file_kept_is_the_persons_alone_and_goes_with_all_beside_it() {
        let (kept, mut file) = Kept::new("photo.heic").expect("a file");
        file.write_all(b"a photo").expect("written");
        drop(file);
        fs::write(kept.beside("photo.jpg"), b"made of it").expect("written");
        assert_eq!(fs::read(&kept.path).expect("read"), b"a photo");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&kept.folder).expect("a folder").permissions();
            assert_eq!(mode.mode() & 0o777, 0o700);
        }
        let folder = kept.folder.clone();
        drop(kept);
        assert!(!folder.exists());
    }
}
