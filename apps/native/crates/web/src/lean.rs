//! CEF's library on Linux without its symbols: as downloaded it is 1.4 GB, four fifths of it for a debugger alone, after the
//! last of what a program loads. It is written up to there as it is unpacked, so the rest never takes the person's disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// As much of the file's start as says what it is and what of it is loaded.
const HEAD: usize = 64 * 1024;

fn number<const N: usize>(head: &[u8], at: usize) -> Option<u64> {
    let bytes = head.get(at..at + N)?;
    Some((bytes.iter().rev()).fold(0, |all, byte| all << 8 | u64::from(*byte)))
}

/// Where what is loaded of a library ends in its file, by its program headers; none for what isn't a 64-bit ELF one.
fn loaded_until(head: &[u8]) -> Option<u64> {
    // Magic, 64 bits, little endian.
    if head.get(..6)? != b"\x7fELF\x02\x01" {
        return None;
    }
    let headers = usize::try_from(number::<8>(head, 32)?).ok()?;
    let (size, count) = (
        number::<2>(head, 54)? as usize,
        number::<2>(head, 56)? as usize,
    );
    if size < 56 || count == 0 {
        return None;
    }
    let mut end = (headers + size * count) as u64;
    for at in (0..count).map(|index| headers + size * index) {
        end = end.max(number::<8>(head, at + 8)?.checked_add(number::<8>(head, at + 32)?)?);
    }
    Some(end)
}

/// Writes the library `from` at `to`, without what no program loads. What it can't read as a library is written whole.
pub fn unpack(from: &mut impl Read, to: &Path) -> io::Result<()> {
    let mut head = Vec::with_capacity(HEAD);
    from.by_ref().take(HEAD as u64).read_to_end(&mut head)?;
    let mut file = made(to)?;
    let Some(end) = loaded_until(&head).filter(|end| *end >= head.len() as u64) else {
        file.write_all(&head)?;
        io::copy(from, &mut file)?;
        return Ok(());
    };
    file.write_all(&head)?;
    let rest = end - head.len() as u64;
    if io::copy(&mut from.take(rest), &mut file)? < rest {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    // The table of its sections was in what is left out, and only a linker or a debugger reads it.
    file.seek(SeekFrom::Start(40))?;
    file.write_all(&[0; 8])?;
    file.seek(SeekFrom::Start(60))?;
    file.write_all(&[0; 4])
}

fn made(to: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    options.open(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library of one segment that ends at `end`, with symbols after it.
    fn library(end: usize) -> Vec<u8> {
        let mut file = vec![7; end + 5000];
        file[..64].fill(0);
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        file[32] = 64;
        file[40..48].fill(9);
        file[54] = 56;
        file[56] = 1;
        file[60..64].fill(9);
        file[64..120].fill(0);
        file[64 + 32..64 + 40].copy_from_slice(&(end as u64).to_le_bytes());
        file
    }

    #[test]
    fn a_library_is_written_as_far_as_it_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("libcef.so");
        let whole = library(HEAD + 1234);
        unpack(&mut whole.as_slice(), &to).unwrap();
        let written = std::fs::read(&to).unwrap();
        assert_eq!(written.len(), HEAD + 1234);
        assert_eq!(
            (&written[40..48], &written[60..64]),
            (&[0; 8][..], &[0; 4][..])
        );
        assert_eq!(written[64..], whole[64..HEAD + 1234]);
        // Cut short, it isn't taken for whole.
        assert!(unpack(&mut &whole[..HEAD + 10], &to).is_err());
        // Anything else is written as it is.
        unpack(&mut &b"not a library"[..], &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"not a library");
    }
}
