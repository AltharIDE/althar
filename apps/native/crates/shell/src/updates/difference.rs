//! An update brought down by its difference from what is here (electron-updater's differential download): a release's
//! file is told in blocks, cut where its bytes say, by a map electron-builder makes beside it (`…-setup.exe.blockmap`, a
//! Mac's `….zip.blockmap`) or at an AppImage's own end. The blocks the file here has too are copied from it, and only the
//! rest are asked for, as ranges.
//!
//! Strict: a map that doesn't add up, a server that answers a range with anything but that range, or bytes whose
//! SHA-512 isn't the feed's is an error, and the caller brings the whole file down instead. Nothing here is trusted that
//! the whole file's digest doesn't hold to in the end.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use ureq::ResponseExt as _;

use super::feed::FeedFile;
use crate::net;

/// How long a request for a range has, whole: past it the difference is given up on.
const RANGE_WITHIN: Duration = Duration::from_secs(10 * 60);
/// The most asked for at once, and the largest map read.
const RANGE: u64 = 8 * 1024 * 1024;
const LARGEST_MAP: u64 = 16 * 1024 * 1024;
/// Blocks kept that are fewer bytes than this between two fetched are fetched with them: a request costs more.
const GAP: u64 = 16 * 1024;

/// The file here an update is told from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    /// An AppImage, whose map is at its own end.
    Within(PathBuf),
    /// A file whose map is kept beside it, or was published beside its release's.
    Beside { file: PathBuf, map: PathBuf },
}

/// A file told in blocks: each one's digest, and how many bytes it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockMap(Vec<(String, u64)>);

#[derive(Deserialize)]
struct Written {
    files: Vec<WrittenFile>,
}

#[derive(Deserialize)]
struct WrittenFile {
    #[serde(default)]
    offset: u64,
    checksums: Vec<String>,
    sizes: Vec<u64>,
}

impl BlockMap {
    /// The map in electron-builder's JSON; none where it isn't one of a single file from its start.
    fn of(json: &[u8]) -> Option<BlockMap> {
        let written: Written = serde_json::from_slice(json).ok()?;
        let [file] = <[WrittenFile; 1]>::try_from(written.files).ok()?;
        if file.offset != 0
            || file.checksums.len() != file.sizes.len()
            || file.sizes.contains(&0)
            || file.checksums.is_empty()
        {
            return None;
        }
        let map = BlockMap(file.checksums.into_iter().zip(file.sizes).collect());
        map.size().map(|_| map)
    }

    /// The bytes it tells of, together; none where they are more than there can be.
    fn size(&self) -> Option<u64> {
        (self.0.iter()).try_fold(0u64, |all, (_, size)| all.checked_add(*size))
    }
}

fn inflated(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut json = Vec::new();
    (reader.take(LARGEST_MAP).read_to_end(&mut json)).map_err(said)?;
    Ok(json)
}

/// A map published beside its file, or kept: gzip.
fn beside(bytes: &[u8]) -> Result<BlockMap, String> {
    BlockMap::of(&inflated(flate2::read::GzDecoder::new(bytes))?)
        .ok_or_else(|| "a map that isn't one".to_owned())
}

/// A map at an AppImage's end: deflated, and then how long it is.
fn within(bytes: &[u8]) -> Result<BlockMap, String> {
    BlockMap::of(&inflated(flate2::read::DeflateDecoder::new(bytes))?)
        .ok_or_else(|| "a map that isn't one".to_owned())
}

/// Where bytes of the new file come from, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// As many of the file here, from there.
    Copy { from: u64, size: u64 },
    /// As many of the new file's own, from there.
    Fetch { from: u64, size: u64 },
}

