use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{FileExt, MetadataExt},
    path::{Path, PathBuf},
};

use rustix::{
    fd::OwnedFd,
    fs::{
        AtFlags, CWD, Dir, FileType, Mode, OFlags, ResolveFlags, mkdirat, openat2, renameat,
        statat, unlinkat,
    },
    io::Errno,
};

use crate::{
    agent::{CHUNK_BYTES, Sender, send},
    wire::{
        AgentFileChunk, AgentFileList, AgentFileListing, AgentFilePart, AgentFilePut, AgentFileRef,
        AgentFileRequest, AgentFileResult, AgentListedFile,
        agent_worker_frame::Payload as WorkerMessage,
    },
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// The most of a file sent as one part of it, however large the whole is.
const MAX_PART: u32 = 2 * 1024 * 1024;
/// How many times a part is read again where the file changes meanwhile.
const PART_READS: usize = 3;
/// The most files a listing says, and how deep it goes: a canvas's folder, not a repository's.
const MAX_LISTED: usize = 512;
const MAX_DEPTH: usize = 16;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "File outside the worker checkout or beyond its limits",
    )
}

fn checked_path(path: &str) -> io::Result<()> {
    if path.len() > 512
        || path
            .chars()
            .any(|value| value.is_control() || value == '\\')
        || path
            .split('/')
            .any(|entry| matches!(entry, "" | "." | "..") || entry.eq_ignore_ascii_case(".git"))
    {
        return Err(invalid());
    }
    Ok(())
}

fn read_file(root: &Path, path: &str) -> io::Result<Vec<u8>> {
    checked_path(path)?;
    read_in_checkout(root, path)
}

/// A file the home puts in a run's checkout, as its bytes arrive: only beneath the checkout's `.althar` folder.
pub(crate) struct FilePut {
    file: Option<AgentFileRef>,
    root: Option<PathBuf>,
    path: String,
    size: usize,
    sha256: Vec<u8>,
    bytes: Vec<u8>,
}

impl FilePut {
    /// Begins taking a file the home puts; one it can't take is refused once its bytes have come (`complete`).
    pub(crate) fn new(root: Option<PathBuf>, request: AgentFilePut) -> io::Result<Self> {
        let size = request.size as usize;
        if size as u64 > MAX_BYTES || request.sha256.len() != 32 {
            return Err(invalid());
        }
        Ok(Self {
            file: request.file,
            root,
            path: request.relative_path,
            size,
            sha256: request.sha256,
            bytes: Vec::with_capacity(size),
        })
    }

    pub(crate) fn is(&self, file: Option<&AgentFileRef>) -> bool {
        self.file.as_ref() == file
    }

    /// Takes a piece of its bytes: whether they have all come.
    pub(crate) fn take(&mut self, data: &[u8]) -> io::Result<bool> {
        if data.is_empty() || data.len() > CHUNK_BYTES || self.bytes.len() + data.len() > self.size
        {
            return Err(invalid());
        }
        self.bytes.extend_from_slice(data);
        Ok(self.complete())
    }

    pub(crate) fn complete(&self) -> bool {
        self.bytes.len() == self.size
    }
}

/// Writes a file the home put, once all of it has come, and says whether it did.
pub(crate) async fn finish_put(outgoing: Sender, put: FilePut) -> io::Result<()> {
    let file = put.file.clone();
    let written = tokio::task::spawn_blocking(move || {
        let digest = ring::digest::digest(&ring::digest::SHA256, &put.bytes);
        if digest.as_ref() != put.sha256.as_slice() {
            return Err(invalid());
        }
        let root = put.root.ok_or_else(invalid)?;
        write_file(&root, &put.path, &put.bytes)
    })
    .await
    .map_err(io::Error::other)?;
    if let Err(error) = &written {
        eprintln!("Could not write a file the home put: {error}");
    }
    send(
        &outgoing,
        WorkerMessage::FilePutResult(AgentFileResult {
            file,
            unavailable: written.is_err(),
            ..Default::default()
        }),
    )
    .await
}

