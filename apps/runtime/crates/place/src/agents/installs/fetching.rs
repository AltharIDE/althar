//! A download's bytes, as they come: each piece hashed and put on disk, so a large one is never whole in memory, and
//! whoever asked hears how far it has got.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use sha2::{Digest as _, Sha256, Sha512};
use tokio::sync::mpsc;

use super::Progress;
use crate::agents::off_thread;

/// A release's metadata, its answer's body and all, must arrive within this time.
pub const RELEASE_WITHIN: Duration = Duration::from_secs(30);

/// Large archives, the pinned server's among them, have longer; a stalled body still ends the download.
pub const DOWNLOAD_WITHIN: Duration = Duration::from_secs(10 * 60);

/// The most an answer about releases may be: thirty of them are well under a megabyte.
const RELEASES_MOST: usize = 16 * 1024 * 1024;

/// Ten minutes, or as long as the download takes at 128 KiB/s where that's longer: a slow line still gets it.
pub(super) fn download_within(bytes: Option<u64>) -> Duration {
    bytes.map_or(DOWNLOAD_WITHIN, |bytes| {
        DOWNLOAD_WITHIN.max(Duration::from_secs(bytes.div_ceil(131_072)))
    })
}

/// How a download is checked: as GitHub and a pin say it, or as npm does.
#[derive(Clone, Copy)]
pub(super) enum Sum {
    Sha256,
    Sha512,
}

enum Summing {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Summing {
    fn new(sum: Sum) -> Self {
        match sum {
            Sum::Sha256 => Self::Sha256(Sha256::new()),
            Sum::Sha512 => Self::Sha512(Sha512::new()),
        }
    }

    fn add(&mut self, piece: &[u8]) {
        match self {
            Self::Sha256(sum) => sum.update(piece),
            Self::Sha512(sum) => sum.update(piece),
        }
    }

    /// The sum as its publisher writes it: a sha256 in hex, or npm's integrity.
    fn done(self) -> String {
        match self {
            Self::Sha256(sum) => hex(&sum.finalize()),
            Self::Sha512(sum) => format!("sha512-{}", STANDARD.encode(sum.finalize())),
        }
    }
}

/// Bytes in hex, as digests are written.
pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing to a String never fails.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// Why a download isn't on disk, with what the system or the network said.
pub(super) enum NotKept {
    /// The disk didn't take it: full, or not writable.
    Disk(String),
    /// The network stopped part-way.
    PartWay(String),
}

/// Writes the pieces given it to a file of its own, and says their sum once there are no more.
fn write_all(
    path: &PathBuf,
    sum: Sum,
    mut pieces: mpsc::Receiver<Vec<u8>>,
) -> std::io::Result<String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    let mut sum = Summing::new(sum);
    while let Some(piece) = pieces.blocking_recv() {
        sum.add(&piece);
        file.write_all(&piece)?;
    }
    file.flush()?;
    Ok(sum.done())
}

/// Puts a body at `path` as it comes, `total` bytes where that is known, and gives its sum. A disk that refuses it fails
/// here, as the network failing does.
pub(super) async fn to_disk(
    mut body: BoxStream<'static, Result<Vec<u8>, String>>,
    path: PathBuf,
    sum: Sum,
    total: Option<u64>,
    progress: Option<&Progress>,
) -> Result<String, NotKept> {
    let (give, pieces) = mpsc::channel(4);
    let writing = off_thread(move || write_all(&path, sum, pieces));
    let reading = async move {
        let mut received = 0;
        loop {
            // A disk that took no more ends it at once, however long the network has still to go.
            let piece = tokio::select! {
                piece = body.next() => piece,
                () = give.closed() => return Ok(()),
            };
            let Some(piece) = piece else { return Ok(()) };
            let piece = piece.map_err(NotKept::PartWay)?;
            received += piece.len() as u64;
            if let Some(progress) = progress {
                progress(received, total);
            }
            if give.send(piece).await.is_err() {
                return Ok(());
            }
        }
    };
    let (written, read) = tokio::join!(writing, reading);
    let sum = written.map_err(|error| NotKept::Disk(error.to_string()))?;
    read.map(|()| sum)
}

/// A whole body, where it is no longer than an answer about releases may be.
pub(super) async fn whole(
    mut body: BoxStream<'static, Result<Vec<u8>, String>>,
) -> Result<Vec<u8>, String> {
    let mut all = Vec::new();
    while let Some(piece) = body.next().await {
        all.extend(piece?);
        if all.len() > RELEASES_MOST {
            return Err("it was longer than an answer about releases is".to_owned());
        }
    }
    Ok(all)
}
