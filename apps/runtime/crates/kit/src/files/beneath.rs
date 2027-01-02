//! A file opened beneath a folder others change as it is read (packages/runtime/src/kit/files/openBeneath.ts), through no
//! link on the way: what any folder of it is swapped for meanwhile is never gone through.
//!
//! On Unix each folder is opened from the one before it, held open (`openat`), which Node has no call for and finds its
//! way around by the open folder's own name. On Windows the file is opened by its path, through no link of its own, and
//! given only where the system says that the file it opened is beneath the folder held, by the way asked for.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use super::{is_name, real_path};

/// Which file or folder it is on this computer, whatever names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    device: u64,
    file: u64,
}

/// A folder files are opened beneath: where it really is, and which folder it was when that was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    path: PathBuf,
    identity: Identity,
}

impl Anchor {
    /// The folder at a path: its identity is taken before its links are followed, so one put in its place from then on is
    /// told from it. None where there is none, or where a link stands in its own place.
    pub fn of(folder: &Path) -> Option<Self> {
        let place = std::path::absolute(folder).ok()?;
        let identity = system::folder_at(&place)?;
        let path = real_path(&place).ok()?;
        Some(Self { path, identity })
    }

    /// Where it really is.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Which folder was at a path when it was asked, to tell it from another put there since, by its links followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderMark(Identity);

impl FolderMark {
    /// The one at a path now.
    pub fn of(folder: &Path) -> io::Result<Self> {
        let found = system::found_at(folder)?;
        found.map(Self).ok_or_else(|| io::ErrorKind::Other.into())
    }

    /// Whether it is at a path still: not where nothing is there, or another is. None where that can't be told.
    pub fn is_at(&self, folder: &Path) -> Option<bool> {
        match system::found_at(folder) {
            Ok(found) => found.map(|found| found == self.0),
            Err(error) => {
                let gone = [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory];
                gone.contains(&error.kind()).then_some(false)
            }
        }
    }
}

/// The number the system knows an open file by on its disk (its inode): another file put at its path has another.
pub fn file_id(file: &File) -> Option<u64> {
    system::identity_of(file).map(|identity| identity.file)
}

/// How many names an open file has, which was opened at this path: more than one, and it may be another's from outside its
/// folder.
#[cfg(unix)]
pub fn names_of(file: &File, _: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt as _;
    file.metadata().ok().map(|found| found.nlink())
}

/// How many names an open file has, which was opened at this path: more than one, and it may be another's from outside its
/// folder.
#[cfg(windows)]
pub fn names_of(file: &File, path: &Path) -> Option<u64> {
    let (there, names) = system::links_of(path).ok()?;
    (there.is_some() && there == which(file)).then_some(names)
}

/// Which file is at a path, itself where it is a link, and how many names it has.
#[cfg(windows)]
pub(super) fn links_of(path: &Path) -> std::io::Result<(Option<(u64, u64)>, u64)> {
    system::links_of(path)
}

/// Which file is open, as [`links_of`] says one.
#[cfg(windows)]
pub(super) fn which(file: &File) -> Option<(u64, u64)> {
    system::identity_of(file).map(|found| (found.device, found.file))
}

/// Opens a file beneath a folder, by the names on the way to it. None where there is no such file there, or it can't be
/// told to be: never what a link leads to, and never waited on, as a pipe would be.
pub fn open_beneath(anchor: &Anchor, pieces: &[&OsStr]) -> Option<File> {
    let (name, folders) = pieces.split_last()?;
    if !pieces.iter().all(|piece| is_name(piece)) {
        return None;
    }
    let file = system::opened(anchor, folders, name)?;
    file.metadata()
        .is_ok_and(|found| found.is_file())
        .then_some(file)
}

#[cfg(unix)]
mod system {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::MetadataExt as _;
    use std::path::Path;

    use rustix::fs::{Mode, OFlags, open, openat};

    use super::{Anchor, Identity};

    const FOLDER: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);
    const FILE: OFlags = OFlags::RDONLY
        .union(OFlags::NOFOLLOW)
        .union(OFlags::NONBLOCK)
        .union(OFlags::CLOEXEC);

    fn identity(found: &std::fs::Metadata) -> Identity {
        Identity {
            device: found.dev(),
            file: found.ino(),
        }
    }

    pub fn identity_of(file: &File) -> Option<Identity> {
        file.metadata().ok().map(|found| identity(&found))
    }

    pub fn found_at(place: &Path) -> std::io::Result<Option<Identity>> {
        Ok(Some(identity(&std::fs::metadata(place)?)))
    }

    pub fn folder_at(place: &Path) -> Option<Identity> {
        let found = std::fs::symlink_metadata(place).ok()?;
        found.is_dir().then(|| identity(&found))
    }

    pub fn opened(anchor: &Anchor, folders: &[&OsStr], name: &OsStr) -> Option<File> {
        let held = File::from(open(&anchor.path, FOLDER, Mode::empty()).ok()?);
        if identity(&held.metadata().ok()?) != anchor.identity {
            return None;
        }
        let mut folder = OwnedFd::from(held);
        for piece in folders {
            folder = openat(&folder, *piece, FOLDER, Mode::empty()).ok()?;
        }
        openat(&folder, name, FILE, Mode::empty())
            .ok()
            .map(File::from)
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::fs::{File, OpenOptions};
    use std::os::windows::ffi::OsStringExt as _;
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    use std::os::windows::io::AsRawHandle as _;
    use std::path::{Path, PathBuf};

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle, GetFinalPathNameByHandleW,
    };

    use super::{Anchor, Identity};

