//! The person's files and folders sent with a message, on disk (packages/runtime/src/kit/files/attachments.ts, ADR-064):
//! what one is and how large, read before it is copied, and its copy, where the thread's agent reads. A folder is walked
//! without following a link in it, and stops being walked as soon as it is over: a dropped workspace folder costs no more
//! than the limit to refuse.
//!
//! The copies are kept in `.althar/attachments` in the folder the agent starts from (the task's worktree, the folder that
//! holds a task's several, or the coordinator's), whose own `.gitignore` ignores everything in it, so none is ever
//! committed or pushed, and each goes with its folder.
//!
//! Each waits on the disk: never on a thread that answers.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use crate::js;

/// Files and folders in one message.
pub const MESSAGE_FILES: usize = 10;
/// Bytes in one file, or in all of one folder's files.
pub const FILE_BYTES: u64 = 50 * 1024 * 1024;
/// Bytes in all of one message's files and folders together.
pub const MESSAGE_BYTES: u64 = 100 * 1024 * 1024;
/// Files in one folder, at every depth.
pub const FOLDER_ENTRIES: u64 = 2000;
/// Bytes of a text file whose words go in the prompt too, for an agent that takes them.
pub const EMBEDDED_BYTES: u64 = 100 * 1024;

/// What a file or folder on disk is, as a message may carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measured {
    File {
        bytes: u64,
    },
    /// A folder, by its files at every depth.
    Folder {
        bytes: u64,
        entries: u64,
    },
}

impl Measured {
    pub fn bytes(self) -> u64 {
        match self {
            Self::File { bytes } | Self::Folder { bytes, .. } => bytes,
        }
    }

    pub fn is_folder(self) -> bool {
        matches!(self, Self::Folder { .. })
    }

    /// How many files a folder has.
    pub fn entries(self) -> Option<u64> {
        match self {
            Self::File { .. } => None,
            Self::Folder { entries, .. } => Some(entries),
        }
    }
}

/// Why a file or a folder can't go with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    TooLarge,
    TooManyFiles,
    Unreadable,
}

/// How much one copy may hold: its bytes, and a folder's files.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub bytes: u64,
    pub entries: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            bytes: FILE_BYTES,
            entries: FOLDER_ENTRIES,
        }
    }
}

/// Measures what is at `path`, a link followed only there: a file's size, or a folder's files at every depth, until either
/// is over.
pub fn measure(path: &Path) -> Result<Measured, Unsent> {
    let top = fs::metadata(path).map_err(|_| Unsent::Unreadable)?;
    if top.is_file() {
        return if top.len() > FILE_BYTES {
            Err(Unsent::TooLarge)
        } else {
            Ok(Measured::File { bytes: top.len() })
        };
    }
    if !top.is_dir() {
        return Err(Unsent::Unreadable);
    }
    let (mut bytes, mut entries) = (0, 0);
    let mut folders = vec![path.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).map_err(|_| Unsent::Unreadable)? {
            let inside = entry.map_err(|_| Unsent::Unreadable)?.path();
            // A link, a socket or a device isn't copied, nor counted; one gone since the folder was listed neither.
            let found = match fs::symlink_metadata(&inside) {
                Ok(found) => found,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Err(Unsent::Unreadable),
            };
            if found.is_dir() {
                folders.push(inside);
            } else if found.is_file() {
                entries += 1;
                bytes += found.len();
                if entries > FOLDER_ENTRIES {
                    return Err(Unsent::TooManyFiles);
                }
                if bytes > FILE_BYTES {
                    return Err(Unsent::TooLarge);
                }
            }
        }
    }
    Ok(Measured::Folder { bytes, entries })
}

/// The folder a message's copies are kept in, in a thread's folder: made where it isn't, with the `.gitignore` that keeps
/// them out of git.
pub fn attachments_in(root: &Path) -> io::Result<PathBuf> {
    let folder = root.join(".althar").join("attachments");
    fs::create_dir_all(&folder)?;
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        fs::write(ignore, "*\n")?;
    }
    Ok(folder)
}

