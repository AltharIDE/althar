//! The files a model reads and writes. Each is found through its links before anything is asked about it, and one is
//! written whole or not at all: beside itself, then in its place.

use std::fs::{File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::Path;

use althar_kit::js;
use tokio_util::sync::CancellationToken;

use super::super::Failed;
use super::node_error::{on_path, said};
use super::{LIMIT, bounded};
use crate::paths::{basename, dirname, join, normalize};
use crate::processes::clean_up;
use crate::programs::packages::real_or;
use crate::system::System;

/// The longest file that is edited, in bytes, and the longest that is written, in JavaScript's units.
const LONGEST: usize = 4_000_000;

/// How many of a folder's names are listed.
const LISTED: usize = 1000;

fn too_large() -> Failed {
    Failed::new("This file is too large for a single edit.")
}

/// `path.resolve(cwd, input)`.
fn resolved(cwd: &str, input: &str) -> String {
    let system = System::here();
    let path = Path::new(cwd).join(input);
    let path = normalize(system, &path.to_string_lossy());
    let slashes: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let trimmed = path.trim_end_matches(slashes);
    // A root keeps its slash.
    if trimmed.len() < path.len() && dirname(system, &path) == path {
        path
    } else {
        trimmed.to_owned()
    }
}

/// Where a path leads once its links are followed: for a file still to be made, those of the folders it is to be in. Asked
/// before anything is allowed, so what is allowed is where it is.
pub fn native_path(cwd: &str, input: &str) -> Result<String, Failed> {
    let path = resolved(cwd, input);
    match real_or(Path::new(&path)) {
        Ok(real) => Ok(real.to_string_lossy().into_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let system = System::here();
            let folder = dirname(system, &path);
            if folder == path {
                // A drive that isn't there.
                return Err(on_path(&error, "realpath", &path));
            }
            let folder = native_path(cwd, &folder)?;
            Ok(join(system, &[&folder, basename(system, &path)]))
        }
        Err(error) => Err(on_path(&error, "realpath", &path)),
    }
}

/// Opens a file to read, never waiting for whoever writes to a pipe.
fn opened(path: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed());
    }
    options.open(path)
}

fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<usize> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::read_at(file, buffer, offset);
    #[cfg(windows)]
    return std::os::windows::fs::FileExt::seek_read(file, buffer, offset);
}

/// Bytes of a file from one place on, at most so many.
pub(in crate::native) fn piece(path: &str, offset: u64, length: usize) -> Result<Vec<u8>, Failed> {
    let file = opened(path).map_err(|error| on_path(&error, "open", path))?;
    let mut buffer = vec![0; length];
    let read = read_at(&file, &mut buffer, offset).map_err(|error| said(&error, "read", ""))?;
    buffer.truncate(read);
    Ok(buffer)
}

/// Reads a piece of a file.
pub fn read(path: &str, offset: u64, length: usize) -> Result<String, Failed> {
    let bytes = piece(path, offset, length.clamp(1, LIMIT))?;
    if bytes.contains(&0) {
        return Err(Failed::new(
            "This file contains binary data; use an image or artifact tool.",
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The names in a folder and whether each is a folder itself, in the order Node lists them.
pub(in crate::native) fn listed(path: &str) -> Result<Vec<(String, bool)>, Failed> {
    let failed = |error: io::Error| on_path(&error, "scandir", path);
    let mut names = Vec::new();
    for entry in std::fs::read_dir(path).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        names.push((entry.file_name(), folder));
    }
    names.sort_unstable_by(|(a, _), (b, _)| a.as_encoded_bytes().cmp(b.as_encoded_bytes()));
    let names = names.into_iter();
    let names = names.map(|(name, folder)| (name.to_string_lossy().into_owned(), folder));
    Ok(names.collect())
}

/// Lists a folder.
pub fn list(path: &str) -> Result<String, Failed> {
    let names = listed(path)?.into_iter().take(LISTED);
    let names = names.map(|(name, folder)| name + if folder { "/" } else { "" });
    Ok(bounded(names.collect::<Vec<_>>().join("\n")))
}

/// Writes a file whole or not at all, with the mode it has. Told to stop before it is in its place, it leaves nothing.
pub fn write(path: &str, content: &str, signal: &CancellationToken) -> Result<(), Failed> {
    let stopped = || Failed::new("The turn was stopped.");
    if signal.is_cancelled() {
        return Err(stopped());
    }
    if content.len() > LONGEST && js::length(content) > LONGEST {
        return Err(too_large());
    }
    let system = System::here();
    let folder = dirname(system, path);
    let temporary = join(
        system,
        &[&folder, &format!(".althar-{}.tmp", super::random_id()?)],
    );
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
        let mode = std::fs::metadata(path).map_or(0o666, |found| found.mode() & 0o777);
        options.mode(mode);
    }
    std::fs::create_dir_all(&folder).map_err(|error| on_path(&error, "mkdir", &folder))?;
    let written = (|| {
        let mut file = options
            .open(&temporary)
            .map_err(|error| on_path(&error, "open", &temporary))?;
        let wrote = file.write_all(content.as_bytes());
        wrote.map_err(|error| said(&error, "write", ""))?;
        // Closed before it is moved: Windows moves no open file.
        drop(file);
        if signal.is_cancelled() {
            return Err(stopped());
        }
        std::fs::rename(&temporary, path)
            .map_err(|error| said(&error, "rename", &format!(" '{temporary}' -> '{path}'")))
    })();
    if written.is_err() {
        clean_up(Path::new(&temporary), "a native agent’s temporary edit");
    }
    written
}

/// What is in a file, to edit it.
pub fn whole(path: &str) -> Result<String, Failed> {
    let found = std::fs::metadata(path).map_err(|error| on_path(&error, "stat", path))?;
    if found.len() > LONGEST as u64 {
        return Err(too_large());
    }
    let file = opened(path).map_err(|error| on_path(&error, "open", path))?;
    let mut bytes = Vec::new();
    let read = file.take(LONGEST as u64 + 1).read_to_end(&mut bytes);
    read.map_err(|error| said(&error, "read", ""))?;
    if bytes.len() > LONGEST {
        return Err(too_large());
    }
    // Read any other way, what isn't text would be written back as something else.
    String::from_utf8(bytes)
        .map_err(|_| Failed::new("This file isn’t UTF-8 text, so it can’t be edited here."))
}

/// A text with its one occurrence of another replaced.
pub fn replaced(before: &str, old: &str, new: &str) -> Result<String, Failed> {
    match before.split_once(old) {
        Some((head, tail)) if !old.is_empty() && !tail.contains(old) => {
            Ok([head, new, tail].concat())
        }
        _ => Err(Failed::new(
            "The text must match exactly one place. Read the file again.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_stopped_or_refused_leaves_the_file_and_nothing_beside_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.txt");
        std::fs::write(&path, "before").expect("a file");
        let path = path.to_string_lossy();
        let stopped = CancellationToken::new();
        stopped.cancel();
        assert!(write(&path, "after", &stopped).is_err());
        let large = "é".repeat(LONGEST + 1);
        let refused = write(&path, &large, &CancellationToken::new());
        assert_eq!(refused, Err(too_large()));
        assert_eq!(whole(&path).as_deref(), Ok("before"));
        assert_eq!(
            listed(&folder.path().to_string_lossy()).map(|all| all.len()),
            Ok(1)
        );
        write(
            &path,
            large.strip_suffix('é').expect("it ends so"),
            &CancellationToken::new(),
        )
        .expect("as long as it may be");
        assert_eq!(whole(&path), Err(too_large()));
    }
}