    #[allow(unsafe_code)]
    fn information_of(file: &File) -> Option<BY_HANDLE_FILE_INFORMATION> {
        // SAFETY: an all-zero BY_HANDLE_FILE_INFORMATION is a valid value of it, filled in below.
        let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: the handle is open for the whole call, and `information` lives across it.
        let read =
            unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut information) };
        (read != 0).then_some(information)
    }

    pub fn identity_of(file: &File) -> Option<Identity> {
        information_of(file).map(|information| Identity {
            device: u64::from(information.dwVolumeSerialNumber),
            file: (u64::from(information.nFileIndexHigh) << 32)
                | u64::from(information.nFileIndexLow),
        })
    }

    pub fn links_of(path: &Path) -> std::io::Result<(Option<(u64, u64)>, u64)> {
        let file = OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let links = information_of(&file).map_or(1, |found| u64::from(found.nNumberOfLinks));
        let which = identity_of(&file).map(|found| (found.device, found.file));
        Ok((which, links))
    }

    pub fn found_at(place: &Path) -> std::io::Result<Option<Identity>> {
        let mut looked = OpenOptions::new();
        looked
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        Ok(identity_of(&looked.open(place)?))
    }

    /// Opened to be looked at alone, itself where it is a link.
    fn looked_at(place: &Path) -> Option<File> {
        OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(place)
            .ok()
    }

    /// Whether what is open is a link of some kind, not what it is named as.
    fn is_link(file: &File) -> bool {
        file.metadata().map_or(true, |found| {
            found.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        })
    }

    pub fn folder_at(place: &Path) -> Option<Identity> {
        let folder = looked_at(place)?;
        let real = folder.metadata().ok()?.is_dir() && !is_link(&folder);
        real.then(|| identity_of(&folder)).flatten()
    }

    /// Where an open file really is, as the system says it.
    #[allow(unsafe_code)]
    fn place_of(file: &File) -> Option<PathBuf> {
        let mut name = vec![0_u16; 1024];
        loop {
            let size = u32::try_from(name.len()).ok()?;
            // SAFETY: the handle is open for the whole call, which writes at most `size` units into the buffer.
            let said = unsafe {
                GetFinalPathNameByHandleW(file.as_raw_handle(), name.as_mut_ptr(), size, 0)
            };
            let said = usize::try_from(said).ok()?;
            match said {
                0 => return None,
                said if said < name.len() => {
                    return Some(OsString::from_wide(name.get(..said)?).into());
                }
                more => name.resize(more, 0),
            }
        }
    }

    pub fn opened(anchor: &Anchor, folders: &[&OsStr], name: &OsStr) -> Option<File> {
        // Held while the file is opened: a folder held isn't one another is put in the place of unseen.
        let held = looked_at(&anchor.path)?;
        if is_link(&held) || identity_of(&held)? != anchor.identity {
            return None;
        }
        let beneath = |mut at: PathBuf| {
            at.extend(folders);
            at.push(name);
            at
        };
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(beneath(anchor.path.clone()))
            .ok()?;
        let lower = |path: PathBuf| path.to_string_lossy().to_lowercase();
        let there = lower(place_of(&file)?) == lower(beneath(place_of(&held)?));
        (there && !is_link(&file)).then_some(file)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read as _;

    use super::*;

    fn read(anchor: &Anchor, way: &str) -> Option<String> {
        let pieces: Vec<&OsStr> = way.split('/').map(OsStr::new).collect();
        let mut said = String::new();
        open_beneath(anchor, &pieces)?
            .read_to_string(&mut said)
            .ok()?;
        Some(said)
    }

    #[test]
    fn opens_a_file_beneath_and_nothing_else() {
        let held = tempfile::tempdir().unwrap();
        let folder = held.path().join("folder");
        fs::create_dir_all(folder.join("a/b")).unwrap();
        fs::write(folder.join("a/b/c"), "said").unwrap();
        fs::write(held.path().join("aside"), "aside").unwrap();
        let anchor = Anchor::of(&folder).unwrap();
        assert_eq!(read(&anchor, "a/b/c").as_deref(), Some("said"));
        for way in ["a/b", "a/none", "a/../../aside", "../aside", "", "a//b/c"] {
            assert_eq!(read(&anchor, way), None, "{way}");
        }
        assert_eq!(open_beneath(&anchor, &[]).map(|_| ()), None);
        assert_eq!(Anchor::of(&folder.join("a/b/c")), None);
        assert_eq!(Anchor::of(&folder.join("none")), None);
    }

    #[test]
    fn another_folder_put_in_its_place_is_not_the_one() {
        let held = tempfile::tempdir().unwrap();
        let folder = held.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a"), "one").unwrap();
        let anchor = Anchor::of(&folder).unwrap();
        fs::rename(&folder, held.path().join("moved")).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a"), "other").unwrap();
        assert_eq!(read(&anchor, "a"), None);
    }

    #[cfg(unix)]
    #[test]
    fn goes_through_no_link_and_waits_on_no_pipe() {
        use std::os::unix::fs::symlink;
        let held = tempfile::tempdir().unwrap();
        let (folder, out) = (held.path().join("folder"), held.path().join("out"));
        for made in [&folder, &out] {
            fs::create_dir(made).unwrap();
        }
        fs::write(out.join("secret"), "secret").unwrap();
        symlink(&out, folder.join("way")).unwrap();
        symlink(out.join("secret"), folder.join("link")).unwrap();
        let pipe = folder.join("pipe");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let anchor = Anchor::of(&folder).unwrap();
        for way in ["way/secret", "link", "pipe"] {
            assert_eq!(read(&anchor, way), None, "{way}");
        }
        assert_eq!(Anchor::of(&folder.join("way")), None);
    }
}
