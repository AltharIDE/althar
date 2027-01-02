//! A bzip2 archive unpacked on several of the computer's cores. Its blocks, of 900 kB each, are packed one by one, so each
//! can be unpacked apart, which `bzip2` itself doesn't do: CEF's archive is most of a minute of one core, and what needs
//! the engine the first time waits for it. A block starts at any bit, after 48 bits that say so. Those bits could come up
//! inside one by chance, about once in a hundred thousand archives: it then fails its checksum, and the archive is refused.

use std::fs::File;
use std::io::{self, Read};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

/// What a block starts with, and what the last one is followed by.
const BLOCK: u64 = 0x3141_5926_5359;
const END: u64 = 0x1772_4538_5090;
const MARK: u64 = (1 << 48) - 1;

/// As many cores as unpack it: one is left for the person.
const MOST: usize = 8;

/// More than a block takes packed, however badly it packs.
const LONGEST: usize = 2 << 20;

type Unpacked = io::Result<Vec<u8>>;

/// A block still packed, and where it goes once it isn't.
struct Work {
    packed: Vec<u8>,
    to: SyncSender<Unpacked>,
}

/// A block on its way, in its place among the others, and how much of the archive has been read with it.
struct Coming {
    until: u64,
    block: Receiver<Unpacked>,
}

/// The archive's bytes, unpacked.
pub struct Blocks<'a> {
    /// None once it is dropped, which ends the threads.
    coming: Option<Receiver<io::Result<Coming>>>,
    threads: Vec<JoinHandle<()>>,
    block: io::Cursor<Vec<u8>>,
    /// Told how much of the archive is unpacked, at each block.
    told: &'a mut dyn FnMut(u64),
}

impl<'a> Blocks<'a> {
    pub fn of(archive: File, told: &'a mut dyn FnMut(u64)) -> Self {
        let cores = thread::available_parallelism().map_or(1, usize::from);
        let workers = cores.saturating_sub(1).clamp(1, MOST);
        let (queue, coming) = sync_channel(workers * 2);
        let (give, take) = sync_channel::<Work>(workers);
        let take = Arc::new(Mutex::new(take));
        let mut threads: Vec<_> = (0..workers)
            .map(|_| {
                let take = take.clone();
                thread::spawn(move || {
                    loop {
                        let work = take.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok(Work { packed, to }) = work else {
                            return;
                        };
                        let _ = to.send(unpacked(&packed));
                    }
                })
            })
            .collect();
        threads.push(thread::spawn(move || {
            let split = split(archive, |packed, until| {
                let (to, block) = sync_channel(1);
                queue.send(Ok(Coming { until, block })).is_ok()
                    && give.send(Work { packed, to }).is_ok()
            });
            if let Err(error) = split {
                let _ = queue.send(Err(error));
            }
        }));
        Self {
            coming: Some(coming),
            threads,
            block: io::Cursor::default(),
            told,
        }
    }
}

impl Read for Blocks<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            let read = self.block.read(into)?;
            if read > 0 || into.is_empty() {
                return Ok(read);
            }
            let Some(Ok(coming)) = self.coming.as_ref().map(Receiver::recv) else {
                return Ok(0);
            };
            let Coming { until, block } = coming?;
            let block = block.recv().map_err(io::Error::other)??;
            self.block = io::Cursor::new(block);
            (self.told)(until);
        }
    }
}

