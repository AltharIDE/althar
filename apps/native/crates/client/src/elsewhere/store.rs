//! The workspaces saved on this computer, in the profile's homes.json (Electron's `main/workspaces/store.ts`): connection
//! settings only, never a key, a token or a secret. What a window names is checked before it is kept: a name, an SSH
//! target only as OpenSSH takes it literally, a distro and its user only as wsl.exe reads them, and a paired workspace's
//! address only as an origin.
//!
//! The file keeps the words it was written in, which a release before this one reads too: its list under `homes`, each
//! workspace's id under `homeId`, and a distro's workspaces under `wsl`, which a release that knows none passes by. It is
//! read whole each time and written whole, to a file of its own first that then takes the place of the old one, so a
//! write that stops half way leaves the old file. One that isn't safe to read (malformed, too big, linked from elsewhere,
//! open to others, in a folder others may write) is refused, and never written over.
//!
//! Electron queued its reads and writes behind one another, since a read beside a write could fail its rename on
//! Windows; here each call is made whole before the next, on the thread that asks, so none can be beside another.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use althar_contract::transport::https::HttpsTarget;
use althar_contract::transport::ssh::{SshTarget, is_identity, js_length, ssh_arguments};
use althar_contract::transport::wsl::{WslTarget, is_wsl_target};
use althar_words::words;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::model::{Reach, RemoteWorkspace, SetupTarget};

/// The largest homes.json read.
pub const MAX_BYTES: usize = 384 * 1024;
/// The most workspaces saved, of each kind.
pub const MAX_WORKSPACES: usize = 50;
const FILE: &str = "homes.json";

fn unsafe_() -> String {
    words().main.app.workspace_store.r#unsafe.to_owned()
}

/// Why a saved workspace can't be found: it was forgotten meanwhile.
pub fn forgotten_workspace() -> String {
    words().main.app.workspace_store.forgotten.to_owned()
}

fn controls(value: &str) -> bool {
    value
        .chars()
        .any(|char| (char as u32) < 32 || char as u32 == 127)
}

/// A workspace's name as the person gave it, trimmed: refused where it's empty, longer than 120, or has controls in it.
pub fn workspace_name(value: &Value) -> Result<String, String> {
    match value.as_str() {
        Some(name)
            if !name.trim().is_empty() && js_length(name.trim()) <= 120 && !controls(name) =>
        {
            Ok(name.trim().to_owned())
        }
        _ => Err(words().main.app.workspace_store.name.to_owned()),
    }
}

fn only_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| keys.contains(&key.as_str())))
}

/// An SSH target as a window gives it: only its own settings, each as OpenSSH takes it literally.
pub fn workspace_target(value: &Value) -> Result<SshTarget, String> {
    let refused = || words().main.app.workspace_store.target.to_owned();
    if !only_keys(
        value,
        &["target", "profile", "launcher", "configFile", "port"],
    ) {
        return Err(refused());
    }
    let target: SshTarget = serde_json::from_value(value.clone()).map_err(|_| refused())?;
    checked_target(target).map_err(|_| refused())
}

fn checked_target(target: SshTarget) -> Result<SshTarget, ()> {
    ssh_arguments(&target, None, None).map_err(|_| ())?;
    Ok(target)
}

/// A distro, and the user named where it isn't the default: only names wsl.exe takes as they are.
pub fn wsl_target(value: &Value) -> Result<WslTarget, String> {
    let refused = || words().main.app.workspace_store.distro.to_owned();
    if !only_keys(value, &["distro", "user"]) {
        return Err(refused());
    }
    let target: WslTarget = serde_json::from_value(value.clone()).map_err(|_| refused())?;
    if !is_wsl_target(&target) {
        return Err(refused());
    }
    Ok(target)
}

/// Where a workspace is checked or set up, as the window names it: a distro, or an SSH target.
pub fn setup_target(value: &Value) -> Result<SetupTarget, String> {
    if value.get("distro").is_some() {
        wsl_target(value).map(SetupTarget::Wsl)
    } else {
        workspace_target(value).map(SetupTarget::Ssh)
    }
}

/// Whether an address is a paired workspace's origin as kept: `https://` and a host, with a port where it has one, and
/// nothing after it.
fn is_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && rest.len() <= 255
            && rest.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'-' | b':' | b'[' | b']')
            })
    })
}

