//! A host's update reserves a stopped profile with a marker beside its database, `<database>.maintenance`: while it is
//! there, the store opens only for the host that holds its permit, passed as an option, never from the environment or
//! a call. Read as the TypeScript store reads it (`maintenance.ts`), so a marker either honours, the other does too.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _};
use std::path::Path;

use crate::error::OpenError;
use crate::files::{beside, open_links, resolve};

/// The marker's suffix on the database's canonical path.
pub const MAINTENANCE_SUFFIX: &str = ".maintenance";

/// The most a marker holds.
const MOST: u64 = 4096;

/// Whether the store may open: no marker, or one whose token is `permit`. Anything else about a marker, one that can't
/// be read or isn't what a host writes, reserves the store.
pub(crate) fn check(filename: &Path, permit: Option<&str>) -> Result<(), OpenError> {
    let reserved = || OpenError::DatabaseInMaintenance {
        filename: filename.to_owned(),
    };
    let database = match fs::canonicalize(filename) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            resolve(filename).map_err(|_| reserved())?
        }
        Err(_) => return Err(reserved()),
    };
    let mut file = match open(&beside(&database, MAINTENANCE_SUFFIX)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(reserved()),
    };
    if permitted(&mut file, permit).unwrap_or(false) {
        Ok(())
    } else {
        Err(reserved())
    }
}

/// The marker, never through a link, and without waiting on something that isn't a file.
#[cfg(unix)]
fn open(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(path)
}

/// The marker. Node has neither `O_NOFOLLOW` nor `O_NONBLOCK` on Windows, so the TypeScript store opens it plainly.
#[cfg(windows)]
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(path)
}

/// Whether the marker is one a host wrote, private to this user, and holds `permit`.
fn permitted(file: &mut File, permit: Option<&str>) -> io::Result<bool> {
    let stat = file.metadata()?;
    if !stat.is_file() || open_links(file)? != 1 || stat.len() > MOST || !private(&stat) {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    file.take(MOST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Ok(false);
    }
    // As a fatal TextDecoder reads it: UTF-8 or nothing, a byte-order mark set aside.
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(false);
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Ok(serde_json::Value::Object(value)) = serde_json::from_str::<serde_json::Value>(text)
    else {
        return Ok(false);
    };
    let format = value.get("format").and_then(serde_json::Value::as_f64);
    let token = value.get("token").and_then(serde_json::Value::as_str);
    Ok(format == Some(1.0) && token.is_some_and(|token| is_token(token) && Some(token) == permit))
}

/// 32 lowercase hex digits.
fn is_token(token: &str) -> bool {
    token.len() == 32
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Readable by its owner alone, who is this process's user.
#[cfg(unix)]
fn private(stat: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    stat.mode() & 0o077 == 0 && stat.uid() == rustix::process::getuid().as_raw()
}

/// Windows has neither the mode nor the user the TypeScript store checks elsewhere.
#[cfg(windows)]
fn private(_: &fs::Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn marker(folder: &Path, text: &str) -> std::path::PathBuf {
        let database = folder.join("althar.sqlite");
        let marker = beside(&database, MAINTENANCE_SUFFIX);
        fs::write(&marker, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        }
        database
    }

    fn reserved(result: Result<(), OpenError>) -> bool {
        matches!(result, Err(OpenError::DatabaseInMaintenance { .. }))
    }

    #[test]
    fn opens_without_a_marker() {
        let folder = tempfile::tempdir().unwrap();
        check(&folder.path().join("althar.sqlite"), None).unwrap();
    }

    #[test]
    fn opens_for_the_permit_alone() {
        let folder = tempfile::tempdir().unwrap();
        let database = marker(
            folder.path(),
            &format!(r#"{{"format":1,"token":"{TOKEN}"}}"#),
        );
        assert!(reserved(check(&database, None)));
        assert!(reserved(check(
            &database,
            Some("ffffffffffffffffffffffffffffffff")
        )));
        check(&database, Some(TOKEN)).unwrap();
        // 1.0 is JavaScript's 1, and a byte-order mark is set aside, as a TextDecoder sets it.
        let database = marker(
            folder.path(),
            &format!("\u{feff}{{\"format\":1.0,\"token\":\"{TOKEN}\"}}"),
        );
        check(&database, Some(TOKEN)).unwrap();
    }

    #[test]
    fn reserves_for_a_marker_that_is_not_a_hosts() {
        let folder = tempfile::tempdir().unwrap();
        for text in [
            String::from("not json"),
            format!(r#"{{"format":2,"token":"{TOKEN}"}}"#),
            format!(r#"{{"format":1,"token":"{}"}}"#, TOKEN.to_uppercase()),
            format!(r#"[{{"format":1,"token":"{TOKEN}"}}]"#),
            format!(
                r#"{{"format":1,"token":"{TOKEN}","pad":"{}"}}"#,
                "x".repeat(5000)
            ),
        ] {
            let database = marker(folder.path(), &text);
            assert!(reserved(check(&database, Some(TOKEN))), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn reserves_for_a_marker_others_can_read_or_one_through_a_link() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let database = marker(
            folder.path(),
            &format!(r#"{{"format":1,"token":"{TOKEN}"}}"#),
        );
        let marker = beside(&database, MAINTENANCE_SUFFIX);
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(reserved(check(&database, Some(TOKEN))));

        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        let linked = folder.path().join("linked.sqlite");
        std::os::unix::fs::symlink(&marker, beside(&linked, MAINTENANCE_SUFFIX)).unwrap();
        assert!(reserved(check(&linked, Some(TOKEN))));
    }
}
