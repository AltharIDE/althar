//! A task's canvases where no repository's checkout carries them (packages/runtime/src/api/workerWorkspace/canvasMirror.ts): above a
//! repository set's repositories, in the folder its lead works in. On a worker that folder is the worker's own, so they travel by
//! themselves, file by file: the workspace's go there as the task's folder opens, and the worker's come back as its lead's tools read
//! them, the workspace's made what the worker's are. All of it waits on the disk.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use althar_kit::js::by_language;
use ring::digest::{SHA256, digest};

use super::copy::{Copied, home_copy_file};
use crate::runs::files::{MOST_FILE, MOST_LISTED, is_file_path};
use crate::runs::received::Part;

/// Where they are, beneath their folder.
pub const CANVASES: &str = ".althar/canvases";

/// Each canvas file by its digest, by its path beneath the folder above its repositories (`.althar/canvases/…`).
pub type Digests = BTreeMap<String, String>;

/// Why one couldn't be kept.
#[derive(Debug, thiserror::Error)]
pub enum NotKept {
    #[error("The worker sent a canvas file the workspace won’t keep: {0}.")]
    Unfit(String),
    #[error("A link stands where a canvas’s folder goes: {0}.")]
    Linked(String),
    #[error("The worker’s copy of a canvas has no room beside the workspace’s: {0}.")]
    NoRoom(String),
    #[error(transparent)]
    System(#[from] io::Error),
}

/// Whether each folder on the way to `path` beneath `root` is a folder, none a link.
fn is_plain_way(root: &Path, path: &str) -> io::Result<bool> {
    let mut at = root.to_owned();
    let (folders, _) = path.rsplit_once('/').unwrap_or_default();
    for piece in folders.split('/').filter(|piece| !piece.is_empty()) {
        at.push(piece);
        match std::fs::symlink_metadata(&at) {
            Ok(found) if !found.is_dir() => return Ok(false),
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// The canvases' files beneath a folder here, each by its path from that folder, never through a link: none where it has more than
/// a worker lists.
fn files(folder: &Path) -> io::Result<Option<Vec<String>>> {
    let mut found = Vec::new();
    Ok(walk(folder, CANVASES, &mut found)?.then_some(found))
}

fn walk(folder: &Path, path: &str, found: &mut Vec<String>) -> io::Result<bool> {
    let listed = match std::fs::read_dir(folder.join(path)) {
        Ok(listed) => listed,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for entry in listed {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push((name, entry.file_type()?));
    }
    entries.sort_by(|(a, _), (b, _)| by_language(a, b));
    for (name, kind) in entries {
        let inner = format!("{path}/{name}");
        if !is_file_path(&inner) {
            continue;
        }
        if kind.is_dir() {
            if !walk(folder, &inner, found)? {
                return Ok(false);
            }
        } else if kind.is_file() {
            if found.len() == MOST_LISTED {
                return Ok(false);
            }
            found.push(inner);
        }
    }
    Ok(true)
}

/// The bytes of each of the workspace's canvas files beneath a folder, to put on its worker: none that can't be read safely.
pub fn read_canvases(folder: &Path) -> io::Result<Vec<(String, Copied)>> {
    let paths = files(folder)?.unwrap_or_default().into_iter();
    let read = paths.filter_map(|path| home_copy_file(folder, &path).map(|file| (path, file)));
    Ok(read.collect())
}

/// The workspace's canvases beneath a folder, each by its digest, as the workspace and its worker agree on them now: what tells later
/// which of the two changed one since.
pub fn canvas_digests(folder: &Path) -> Option<Digests> {
    let paths = files(folder).ok()??.into_iter();
    let read = paths.filter_map(|path| home_copy_file(folder, &path).map(|file| (path, file)));
    Some(read.map(|(path, file)| (path, file.sha256)).collect())
}

fn check(folder: &Path, path: &str, bytes: &[u8]) -> Result<(), NotKept> {
    let is_canvas = path
        .strip_prefix(CANVASES)
        .is_some_and(|rest| rest.starts_with('/'));
    if !is_canvas || !is_file_path(path) || bytes.len() > MOST_FILE {
        return Err(NotKept::Unfit(path.to_owned()));
    }
    if !is_plain_way(folder, path)? {
        let (at, _) = path.rsplit_once('/').unwrap_or_default();
        return Err(NotKept::Linked(at.to_owned()));
    }
    Ok(())
}

/// Writes a canvas file in whole or not at all: beside it first, then in its place.
fn write(folder: &Path, path: &str, bytes: &[u8]) -> io::Result<()> {
    let target = folder.join(path);
    let beside = target.parent().unwrap_or(folder);
    std::fs::create_dir_all(beside)?;
    let mut made = tempfile::Builder::new();
    // As the person's own files are: another of their programs may show it.
    #[cfg(unix)]
    made.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut aside = made.suffix(".part").tempfile_in(beside)?;
    aside.write_all(bytes)?;
    aside.persist(&target).map_err(|error| error.error)?;
    Ok(())
}

/// Where a canvas file the workspace keeps goes beside it, the worker's copy of it: `index.html`, `index.worker.html`.
fn beside(path: &str) -> String {
    let name = path.rfind('/').map_or(0, |at| at + 1);
    match path.rfind('.') {
        Some(dot) if dot > name => format!("{}.worker{}", &path[..dot], &path[dot..]),
        _ => format!("{path}.worker"),
    }
}

/// Brings back the canvases a worker kept through a while away, as it comes back without its run: its copy is from before then, and the
/// workspace's may have moved on since, so this adds and updates, and never removes. A canvas the worker didn't change since the two
/// last agreed stays as the workspace has it; one only the worker changed, or the workspace doesn't have, is taken; one both changed,
/// or any that differs where there's no record of where they agreed, keeps the workspace's, the worker's beside it. The paths of those
/// it put beside.
pub fn bring_canvases(
    folder: &Path,
    came: &[(String, Part)],
    agreed: Option<&Digests>,
) -> Result<Vec<String>, NotKept> {
    let mut put = Vec::new();
    for (path, part) in came {
        let bytes = part.read()?;
        check(folder, path, &bytes)?;
        let there = home_copy_file(folder, path).map(|file| file.sha256);
        let theirs = althar_rt_reach::encoded::hex(digest(&SHA256, &bytes).as_ref());
        let was = agreed.and_then(|agreed| agreed.get(path));
        // The same already; or the worker didn't change it, and what the workspace did since stands.
        if there.as_ref() == Some(&theirs) || was == Some(&theirs) {
            continue;
        }
        // Only the worker changed it, or the workspace has none: taken.
        if there.is_none() || (agreed.is_some() && there.as_ref() == was) {
            write(folder, path, &bytes)?;
            continue;
        }
        let kept = beside(path);
        if !is_file_path(&kept) {
            return Err(NotKept::NoRoom(path.clone()));
        }
        write(folder, &kept, &bytes)?;
        put.push(kept);
    }
    Ok(put)
}

/// Makes the workspace's canvases beneath a folder what the worker's are: each file written where it differs or isn't there, each the
/// worker no longer has removed where all it listed came (`whole`); nothing outside `.althar/canvases`, and never through a link.
pub fn mirror_canvases(
    folder: &Path,
    came: &BTreeMap<String, Vec<u8>>,
    whole: bool,
) -> Result<(), NotKept> {
    for (path, bytes) in came {
        check(folder, path, bytes)?;
        let there = home_copy_file(folder, path);
        if there.is_none_or(|there| there.bytes != *bytes) {
            write(folder, path, bytes)?;
        }
    }
    if !whole {
        return Ok(());
    }
    for path in files(folder)?.unwrap_or_default() {
        if came.contains_key(&path) || !is_plain_way(folder, &path)? {
            continue;
        }
        match std::fs::remove_file(folder.join(&path)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, name: &str, text: &str) {
        let path = root.join(CANVASES).join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn has(root: &Path, name: &str) -> Option<String> {
        std::fs::read_to_string(root.join(CANVASES).join(name)).ok()
    }

    fn at(name: &str) -> String {
        format!("{CANVASES}/{name}")
    }

    #[test]
    fn the_workspaces_are_made_what_the_workers_are_and_only_there() {
        let root = tempfile::tempdir().unwrap();
        put(root.path(), "a/index.html", "old");
        put(root.path(), "b/gone.html", "gone");
        let came = |name: &str, text: &str| (at(name), text.as_bytes().to_vec());
        let files = BTreeMap::from([came("a/index.html", "new"), came("c.json", "{}")]);
        mirror_canvases(root.path(), &files, false).unwrap();
        assert_eq!(has(root.path(), "b/gone.html").as_deref(), Some("gone"));
        mirror_canvases(root.path(), &files, true).unwrap();
        assert_eq!(has(root.path(), "a/index.html").as_deref(), Some("new"));
        assert_eq!(
            (
                has(root.path(), "b/gone.html"),
                has(root.path(), "c.json").as_deref()
            ),
            (None, Some("{}"))
        );
        let read: Vec<_> = read_canvases(root.path())
            .unwrap()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(read, [at("a/index.html"), at("c.json")]);
        for path in [
            ".althar/notes.md",
            ".althar/canvases/../../a",
            ".althar/canvases",
            "/etc/a",
        ] {
            let files = BTreeMap::from([(path.to_owned(), Vec::new())]);
            assert!(
                matches!(
                    mirror_canvases(root.path(), &files, true),
                    Err(NotKept::Unfit(_))
                ),
                "{path}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn nothing_goes_through_a_link() {
        let (root, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(root.path(), "a.html", "a");
        let link = root.path().join(CANVASES).join("away");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        std::fs::write(outside.path().join("b.html"), "b").unwrap();
        let files = BTreeMap::from([(at("away/b.html"), b"c".to_vec())]);
        assert!(matches!(
            mirror_canvases(root.path(), &files, true),
            Err(NotKept::Linked(_))
        ));
        assert_eq!(std::fs::read(outside.path().join("b.html")).unwrap(), b"b");
        assert!(home_copy_file(root.path(), &at("away/b.html")).is_none());
        // Nor is one with another name read: it may be a file from outside.
        std::fs::hard_link(
            outside.path().join("b.html"),
            root.path().join(CANVASES).join("c.html"),
        )
        .unwrap();
        assert!(home_copy_file(root.path(), &at("c.html")).is_none());
        assert_eq!(canvas_digests(root.path()).unwrap().len(), 1);
    }

    #[test]
    fn one_both_changed_keeps_the_workspaces_with_the_workers_beside_it() {
        let root = tempfile::tempdir().unwrap();
        for name in ["same", "theirs", "ours", "both.html"] {
            put(root.path(), name, "agreed");
        }
        let agreed = canvas_digests(root.path()).unwrap();
        put(root.path(), "ours", "ours");
        put(root.path(), "both.html", "ours");
        let part = |name: &str, text: &str| (at(name), Part::holding(text.as_bytes()).unwrap());
        let came = [
            part("same", "agreed"),
            part("theirs", "theirs"),
            part("ours", "agreed"),
            part("both.html", "theirs"),
            part("new", "theirs"),
        ];
        let beside = bring_canvases(root.path(), &came, Some(&agreed)).unwrap();
        assert_eq!(beside, [at("both.worker.html")]);
        let read = |name| has(root.path(), name).unwrap();
        assert_eq!(
            (read("theirs"), read("ours"), read("new")),
            ("theirs".into(), "ours".into(), "theirs".into())
        );
        assert_eq!(
            (read("both.html"), read("both.worker.html")),
            ("ours".into(), "theirs".into())
        );
        // With no record of where they agreed, any that differs is put beside.
        let beside = bring_canvases(root.path(), &came[2..3], None).unwrap();
        assert_eq!(beside, [at("ours.worker")]);
    }
}