fn is_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn checked_https(https: &HttpsTarget, workspace_id: &str) -> bool {
    is_origin(&https.origin)
        && https.workspace_id == workspace_id
        && is_identity(&https.device_id, "dev")
        && is_hex(&https.tls_key_pin, 64)
        && (https.relays.as_ref()).is_none_or(|relays| are_relay_names(relays))
}

/// A saved workspace, checked whole: its id, its name, its workspace's id and how it is reached.
pub fn saved_workspace(workspace: &RemoteWorkspace) -> Result<RemoteWorkspace, String> {
    let id_ok = workspace
        .id
        .strip_prefix("remote_")
        .is_some_and(|hex| is_hex(hex, 32));
    if !id_ok || !is_identity(&workspace.workspace_id, "home") {
        return Err(unsafe_());
    }
    workspace_name(&Value::String(workspace.name.clone())).map_err(|_| unsafe_())?;
    if workspace.name.trim() != workspace.name {
        return Err(unsafe_());
    }
    let reach_ok = match &workspace.reach {
        Reach::Ssh { ssh } => checked_target(ssh.clone()).is_ok(),
        Reach::Wsl { wsl } => is_wsl_target(wsl),
        Reach::Https { https } => checked_https(https, &workspace.workspace_id),
    };
    if !reach_ok {
        return Err(unsafe_());
    }
    Ok(workspace.clone())
}

/// Whether these are a workspace's names at a relay, as the contract's `RelayNames` has them: up to eight, each
/// `h-<32 hex digits>.<region>.<domain>`. Electron reads homes.json too, and refuses all of it over one that isn't.
pub(super) fn are_relay_names(names: &[String]) -> bool {
    let label = |label: &str| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && (label.bytes())
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    };
    (1..=8).contains(&names.len())
        && names.iter().all(|name| {
            let mut parts = name.split('.');
            let home = parts.next().and_then(|first| first.strip_prefix("h-"));
            let region = parts.next().unwrap_or_default();
            let domain: Vec<&str> = parts.collect();
            name.len() <= 253
                && home.is_some_and(|hex| is_hex(hex, 32))
                && (2..=8).contains(&region.len())
                && region.bytes().all(|byte| byte.is_ascii_lowercase())
                && domain.len() >= 2
                && domain.into_iter().all(label)
        })
}

/// A saved workspace as homes.json keeps it: its workspace's id under `homeId`, and exactly one way to reach it.
#[derive(Serialize, Deserialize)]
struct Kept {
    id: String,
    name: String,
    #[serde(rename = "homeId")]
    home_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ssh: Option<SshTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    https: Option<HttpsTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wsl: Option<WslTarget>,
}

impl Kept {
    fn of(workspace: &RemoteWorkspace) -> Kept {
        let (mut ssh, mut https, mut wsl) = (None, None, None);
        match &workspace.reach {
            Reach::Ssh { ssh: target } => ssh = Some(target.clone()),
            Reach::Https { https: target } => https = Some(target.clone()),
            Reach::Wsl { wsl: target } => wsl = Some(target.clone()),
        }
        Kept {
            id: workspace.id.clone(),
            name: workspace.name.clone(),
            home_id: workspace.workspace_id.clone(),
            ssh,
            https,
            wsl,
        }
    }

    fn workspace(self) -> Option<RemoteWorkspace> {
        let reach = match (self.ssh, self.https, self.wsl) {
            (Some(ssh), None, None) => Reach::Ssh { ssh },
            (None, Some(https), None) => Reach::Https { https },
            (None, None, Some(wsl)) => Reach::Wsl { wsl },
            _ => return None,
        };
        Some(RemoteWorkspace {
            id: self.id,
            name: self.name,
            workspace_id: self.home_id,
            reach,
        })
    }
}

/// homes.json, read: version 1 had only SSH; version 2 has paired workspaces beside them, and distros' apart.
#[derive(Deserialize)]
struct File {
    version: i64,
    homes: Vec<Kept>,
    #[serde(default)]
    wsl: Option<Vec<Kept>>,
}

#[derive(Serialize)]
struct Written<'a> {
    version: i64,
    homes: &'a [Kept],
    #[serde(skip_serializing_if = "Option::is_none")]
    wsl: Option<&'a [Kept]>,
}