impl Drop for Blocks<'_> {
    /// Its threads end before the archive is thrown away, which Windows refuses of a file still open.
    fn drop(&mut self) {
        self.coming = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Gives each block of `archive` as an archive of its own, with how many bytes were read by its end, until one is refused.
fn split(mut archive: impl Read, mut give: impl FnMut(Vec<u8>, u64) -> bool) -> io::Result<()> {
    let mut block: Option<Bits> = None;
    let (mut last, mut read, mut ended) = (0u64, 0u64, false);
    let mut buffer = vec![0; 1 << 20];
    loop {
        let got = archive.read(&mut buffer)?;
        if got == 0 {
            break;
        }
        for byte in &buffer[..got] {
            last = last << 8 | u64::from(*byte);
            read += 1;
            if let Some(block) = &mut block {
                block.push(last as u8, 8);
                if block.bytes.len() > LONGEST {
                    return Err(damaged());
                }
            }
            // Whether a mark ends at any of this byte's bits, the first of them first.
            for after in (0..8).rev() {
                let mark = last >> after & MARK;
                if mark != BLOCK && mark != END {
                    continue;
                }
                if let Some(whole) = block.take()
                    && !give(whole.closed(48 + after), read)
                {
                    return Ok(());
                }
                ended = mark == END;
                if mark == BLOCK {
                    let mut starts = Bits::default();
                    starts.push_all(BLOCK, 48);
                    starts.push(last as u8 & ((1u16 << after) - 1) as u8, after);
                    block = Some(starts);
                }
            }
        }
    }
    if ended { Ok(()) } else { Err(damaged()) }
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the archive ends part way")
}

/// Bits written one after another, after the head every bzip2 archive has.
struct Bits {
    bytes: Vec<u8>,
    /// What isn't a whole byte yet, and how many bits of it there are.
    rest: u16,
    over: u32,
}

impl Default for Bits {
    fn default() -> Self {
        Self {
            bytes: b"BZh9".to_vec(),
            rest: 0,
            over: 0,
        }
    }
}

impl Bits {
    /// Adds the last `count` bits of `bits`, eight at most.
    fn push(&mut self, bits: u8, count: u32) {
        self.rest = self.rest << count | u16::from(bits);
        self.over += count;
        if self.over >= 8 {
            self.over -= 8;
            self.bytes.push((self.rest >> self.over) as u8);
            self.rest &= (1 << self.over) - 1;
        }
    }

    fn push_all(&mut self, bits: u64, count: u32) {
        for byte in (0..count / 8).rev() {
            self.push((bits >> (byte * 8)) as u8, 8);
        }
    }

    /// The block without its last `beyond` bits, which are the next one's, closed as an archive of one block is: with the
    /// block's own checksum, which follows its mark.
    fn closed(mut self, beyond: u32) -> Vec<u8> {
        let bits = self.bytes.len() as u32 * 8 + self.over - beyond;
        self.push(0, (8 - self.over) % 8);
        self.bytes.truncate(bits.div_ceil(8) as usize);
        self.over = bits % 8;
        self.rest = 0;
        if self.over > 0 {
            self.rest = u16::from(self.bytes.pop().unwrap_or_default() >> (8 - self.over));
        }
        let sum = self.bytes.get(10..14).and_then(|sum| sum.try_into().ok());
        self.push_all(END, 48);
        self.push_all(u64::from(sum.map_or(0, u32::from_be_bytes)), 32);
        self.push(0, (8 - self.over) % 8);
        self.bytes
    }
}

fn unpacked(packed: &[u8]) -> Unpacked {
    let mut all = Vec::with_capacity(900_000);
    bzip2::read::BzDecoder::new(packed).read_to_end(&mut all)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Bytes that pack badly, then ones that pack to nothing: blocks of every length, at every bit.
    fn plain(length: usize) -> Vec<u8> {
        let mut state = 7u32;
        let mut plain: Vec<u8> = (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8 & 0x3f
            })
            .collect();
        plain.extend(vec![0; length]);
        plain
    }

    fn packed(plain: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        bzip2::read::BzEncoder::new(plain, bzip2::Compression::best())
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    fn read(archive: &[u8]) -> (io::Result<Vec<u8>>, Vec<u64>) {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(archive).unwrap();
        io::Seek::rewind(&mut file).unwrap();
        let mut told = Vec::new();
        let mut say = |until| told.push(until);
        let mut all = Vec::new();
        let done = Blocks::of(file, &mut say).read_to_end(&mut all);
        (done.map(|_| all), told)
    }

    #[test]
    fn what_is_unpacked_in_blocks_is_what_was_packed() {
        for length in [1, 1000, 7_000_003] {
            let plain = plain(length);
            let archive = packed(&plain);
            let (all, told) = read(&archive);
            assert!(all.unwrap() == plain, "{length}");
            assert!(told.is_sorted() && told.last().unwrap() + 16 >= archive.len() as u64);
            assert_eq!(told.len() > 5, length > 1_000_000, "{told:?}");
        }
    }

    #[test]
    fn an_archive_cut_short_or_spoiled_is_refused() {
        let mut archive = packed(&plain(3_000_000));
        assert!(read(&archive[..archive.len() / 2]).0.is_err());
        assert!(read(b"").0.is_err());
        let middle = archive.len() / 2;
        archive[middle] ^= 1;
        assert!(read(&archive).0.is_err());
    }

    #[test]
    fn one_left_part_way_ends_its_threads() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&packed(&plain(9_000_000))).unwrap();
        io::Seek::rewind(&mut file).unwrap();
        let mut say = |_| ();
        let mut first = [0; 10];
        Blocks::of(file, &mut say).read_exact(&mut first).unwrap();
    }
}
