//! A file's bytes as the window's viewer draws it (a PDF, a spreadsheet, a video), a piece at a time, whatever it is
//! (packages/runtime/src/workspace/worktrees/fileBytes.ts): from a folder as it is now, a piece read from the disk; or
//! from git, as it was at a commit, which gives a blob whole, so one is held while its pieces are asked for. A version goes
//! with each piece, so a file that changes between two is never drawn as half of each. Only read; nothing is kept past the
//! reading.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use althar_git::Git;
use althar_kit::clock::SharedClock;
use althar_kit::errors::{DocumentRefusedWhy, ErrorCode};
use althar_kit::files::{Anchor, file_id, open_beneath, real_path};
use althar_kit::js::patterns;
use althar_rt_store::reads::ReadError;
use althar_wire::generated::FilePiece;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::sync::Mutex;

use super::on_disk;

/// Which piece is asked for: where it starts, how long it is, and which bytes the pieces before it were of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PieceAsked {
    pub offset: u64,
    pub length: u64,
    pub version: Option<String>,
}

/// The largest file read from git, which gives it whole: a code host takes none much larger but through Git LFS.
pub const BLOB_READ: usize = 64 * 1024 * 1024;

/// How much is held at once of files read whole.
const HELD_BYTES: usize = 96 * 1024 * 1024;
/// How long one is held after a piece of it was last asked for, in milliseconds.
const HELD_FOR: i64 = 60_000;

patterns! {
    /// What Git LFS commits in a file's place, naming the file it keeps apart.
    LFS = new(r"^version https:\/\/git-lfs\.github\.com\/spec\/v1\n(?:.*\n)*?oid sha256:([0-9a-f]{64})\n");
}

fn gone(path: &str) -> ReadError {
    ReadError::not_found("file", path)
}

/// A file read whole for its pieces.
#[derive(Clone, Debug)]
struct Whole {
    version: String,
    bytes: Arc<[u8]>,
}

impl Whole {
    fn piece(&self, asked: &PieceAsked) -> FilePiece {
        let place =
            |at: u64| usize::try_from(at).map_or(self.bytes.len(), |at| at.min(self.bytes.len()));
        let (from, to) = (
            place(asked.offset),
            place(asked.offset.saturating_add(asked.length)),
        );
        FilePiece {
            bytes: i64::try_from(self.bytes.len()).unwrap_or(i64::MAX),
            version: self.version.clone(),
            body_base64: STANDARD.encode(self.bytes.get(from..to).unwrap_or_default()),
            ..Default::default()
        }
    }
}

#[derive(Debug)]
struct HeldFile {
    key: String,
    file: Whole,
    at: i64,
}

/// Files read whole for their pieces, each held from its first piece to its last: let go as its last is given, a minute
/// after one was last asked for, or as others need the room, the one asked for longest ago first.
pub struct HeldFiles {
    clock: SharedClock,
    /// The one asked for longest ago first.
    held: Mutex<Vec<HeldFile>>,
}

impl HeldFiles {
    pub fn new(clock: SharedClock) -> Self {
        Self {
            clock,
            held: Mutex::default(),
        }
    }

    /// How many are held.
    pub async fn count(&self) -> usize {
        self.held.lock().await.len()
    }

    /// What is held of the bytes `version` names.
    async fn there(&self, key: &str, version: Option<&str>) -> Option<Whole> {
        let held = self.held.lock().await;
        let found = held.iter().find(|one| one.key == key)?;
        (Some(found.file.version.as_str()) == version).then(|| found.file.clone())
    }

    /// A piece of the file `key` names: from what is held of the bytes the piece's version names, else of those `read` reads
    /// now.
    async fn piece(
        &self,
        key: String,
        asked: &PieceAsked,
        read: impl Future<Output = Result<Whole, ReadError>>,
    ) -> Result<FilePiece, ReadError> {
        let file = match self.there(&key, asked.version.as_deref()).await {
            Some(file) => file,
            None => read.await?,
        };
        let now = self.clock.now_millis();
        let mut held = self.held.lock().await;
        held.retain(|one| one.key != key);
        let mut total: usize = held.iter().map(|one| one.file.bytes.len()).sum();
        total += file.bytes.len();
        let mut let_go = 0;
        for one in held.iter() {
            if total <= HELD_BYTES && now - one.at < HELD_FOR {
                break;
            }
            let_go += 1;
            total -= one.file.bytes.len();
        }
        held.drain(..let_go);
        let piece = file.piece(asked);
        if asked.offset.saturating_add(asked.length) < file.bytes.len() as u64 {
            held.push(HeldFile { key, file, at: now });
        }
        Ok(piece)
    }
}