/// How the new file is put together from the one here: neighbours as one step, and a few bytes kept between two fetched
/// fetched too.
fn plan(old: &BlockMap, new: &BlockMap) -> Vec<Step> {
    let mut here: HashMap<(&str, u64), u64> = HashMap::new();
    let mut at = 0;
    for (digest, size) in &old.0 {
        here.entry((digest, *size)).or_insert(at);
        at += size;
    }
    let mut steps: Vec<Step> = Vec::new();
    let mut at = 0;
    for (digest, size) in &new.0 {
        let next = match here.get(&(digest.as_str(), *size)) {
            Some(from) => Step::Copy {
                from: *from,
                size: *size,
            },
            None => Step::Fetch {
                from: at,
                size: *size,
            },
        };
        at += size;
        match (steps.last_mut(), next) {
            (
                Some(Step::Copy { from, size }),
                Step::Copy {
                    from: more,
                    size: by,
                },
            ) if *from + *size == more => {
                *size += by;
            }
            (Some(Step::Fetch { size, .. }), Step::Fetch { size: by, .. }) => *size += by,
            _ => steps.push(next),
        }
    }
    let mut joined: Vec<Step> = Vec::new();
    let mut rest = steps.into_iter().peekable();
    while let Some(step) = rest.next() {
        let last = joined.last_mut();
        match (last, step) {
            (Some(Step::Fetch { size, .. }), Step::Copy { size: kept, .. })
                if kept < GAP && matches!(rest.peek(), Some(Step::Fetch { .. })) =>
            {
                *size += kept;
            }
            (Some(Step::Fetch { size, .. }), Step::Fetch { size: by, .. }) => *size += by,
            _ => joined.push(step),
        }
    }
    joined
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A release's file, asked for in ranges: where it was sent on to is asked from then on.
struct Remote {
    agent: ureq::Agent,
    at: String,
    size: u64,
    fetched: u64,
}

impl Remote {
    fn new(url: &str, size: u64) -> Remote {
        Remote {
            agent: net::agent_for(url, Some(RANGE_WITHIN)),
            at: url.to_owned(),
            size,
            fetched: 0,
        }
    }

    /// Hands on `size` bytes from `from`, or fails where the server gives anything but those.
    fn range(
        &mut self,
        from: u64,
        size: u64,
        mut into: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let last = from + size - 1;
        let answer = (self.agent.get(&self.at))
            .header("Range", format!("bytes={from}-{last}"))
            // As it lies there: the range is of these very bytes.
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|error| net::why(&error))?;
        let gives = answer.headers().get("Content-Range");
        let gives = gives.and_then(|value| value.to_str().ok());
        let wanted = format!("bytes {from}-{last}/{}", self.size);
        if answer.status().as_u16() != 206 || gives != Some(wanted.as_str()) {
            return Err(format!(
                "the server gave no range ({}, {})",
                answer.status(),
                gives.unwrap_or("none")
            ));
        }
        let sent_on = answer.get_uri().to_string();
        let mut body = answer.into_body().into_reader();
        let mut left = size;
        let mut piece = vec![0; 256 * 1024];
        while left > 0 {
            let most = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let read = body.read(&mut piece[..most]).map_err(said)?;
            if read == 0 {
                return Err(format!("the connection ended {left} bytes early"));
            }
            into(&piece[..read])?;
            left -= read as u64;
            self.fetched += read as u64;
        }
        // Read to its end, the connection is kept for the next.
        if body.read(&mut piece[..1]).map_err(said)? != 0 {
            return Err("the server gave more than the range".to_owned());
        }
        if sent_on != self.at {
            self.agent = net::agent_for(&sent_on, Some(RANGE_WITHIN));
            self.at = sent_on;
        }
        Ok(())
    }

    fn bytes(&mut self, from: u64, size: u64) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        self.range(from, size, |piece| {
            bytes.extend_from_slice(piece);
            Ok(())
        })?;
        Ok(bytes)
    }
}

/// A map published beside a file.
fn published(url: &str) -> Result<Vec<u8>, String> {
    let answer = net::agent_for(url, Some(net::QUICK))
        .get(url)
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|error| net::why(&error))?;
    let mut bytes = Vec::new();
    let mut body = answer.into_body().into_reader().take(LARGEST_MAP + 1);
    body.read_to_end(&mut bytes).map_err(said)?;
    if bytes.len() as u64 > LARGEST_MAP {
        return Err("a map larger than one is".to_owned());
    }
    Ok(bytes)
}