/// A name's extension as Node's `extname` reads it, its dot with it.
pub fn extension_of(name: &str) -> &str {
    match name.rfind('.') {
        None | Some(0) => "",
        Some(_) if name == ".." => "",
        Some(dot) => &name[dot..],
    }
}

/// A name a copy can have: the file's own, but for what a path or the system can't hold (separators, control characters, a
/// name of dots), cut to 200 characters with its extension kept.
pub fn copy_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).find(|part| !part.is_empty());
    let plain: String = (last.unwrap_or_default().chars())
        .map(|character| match character {
            '\0'..='\u{1F}' | '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let plain = js::trim(&plain);
    let named = if plain.bytes().all(|byte| byte == b'.') {
        "file"
    } else {
        plain
    };
    if js::length(named) <= 200 {
        return named.to_owned();
    }
    let extension = js::slice_to(extension_of(named), 20);
    let stem = js::slice_to(named, 200 - js::length(&extension));
    format!("{stem}{extension}")
}

/// What a file's name says it is, for the few kinds an agent reads differently; none where it says nothing Althar knows.
pub fn media_type_of(name: &str) -> Option<&'static str> {
    Some(match extension_of(name).to_lowercase().as_str() {
        ".pdf" => "application/pdf",
        ".txt" | ".log" => "text/plain",
        ".md" | ".markdown" => "text/markdown",
        ".csv" => "text/csv",
        ".tsv" => "text/tab-separated-values",
        ".json" => "application/json",
        ".jsonl" => "application/jsonl",
        ".yaml" | ".yml" => "application/yaml",
        ".toml" => "application/toml",
        ".xml" => "application/xml",
        ".html" | ".htm" => "text/html",
        ".css" => "text/css",
        ".js" => "text/javascript",
        ".ts" | ".tsx" => "text/x-typescript",
        ".py" => "text/x-python",
        ".sh" => "text/x-shellscript",
        ".sql" => "application/sql",
        ".diff" | ".patch" => "text/x-diff",
        ".zip" => "application/zip",
        ".gz" => "application/gzip",
        ".tar" => "application/x-tar",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".gif" => "image/gif",
        ".webp" => "image/webp",
        ".svg" => "image/svg+xml",
        ".docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ".xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ".pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => return None,
    })
}

/// Opens a file to copy. A link put where it was, after the folder was listed, isn't followed (where the system can say
/// so).
fn open_to_copy(path: &Path) -> io::Result<File> {
    let mut how = OpenOptions::new();
    how.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        how.custom_flags(libc::O_NOFOLLOW);
    }
    how.open(path)
}

/// A file made new for a copy, with its source's permissions.
fn make_new(path: &Path, source: &File) -> io::Result<File> {
    let mut how = OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
        how.mode(source.metadata()?.mode() & 0o777);
    }
    #[cfg(not(unix))]
    let _ = source;
    how.open(path)
}

/// A copy under way: what it has taken of its budget, and whether it made anything.
struct Copying<'a> {
    target: &'a Path,
    budget: Budget,
    bytes: u64,
    entries: u64,
    /// Only what this copy made is taken away: never something already at its target.
    made: bool,
}

const PIECE: usize = 1024 * 1024;