/// The folder of `folders` a file is in, and the file opened there: the folders are looked at first, so each is the one
/// allowed, whatever becomes of its place.
pub(super) fn opened_in(path: &Path, folders: &[PathBuf]) -> Option<File> {
    let anchors: Vec<Anchor> = folders.iter().filter_map(|at| Anchor::of(at)).collect();
    let real = real_path(path).ok()?;
    let (anchor, way) = anchors.iter().find_map(|anchor| {
        let way = real.strip_prefix(anchor.path()).ok()?;
        (way.components().next().is_some()).then_some((anchor, way))
    })?;
    let pieces: Vec<&OsStr> = way.components().map(Component::as_os_str).collect();
    open_beneath(anchor, &pieces)
}

/// Which bytes an open file has: it changes as the file does, or as another is put in its place.
fn version_of(file: &File) -> io::Result<(u64, String)> {
    let found = file.metadata()?;
    let changed = found.modified()?.duration_since(UNIX_EPOCH);
    // Before 1970 a time is read as how long before.
    let changed = changed.unwrap_or_else(|before| before.duration());
    let id = file_id(file).unwrap_or_default();
    let version = format!("{id}-{}-{}", found.len(), changed.as_nanos());
    Ok((found.len(), version))
}

fn read_piece(mut file: File, asked: &PieceAsked) -> io::Result<FilePiece> {
    let (size, version) = version_of(&file)?;
    let mut bytes = Vec::new();
    if asked.offset < size {
        file.seek(SeekFrom::Start(asked.offset))?;
        let length = asked.length.min(size - asked.offset);
        file.take(length).read_to_end(&mut bytes)?;
    }
    Ok(FilePiece {
        bytes: i64::try_from(size).unwrap_or(i64::MAX),
        version,
        body_base64: STANDARD.encode(bytes),
        ..Default::default()
    })
}

/// A piece of a file on the disk inside one of `folders`, links followed, as it is now. Agents change those folders as it
/// is read, so the bytes are those of the file found there and of no other: one put in its way meanwhile gives nothing.
pub async fn disk_piece(
    path: &Path,
    folders: &[PathBuf],
    asked: &PieceAsked,
) -> Result<FilePiece, ReadError> {
    let (at, folders, asked) = (path.to_owned(), folders.to_vec(), asked.clone());
    let read = on_disk(move || read_piece(opened_in(&at, &folders)?, &asked).ok());
    let read = read.await.flatten();
    read.ok_or_else(|| gone(&path.to_string_lossy()))
}

/// Where Git LFS keeps a file's bytes in a repository here, by its digest, whether or not they were fetched.
async fn lfs_folder(git: &Git, root: &Path, digest: &str) -> Option<PathBuf> {
    let common = git
        .git(root, ["rev-parse", "--git-common-dir"])
        .await
        .ok()?;
    let objects = root.join(common).join("lfs").join("objects");
    Some(objects.join(digest.get(..2)?).join(digest.get(2..4)?))
}

async fn blob(git: &Git, root: &Path, object: &str) -> Option<Whole> {
    let body = git.blob_base64(root, object, Some(BLOB_READ)).await.ok()?;
    Some(Whole {
        version: object.to_owned(),
        bytes: STANDARD.decode(body).ok()?.into(),
    })
}