/// The workspaces saved in a profile.
pub struct SavedWorkspaces {
    profile: PathBuf,
}

impl SavedWorkspaces {
    pub fn new(profile: impl Into<PathBuf>) -> SavedWorkspaces {
        SavedWorkspaces {
            profile: profile.into(),
        }
    }

    fn path(&self) -> PathBuf {
        self.profile.join(FILE)
    }

    /// Every saved workspace, in the order saved: SSH's and paired ones, then distros'.
    pub fn list(&self) -> Result<Vec<RemoteWorkspace>, String> {
        self.directory()?;
        self.read()
    }

    /// The profile's folder, made where there's none: refused where it is a link, someone else's, or others may write in it.
    fn directory(&self) -> Result<(), String> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.profile).map_err(|_| unsafe_())?;
        let stat = fs::symlink_metadata(&self.profile).map_err(|_| unsafe_())?;
        if !stat.is_dir() {
            return Err(unsafe_());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and can't fail.
            if stat.uid() != unsafe { libc::getuid() } || stat.mode() & 0o022 != 0 {
                return Err(unsafe_());
            }
        }
        Ok(())
    }

    fn read(&self) -> Result<Vec<RemoteWorkspace>, String> {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = match options.open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(unsafe_()),
        };
        let stat = file.metadata().map_err(|_| unsafe_())?;
        if !stat.is_file() || stat.len() > MAX_BYTES as u64 {
            return Err(unsafe_());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and can't fail.
            if stat.nlink() != 1
                || stat.uid() != unsafe { libc::getuid() }
                || stat.mode() & 0o077 != 0
            {
                return Err(unsafe_());
            }
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| unsafe_())?;
        if bytes.len() > MAX_BYTES {
            return Err(unsafe_());
        }
        let parsed: File = serde_json::from_slice(&bytes).map_err(|_| unsafe_())?;
        let homes_of_ssh_only = parsed.version == 1;
        if !(1..=2).contains(&parsed.version)
            || (homes_of_ssh_only && parsed.wsl.is_some())
            || parsed.homes.len() > MAX_WORKSPACES
            || parsed
                .wsl
                .as_ref()
                .is_some_and(|wsl| wsl.len() > MAX_WORKSPACES)
        {
            return Err(unsafe_());
        }
        let mut workspaces = Vec::new();
        for kept in parsed.homes {
            let workspace = kept.workspace().ok_or_else(unsafe_)?;
            let allowed = match workspace.reach {
                Reach::Ssh { .. } => true,
                Reach::Https { .. } => !homes_of_ssh_only,
                Reach::Wsl { .. } => false,
            };
            if !allowed {
                return Err(unsafe_());
            }
            workspaces.push(workspace);
        }
        for kept in parsed.wsl.unwrap_or_default() {
            let workspace = kept.workspace().ok_or_else(unsafe_)?;
            if workspace.wsl().is_none() {
                return Err(unsafe_());
            }
            workspaces.push(workspace);
        }
        let mut ids = std::collections::HashSet::new();
        for workspace in &workspaces {
            saved_workspace(workspace)?;
            if !ids.insert(workspace.id.clone()) {
                return Err(unsafe_());
            }
        }
        Ok(workspaces)
    }

    /// Reads, changes and writes the file whole: what the change gives.
    fn change<A>(
        &self,
        update: impl FnOnce(Vec<RemoteWorkspace>) -> Result<(Vec<RemoteWorkspace>, A), String>,
    ) -> Result<A, String> {
        self.directory()?;
        let (workspaces, result) = update(self.read()?)?;
        let homes: Vec<Kept> = workspaces
            .iter()
            .filter(|one| one.wsl().is_none())
            .map(Kept::of)
            .collect();
        let distros: Vec<Kept> = workspaces
            .iter()
            .filter(|one| one.wsl().is_some())
            .map(Kept::of)
            .collect();
        let contents = serde_json::to_vec(&Written {
            version: 2,
            homes: &homes,
            wsl: (!distros.is_empty()).then_some(distros.as_slice()),
        })
        .map_err(|_| unsafe_())?;
        if workspaces.len() > MAX_WORKSPACES || contents.len() > MAX_BYTES {
            return Err(words().main.app.workspace_store.full.to_owned());
        }
        let temporary = self
            .profile
            .join(format!("workspaces-{}.tmp", uuid::Uuid::new_v4().simple()));
        let written =
            write_new(&temporary, &contents).and_then(|()| fs::rename(&temporary, self.path()));
        let _ = fs::remove_file(&temporary);
        // As the system says it, a full disk among it: what was kept is as it was.
        written.map_err(|error| error.to_string())?;
        Ok(result)
    }

    /// Saves a workspace: the one saved already where it's the same workspace reached the same way, else this one, in the
    /// place of the one saved by its id before.
    pub fn save(&self, given: &RemoteWorkspace) -> Result<RemoteWorkspace, String> {
        self.change(|workspaces| {
            let parsed = saved_workspace(given)?;
            if let Some(existing) = workspaces
                .iter()
                .find(|one| one.workspace_id == parsed.workspace_id && one.reach == parsed.reach)
            {
                let existing = existing.clone();
                return Ok((workspaces, existing));
            }
            let previous = workspaces.iter().position(|one| one.id == parsed.id);
            let mut workspaces = workspaces;
            match previous {
                Some(at) if workspaces[at].workspace_id != parsed.workspace_id => {
                    return Err(unsafe_());
                }
                Some(at) => workspaces[at] = parsed.clone(),
                None => workspaces.push(parsed.clone()),
            }
            Ok((workspaces, parsed))
        })
    }

    /// Forgets a saved workspace's settings here: nothing of the workspace itself.
    pub fn forget(&self, id: &str) -> Result<(), String> {
        self.change(|workspaces| {
            Ok((
                workspaces.into_iter().filter(|one| one.id != id).collect(),
                (),
            ))
        })
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<RemoteWorkspace, String> {
        self.change(|mut workspaces| {
            let label = workspace_name(&Value::String(name.to_owned()))?;
            let found = workspaces
                .iter_mut()
                .find(|one| one.id == id)
                .ok_or_else(forgotten_workspace)?;
            found.name = label;
            let renamed = found.clone();
            Ok((workspaces, renamed))
        })
    }

    /// A paired workspace's relay names, as it said them: kept where they changed, for reaching it from anywhere.
    pub fn relayed(&self, id: &str, relays: &[String]) -> Result<(), String> {
        let changed = |one: &RemoteWorkspace| {
            one.id == id
                && (one.https())
                    .is_some_and(|https| https.relays.as_deref().unwrap_or_default() != relays)
        };
        if !self.list()?.iter().any(changed) {
            return Ok(());
        }
        self.change(|mut workspaces| {
            if let Some(Reach::Https { https }) = workspaces
                .iter_mut()
                .find(|one| one.id == id)
                .map(|one| &mut one.reach)
                && https.relays.as_deref().unwrap_or_default() != relays
            {
                https.relays = (!relays.is_empty()).then(|| relays.to_vec());
            }
            Ok((workspaces, ()))
        })
    }

    /// A saved workspace reached another way over SSH: its identity stays, only how SSH reaches it changes.
    pub fn change_target(&self, id: &str, ssh: &SshTarget) -> Result<RemoteWorkspace, String> {
        self.change(|mut workspaces| {
            let target = checked_target(ssh.clone())
                .map_err(|_| words().main.app.workspace_store.target.to_owned())?;
            let found = workspaces
                .iter_mut()
                .find(|one| one.id == id)
                .ok_or_else(forgotten_workspace)?;
            let Reach::Ssh { ssh } = &mut found.reach else {
                return Err(words().main.app.workspace_store.new_code.to_owned());
            };
            *ssh = target;
            let changed = found.clone();
            Ok((workspaces, changed))
        })
    }

    /// A workspace forgotten a moment ago, back where it was, unless it is saved again already.
    pub fn restore(&self, given: &RemoteWorkspace, index: usize) -> Result<(), String> {
        self.change(|mut workspaces| {
            let parsed = saved_workspace(given)?;
            if workspaces.iter().all(|one| one.id != parsed.id) {
                let at = index.min(workspaces.len());
                workspaces.insert(at, parsed);
            }
            Ok((workspaces, ()))
        })
    }
}

/// A file made new, only its owner's, its bytes on the disk before it is closed.
fn write_new(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}
