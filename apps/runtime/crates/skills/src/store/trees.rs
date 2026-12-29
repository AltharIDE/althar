//! Folders of files as the store uses them: read whole, written read-only, opened up again to be removed. A link is never
//! gone through: it could lead anywhere.

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use crate::errors::{StoreFailed, doing};
use crate::skill::Files;

/// Whether anything is at a path, a link to nothing included.
pub(crate) fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// The plain files under a folder, by their path in it. Anything else, such as a link, is refused.
pub(super) fn read_tree(base: &Path, named: &str) -> Result<Files, StoreFailed> {
    let mut files = Files::default();
    // The folders and files still to read, last first, so they come in the order the TypeScript walks them.
    let mut left = vec![String::new()];
    let reading = || doing(format!("reading {named}"));
    while let Some(path) = left.pop() {
        let at = base.join(&path);
        let kind = fs::symlink_metadata(&at).map_err(reading())?.file_type();
        if kind.is_file() {
            files.set(path, fs::read(&at).map_err(reading())?);
        } else if kind.is_dir() {
            let mut names = Vec::new();
            for entry in fs::read_dir(&at).map_err(reading())? {
                let name = entry.map_err(reading())?.file_name();
                names.push(name.to_string_lossy().into_owned());
            }
            names.sort_unstable_by(|a, b| b.cmp(a));
            left.extend(names.into_iter().map(|name| match path.as_str() {
                "" => name,
                folder => format!("{folder}/{name}"),
            }));
        } else {
            return Err(StoreFailed(format!(
                "{path} in {named} is not a plain file"
            )));
        }
    }
    Ok(files)
}

/// Writes one file of a skill under a folder, read-only. One that `runs` stays runnable, as a skill's text runs a script by
/// its path (the agent runs it, under its rules).
pub(crate) fn write_file(base: &Path, path: &str, bytes: &[u8], runs: bool) -> io::Result<()> {
    let target = path
        .split('/')
        .fold(base.to_owned(), |at, part| at.join(part));
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        let mode = if runs { 0o555 } else { 0o444 };
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    }
    options.open(&target)?.write_all(bytes)?;
    // Windows has no bit for what may run.
    #[cfg(windows)]
    {
        let _ = runs;
        let mut permissions = fs::metadata(&target)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&target, permissions)?;
    }
    Ok(())
}

/// Goes over a tree's folders and files, each folder said before what is in it, or after.
fn walk(path: &Path, first: bool, each: &impl Fn(&Path, bool) -> io::Result<()>) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_dir() {
        return each(path, false);
    }
    if first {
        each(path, true)?;
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_symlink() {
            walk(&entry.path(), first, each)?;
        }
    }
    if first { Ok(()) } else { each(path, true) }
}

/// Makes every folder in a tree read-only, as its files are, so nothing can be added to a copy or taken out of it.
pub(crate) fn lock_tree(folder: &Path) -> Result<(), StoreFailed> {
    let lock = |path: &Path, is_folder: bool| match is_folder {
        true => set_mode(path, 0o555),
        false => Ok(()),
    };
    walk(folder, false, &lock).map_err(doing(format_args!("making {} read-only", folder.display())))
}

/// Removes a tree, its read-only folders opened up first; nothing where there is none. A link there is removed itself, and
/// what it leads to is left.
pub(crate) fn remove_tree(folder: &Path) -> Result<(), StoreFailed> {
    let removing = || doing(format!("removing {}", folder.display()));
    match fs::symlink_metadata(folder) {
        Ok(there) if there.is_dir() => {}
        Ok(_) => return fs::remove_file(folder).map_err(removing()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(removing()(error)),
    }
    let open = |path: &Path, is_folder: bool| match is_folder {
        true => set_mode(path, 0o755),
        false => writable(path),
    };
    walk(folder, true, &open)
        .and_then(|()| fs::remove_dir_all(folder))
        .map_err(removing())
}

#[cfg(unix)]
fn set_mode(folder: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(folder, fs::Permissions::from_mode(mode))
}

/// A folder on Windows holds what is put in it whatever its mark: its files are what is read-only.
#[cfg(windows)]
fn set_mode(_: &Path, _: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn writable(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Windows removes no file that is read-only.
#[cfg(windows)]
fn writable(file: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(file)?.permissions();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "Windows' own mark, not a mode"
    )]
    permissions.set_readonly(false);
    fs::set_permissions(file, permissions)
}