/// The end of an AppImage, its map and how long that is; and the map's own bytes in it.
fn end_of(remote: &mut Remote, said_size: Option<u64>) -> Result<(Vec<u8>, BlockMap), String> {
    let size = remote.size;
    let short = || "too short to hold a map".to_owned();
    let long = match said_size {
        Some(long) => long,
        None => {
            let last = remote.bytes(size.checked_sub(4).ok_or_else(short)?, 4)?;
            u64::from(u32::from_be_bytes([last[0], last[1], last[2], last[3]]))
        }
    };
    let whole = long + 4;
    if long == 0 || long > LARGEST_MAP || whole >= size {
        return Err(short());
    }
    let end = remote.bytes(size - whole, whole)?;
    let map = within(&end[..end.len() - 4])?;
    Ok((end, map))
}

/// The map at the end of an AppImage here.
fn end_here(file: &mut File, size: u64) -> Result<BlockMap, String> {
    let mut long = [0; 4];
    file.seek(SeekFrom::End(-4)).map_err(said)?;
    file.read_exact(&mut long).map_err(said)?;
    let long = u64::from(u32::from_be_bytes(long));
    if long == 0 || long > LARGEST_MAP || long + 4 >= size {
        return Err("the app here has no map".to_owned());
    }
    file.seek(SeekFrom::Start(size - 4 - long)).map_err(said)?;
    let mut bytes = vec![0; long as usize];
    file.read_exact(&mut bytes).map_err(said)?;
    let map = within(&bytes)?;
    match map.size() == Some(size - 4 - long) {
        true => Ok(map),
        false => Err("the app here isn't what its map says".to_owned()),
    }
}

/// What came of a difference.
#[derive(Debug)]
pub struct Came {
    /// How many bytes were asked for.
    pub fetched: u64,
    /// The new file's map as it was published, to keep beside the file.
    pub map: Option<Vec<u8>>,
}

/// What an update is told by: where its file is, what the feed says of it, and the versions it goes from and to.
pub struct Wanted<'a> {
    pub url: &'a str,
    pub file: &'a FeedFile,
    pub from: &'a str,
    pub to: &'a str,
}

