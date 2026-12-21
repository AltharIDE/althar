//! The connection-keys folder in the profile, as Electron's `apps/desktop/src/main/workspaces/credentials.ts` keeps it, and
//! the file formats are the same so either app reads the other's: `connection-keys/devices.json` holds each paired device's
//! Ed25519 key, sealed, with the hash of the pairing code it was made for; `connection-keys/owners.json` holds the key this
//! window offers a workspace as its owner, made for that workspace alone. Only the public half and what identifies a key
//! are plain; the private half is sealed with the OS protection, which the app gives as its keyring
//! (`crate::system::sealing`, `Keyring`) through [`Protect`], and nothing is kept unsealed.
//!
//! A key made for a pairing code is kept first and found again by the code's hash, so a retry or a restart before the
//! exchange finished uses the same key; keys of codes run out are let go unless a saved workspace still names them.
//! Forgetting a key gives what puts back that very sealed record, for as long as Undo is offered, and never over a newer
//! key. A file is read only where it and its folder are this user's alone, with no link, and written whole, to a new file
//! beside it and then renamed over, mode 0600; any doubt is that the keys can't be opened safely.
//!
//! Electron queued every change behind the one before and refused a seventeenth waiting. Here each call is made one at a
//! time on the one thread that answers the person, so there is no queue and the `busy` words are not used. The sync file
//! work is done as the call is made and handed back as an already-done future, as the port asks.

use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use althar_client::elsewhere::ports::{Keys, OwnerKey, PendingKey, Restore, Signer};
use althar_contract::transport::device::DeviceKey;
use althar_words::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_lite::future::BoxedLocal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What seals and opens a secret with the OS protection: Electron's `ProtectCredential`. An error is in words the window
/// shows, and is said as it is.
pub trait Protect {
    /// A secret, sealed.
    fn seal(&self, plain: &str) -> Result<Vec<u8>, String>;
    /// A secret opened, from what [`Protect::seal`] made, here or in Electron.
    fn open(&self, sealed: &[u8]) -> Result<String, String>;
    /// Whether this computer can seal at all, before a key is made.
    fn available(&self) -> bool;
}

const MAX_BYTES: usize = 256 * 1024;
const MAX_KEYS: usize = 64;

fn unavailable() -> String {
    words().main.app.credentials.r#unsafe.to_owned()
}

fn is_identity(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_prefix('_'))
        .is_some_and(|rest| {
            rest.len() == 32 && rest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_base64url(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A device's key as kept: its public half and what identifies it plain, the rest sealed.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceRecord {
    id: String,
    pairing_hash: String,
    expires_at: i64,
    public_key: String,
    sealed: String,
}

impl DeviceRecord {
    fn valid(&self) -> bool {
        is_identity(&self.id, "remote")
            && is_hash(&self.pairing_hash)
            && is_base64url(&self.public_key, 43)
            && self.sealed.len() <= 8192
    }
}

/// A window's owner key for one workspace, and its device there once the workspace took it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnerRecord {
    workspace_id: String,
    public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    sealed: String,
}

impl OwnerRecord {
    fn valid(&self) -> bool {
        is_identity(&self.workspace_id, "home")
            && is_base64url(&self.public_key, 43)
            && self
                .device_id
                .as_deref()
                .is_none_or(|id| is_identity(id, "dev"))
            && self.sealed.len() <= 8192
    }
}

#[derive(Deserialize)]
struct DevicesFile {
    version: u8,
    keys: Vec<DeviceRecord>,
}

#[derive(Deserialize)]
struct OwnersFile {
    version: u8,
    owners: Vec<OwnerRecord>,
}

/// What a sealed device key says of itself, checked against its record.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedDevice {
    id: String,
    pairing_hash: String,
    public_key: String,
    private_key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SealedOwner {
    workspace_id: String,
    public_key: String,
    private_key: String,
}

/// A file of the connection-keys folder, by its name.
struct Kept {
    directory: PathBuf,
    name: &'static str,
}

impl Kept {
    fn path(&self) -> PathBuf {
        self.directory.join(format!("{}.json", self.name))
    }

    /// What it holds, or none where there's no file yet: read only where it and its folder are this user's alone and no link.
    fn read(&self) -> Result<Option<Value>, String> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.directory).map_err(|_| unavailable())?;
        let directory = fs::symlink_metadata(&self.directory).map_err(|_| unavailable())?;
        if !directory.is_dir() {
            return Err(unavailable());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and can't fail.
            if directory.uid() != unsafe { libc::getuid() } || directory.mode() & 0o077 != 0 {
                return Err(unavailable());
            }
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = match options.open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(unavailable()),
        };
        let stat = file.metadata().map_err(|_| unavailable())?;
        if !stat.is_file() || stat.len() > MAX_BYTES as u64 {
            return Err(unavailable());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and can't fail.
            if stat.nlink() != 1
                || stat.uid() != unsafe { libc::getuid() }
                || stat.mode() & 0o077 != 0
            {
                return Err(unavailable());
            }
        }
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| unavailable())?;
        if bytes.len() > MAX_BYTES {
            return Err(unavailable());
        }
        let text = String::from_utf8(bytes).map_err(|_| unavailable())?;
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|_| unavailable())
    }

    /// Writes it whole: to a new file only its owner's, on the disk before it is renamed over.
    fn write(&self, value: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(value).map_err(|_| unavailable())?;
        if bytes.len() > MAX_BYTES {
            return Err(unavailable());
        }
        let temporary = self.directory.join(format!(
            "{}-{}.tmp",
            self.name,
            uuid::Uuid::new_v4().simple()
        ));
        let written = (|| -> std::io::Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, self.path())?;
            #[cfg(unix)]
            fs::File::open(&self.directory)?.sync_all()?;
            Ok(())
        })();
        let _ = fs::remove_file(&temporary);
        written.map_err(|_| unavailable())
    }
}

