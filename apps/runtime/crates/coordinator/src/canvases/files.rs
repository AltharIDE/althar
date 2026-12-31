//! A canvas's working copies on disk (ADR-104; packages/runtime/src/coordinator/canvases/canvasFiles.ts): the files an agent
//! edits with its own tools, in `.althar/canvases/<name>/` in the folder it starts from, which git ignores. Read whole to
//! publish, without following a link or leaving the copy; compared with what was put there, to tell an edit; and written, a
//! version's files, into a folder of their own, never over a copy with edits in it. All of it waits on the disk.

use std::collections::HashMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use althar_agents::processes::{clean_up, remove_fully};
use althar_record::json::sha256_hex_of;
use althar_rt_store::Artifacts;

use super::boards::BOARDS_ENTRY;
use super::kinds::{BYTES, FILE, FILES, FOLDER, Manifest, in_order, is_reserved};
use super::random_id;

/// A file of a copy, as read to publish: its path in the canvas, with `/`, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A path inside a folder, by its names.
pub(super) fn within(folder: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(folder.to_owned(), |at, part| at.join(part))
}

/// The folder an agent's working copies are in, made where it isn't, with the `.gitignore` that keeps them out of git.
pub fn canvases_in(root: &Path) -> io::Result<PathBuf> {
    let folder = within(root, FOLDER);
    fs::create_dir_all(&folder)?;
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        fs::write(ignore, "*\n")?;
    }
    Ok(folder)
}

const MB: u64 = 1024 * 1024;

