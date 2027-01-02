//! Unpacking a release (apps/host/src/updates/archive.ts): the whole archive is looked through before anything comes out of it,
//! and what comes out is this account's alone.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek as _};
use std::path::Path;

use althar_kit::files::private_directory;
use flate2::read::MultiGzDecoder;
use tar::{Archive, Entry};

use super::release::Holds;
use crate::config::error::{Code, HostError, Hosted};

/// How long what an archive says of an entry, beside its header, may be.
const MOST_SAID: u64 = 4096;
/// How many times its own size an archive may unpack to.
const MOST_RATIO: u64 = 256;
/// What may come out before its ratio is looked at: a small archive of a small file is mostly padding.
const RATIO_FROM: u64 = 1 << 20;

fn unsafe_archive() -> HostError {
    HostError::new(
        Code::ReleaseRejected,
        "The host archive contains unsafe paths, links, permissions, duplicates or unexpected sizes. It will not be installed.",
    )
}

/// An archive as it unpacks, which stops where it unpacks to far more than it is.
struct Unpacked<R> {
    from: R,
    most: u64,
    read: u64,
}

impl<R: Read> Read for Unpacked<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;
        self.read += read as u64;
        if self.read > self.most {
            return Err(io::Error::other("the archive unpacks to far too much"));
        }
        Ok(read)
    }
}

/// The archive's entries, compressed with gzip or not.
pub(crate) fn opened(file: File) -> io::Result<Archive<Box<dyn Read>>> {
    let most = file.metadata()?.len().saturating_mul(MOST_RATIO);
    let mut file = BufReader::new(file);
    let mut starts = [0; 2];
    let compressed = match file.read_exact(&mut starts) {
        Ok(()) => starts == [0x1f, 0x8b],
        Err(_) => false,
    };
    file.rewind()?;
    let from: Box<dyn Read> = match compressed {
        true => Box::new(Unpacked {
            from: MultiGzDecoder::new(file),
            most: most.max(RATIO_FROM),
            read: 0,
        }),
        false => Box::new(file),
    };
    Ok(Archive::new(from))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Folder,
}

/// What an entry is, where it may be here at all: a file or a folder, and none of a link, a device or anything else.
fn kind_of(entry: &Entry<'_, impl Read>, path: &str) -> Option<Kind> {
    match entry.header().as_old().linkflag {
        [b'0' | 0] if path.ends_with('/') => Some(Kind::Folder),
        [b'0' | 0] => Some(Kind::File),
        [b'5'] => Some(Kind::Folder),
        _ => None,
    }
}

fn is_safe(path: &str) -> bool {
    path.encode_utf16().count() <= 1024
        && !path.contains('\\')
        && !path.chars().any(|char| char < ' ' || char == '\x7f')
        && (path.split('/')).all(|part| !matches!(part, "" | "." | ".."))
}

/// What an archive holds, as it is looked through.
struct Inventory {
    holds: Holds,
    seen: HashMap<String, Kind>,
    parents: HashSet<String>,
    files: u64,
    bytes: u64,
}

impl Inventory {
    fn of(holds: Holds) -> Self {
        Self {
            holds,
            seen: HashMap::new(),
            parents: HashSet::new(),
            files: 0,
            bytes: 0,
        }
    }

    fn add(&mut self, entry: &Entry<'_, impl Read>) -> Option<()> {
        let path = entry.path_bytes();
        let path = std::str::from_utf8(&path).ok()?;
        let kind = kind_of(entry, path)?;
        let path = path.strip_suffix('/').unwrap_or(path);
        let most = self.holds.files * 2 + 1000;
        let taken = is_safe(path)
            && entry.header().mode().ok()? & 0o7000 == 0
            && !self.seen.contains_key(path)
            && (self.seen.len() as u64) < most
            && !(kind == Kind::File && self.parents.contains(path));
        if !taken {
            return None;
        }
        let mut parent = path;
        while let Some((above, _)) = parent.rsplit_once('/') {
            if self.seen.get(above) == Some(&Kind::File) {
                return None;
            }
            self.parents.insert(above.to_owned());
            parent = above;
        }
        self.seen.insert(path.to_owned(), kind);
        if kind == Kind::File {
            self.files += 1;
            self.bytes = self.bytes.checked_add(entry.size())?;
        }
        let within = self.files <= self.holds.files && self.bytes <= self.holds.unpacked_bytes;
        within.then_some(())
    }