/// A path in a commit's tree, from its top: none that climbs, or starts from the root.
pub(super) fn is_in_tree(path: &str) -> bool {
    !Path::new(path).is_absolute() && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// A piece of a file as a commit has it, in its repository at `root`: the blob's own bytes, or, of a file Git LFS keeps,
/// the file's, where they are on this computer. Nothing is fetched for it.
pub async fn blob_piece(
    git: &Git,
    held: &HeldFiles,
    root: &Path,
    commit: &str,
    path: &str,
    asked: &PieceAsked,
) -> Result<FilePiece, ReadError> {
    let not_there = |_| gone(path);
    if !is_in_tree(path) {
        return Err(gone(path));
    }
    let named = format!("{commit}:{path}");
    let args = ["rev-parse", "--verify", "--quiet", &named];
    let object = git.git(root, args).await.map_err(not_there)?;
    let kind = git.git(root, ["cat-file", "-t", &object]).await;
    if kind.unwrap_or_default() != "blob" {
        return Err(gone(path));
    }
    let size = git.git(root, ["cat-file", "-s", &object]).await;
    let size: usize = size.map_err(not_there)?.parse().unwrap_or(usize::MAX);
    if size > BLOB_READ {
        let why = DocumentRefusedWhy::TooLarge;
        return Err(ReadError::Coded(Box::new(ErrorCode::DocumentRefused {
            why,
        })));
    }
    // Small enough to be what Git LFS leaves in a file's place.
    if size < 1024 {
        let left = blob(git, root, &object).await.ok_or_else(|| gone(path))?;
        let left = String::from_utf8_lossy(&left.bytes);
        let kept = match LFS.exec(left.strip_prefix('\u{FEFF}').unwrap_or(&left)) {
            Some([_, Some(digest)]) => lfs_folder(git, root, digest)
                .await
                .map(|folder| (folder.join(digest), folder)),
            _ => None,
        };
        if let Some((kept, folder)) = kept {
            let piece = disk_piece(&kept, &[folder], asked).await;
            return piece.map_err(|_| gone(path));
        }
    }
    let key = format!("{}\0{object}", root.to_string_lossy());
    let read = async { blob(git, root, &object).await.ok_or_else(|| gone(path)) };
    held.piece(key, asked, read).await
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::time::Duration;

    use althar_kit::clock::{Clock, Sleep};

    use super::*;

    #[derive(Default)]
    struct At(AtomicI64);

    impl Clock for At {
        fn now_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }

        fn sleep(&self, _: Duration) -> Sleep {
            Box::pin(std::future::pending())
        }
    }

    /// Files of so many bytes, each read counted.
    struct Files {
        held: HeldFiles,
        clock: Arc<At>,
        read: AtomicUsize,
    }

    impl Files {
        fn new() -> Self {
            let clock = Arc::new(At::default());
            Self {
                held: HeldFiles::new(clock.clone()),
                clock,
                read: AtomicUsize::new(0),
            }
        }

        async fn piece(
            &self,
            key: &str,
            size: usize,
            asked: (u64, u64, Option<&str>),
        ) -> FilePiece {
            let read = async {
                self.read.fetch_add(1, Ordering::SeqCst);
                Ok(Whole {
                    version: "v".to_owned(),
                    bytes: vec![1; size].into(),
                })
            };
            let (offset, length, version) = asked;
            let version = version.map(str::to_owned);
            let asked = PieceAsked {
                offset,
                length,
                version,
            };
            let piece = self.held.piece(key.to_owned(), &asked, read).await;
            piece.unwrap()
        }

        fn reads(&self) -> usize {
            self.read.swap(0, Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn a_file_is_held_from_its_first_piece_to_its_last() {
        let files = Files::new();
        let first = files.piece("a", 10, (0, 4, None)).await;
        assert_eq!((first.bytes, first.version.as_str()), (10, "v"));
        assert_eq!((files.reads(), files.held.count().await), (1, 1));
        files.piece("a", 10, (4, 4, Some("v"))).await;
        assert_eq!((files.reads(), files.held.count().await), (0, 1));
        // Of other bytes than those held.
        files.piece("a", 10, (4, 4, Some("w"))).await;
        assert_eq!((files.reads(), files.held.count().await), (1, 1));
        let last = files.piece("a", 10, (8, 4, Some("v"))).await;
        assert_eq!(STANDARD.decode(last.body_base64).unwrap(), [1, 1]);
        assert_eq!((files.reads(), files.held.count().await), (0, 0));
    }

    #[tokio::test]
    async fn files_are_let_go_of_after_a_minute_and_as_others_need_the_room() {
        let files = Files::new();
        files.piece("a", 10, (0, 4, None)).await;
        files.clock.0.store(HELD_FOR, Ordering::SeqCst);
        files.piece("b", 10, (0, 4, None)).await;
        assert_eq!(files.held.count().await, 1);
        files.piece("c", HELD_BYTES - 15, (0, 4, None)).await;
        assert_eq!(files.held.count().await, 2);
        files.piece("d", 10, (0, 4, None)).await;
        assert_eq!(files.held.count().await, 2);
        files.reads();
        files.piece("c", 1, (4, 4, Some("v"))).await;
        assert_eq!(files.reads(), 0);
    }
}
