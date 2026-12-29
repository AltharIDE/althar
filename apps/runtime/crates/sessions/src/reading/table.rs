//! A CSV or TSV read a piece at a time: a page of its rows, or how many it has.

use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_kit::delimited::{Reading, mark_of, rows_in};

/// How many rows a page of a table has at most, past its head.
pub const TABLE_PAGE: usize = 200;

/// How far past where it starts a page of a table reads, at most: past it, a page ends at the next row's end, however few.
const PAGE_BYTES: u64 = 256 * 1024;

/// How much of a table is read at a time.
const CHUNK: u64 = 64 * 1024;

/// Where a row of a table starts: its byte in the file, and the line it is on, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TablePlace {
    pub byte: u64,
    pub line: usize,
}

/// A table's bytes, as they are read: a file's a piece at a time, or a blob's, kept whole.
pub trait TableBytes {
    fn size(&self) -> u64;
    /// Up to `length` bytes from `at`: fewer only where they end there.
    fn read(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>>;
}

/// The line the row that isn't one starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken(pub usize);

/// A page of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub next: Option<TablePlace>,
}

/// Dropped with the read that asked, so what reads for it stops at its next piece.
#[derive(Default)]
pub struct GivenUp(Arc<AtomicBool>);

impl Drop for GivenUp {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl GivenUp {
    pub fn watch(&self) -> Watched {
        Watched(Arc::clone(&self.0))
    }
}

/// Whether what asked for a read still waits for it.
pub struct Watched(Arc<AtomicBool>);

impl Watched {
    fn wanted(&self) -> io::Result<()> {
        if self.0.load(Ordering::Relaxed) {
            return Err(io::Error::other("the read was given up"));
        }
        Ok(())
    }

    /// A file's bytes, `size` as it was measured.
    pub fn open(self, path: &Path, size: u64) -> io::Result<FileBytes> {
        let file = File::open(path)?;
        Ok(FileBytes {
            file,
            size,
            watched: self,
        })
    }
}

pub struct FileBytes {
    file: File,
    size: u64,
    watched: Watched,
}

impl TableBytes for FileBytes {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        self.watched.wanted()?;
        self.file.seek(SeekFrom::Start(at))?;
        let mut read = Vec::new();
        (&mut self.file).take(length).read_to_end(&mut read)?;
        Ok(read)
    }
}

/// Bytes held whole.
pub struct HeldBytes {
    held: Vec<u8>,
    watched: Watched,
}

impl HeldBytes {
    pub fn new(held: Vec<u8>, watched: Watched) -> Self {
        Self { held, watched }
    }
}

impl TableBytes for HeldBytes {
    fn size(&self) -> u64 {
        self.held.len() as u64
    }

    fn read(&mut self, at: u64, length: u64) -> io::Result<Vec<u8>> {
        self.watched.wanted()?;
        let place = |byte: u64| {
            let byte = usize::try_from(byte).unwrap_or(usize::MAX);
            byte.min(self.held.len())
        };
        Ok(self.held[place(at)..place(at.saturating_add(length))].to_vec())
    }
}

/// What reading a table's rows found: its rows, how many, and where the next starts.
struct Read {
    rows: Vec<Vec<String>>,
    count: usize,
    next: Option<TablePlace>,
}

/// How far rows are read: up to `most`, and no more than `budget` bytes past where they start but a whole row; only
/// counted where they aren't kept.
struct Far {
    most: usize,
    budget: u64,
    keep: bool,
}

/// A table's rows from `from`, a row's start, a piece at a time. It reads only as far as they take.
fn rows_from(
    bytes: &mut dyn TableBytes,
    from: TablePlace,
    separator: u8,
    far: Far,
) -> io::Result<Result<Read, Broken>> {
    let mut rows = Vec::new();
    let mut count = 0;
    let TablePlace {
        byte: mut at,
        mut line,
    } = from;
    let mut read = from.byte;
    let mut held: Vec<u8> = Vec::new();
    loop {
        // A piece, or as much again as is held where a row runs on past it, so a long row is scanned a few times, never once
        // a piece.
        let asked = CHUNK
            .max(held.len() as u64)
            .min(bytes.size().saturating_sub(read));
        let chunk = if asked == 0 {
            Vec::new()
        } else {
            bytes.read(read, asked)?
        };
        read += chunk.len() as u64;
        // Its end, or the file cut shorter since it was measured.
        let last = (chunk.len() as u64) < asked || read >= bytes.size();
        held.extend(chunk);
        let reading = Reading {
            separator,
            most: far.most - count,
            last,
            keep: far.keep,
        };
        let got = rows_in(&held, line, reading);
        if let Some(line) = got.broken {
            return Ok(Err(Broken(line)));
        }
        rows.extend(got.rows);
        count += got.count;
        at += got.used as u64;
        line = got.line;
        held.drain(..got.used);
        if last && held.is_empty() {
            return Ok(Ok(Read {
                rows,
                count,
                next: None,
            }));
        }
        if count >= far.most || (count > 0 && at - from.byte >= far.budget) {
            let next = Some(TablePlace { byte: at, line });
            return Ok(Ok(Read { rows, count, next }));
        }
    }
}

/// Where a table's first row starts: past a byte order mark, on its first line.
fn start_of(bytes: &mut dyn TableBytes) -> io::Result<TablePlace> {
    let length = bytes.size().min(3);
    let mark = mark_of(&bytes.read(0, length)?) as u64;
    Ok(TablePlace {
        byte: mark,
        line: 1,
    })
}

/// A page of a table: its head, its first row, and up to [`TABLE_PAGE`] rows after `after`, or after its head; where a row
/// it reads doesn't read as one, the line it starts on.
pub fn page_in(
    bytes: &mut dyn TableBytes,
    separator: u8,
    after: Option<TablePlace>,
) -> io::Result<Result<Page, Broken>> {
    let start = start_of(bytes)?;
    let page = |most| Far {
        most,
        budget: PAGE_BYTES,
        keep: true,
    };
    let Some(after) = after else {
        let read = rows_from(bytes, start, separator, page(TABLE_PAGE + 1))?;
        return Ok(read.map(|read| {
            let mut rows = read.rows.into_iter();
            Page {
                head: rows.next().unwrap_or_default(),
                rows: rows.collect(),
                next: read.next,
            }
        }));
    };
    let first = Far {
        most: 1,
        budget: u64::MAX,
        keep: true,
    };
    let head = match rows_from(bytes, start, separator, first)? {
        Ok(read) => read.rows.into_iter().next().unwrap_or_default(),
        Err(broken) => return Ok(Err(broken)),
    };
    let read = rows_from(bytes, after, separator, page(TABLE_PAGE))?;
    Ok(read.map(|read| Page {
        head,
        rows: read.rows,
        next: read.next,
    }))
}

/// How many rows a table has past its head, read to its end a piece at a time; or the line it stops reading as one.
pub fn count_in(bytes: &mut dyn TableBytes, separator: u8) -> io::Result<Result<usize, Broken>> {
    let start = start_of(bytes)?;
    let all = Far {
        most: usize::MAX,
        budget: u64::MAX,
        keep: false,
    };
    let read = rows_from(bytes, start, separator, all)?;
    Ok(read.map(|read| read.count.saturating_sub(1)))
}