impl Copying<'_> {
    /// Copies one file; false as soon as it takes the copy over.
    fn file(&mut self, from: &Path, to: &Path) -> io::Result<bool> {
        let mut input = open_to_copy(from)?;
        let mut output = make_new(to, &input)?;
        self.made = true;
        let mut piece = vec![0; PIECE];
        loop {
            let read = match input.read(&mut piece) {
                Ok(0) => return Ok(true),
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            self.bytes += read as u64;
            if self.bytes > self.budget.bytes {
                return Ok(false);
            }
            output.write_all(&piece[..read])?;
        }
    }

    fn whole(&mut self, source: &Path) -> io::Result<Result<Measured, Unsent>> {
        let top = fs::metadata(source)?;
        if let Some(parent) = self.target.parent() {
            fs::create_dir_all(parent)?;
        }
        if top.is_file() {
            let whole = self.file(source, self.target)?;
            let bytes = self.bytes;
            return Ok(whole
                .then_some(Measured::File { bytes })
                .ok_or(Unsent::TooLarge));
        }
        if !top.is_dir() {
            return Ok(Err(Unsent::Unreadable));
        }
        fs::create_dir(self.target)?;
        self.made = true;
        let mut folders = vec![(source.to_owned(), self.target.to_owned())];
        while let Some((from, to)) = folders.pop() {
            for entry in fs::read_dir(&from)? {
                let entry = entry?;
                let (inside, copy) = (entry.path(), to.join(entry.file_name()));
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    // Listed as a folder; one that is a link by now isn't walked.
                    if fs::symlink_metadata(&inside)?.is_symlink() {
                        continue;
                    }
                    fs::create_dir(&copy)?;
                    folders.push((inside, copy));
                } else if kind.is_file() {
                    self.entries += 1;
                    if self.entries > self.budget.entries {
                        return Ok(Err(Unsent::TooManyFiles));
                    }
                    if !self.file(&inside, &copy)? {
                        return Ok(Err(Unsent::TooLarge));
                    }
                }
            }
        }
        Ok(Ok(Measured::Folder {
            bytes: self.bytes,
            entries: self.entries,
        }))
    }
}

/// Takes away a file or a folder, tried again over a moment, as where another program still has it open; what stays is said
/// in the log, by what it is.
pub fn clean_up(path: &Path, what: &str) {
    for tried in 0..5 {
        let gone = match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            Ok(found) if found.is_dir() => fs::remove_dir_all(path),
            _ => fs::remove_file(path),
        };
        match gone {
            Ok(()) => return,
            Err(error) if tried == 4 => {
                tracing::warn!(%error, path = %path.display(), "Could not remove {what}; it is left there");
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
}

/// Copies a file or a folder to `target`, which isn't there yet, counting what it copies against `budget`: what it was
/// measured at before may have grown since, so a file is copied a piece at a time, and the copy stops, and goes, as soon as
/// it is over. What is dropped is followed if it is a link; a folder's links, sockets and devices are left out. What was
/// copied, as `measure` says it; or why not, with nothing left at `target`. Fails where it can't be read or written.
pub fn copy_to(
    dropped: &Path,
    target: &Path,
    budget: Budget,
) -> io::Result<Result<Measured, Unsent>> {
    let source = fs::canonicalize(dropped)?;
    let mut copying = Copying {
        target,
        budget,
        bytes: 0,
        entries: 0,
        made: false,
    };
    let done = copying.whole(&source);
    if copying.made && !matches!(done, Ok(Ok(_))) {
        clean_up(target, "what was copied of a file refused");
    }
    done
}

/// A small file's words, where it is text: at most [`EMBEDDED_BYTES`], UTF-8 throughout, with no NUL in it. None for
/// anything else, or one that can't be read: it goes as a link alone. `bytes` is its size as it was copied.
pub fn words_of(path: &Path, bytes: u64) -> Option<String> {
    if bytes > EMBEDDED_BYTES {
        return None;
    }
    let mut read = Vec::new();
    let file = File::open(path).ok()?;
    file.take(bytes + 1).read_to_end(&mut read).ok()?;
    if read.len() as u64 > EMBEDDED_BYTES || read.contains(&0) {
        return None;
    }
    let text = String::from_utf8(read).ok()?;
    Some(match text.strip_prefix('\u{FEFF}') {
        Some(unmarked) => unmarked.to_owned(),
        None => text,
    })
}
