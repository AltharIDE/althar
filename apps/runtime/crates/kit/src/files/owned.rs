//! What removing folders frees (`ownedBytes`, packages/runtime/src/workflow/tasks/folderCleanup.ts): what their files hold
//! that nothing outside them shares. A file hardlinked from outside them, as bun and pnpm install `node_modules` on Linux
//! and Windows, counts nothing; one whose links are all inside, once.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// What one thing takes, and, where a file has other names, which file it is and how many it has.
pub(super) struct Found {
    pub(super) bytes: u64,
    folder: bool,
    pub(super) linked: Option<((u64, u64), u64)>,
}

#[cfg(unix)]
pub(super) fn found(_: &Path, stats: &std::fs::Metadata) -> io::Result<Found> {
    use std::os::unix::fs::MetadataExt as _;
    let bytes = match stats.blocks() {
        0 if stats.is_file() => stats.len(),
        blocks => blocks.saturating_mul(512),
    };
    let linked = stats.nlink() > 1 && !stats.is_dir();
    Ok(Found {
        bytes,
        folder: stats.is_dir(),
        linked: linked.then(|| ((stats.dev(), stats.ino()), stats.nlink())),
    })
}

/// A file's length, as its blocks take a call of their own to read there.
#[cfg(windows)]
pub(super) fn found(path: &Path, stats: &std::fs::Metadata) -> io::Result<Found> {
    let folder = stats.is_dir();
    let (which, links) = if folder {
        (None, 1)
    } else {
        super::beneath::links_of(path)?
    };
    Ok(Found {
        bytes: if stats.is_file() { stats.len() } else { 0 },
        folder,
        linked: which.filter(|_| links > 1).map(|which| (which, links)),
    })
}

pub(super) fn gone(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// What removing `roots` together frees, in bytes: what a folder can't say all of fails it, as a part is not the whole.
/// It walks all of them, so never on a thread that answers.
pub fn owned_bytes(roots: &[PathBuf]) -> io::Result<u64> {
    if cfg!(target_os = "macos")
        && let Some(said) = privately_held(roots)
    {
        return said;
    }
    walked(roots)
}

fn walked(roots: &[PathBuf]) -> io::Result<u64> {
    let mut total: u64 = 0;
    let mut seen: HashMap<(u64, u64), u64> = HashMap::new();
    let mut count = |path: &Path, stats: &std::fs::Metadata| {
        let found = found(path, stats)?;
        let whole = found.linked.is_none_or(|(which, links)| {
            let seen = seen.entry(which).or_default();
            *seen += 1;
            *seen == links
        });
        if whole {
            total = total.saturating_add(found.bytes);
        }
        Ok::<_, io::Error>(found.folder)
    };
    for root in roots {
        // The place itself may be a link, as a folder moved to another disk: what it points at is measured.
        let top = match std::fs::metadata(root) {
            Ok(top) => top,
            Err(error) if gone(&error) => continue,
            Err(error) => return Err(error),
        };
        let mut waiting = Vec::new();
        if count(root, &top)? {
            waiting.push(root.clone());
        }
        while let Some(folder) = waiting.pop() {
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if gone(&error) => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let path = entry?.path();
                match std::fs::symlink_metadata(&path) {
                    Ok(stats) => {
                        if count(&path, &stats)? {
                            waiting.push(path);
                        }
                    }
                    Err(error) if gone(&error) => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(total)
}

/// On APFS, what folders hold that nothing outside them shares, by getattrlist through the perl every Mac has. bun installs
/// `node_modules` as clones of its cache, which `du` counts in full, though removing them frees next to nothing. A file
/// counts its private size (`ATTR_CMNEXT_PRIVATESIZE`): blocks a clone shares count nothing, even where every clone of them
/// is among the folders, so it says too little there, never what removing them doesn't free. What it can't read fails it.
const PRIVATE: &str = r#"
use strict; use warnings; use File::Find;
my $list = pack('SSLLLLL', 5, 0, 0x80000000, 0, 0, 0, 0x8);
my ($total, $failed, %seen) = (0, 0);
local $SIG{__WARN__} = sub { $failed = 1 };
find({ no_chdir => 1, wanted => sub {
  my @st = lstat $_;
  unless (@st) { $failed = 1 unless $!{ENOENT}; return }
  my $own = $st[12] * 512;
  if (-f _) {
    return if $st[3] > 1 && ++$seen{"$st[0]:$st[1]"} != $st[3];
    my $buf = "\0" x 64;
    if (syscall(220, $_, $list, $buf, 64, 0x21) == 0 && unpack('L', $buf) >= 32) {
      $own = unpack('q', substr($buf, 24, 8));
    }
  }
  $total += $own;
}}, @ARGV);
exit 1 if $failed;
print "$total\n";
"#;

/// As perl says it; none where it isn't there to say so, or didn't say a number, and the walk says instead.
fn privately_held(roots: &[PathBuf]) -> Option<io::Result<u64>> {
    let said = std::process::Command::new("/usr/bin/perl")
        .args([OsStr::new("-e"), OsStr::new(PRIVATE)])
        .args(roots)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if said.status.success() {
        return std::str::from_utf8(&said.stdout)
            .ok()?
            .trim()
            .parse()
            .ok()
            .map(Ok);
    }
    // It ran and couldn't read it all: so can't a walk.
    said.status
        .code()
        .map(|_| Err(io::Error::other("part of it can’t be read")))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const MB: usize = 1024 * 1024;

    #[test]
    fn counts_a_file_linked_from_outside_as_nothing_and_one_linked_inside_once() {
        let root = tempfile::tempdir().unwrap();
        let (folder, next) = (root.path().join("folder"), root.path().join("next"));
        fs::create_dir(&folder).unwrap();
        fs::create_dir(&next).unwrap();
        fs::write(root.path().join("outside"), vec![1; 2 * MB]).unwrap();
        fs::hard_link(root.path().join("outside"), folder.join("shared")).unwrap();
        fs::write(folder.join("own"), vec![2; MB]).unwrap();
        fs::hard_link(folder.join("own"), folder.join("own-again")).unwrap();
        fs::hard_link(folder.join("own"), next.join("own-there")).unwrap();
        let both = walked(&[folder.clone(), next]).unwrap();
        assert!((MB as u64..(MB + 64 * 1024) as u64).contains(&both));
        // One alone doesn't have every link of the file, which stays where the other is.
        assert!(walked(&[folder]).unwrap() < 64 * 1024);
        assert_eq!(walked(&[root.path().join("gone")]).unwrap(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_itself_never_what_it_points_at() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("folder");
        fs::create_dir(&folder).unwrap();
        fs::write(root.path().join("big"), vec![1; 2 * MB]).unwrap();
        std::os::unix::fs::symlink(root.path(), folder.join("up")).unwrap();
        assert!(walked(&[folder]).unwrap() < 64 * 1024);
    }

    #[cfg(unix)]
    #[test]
    fn cannot_say_what_a_folder_holds_where_part_of_it_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let locked = root.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        // Whoever may read everything, as root may, is told all of it.
        let refused = fs::read_dir(&locked).is_err();
        assert_eq!(walked(&[root.path().to_owned()]).is_err(), refused);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