fn write_file(root: &Path, path: &str, bytes: &[u8]) -> io::Result<()> {
    checked_path(path)?;
    if !path.starts_with(".althar/") {
        return Err(invalid());
    }
    write_in_checkout(root, path, bytes)
}

/// Replaces a file beneath the checkout, making the folders on its way, never through a link: written aside, then moved in.
fn write_in_checkout(root: &Path, path: &str, bytes: &[u8]) -> io::Result<()> {
    let (folders, name) = path.rsplit_once('/').ok_or_else(invalid)?;
    let mut folder: OwnedFd = openat2(
        CWD,
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?;
    for part in folders.split('/') {
        let open = |at: &OwnedFd| {
            openat2(
                at,
                part,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
                Mode::empty(),
                ResolveFlags::BENEATH | ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
            )
        };
        folder = match open(&folder) {
            Ok(next) => next,
            Err(error) if error == Errno::NOENT => {
                match mkdirat(&folder, part, Mode::RWXU) {
                    Ok(()) => {}
                    Err(error) if error == Errno::EXIST => {}
                    Err(error) => return Err(error.into()),
                }
                open(&folder)?
            }
            Err(error) => return Err(error.into()),
        };
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let aside = format!(".{name}.{}-{nanos}.part", std::process::id());
    let part = openat2(
        &folder,
        aside.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    )?;
    let written = (|| {
        use std::io::Write as _;
        let mut file = File::from(part);
        file.write_all(bytes)?;
        file.sync_all()?;
        renameat(&folder, aside.as_str(), &folder, name)?;
        Ok::<_, io::Error>(())
    })();
    if written.is_err() {
        let _ = unlinkat(&folder, aside.as_str(), AtFlags::empty());
    }
    written
}

/** Opens a fixed file beneath the authenticated checkout without following links. */
fn open_in_checkout(root: &Path, path: &str) -> io::Result<(File, std::fs::Metadata)> {
    let checkout = openat2(
        CWD,
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?;
    let source = openat2(
        checkout,
        path,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )?;
    let file = File::from(source);
    let about = file.metadata()?;
    if !about.is_file() || about.nlink() != 1 {
        return Err(invalid());
    }
    Ok((file, about))
}

/// What tells a file's bytes from those it has once it is changed, or another file takes its place.
fn version_of(about: &std::fs::Metadata) -> String {
    format!(
        "{}-{}-{}-{}",
        about.ino(),
        about.len(),
        about.ctime(),
        about.ctime_nsec()
    )
}

/// A part of a file, with how large the whole is and which version of it this is of.
struct FilePart {
    bytes: Vec<u8>,
    total: u64,
    version: String,
}

fn read_part(root: &Path, path: &str, part: &AgentFilePart) -> io::Result<FilePart> {
    checked_path(path)?;
    if part.length == 0 || part.length > MAX_PART {
        return Err(invalid());
    }
    for _ in 0..PART_READS {
        let (file, before) = open_in_checkout(root, path)?;
        let total = before.len();
        let length = total
            .saturating_sub(part.offset)
            .min(u64::from(part.length));
        let mut bytes = vec![0; length as usize];
        match file.read_exact_at(&mut bytes, part.offset) {
            Ok(()) => {}
            // Cut short as it was read: read again, as it is now.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => continue,
            Err(error) => return Err(error),
        }
        let version = version_of(&before);
        if version_of(&file.metadata()?) == version {
            return Ok(FilePart {
                bytes,
                total,
                version,
            });
        }
    }
    Err(invalid())
}

pub(crate) fn read_in_checkout(root: &Path, path: &str) -> io::Result<Vec<u8>> {
    let (mut file, before) = open_in_checkout(root, path)?;
    if before.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut contents = Vec::with_capacity(before.len() as usize);
    (&mut file).take(MAX_BYTES + 1).read_to_end(&mut contents)?;
    let after = file.metadata()?;
    if contents.len() as u64 != before.len()
        || after.len() != before.len()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err(invalid());
    }
    Ok(contents)
}

fn open_beneath(at: &OwnedFd, path: &str) -> io::Result<OwnedFd> {
    Ok(openat2(
        at,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_XDEV | ResolveFlags::NO_SYMLINKS,
    )?)
}

/// Each regular file beneath a folder of the checkout, by its path from that folder, in order; never through a link,
/// and never into a .git folder. More than a listing says is refused, not cut short.
fn list_files(root: &Path, path: &str) -> io::Result<Vec<AgentListedFile>> {
    checked_path(path)?;
    let checkout = openat2(
        CWD,
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?;
    let mut found = Vec::new();
    walk(open_beneath(&checkout, path)?, "", 0, &mut found)?;
    Ok(found)
}

fn walk(
    folder: OwnedFd,
    prefix: &str,
    depth: usize,
    found: &mut Vec<AgentListedFile>,
) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Err(invalid());
    }
    let mut names = Vec::new();
    for entry in Dir::read_from(&folder)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().to_str() else {
            continue;
        };
        if matches!(name, "." | "..") || name.eq_ignore_ascii_case(".git") {
            continue;
        }
        names.push((name.to_owned(), entry.file_type()));
    }
    names.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, kind) in names {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if checked_path(&path).is_err() {
            continue;
        }
        let kind = match kind {
            FileType::Unknown => FileType::from_raw_mode(
                statat(&folder, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?.st_mode,
            ),
            known => known,
        };
        match kind {
            FileType::Directory => walk(open_beneath(&folder, &name)?, &path, depth + 1, found)?,
            FileType::RegularFile => {
                let stat = statat(&folder, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
                if found.len() == MAX_LISTED {
                    return Err(io::Error::new(
                        io::ErrorKind::FileTooLarge,
                        "The folder holds too many files",
                    ));
                }
                found.push(AgentListedFile {
                    path,
                    size: u32::try_from(stat.st_size).unwrap_or(u32::MAX),
                });
            }
            // Links, and anything not a file, are left out.
            _ => {}
        }
    }
    Ok(())
}

pub(crate) async fn send_listing(
    outgoing: Sender,
    root: Option<PathBuf>,
    request: AgentFileList,
) -> io::Result<()> {
    let file = request.file;
    let listed = tokio::task::spawn_blocking(move || {
        let root = root.ok_or_else(invalid)?;
        list_files(&root, &request.relative_path)
    })
    .await
    .map_err(io::Error::other)?;
    send(
        &outgoing,
        WorkerMessage::FileListing(match listed {
            Ok(files) => AgentFileListing {
                file,
                unavailable: false,
                files,
                problem: String::new(),
            },
            Err(_) => AgentFileListing {
                file,
                unavailable: true,
                files: Vec::new(),
                problem: String::new(),
            },
        }),
    )
    .await
}

pub(crate) async fn send_file(
    outgoing: Sender,
    root: Option<PathBuf>,
    request: AgentFileRequest,
) -> io::Result<()> {
    let file = request.file;
    let contents = tokio::task::spawn_blocking(move || {
        let root = root.ok_or_else(invalid)?;
        match &request.part {
            Some(part) => read_part(&root, &request.relative_path, part),
            None => read_file(&root, &request.relative_path).map(|bytes| FilePart {
                bytes,
                total: 0,
                version: String::new(),
            }),
        }
    })
    .await
    .map_err(io::Error::other)?;
    let FilePart {
        bytes,
        total,
        version,
    } = match contents {
        Ok(part) => part,
        Err(_) => {
            return send(
                &outgoing,
                WorkerMessage::FileResult(AgentFileResult {
                    file,
                    unavailable: true,
                    ..Default::default()
                }),
            )
            .await;
        }
    };
    let digest = ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .to_vec();
    send(
        &outgoing,
        WorkerMessage::FileResult(AgentFileResult {
            file: file.clone(),
            unavailable: false,
            size: bytes.len() as u32,
            sha256: digest,
            total,
            version,
        }),
    )
    .await?;
    for piece in bytes.chunks(CHUNK_BYTES) {
        send(
            &outgoing,
            WorkerMessage::FileChunk(AgentFileChunk {
                file: file.clone(),
                data: piece.to_vec(),
            }),
        )
        .await?;
    }
    Ok(())
}

/// Where a run's canvases are kept, beneath its folder: a repository set's, above its repositories.
const CANVASES: &str = ".althar/canvases";

/// Why a run's canvases couldn't be listed, as its home is told: nothing where there is no canvases' folder at all, so
/// the home keeps its own; else why, so it keeps the run. A file or folder gone beneath one that is there, as the listing
/// walked it, is a listing that failed, not a folder that isn't there.
fn canvases_problem(error: &io::Error, root: Option<&Path>) -> String {
    let absent = error.kind() == io::ErrorKind::NotFound
        && root.is_some_and(|root| {
            matches!(fs::symlink_metadata(root.join(CANVASES)), Err(gone) if gone.kind() == io::ErrorKind::NotFound)
        });
    match error.kind() {
        _ if absent => String::new(),
        io::ErrorKind::FileTooLarge => {
            "The task’s canvases there hold too many files to send at once.".to_owned()
        }
        _ => "The worker couldn’t list the task’s canvases there.".to_owned(),
    }
}

/// Sends a run's canvases home as its home reconciles it (`AgentRunReconcile.canvases`): their listing, then each file it
/// listed, in order, all with the one reference the home gave. Unavailable where there is no such folder; where there is
/// and it can't be listed whole (too many files, too deep, unreadable), unavailable with why, so its home keeps the run.
pub(crate) async fn send_canvases(
    outgoing: Sender,
    root: Option<PathBuf>,
    file: AgentFileRef,
) -> io::Result<()> {
    let listed = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || list_files(&root.ok_or_else(invalid)?, CANVASES))
            .await
            .map_err(io::Error::other)?
    };
    let files = match listed {
        Ok(files) => files,
        Err(error) => {
            let problem = canvases_problem(&error, root.as_deref());
            return send(
                &outgoing,
                WorkerMessage::FileListing(AgentFileListing {
                    file: Some(file),
                    unavailable: true,
                    files: Vec::new(),
                    problem,
                }),
            )
            .await;
        }
    };
    send(
        &outgoing,
        WorkerMessage::FileListing(AgentFileListing {
            file: Some(file.clone()),
            unavailable: false,
            files: files.clone(),
            problem: String::new(),
        }),
    )
    .await?;
    for listed in files {
        send_file(
            outgoing.clone(),
            root.clone(),
            AgentFileRequest {
                file: Some(file.clone()),
                workspace_id: String::new(),
                relative_path: format!("{CANVASES}/{}", listed.path),
                part: None,
            },
        )
        .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::AgentWorkerFrame;
    use std::{fs, os::unix::fs::symlink};
    use tokio::sync::mpsc;

    fn file() -> AgentFileRef {
        AgentFileRef {
            run_id: "run_1".into(),
            file_id: "file_1".into(),
        }
    }

    /// What the worker said to its home, once it has said all it will.
    fn said(mut frames: mpsc::Receiver<AgentWorkerFrame>) -> Vec<WorkerMessage> {
        let mut out = Vec::new();
        while let Ok(frame) = frames.try_recv() {
            out.extend(frame.payload);
        }
        out
    }

    fn sha256(bytes: &[u8]) -> Vec<u8> {
        ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref()
            .to_vec()
    }

    #[tokio::test]
    async fn puts_a_file_the_home_sends_once_all_of_it_has_come_whole() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let bytes = vec![7; CHUNK_BYTES + 10];
        let put = |path: &str, size: usize, sha256: Vec<u8>| AgentFilePut {
            file: Some(file()),
            relative_path: path.into(),
            size: size as u32,
            sha256,
            ..Default::default()
        };
        let mut taking = FilePut::new(
            Some(root.clone()),
            put(
                ".althar/canvases/flow/index.html",
                bytes.len(),
                sha256(&bytes),
            ),
        )?;
        assert!(taking.is(Some(&file())));
        assert!(!taking.is(None));
        assert!(!taking.take(&bytes[..CHUNK_BYTES])?);
        // Nothing, more than a frame holds, or more than it said, is the home's mistake.
        assert!(taking.take(b"").is_err());
        assert!(taking.take(&bytes).is_err());
        assert!(taking.take(&bytes[..20]).is_err());
        assert!(taking.take(&bytes[CHUNK_BYTES..])?);
        let (outgoing, frames) = mpsc::channel(8);
        finish_put(outgoing.clone(), taking).await?;
        assert_eq!(
            fs::read(root.join(".althar/canvases/flow/index.html"))?,
            bytes
        );
        // Bytes that aren't the ones it said, and a run with no checkout: nothing is written, and it says so.
        let mut changed = FilePut::new(
            Some(root.clone()),
            put(".althar/other.html", 3, sha256(b"abd")),
        )?;
        assert!(changed.take(b"abc")?);
        finish_put(outgoing.clone(), changed).await?;
        let mut nowhere = FilePut::new(None, put(".althar/other.html", 3, sha256(b"abc")))?;
        assert!(nowhere.take(b"abc")?);
        finish_put(outgoing, nowhere).await?;
        assert!(!root.join(".althar/other.html").exists());
        let result = |unavailable| {
            WorkerMessage::FilePutResult(AgentFileResult {
                file: Some(file()),
                unavailable,
                ..Default::default()
            })
        };
        assert_eq!(said(frames), [result(false), result(true), result(true)]);
        // More than a file may be, or a digest that isn't SHA-256's, is refused before any of it comes.
        assert!(FilePut::new(None, put(".althar/x", MAX_BYTES as usize + 1, sha256(b""))).is_err());
        assert!(FilePut::new(None, put(".althar/x", 3, vec![0; 31])).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn sends_a_file_in_pieces_and_a_folders_listing_or_says_it_has_neither() -> io::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let bytes: Vec<u8> = (0..CHUNK_BYTES + 10).map(|at| at as u8).collect();
        fs::write(root.join("work.bin"), &bytes)?;
        fs::create_dir(root.join("out"))?;
        fs::write(root.join("out/a.txt"), "a")?;
        let request = |path: &str| AgentFileRequest {
            file: Some(file()),
            relative_path: path.into(),
            ..Default::default()
        };
        let list = |path: &str| AgentFileList {
            file: Some(file()),
            relative_path: path.into(),
            ..Default::default()
        };
        let (outgoing, frames) = mpsc::channel(16);
        send_file(outgoing.clone(), Some(root.clone()), request("work.bin")).await?;
        send_file(outgoing.clone(), Some(root.clone()), request("missing")).await?;
        send_file(outgoing.clone(), None, request("work.bin")).await?;
        send_listing(outgoing.clone(), Some(root.clone()), list("out")).await?;
        send_listing(outgoing.clone(), Some(root.clone()), list("missing")).await?;
        send_listing(outgoing.clone(), None, list("out")).await?;
        let chunk = |data: &[u8]| {
            WorkerMessage::FileChunk(AgentFileChunk {
                file: Some(file()),
                data: data.to_vec(),
            })
        };
        let no_file = WorkerMessage::FileResult(AgentFileResult {
            file: Some(file()),
            unavailable: true,
            ..Default::default()
        });
        let no_listing = WorkerMessage::FileListing(AgentFileListing {
            file: Some(file()),
            unavailable: true,
            files: Vec::new(),
            problem: String::new(),
        });
        assert_eq!(
            said(frames),
            [
                WorkerMessage::FileResult(AgentFileResult {
                    file: Some(file()),
                    unavailable: false,
                    size: bytes.len() as u32,
                    sha256: sha256(&bytes),
                    ..Default::default()
                }),
                chunk(&bytes[..CHUNK_BYTES]),
                chunk(&bytes[CHUNK_BYTES..]),
                no_file.clone(),
                no_file,
                WorkerMessage::FileListing(AgentFileListing {
                    file: Some(file()),
                    unavailable: false,
                    files: vec![AgentListedFile {
                        path: "a.txt".into(),
                        size: 1,
                    }],
                    problem: String::new(),
                }),
                no_listing.clone(),
                no_listing,
            ]
        );
        // A stream that has ended takes nothing more.
        let (outgoing, frames) = mpsc::channel(1);
        drop(frames);
        let gone = send_file(outgoing, Some(root), request("work.bin")).await;
        assert!(gone.is_err_and(|error| error.kind() == io::ErrorKind::BrokenPipe));
        Ok(())
    }

    #[tokio::test]
    async fn sends_a_runs_canvases_or_says_why_it_couldnt_list_them() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let listing = |frames: Vec<WorkerMessage>| match frames.into_iter().next() {
            Some(WorkerMessage::FileListing(listing)) => listing,
            _ => panic!("No listing came first"),
        };
        // No canvases' folder: unavailable, with no problem, so its home keeps its own.
        let (outgoing, frames) = mpsc::channel(16);
        send_canvases(outgoing, Some(root.clone()), file()).await?;
        let none = listing(said(frames));
        assert!(none.unavailable && none.problem.is_empty());
        // One it lists whole: its listing, then each file.
        write_file(&root, ".althar/canvases/flow/index.html", b"<p>drawn</p>")?;
        let (outgoing, frames) = mpsc::channel(16);
        send_canvases(outgoing, Some(root.clone()), file()).await?;
        let frames = said(frames);
        assert_eq!(frames.len(), 3);
        let listed = listing(frames);
        assert!(!listed.unavailable);
        assert_eq!(listed.files[0].path, "flow/index.html");
        // One too large to list whole: unavailable, saying why, so its home keeps the run rather than lose them.
        for at in 0..=MAX_LISTED {
            write_file(
                &root,
                &format!(".althar/canvases/many/{at}.html"),
                b"<p></p>",
            )?;
        }
        let (outgoing, frames) = mpsc::channel(16);
        send_canvases(outgoing, Some(root.clone()), file()).await?;
        let refused = listing(said(frames));
        assert!(refused.unavailable);
        assert!(refused.problem.contains("too many files"));
        // Something gone beneath a canvases' folder that is there, as the listing walked it: it failed, and says so.
        let gone = io::Error::from(io::ErrorKind::NotFound);
        assert!(canvases_problem(&gone, Some(&root)).contains("couldn’t list"));
        assert!(canvases_problem(&gone, Some(&root.join("elsewhere"))).is_empty());
        Ok(())
    }

    #[tokio::test]
    async fn sends_a_part_of_a_file_larger_than_a_whole_one_may_be() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let total = MAX_BYTES + 4;
        let large = File::create(root.join("film.mp4"))?;
        large.set_len(total)?;
        large.write_all_at(b"tail", MAX_BYTES)?;
        assert!(read_file(&root, "film.mp4").is_err());

        let (outgoing, frames) = mpsc::channel(16);
        let request = AgentFileRequest {
            file: Some(file()),
            relative_path: "film.mp4".into(),
            part: Some(AgentFilePart {
                offset: MAX_BYTES,
                length: 100,
            }),
            ..Default::default()
        };
        send_file(outgoing, Some(root.clone()), request).await?;
        let version = version_of(&fs::metadata(root.join("film.mp4"))?);
        assert_eq!(
            said(frames),
            [
                WorkerMessage::FileResult(AgentFileResult {
                    file: Some(file()),
                    unavailable: false,
                    size: 4,
                    sha256: sha256(b"tail"),
                    total,
                    version: version.clone(),
                }),
                WorkerMessage::FileChunk(AgentFileChunk {
                    file: Some(file()),
                    data: b"tail".to_vec(),
                }),
            ]
        );

        let part = |path: &str, offset, length| {
            read_part(&root, path, &AgentFilePart { offset, length })
                .map(|part| (part.bytes.len(), part.total, part.version))
        };
        assert_eq!(
            part("film.mp4", 0, MAX_PART)?,
            (MAX_PART as usize, total, version.clone())
        );
        // Past its end there is none of it, and it says how much there is.
        assert_eq!(part("film.mp4", total + 1, 8)?, (0, total, version.clone()));
        assert!(part("film.mp4", 0, 0).is_err());
        assert!(part("film.mp4", 0, MAX_PART + 1).is_err());
        assert!(part("../film.mp4", 0, 8).is_err());
        symlink(root.join("film.mp4"), root.join("linked.mp4"))?;
        assert!(part("linked.mp4", 0, 8).is_err());

        large.set_len(total + 1)?;
        assert_ne!(part("film.mp4", 0, 8)?.2, version);
        Ok(())
    }

    #[test]
    fn writes_only_beneath_althar_and_never_through_links() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("repo");
        fs::create_dir(&root)?;
        write_file(&root, ".althar/canvases/flow/index.html", b"<p>v1</p>")?;
        write_file(&root, ".althar/canvases/flow/index.html", b"<p>v2</p>")?;
        assert_eq!(
            fs::read(root.join(".althar/canvases/flow/index.html"))?,
            b"<p>v2</p>"
        );
        let outside = temp.path().join("outside");
        fs::create_dir(&outside)?;
        symlink(&outside, root.join(".althar/linked"))?;
        for path in [
            "src/app.ts",
            ".althar/../src/app.ts",
            ".althar/linked/escape.html",
            ".git/config",
            "/.althar/x",
        ] {
            assert!(write_file(&root, path, b"x").is_err(), "{path}");
        }
        assert!(fs::read_dir(&outside)?.next().is_none());
        Ok(())
    }

    #[test]
    fn lists_a_folders_files_and_never_follows_links() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("set");
        fs::create_dir(&root)?;
        write_file(&root, ".althar/canvases/flow/index.html", b"<p>v1</p>")?;
        write_file(&root, ".althar/canvases/flow/parts/style.css", b"p{}")?;
        let outside = temp.path().join("outside");
        fs::create_dir(&outside)?;
        fs::write(outside.join("secret"), "s")?;
        symlink(&outside, root.join(".althar/canvases/flow/linked"))?;
        symlink(
            outside.join("secret"),
            root.join(".althar/canvases/flow/file-link"),
        )?;
        let listed = list_files(&root, ".althar/canvases/flow")?;
        assert_eq!(
            listed
                .iter()
                .map(|one| (one.path.as_str(), one.size))
                .collect::<Vec<_>>(),
            [("index.html", 9), ("parts/style.css", 3)]
        );
        assert!(list_files(&root, ".althar/canvases/flow/linked").is_err());
        assert!(list_files(&root, "../outside").is_err());
        assert!(list_files(&root, ".althar/canvases/missing").is_err());
        Ok(())
    }

    #[test]
    fn reads_untracked_outputs_and_never_follows_links_or_git_internals() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?.join("repo");
        fs::create_dir(&root)?;
        fs::write(root.join("work.bin"), [4, 2])?;
        let external = temp.path().join("outside");
        fs::write(&external, "external")?;
        symlink(&external, root.join("link"))?;
        fs::hard_link(&external, root.join("hard"))?;
        fs::create_dir(root.join(".git"))?;
        fs::write(root.join(".git/private"), "git internals")?;
        assert_eq!(read_file(&root, "work.bin")?, [4, 2]);
        for path in [
            "../outside",
            "/work.bin",
            "link",
            "hard",
            ".git/private",
            "missing",
        ] {
            assert!(read_file(&root, path).is_err());
        }
        Ok(())
    }
}