/// What a workspace's owner key is, as offered: its public half, and its device there where the workspace took it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerOffer {
    pub public_key: String,
    pub device_id: Option<String>,
}

struct Inner {
    devices: Kept,
    // In a file of their own, so a release from before owners still reads its devices.
    owners: Kept,
    protect: Rc<dyn Protect>,
    now: Rc<dyn Fn() -> i64>,
}

/// OS-sealed connection keys, separate from public workspace settings. No plaintext fallback.
#[derive(Clone)]
pub struct ConnectionKeys {
    inner: Rc<Inner>,
}

impl ConnectionKeys {
    /// The keys kept in `profile`'s connection-keys folder, sealed with `protect`, a code's expiry told by the system's clock.
    pub fn new(profile: impl AsRef<Path>, protect: Rc<dyn Protect>) -> ConnectionKeys {
        let now = Rc::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64)
        });
        ConnectionKeys::with_clock(profile, protect, now)
    }

    /// The same, with its own clock in milliseconds: a test's.
    pub fn with_clock(
        profile: impl AsRef<Path>,
        protect: Rc<dyn Protect>,
        now: Rc<dyn Fn() -> i64>,
    ) -> ConnectionKeys {
        let directory = profile.as_ref().join("connection-keys");
        ConnectionKeys {
            inner: Rc::new(Inner {
                devices: Kept {
                    directory: directory.clone(),
                    name: "devices",
                },
                owners: Kept {
                    directory,
                    name: "owners",
                },
                protect,
                now,
            }),
        }
    }

    fn read_devices(&self) -> Result<Vec<DeviceRecord>, String> {
        let Some(kept) = self.inner.devices.read()? else {
            return Ok(Vec::new());
        };
        let file: DevicesFile = serde_json::from_value(kept).map_err(|_| unavailable())?;
        let ids: std::collections::HashSet<_> = file.keys.iter().map(|key| &key.id).collect();
        let hashes: std::collections::HashSet<_> =
            file.keys.iter().map(|key| &key.pairing_hash).collect();
        if file.version != 1
            || file.keys.len() > MAX_KEYS
            || !file.keys.iter().all(DeviceRecord::valid)
            || ids.len() != file.keys.len()
            || hashes.len() != file.keys.len()
        {
            return Err(unavailable());
        }
        Ok(file.keys)
    }

    fn write_devices(&self, keys: &[DeviceRecord]) -> Result<(), String> {
        self.inner
            .devices
            .write(&json!({ "version": 1, "keys": keys }))
    }

    fn read_owners(&self) -> Result<Vec<OwnerRecord>, String> {
        let Some(kept) = self.inner.owners.read()? else {
            return Ok(Vec::new());
        };
        let file: OwnersFile = serde_json::from_value(kept).map_err(|_| unavailable())?;
        let ids: std::collections::HashSet<_> =
            file.owners.iter().map(|one| &one.workspace_id).collect();
        if file.version != 1
            || file.owners.len() > MAX_KEYS
            || !file.owners.iter().all(OwnerRecord::valid)
            || ids.len() != file.owners.len()
        {
            return Err(unavailable());
        }
        Ok(file.owners)
    }

    fn write_owners(&self, owners: &[OwnerRecord]) -> Result<(), String> {
        self.inner
            .owners
            .write(&json!({ "version": 1, "owners": owners }))
    }

    fn seal(&self, plain: &Value) -> Result<String, String> {
        let sealed = self.inner.protect.seal(&plain.to_string())?;
        Ok(STANDARD.encode(sealed))
    }

    fn open(&self, sealed: &str) -> Result<String, String> {
        let bytes = STANDARD.decode(sealed).map_err(|_| unavailable())?;
        self.inner.protect.open(&bytes)
    }

    fn unlock(&self, record: &DeviceRecord) -> Result<DeviceKey, String> {
        let plain = self.open(&record.sealed)?;
        let key: SealedDevice = serde_json::from_str(&plain).map_err(|_| unavailable())?;
        if !is_base64url(&key.private_key, 64)
            || key.id != record.id
            || key.pairing_hash != record.pairing_hash
            || key.public_key != record.public_key
        {
            return Err(unavailable());
        }
        Ok(DeviceKey {
            public_key: key.public_key,
            private_key: key.private_key,
        })
    }

    fn unlock_owner(&self, record: &OwnerRecord) -> Result<DeviceKey, String> {
        let plain = self.open(&record.sealed)?;
        let key: SealedOwner = serde_json::from_str(&plain).map_err(|_| unavailable())?;
        if !is_base64url(&key.private_key, 64)
            || key.workspace_id != record.workspace_id
            || key.public_key != record.public_key
        {
            return Err(unavailable());
        }
        Ok(DeviceKey {
            public_key: key.public_key,
            private_key: key.private_key,
        })
    }

    /// The key for a pairing code's hash: the one made for it before, or one made, sealed and kept now.
    pub fn pending_key(
        &self,
        pairing_hash: &str,
        expires_at: i64,
        used: &[String],
    ) -> Result<(String, DeviceKey), String> {
        if !is_hash(pairing_hash) {
            return Err(unavailable());
        }
        let now = (self.inner.now)();
        let records: Vec<DeviceRecord> = self
            .read_devices()?
            .into_iter()
            .filter(|key| key.expires_at > now || used.contains(&key.id))
            .collect();
        if let Some(previous) = records.iter().find(|key| key.pairing_hash == pairing_hash) {
            return Ok((previous.id.clone(), self.unlock(previous)?));
        }
        if records.len() >= MAX_KEYS {
            return Err(words().main.app.credentials.full.to_owned());
        }
        let id = format!("remote_{}", uuid::Uuid::new_v4().simple());
        let key = DeviceKey::create().map_err(|_| unavailable())?;
        let sealed = self.seal(&json!({
            "id": id,
            "pairingHash": pairing_hash,
            "publicKey": key.public_key,
            "privateKey": key.private_key,
        }))?;
        let mut kept = records;
        kept.push(DeviceRecord {
            id: id.clone(),
            pairing_hash: pairing_hash.to_owned(),
            expires_at,
            public_key: key.public_key.clone(),
            sealed,
        });
        self.write_devices(&kept)?;
        Ok((id, key))
    }

    /// A paired workspace's key, by its saved id.
    pub fn load(&self, id: &str) -> Result<DeviceKey, String> {
        let records = self.read_devices()?;
        let record = records
            .iter()
            .find(|key| key.id == id)
            .ok_or_else(unavailable)?;
        self.unlock(record)
    }

    /// Forgets a key from the disk: what puts back only the sealed record it had, where there was one. That never leaves
    /// the shell, and holds nothing of the key but what the disk held.
    pub fn forget_key(&self, id: &str) -> Result<Option<Restore>, String> {
        let records = self.read_devices()?;
        let forgotten = records.iter().find(|key| key.id == id).cloned();
        let rest: Vec<DeviceRecord> = records.into_iter().filter(|key| key.id != id).collect();
        self.write_devices(&rest)?;
        let Some(forgotten) = forgotten else {
            return Ok(None);
        };
        let keys = self.clone();
        Ok(Some(Box::new(move || {
            Box::pin(async move { keys.put_back(&forgotten) })
        })))
    }

    fn put_back(&self, forgotten: &DeviceRecord) -> Result<(), String> {
        let mut current = self.read_devices()?;
        if let Some(present) = current.iter().find(|key| key.id == forgotten.id) {
            return if present.sealed == forgotten.sealed {
                Ok(())
            } else {
                Err(unavailable())
            };
        }
        if current.len() >= MAX_KEYS
            || current
                .iter()
                .any(|key| key.pairing_hash == forgotten.pairing_hash)
        {
            return Err(unavailable());
        }
        current.push(forgotten.clone());
        self.write_devices(&current)
    }

    /// The public half of the key this window offers a workspace as its owner's, made the first time and kept as long as
    /// this profile is, the workspace forgotten here or not: the workspace takes no other owner after it. With its device
    /// there, once the workspace took it.
    pub fn owner_key(&self, workspace_id: &str) -> Result<OwnerOffer, String> {
        if !is_identity(workspace_id, "home") {
            return Err(unavailable());
        }
        let mut kept = self.read_owners()?;
        if let Some(previous) = kept.iter().find(|one| one.workspace_id == workspace_id) {
            return Ok(OwnerOffer {
                public_key: previous.public_key.clone(),
                device_id: previous.device_id.clone(),
            });
        }
        if kept.len() >= MAX_KEYS {
            return Err(words().main.app.credentials.full.to_owned());
        }
        let key = DeviceKey::create().map_err(|_| unavailable())?;
        let sealed = self.seal(&json!({
            "workspaceId": workspace_id,
            "publicKey": key.public_key,
            "privateKey": key.private_key,
        }))?;
        kept.push(OwnerRecord {
            workspace_id: workspace_id.to_owned(),
            public_key: key.public_key.clone(),
            device_id: None,
            sealed,
        });
        self.write_owners(&kept)?;
        Ok(OwnerOffer {
            public_key: key.public_key,
            device_id: None,
        })
    }

    /// The workspace took the key as its owner's, as this device of its own.
    pub fn owner_taken(
        &self,
        workspace_id: &str,
        public_key: &str,
        device_id: &str,
    ) -> Result<(), String> {
        if !is_identity(device_id, "dev") {
            return Err(unavailable());
        }
        let mut kept = self.read_owners()?;
        let previous = kept
            .iter_mut()
            .find(|one| one.workspace_id == workspace_id && one.public_key == public_key)
            .ok_or_else(unavailable)?;
        if previous.device_id.as_deref() != Some(device_id) {
            previous.device_id = Some(device_id.to_owned());
            self.write_owners(&kept)?;
        }
        Ok(())
    }

    /// How this window signs in as a workspace's owner, where the workspace took its key: its device there, and the key.
    pub fn signing_owner(&self, workspace_id: &str) -> Result<Option<(String, DeviceKey)>, String> {
        let kept = self.read_owners()?;
        let Some(previous) = kept.iter().find(|one| one.workspace_id == workspace_id) else {
            return Ok(None);
        };
        let Some(device_id) = previous.device_id.clone() else {
            return Ok(None);
        };
        Ok(Some((device_id, self.unlock_owner(previous)?)))
    }
}