fn looked_at(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Reads every file of a copy, in path order: links aren't followed, Althar's own paths are refused, and the limits hold.
/// Why it can't be published is in words for the agent.
pub fn read_copy(folder: &Path) -> io::Result<Result<Vec<CopyFile>, String>> {
    let Some(top) = looked_at(folder)? else {
        return Ok(Err("There is nothing there yet.".to_owned()));
    };
    if !top.is_dir() {
        return Ok(Err(
            "It is not a folder of its own: a link or a file is in its place.".to_owned(),
        ));
    }
    let mut files: Vec<CopyFile> = Vec::new();
    let mut bytes = 0;
    let mut folders = vec![(folder.to_owned(), String::new())];
    while let Some((at, before)) = folders.pop() {
        let mut names = Vec::new();
        for entry in fs::read_dir(&at)? {
            names.push(entry?.file_name());
        }
        names.sort_by(|one, other| in_order(&one.to_string_lossy(), &other.to_string_lossy()));
        for name in names {
            let inside = at.join(&name);
            let path = format!("{before}{}", name.to_string_lossy());
            let Some(found) = looked_at(&inside)? else {
                continue;
            };
            // A link could lead out of the copy: it isn't followed, and the agent hears so.
            if found.is_symlink() {
                return Ok(Err(format!(
                    "{path} is a link. A canvas holds its own files; copy what it links to instead."
                )));
            }
            if is_reserved(&path) {
                return Ok(Err(format!(
                    "{path} is Althar's own: nothing in a canvas can be under .althar/."
                )));
            }
            if found.is_dir() {
                folders.push((inside, format!("{path}/")));
                continue;
            }
            if !found.is_file() {
                continue;
            }
            if found.len() > FILE {
                return Ok(Err(format!(
                    "{path} is {} MB; a file can be at most {} MB.",
                    found.len().div_ceil(MB),
                    FILE / MB
                )));
            }
            bytes += found.len();
            if bytes > BYTES {
                let most = BYTES / MB;
                return Ok(Err(format!(
                    "It holds more than {most} MB; a version can be at most that."
                )));
            }
            if files.len() + 1 > FILES {
                return Ok(Err(
                    "It holds more than 2,000 files; a version can hold at most that many."
                        .to_owned(),
                ));
            }
            files.push(CopyFile {
                path,
                bytes: fs::read(&inside)?,
            });
        }
    }
    if files.is_empty() {
        return Ok(Err("It has no files in it.".to_owned()));
    }
    files.sort_by(|one, other| in_order(&one.path, &other.path));
    Ok(Ok(files))
}

/// The entry a copy is drawn from where the agent names none: the latest version's, the one file, or an index or README.
pub fn entry_among(files: &[CopyFile], latest: Option<&str>) -> Option<String> {
    let there = |path: &str| files.iter().any(|file| file.path == path);
    if let Some(latest) = latest.filter(|latest| there(latest)) {
        return Some(latest.to_owned());
    }
    if let [only] = files {
        return Some(only.path.clone());
    }
    let usual = [
        BOARDS_ENTRY,
        "index.html",
        "index.htm",
        "index.md",
        "README.md",
        "index.mmd",
        "index.svg",
    ];
    usual
        .into_iter()
        .find(|usual| there(usual))
        .map(str::to_owned)
}

/// A version's manifest and exact bytes, as kept in the artifact store; none where any of it isn't there.
pub fn version_files(artifacts: &Artifacts, digest: &str) -> Option<(Manifest, Vec<CopyFile>)> {
    let manifest = Manifest::read(&artifacts.read(digest)?)?;
    let file = |file: &super::kinds::File| {
        Some(CopyFile {
            path: file.path.clone(),
            bytes: artifacts.read(&file.sha256)?,
        })
    };
    let files = manifest.files.iter().map(file).collect::<Option<_>>()?;
    Some((manifest, files))
}

/// Whether a copy holds exactly a manifest's files, unchanged: nothing added, taken away or edited since it was put there.
pub fn holds_only(folder: &Path, manifest: &Manifest) -> io::Result<bool> {
    let Ok(files) = read_copy(folder)? else {
        return Ok(false);
    };
    let wanted = manifest.files.iter();
    let wanted: HashMap<&str, &str> = wanted
        .map(|file| (file.path.as_str(), file.sha256.as_str()))
        .collect();
    let same = |file: &CopyFile| {
        let wanted = wanted.get(file.path.as_str());
        wanted.is_some_and(|wanted| *wanted == sha256_hex_of(&file.bytes))
    };
    Ok(files.len() == manifest.files.len() && files.iter().all(same))
}

/// Writes a version's files as a copy at `folder`, replacing what is there: written aside first, then put in its place, so a
/// copy is never half one version and half another. Only for a folder that isn't there, or holds nothing but a version put
/// there before.
pub fn write_copy(folder: &Path, files: &[CopyFile]) -> io::Result<()> {
    let mut aside = folder.as_os_str().to_owned();
    aside.push(format!(".{}.incoming", random_id()?));
    let aside = PathBuf::from(aside);
    let writing = || {
        for file in files {
            let target = within(&aside, &file.path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(target, &file.bytes)?;
        }
        fs::create_dir_all(&aside)?;
        remove_fully(folder).map_err(|failed| io::Error::other(failed.reason))?;
        fs::rename(&aside, folder)
    };
    let written = writing();
    clean_up(&aside, "a canvas's copy written aside");
    written
}

/// Where a version goes beside an edited copy: `<name>@<n>`, or the next free `<name>@<n>-2`, `-3`, where that is taken by
/// something that isn't the version as it was put there (`is_version`); and whether that is it, there already.
pub fn aside_for(
    root: &Path,
    name: &str,
    version: i64,
    is_version: impl Fn(&str) -> bool,
) -> (String, bool) {
    let mut n = 1;
    loop {
        let path = aside_named(name, version, n);
        if !root.join(&path).exists() {
            return (path, false);
        }
        if is_version(&path) {
            return (path, true);
        }
        n += 1;
    }
}

/// The `n`th place beside a copy a version can go.
pub fn aside_named(name: &str, version: i64, n: u32) -> String {
    match n {
        1 => format!("{name}@{version}"),
        n => format!("{name}@{version}-{n}"),
    }
}
