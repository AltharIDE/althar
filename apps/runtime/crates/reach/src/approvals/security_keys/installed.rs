//! The keys a server's administrator installed (`readApprovalKeys`, apps/host/src/network/approvalKeys.ts): a file of their
//! own, for one workspace at one address. An agent runs as the workspace does, so it must never be able to add a key of its
//! own: the file, and every folder on its way, are the administrator's, and no one else may write in any.

use std::path::Path;

use serde_json::Value;

use super::Credential;
use crate::encoded::is_id;

/// How long the file may be.
#[cfg(unix)]
const MOST: u64 = 384 * 1024;

/// It isn't a file an administrator installed for this workspace's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "Use an approval-key file installed by the server administrator for this workspace and HTTPS address."
)]
pub struct NotInstalled;

/// The keys installed, and the workspace they are for, which whoever serves with them holds to its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub workspace_id: String,
    pub credentials: Vec<Credential>,
}

impl Installed {
    fn of(said: &[u8], origin: &str) -> Option<Self> {
        let said = std::str::from_utf8(said).ok()?;
        let said: Value =
            serde_json::from_str(said.strip_prefix('\u{feff}').unwrap_or(said)).ok()?;
        let version = said.get("version")?.as_f64()?;
        let workspace_id = said
            .get("homeId")?
            .as_str()
            .filter(|id| is_id(id, "home"))?;
        if version != 1.0 || said.get("origin")?.as_str()? != origin {
            return None;
        }
        Some(Self {
            workspace_id: workspace_id.to_owned(),
            credentials: Credential::read_all(said.get("credentials")?)?,
        })
    }
}

/// Reads them, for a workspace at `origin`.
pub fn read(path: &Path, origin: &str) -> Result<Installed, NotInstalled> {
    let said = administrators(path).ok_or(NotInstalled)?;
    Installed::of(&said, origin).ok_or(NotInstalled)
}

/// Whether something of this owner and these permissions is the administrator's alone to write.
#[cfg(unix)]
fn is_administrators(owner: u32, mode: u32) -> bool {
    owner == 0 && mode & 0o022 == 0
}

/// What a file of the administrator's says; none where it isn't one.
#[cfg(unix)]
fn administrators(path: &Path) -> Option<Vec<u8>> {
    use std::fs::{File, symlink_metadata};
    use std::io::Read as _;
    use std::os::unix::fs::MetadataExt as _;
    use std::path::Component;

    use rustix::fs::{Mode, OFlags, open};

    // Said the one way it can be, so each folder looked at is one the file is reached through.
    let plain = |part: Component<'_>| matches!(part, Component::RootDir | Component::Normal(_));
    let again: std::path::PathBuf = path.components().collect();
    let as_said = again.as_os_str() == path.as_os_str();
    if !path.is_absolute() || !as_said || !path.components().all(plain) {
        return None;
    }
    for folder in path.ancestors().skip(1) {
        let found = symlink_metadata(folder).ok()?;
        if !found.is_dir() || !is_administrators(found.uid(), found.mode()) {
            return None;
        }
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(open(path, flags, Mode::empty()).ok()?);
    let found = file.metadata().ok()?;
    if !found.is_file() || !is_administrators(found.uid(), found.mode()) || found.len() > MOST {
        return None;
    }
    let mut said = Vec::new();
    file.take(MOST + 1).read_to_end(&mut said).ok()?;
    (said.len() as u64 <= MOST).then_some(said)
}

/// Whose a file is isn't known on Windows, so none is taken, as the TypeScript takes none there.
#[cfg(not(unix))]
fn administrators(_: &Path) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ORIGIN: &str = "https://my-home.example:6771";

    fn said() -> Value {
        json!({
            "version": 1,
            "homeId": format!("home_{}", "1".repeat(32)),
            "origin": ORIGIN,
            "credentials": [{ "deviceId": format!("dev_{}", "3".repeat(32)), "credentialId": "a2V5", "publicKey": "a2V5" }],
        })
    }

    #[test]
    fn a_file_is_for_one_workspace_at_one_address() {
        let read = |said: &Value| Installed::of(said.to_string().as_bytes(), ORIGIN);
        assert_eq!(read(&said()).unwrap().credentials.len(), 1);
        for (name, value) in [
            ("version", json!(2)),
            ("homeId", json!("home_1")),
            ("origin", json!("https://my-home.example")),
            (
                "credentials",
                json!([{ "deviceId": "dev_1", "credentialId": "a", "publicKey": "a" }]),
            ),
            ("credentials", json!({})),
        ] {
            let mut other = said();
            other[name] = value;
            assert_eq!(read(&other), None, "{name}");
        }
        assert_eq!(Installed::of(b"\xff{}", ORIGIN), None);
    }

    #[cfg(unix)]
    #[test]
    fn nothing_but_the_administrators_is_theirs() {
        assert!(is_administrators(0, 0o100_644) && is_administrators(0, 0o040_755));
        for (owner, mode) in [
            (1000, 0o100_600),
            (0, 0o100_664),
            (0, 0o100_646),
            (0, 0o041_777),
        ] {
            assert!(!is_administrators(owner, mode), "{owner} {mode:o}");
        }
    }

    /// A temporary folder is anyone's to write in, whoever runs this.
    #[cfg(unix)]
    #[test]
    fn a_file_in_a_folder_others_write_in_is_refused() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let shared = folder.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
        let file = shared.join("keys.json");
        std::fs::write(&file, said().to_string()).unwrap();
        assert_eq!(read(&file, ORIGIN), Err(NotInstalled));
        assert_eq!(read(Path::new("keys.json"), ORIGIN), Err(NotInstalled));
        assert_eq!(
            read(Path::new("/etc/../etc/hostname"), ORIGIN),
            Err(NotInstalled)
        );
    }
}