impl Keys for ConnectionKeys {
    fn pending(
        &self,
        pairing_hash: &str,
        expires_at: i64,
        used: Vec<String>,
    ) -> BoxedLocal<Result<PendingKey, String>> {
        let result = self
            .pending_key(pairing_hash, expires_at, &used)
            .map(|(id, key)| PendingKey {
                id,
                public_key: key.public_key.clone(),
                signer: Rc::new(key) as Signer,
            });
        Box::pin(async move { result })
    }

    fn device(&self, id: &str) -> BoxedLocal<Result<Signer, String>> {
        let result = self.load(id).map(|key| Rc::new(key) as Signer);
        Box::pin(async move { result })
    }

    fn forget(&self, id: &str) -> BoxedLocal<Result<Option<Restore>, String>> {
        let result = self.forget_key(id);
        Box::pin(async move { result })
    }

    /// None where the workspace hasn't taken a key of this window's, or where the key can't be opened.
    fn owner(&self, workspace_id: &str) -> BoxedLocal<Option<OwnerKey>> {
        let result = self
            .signing_owner(workspace_id)
            .ok()
            .flatten()
            .map(|(device_id, key)| OwnerKey {
                device_id,
                signer: Rc::new(key) as Signer,
            });
        Box::pin(async move { result })
    }
}
