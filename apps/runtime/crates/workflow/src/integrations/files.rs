//! A file an agent attaches to an issue (`attachmentBytes`, packages/runtime/src/coordinator/tools/integrationTools.ts): one of
//! its conversation's working folder, wherever a link in it leads, and no larger than services take.

use std::ffi::OsStr;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};

use althar_kit::files::{Anchor, open_beneath};

/// The largest file attached, in bytes.
const MOST: u64 = 5 * 1024 * 1024;

const UNREAD: &str = "The attachment could not be read.";
const ELSEWHERE: &str = "The attachment must be in this conversation’s working folder.";
const NOT_ONE: &str = "Choose a regular file of at most 5 MiB.";

/// Where a path really is, or why not, as Node says a path nothing is at.
fn real(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => format!(
            "ENOENT: no such file or directory, realpath '{}'",
            path.display()
        ),
        _ => UNREAD.to_owned(),
    })
}

fn read(folder: &Path, path: &str) -> Result<(String, Vec<u8>), String> {
    let root = real(folder)?;
    // An absolute one takes the folder's place.
    let file = real(&root.join(path))?;
    let under = file.strip_prefix(&root).map_err(|_| ELSEWHERE.to_owned())?;
    let pieces: Vec<&OsStr> = under
        .components()
        .filter_map(|piece| match piece {
            Component::Normal(piece) => Some(piece),
            _ => None,
        })
        .collect();
    // Opened by the names on its way, so a link put there since leads nowhere.
    let anchor = Anchor::of(&root).ok_or(UNREAD)?;
    let opened = open_beneath(&anchor, &pieces).ok_or(NOT_ONE)?;
    let mut bytes = Vec::new();
    let read = opened.take(MOST + 1).read_to_end(&mut bytes);
    read.map_err(|_| UNREAD.to_owned())?;
    if bytes.len() as u64 > MOST {
        return Err(NOT_ONE.to_owned());
    }
    let name = file.file_name().unwrap_or_default();
    Ok((name.to_string_lossy().into_owned(), bytes))
}

/// The file at a path of the conversation's folder: its name, and what is in it.
pub(super) async fn attachment(
    folder: Option<PathBuf>,
    path: &str,
) -> Result<(String, Vec<u8>), String> {
    let none = "This conversation has no working folder for an attachment.";
    let (folder, path) = (folder.ok_or(none)?, path.to_owned());
    let reading = tokio::task::spawn_blocking(move || read(&folder, &path));
    reading.await.map_err(|_| UNREAD.to_owned())?
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_a_file_of_the_folder_is_read_whatever_its_path_or_a_link_in_it_says() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("work");
        fs::create_dir_all(folder.join("shots")).unwrap();
        fs::write(folder.join("shots/one.txt"), "one").unwrap();
        fs::write(home.path().join("theirs.txt"), "theirs").unwrap();
        let one = Ok(("one.txt".to_owned(), b"one".to_vec()));
        assert_eq!(read(&folder, "shots/one.txt"), one);
        let whole = folder.join("shots/../shots/one.txt");
        assert_eq!(read(&folder, whole.to_str().unwrap()), one);
        assert_eq!(read(&folder, "../theirs.txt"), Err(ELSEWHERE.to_owned()));
        assert_eq!(read(&folder, "shots"), Err(NOT_ONE.to_owned()));
        assert_eq!(read(&folder, "."), Err(NOT_ONE.to_owned()));
        assert!(read(&folder, "gone.txt").unwrap_err().starts_with("ENOENT"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.path(), folder.join("out")).unwrap();
            assert_eq!(read(&folder, "out/theirs.txt"), Err(ELSEWHERE.to_owned()));
        }
        fs::write(folder.join("large"), vec![0; MOST as usize + 1]).unwrap();
        assert_eq!(read(&folder, "large"), Err(NOT_ONE.to_owned()));
    }
}