    fn is_whole(&self) -> bool {
        self.files == self.holds.files && self.bytes == self.holds.unpacked_bytes
    }
}

/// What entries say of the one after them, its long name above all, is short, and never another size for it.
fn says_little(file: File) -> io::Result<bool> {
    for entry in opened(file)?.entries()?.raw(true) {
        let mut entry = entry?;
        let is_said = matches!(
            entry.header().as_old().linkflag,
            [b'x' | b'X' | b'g' | b'L' | b'K' | b'N']
        );
        if !is_said {
            continue;
        }
        if entry.size() > MOST_SAID {
            return Ok(false);
        }
        let mut said = Vec::new();
        entry.read_to_end(&mut said)?;
        if said.windows(6).any(|part| part == b" size=") {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_sound(file: &File, holds: Holds) -> io::Result<bool> {
    if !says_little(file.try_clone()?)? {
        return Ok(false);
    }
    let mut file = file.try_clone()?;
    file.rewind()?;
    let mut inventory = Inventory::of(holds);
    for entry in opened(file)?.entries()? {
        if inventory.add(&entry?).is_none() {
            return Ok(false);
        }
    }
    Ok(inventory.is_whole())
}

fn open_plain(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32);
    }
    options.open(path)
}

/// Looks through the whole archive, which has to hold exactly what its manifest says and nothing that isn't a plain file or
/// folder of its own.
pub fn inspect_archive(archive: &Path, holds: Holds) -> Hosted<()> {
    let sound = open_plain(archive).and_then(|file| is_sound(&file, holds));
    (sound.unwrap_or(false))
        .then_some(())
        .ok_or_else(unsafe_archive)
}

#[cfg(unix)]
fn only_mine(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn only_mine(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

/// Makes a tree last through a loss of power, each of its files and folders this account's alone: what may be run may still
/// be.
pub fn sync_tree(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let (kind, path) = (entry.file_type()?, entry.path());
        if kind.is_dir() {
            only_mine(&path, 0o700)?;
            sync_tree(&path)?;
        } else if kind.is_file() {
            let file = open_plain(&path)?;
            only_mine(&path, if is_program(&file)? { 0o700 } else { 0o600 })?;
            file.sync_all()?;
        } else {
            return Err(io::Error::other("neither a file nor a folder"));
        }
    }
    sync_folder(folder)
}

#[cfg(unix)]
fn is_program(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt as _;
    Ok(file.metadata()?.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(_: &File) -> io::Result<bool> {
    Ok(false)
}

/// Makes what a folder names last.
pub fn sync_folder(folder: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(folder)?.sync_all()?;
    }
    Ok(())
}

fn unpack(archive: &Path, folder: &Path) -> io::Result<()> {
    for entry in opened(open_plain(archive)?)?.entries()? {
        let mut entry = entry?;
        let path = entry.path_bytes().into_owned();
        let path = std::str::from_utf8(&path).map_err(io::Error::other)?;
        let kind =
            kind_of(&entry, path).filter(|_| is_safe(path.strip_suffix('/').unwrap_or(path)));
        let place = folder.join(path);
        match kind.ok_or_else(|| io::Error::other("neither a file nor a folder"))? {
            Kind::Folder => fs::create_dir_all(&place)?,
            Kind::File => {
                if let Some(parent) = place.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mode = entry.header().mode()?;
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt as _;
                    // The mode it ends with from the first, so one that comes unreadable by its owner is taken too.
                    options.mode(if mode & 0o111 == 0 { 0o600 } else { 0o700 });
                }
                let _ = mode;
                io::copy(&mut entry, &mut options.open(&place)?)?;
            }
        }
    }
    sync_tree(folder)
}

/// Unpacks a release into a folder that holds nothing yet, once the whole of it was looked through.
pub fn extract_release(archive: &Path, folder: &Path, holds: Holds) -> Hosted<()> {
    inspect_archive(archive, holds)?;
    let folder = private_directory(folder)?;
    if fs::read_dir(&folder)?.next().is_some() {
        return Err(unsafe_archive());
    }
    unpack(archive, &folder).map_err(|_| unsafe_archive())
}
