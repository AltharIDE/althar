//! A file or folder the person adds to a message (apps/desktop/src/main/places/attachments.ts, and `measure` of the
//! runtime's `kit/files/attachments.ts`): measured here, where the path is, so a folder too large is refused as it is
//! dropped rather than when it is sent, and granted to the runtime, which copies it as the message goes. The window gets
//! its name, what it is and how large, and the grant; never its path.

use std::fs;
use std::path::Path;

/// Bytes in one file or folder sent with a message (the contract's `MESSAGE_FILES.bytes`).
const BYTES: u64 = 50 * 1024 * 1024;
/// Files in one folder (`MESSAGE_FILES.entries`).
const ENTRIES: u64 = 2000;

/// What a file or folder on disk is, as a message may carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measured {
    pub bytes: u64,
    /// A folder's files, at every depth; none for a file.
    pub entries: Option<u64>,
}

/// Why a message can't carry it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    TooLarge,
    TooManyFiles,
    Unreadable,
}

/// Measures what is at `path`, a link followed only there: a file's size, or a folder's files at every depth, until
/// either is over, so a workspace dropped by mistake costs no more than the limit to refuse. Blocking.
pub fn measure(path: &Path) -> Result<Measured, Refused> {
    let top = fs::metadata(path).map_err(|_| Refused::Unreadable)?;
    if top.is_file() {
        return if top.len() > BYTES {
            Err(Refused::TooLarge)
        } else {
            Ok(Measured {
                bytes: top.len(),
                entries: None,
            })
        };
    }
    if !top.is_dir() {
        return Err(Refused::Unreadable);
    }
    let (mut bytes, mut entries) = (0, 0);
    let mut folders = vec![path.to_owned()];
    while let Some(folder) = folders.pop() {
        for inside in fs::read_dir(folder).map_err(|_| Refused::Unreadable)? {
            let inside = inside.map_err(|_| Refused::Unreadable)?.path();
            // A link, a socket or a device isn't copied, nor counted.
            let Ok(found) = fs::symlink_metadata(&inside) else {
                continue;
            };
            if found.is_dir() {
                folders.push(inside);
            } else if found.is_file() {
                entries += 1;
                bytes += found.len();
                if entries > ENTRIES {
                    return Err(Refused::TooManyFiles);
                }
                if bytes > BYTES {
                    return Err(Refused::TooLarge);
                }
            }
        }
    }
    Ok(Measured {
        bytes,
        entries: Some(entries),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_a_file_and_a_folder_at_every_depth() {
        let place = tempfile::tempdir().expect("a folder");
        fs::write(place.path().join("a.txt"), "four").expect("written");
        fs::create_dir(place.path().join("in")).expect("made");
        fs::write(place.path().join("in/b.txt"), "sixsix").expect("written");
        assert_eq!(
            measure(&place.path().join("a.txt")),
            Ok(Measured {
                bytes: 4,
                entries: None
            })
        );
        assert_eq!(
            measure(place.path()),
            Ok(Measured {
                bytes: 10,
                entries: Some(2)
            })
        );
        assert_eq!(
            measure(&place.path().join("none")),
            Err(Refused::Unreadable)
        );
    }

    #[cfg(unix)]
    #[test]
    fn leaves_out_a_link_in_a_folder() {
        let place = tempfile::tempdir().expect("a folder");
        fs::write(place.path().join("a.txt"), "four").expect("written");
        std::os::unix::fs::symlink(place.path(), place.path().join("round")).expect("linked");
        assert_eq!(
            measure(place.path()),
            Ok(Measured {
                bytes: 4,
                entries: Some(1)
            })
        );
    }

    #[test]
    fn refuses_a_file_over_the_limit_and_a_folder_of_too_many() {
        let place = tempfile::tempdir().expect("a folder");
        let large = place.path().join("large.bin");
        fs::File::create(&large)
            .and_then(|file| file.set_len(BYTES + 1))
            .expect("made");
        assert_eq!(measure(&large), Err(Refused::TooLarge));
        assert_eq!(measure(place.path()), Err(Refused::TooLarge));
        fs::remove_file(&large).expect("gone");
        for at in 0..=ENTRIES {
            fs::write(place.path().join(at.to_string()), "").expect("written");
        }
        assert_eq!(measure(place.path()), Err(Refused::TooManyFiles));
    }
}