/// Puts the update's file together at `out` from `base` and what of it is new; why not, where it can't be done or what
/// came of it isn't what the feed says.
pub fn download(wanted: &Wanted, base: &Base, out: &Path) -> Result<Came, String> {
    let size = (wanted.file.size).ok_or("the feed doesn't say how large it is")?;
    let mut remote = Remote::new(wanted.url, size);
    let (Base::Within(path) | Base::Beside { file: path, .. }) = base;
    let mut here = File::open(path).map_err(|error| format!("nothing to tell it from: {error}"))?;
    let here_size = here.metadata().map_err(said)?.len();

    let (old, new, end, map) = match base {
        Base::Within(_) => {
            let old = end_here(&mut here, here_size)?;
            let (end, new) = end_of(&mut remote, wanted.file.block_map_size)?;
            (old, new, end, None)
        }
        Base::Beside { map: kept, .. } => {
            let bytes = published(&format!("{}.blockmap", wanted.url))?;
            let new = beside(&bytes)?;
            let fits = |map: &BlockMap| map.size() == Some(here_size);
            // The one kept beside the file, where it is that file's; else the one its own release was published with.
            let kept = (std::fs::read(kept).ok())
                .and_then(|bytes| beside(&bytes).ok())
                .filter(fits);
            let old = match kept {
                Some(map) => map,
                None => {
                    let url = wanted.url.replace(wanted.to, wanted.from);
                    beside(&published(&format!("{url}.blockmap"))?)?
                }
            };
            if !fits(&old) {
                return Err("the file here isn't what its map says".to_owned());
            }
            (old, new, Vec::new(), Some(bytes))
        }
    };
    if new
        .size()
        .and_then(|told| told.checked_add(end.len() as u64))
        != Some(size)
    {
        return Err("the update isn't what its map says".to_owned());
    }
    let steps = plan(&old, &new);
    if !steps.iter().any(|step| matches!(step, Step::Copy { .. })) {
        return Err("nothing of it is here".to_owned());
    }

    let mut written = File::create(out).map_err(said)?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA512);
    let mut write = |bytes: &[u8]| {
        digest.update(bytes);
        written.write_all(bytes).map_err(said)
    };
    let mut piece = vec![0; 256 * 1024];
    for step in steps {
        match step {
            Step::Copy { from, size } => {
                here.seek(SeekFrom::Start(from)).map_err(said)?;
                let mut left = size;
                while left > 0 {
                    let most = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    here.read_exact(&mut piece[..most]).map_err(said)?;
                    write(&piece[..most])?;
                    left -= most as u64;
                }
            }
            Step::Fetch { mut from, mut size } => {
                while size > 0 {
                    let most = size.min(RANGE);
                    remote.range(from, most, &mut write)?;
                    from += most;
                    size -= most;
                }
            }
        }
    }
    write(&end)?;
    written.sync_all().map_err(said)?;
    use base64::Engine as _;
    let got = base64::engine::general_purpose::STANDARD.encode(digest.finish().as_ref());
    if got != wanted.file.sha512 {
        return Err("what came of the difference isn't the update".to_owned());
    }
    Ok(Came {
        fetched: remote.fetched,
        map,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(blocks: &[(&str, u64)]) -> BlockMap {
        BlockMap(
            (blocks.iter())
                .map(|(digest, size)| ((*digest).to_owned(), *size))
                .collect(),
        )
    }

    const BIG: u64 = GAP * 2;

    #[test]
    fn copies_what_is_here_wherever_it_lies_and_fetches_the_rest_neighbours_as_one() {
        let old = map(&[("a", BIG), ("b", BIG), ("c", BIG)]);
        let new = map(&[
            ("a", BIG),
            ("b", BIG),
            ("x", 10),
            ("y", 20),
            ("c", BIG),
            ("a", BIG),
        ]);
        assert_eq!(
            plan(&old, &new),
            [
                Step::Copy {
                    from: 0,
                    size: BIG * 2
                },
                Step::Fetch {
                    from: BIG * 2,
                    size: 30
                },
                Step::Copy {
                    from: BIG * 2,
                    size: BIG
                },
                Step::Copy { from: 0, size: BIG },
            ]
        );
        // The same digest of another length is another block.
        let other = map(&[("a", 5)]);
        assert_eq!(plan(&old, &other), [Step::Fetch { from: 0, size: 5 }]);
    }

    #[test]
    fn fetches_the_few_bytes_between_two_it_fetches() {
        let old = map(&[("a", 100), ("b", BIG)]);
        let new = map(&[
            ("x", 10),
            ("a", 100),
            ("y", 10),
            ("b", BIG),
            ("z", 1),
            ("a", 100),
        ]);
        assert_eq!(
            plan(&old, &new),
            [
                Step::Fetch { from: 0, size: 120 },
                Step::Copy {
                    from: 100,
                    size: BIG
                },
                Step::Fetch {
                    from: 120 + BIG,
                    size: 1
                },
                Step::Copy { from: 0, size: 100 },
            ]
        );
    }

    #[test]
    fn reads_only_a_map_that_adds_up() {
        let read = |json: &str| BlockMap::of(json.as_bytes());
        assert_eq!(
            read(
                r#"{"version":"2","files":[{"name":"file","offset":0,"checksums":["a","b"],"sizes":[3,4]}]}"#
            ),
            Some(map(&[("a", 3), ("b", 4)]))
        );
        for wrong in [
            "{}",
            r#"{"files":[]}"#,
            r#"{"files":[{"checksums":["a"],"sizes":[]}]}"#,
            r#"{"files":[{"checksums":["a"],"sizes":[0]}]}"#,
            r#"{"files":[{"checksums":["a"],"sizes":[-1]}]}"#,
            r#"{"files":[{"offset":4,"checksums":["a"],"sizes":[1]}]}"#,
            r#"{"files":[{"checksums":["a","b"],"sizes":[18446744073709551615,1]}]}"#,
        ] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
