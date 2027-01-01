//! The host's own encrypted store of secrets (apps/host/src/service/vault.ts), where no keyring of a person's session is: each
//! secret a file sealed with AES-256-GCM, by a master key kept apart from the profile, its backups and its worktrees, as
//! whoever has both has the secrets. Its name and the vault's id are sealed in with it, so no secret's file passes for
//! another's.
//!
//! A key is made once, as the vault is, and never again: one missing or wrong is refused, and nothing is written over what
//! it sealed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_git::resolve;
use althar_kit::files::{
    create_private, existing_directory, private_directory, read_alone, remove_private,
    write_private,
};
use althar_rt_place::secrets::{Secrets, SecretsUnavailable};
use althar_web::Secret;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::future::BoxFuture;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::config::error::{Code, HostError, Hosted, not_initialized};
use crate::config::options::{HostOptions, is_hex};
use crate::config::private::{is_inside, on_disk, read};

const MAX_SECRET_BYTES: usize = 1_048_576;
const MAX_SEALED_BYTES: usize = 1_500_000;
const KEY_BYTES: usize = 32;
const TAG_BYTES: usize = 16;

/// Where a vault is, its key, and where its key may not be.
#[derive(Clone, Debug)]
pub struct VaultOptions {
    pub profile: PathBuf,
    pub key_file: PathBuf,
    pub worktrees: Option<PathBuf>,
}

impl VaultOptions {
    pub fn of(options: &HostOptions) -> Self {
        Self {
            profile: options.profile.as_str().into(),
            key_file: options.key_file.as_str().into(),
            worktrees: Some(options.worktrees.as_str().into()),
        }
    }
}

/// Whether a profile has a vault this host can read, of whichever key.
pub fn has_vault(profile: &Path) -> bool {
    let kept = read(&profile.join("host-vault.json"), 4096);
    kept.is_ok_and(|kept| kept.is_some_and(|kept| VaultMetadata::read(&kept).is_some()))
}

/// What the profile keeps of its vault: its id, and which key it is sealed by.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VaultMetadata {
    version: u8,
    vault_id: String,
    key_id: String,
}

impl VaultMetadata {
    pub(crate) fn read(stored: &[u8]) -> Option<Self> {
        let read: Self = serde_json::from_slice(stored).ok()?;
        let whole = read.version == 1 && is_hex(&read.vault_id, 32) && is_hex(&read.key_id, 64);
        whole.then_some(read)
    }
}

/// A secret as its file has it, each part in base64url.
#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u8,
    iv: String,
    tag: String,
    ciphertext: String,
}

/// The key's own bytes, gone from memory with it.
struct KeyBytes(Vec<u8>);

impl Drop for KeyBytes {
    fn drop(&mut self) {
        self.0.fill(0);
        // The compiler would leave out a write nothing reads.
        std::hint::black_box(&self.0);
    }
}

fn random<const N: usize>() -> Hosted<[u8; N]> {
    let mut bytes = [0_u8; N];
    getrandom::fill(&mut bytes).map_err(|_| HostError::storage())?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unsafe_location(words: &'static str) -> HostError {
    HostError::new(Code::UnsafeKeyLocation, words)
}

const OUTSIDE: &str =
    "Keep the host master key outside the profile, its backups and task worktrees.";

/// Where a key really is, refused in the profile or the worktrees' folder, by any name of either. Its own folder is made, where
/// the host is being initialized.
pub(crate) fn external_key_file(
    options: &VaultOptions,
    profile: &Path,
    initialize: bool,
) -> Hosted<PathBuf> {
    let from_here = |path: &Path| resolve(Path::new(""), path);
    let key_file = from_here(&options.key_file);
    let in_worktrees = |path: &Path| {
        let worktrees = options.worktrees.as_deref().map(from_here);
        worktrees.is_some_and(|worktrees| is_inside(&worktrees, path))
    };
    if is_inside(&from_here(&options.profile), &key_file) || in_worktrees(&key_file) {
        return Err(unsafe_location(OUTSIDE));
    }
    // A path with no folder or no name of its own is the root, which is no key.
    let (Some(folder), Some(name)) = (key_file.parent(), key_file.file_name()) else {
        return Err(HostError::storage());
    };
    let folder = if initialize {
        private_directory(folder)?
    } else {
        std::fs::canonicalize(folder).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => HostError::new(
                Code::NotInitialized,
                "The host master key is missing. Restore the original key; do not generate a replacement for an existing host.",
            ),
            _ => HostError::storage(),
        })?
    };
    let canonical = folder.join(name);
    if is_inside(profile, &canonical) {
        return Err(unsafe_location(OUTSIDE));
    }
    if let Some(worktrees) = &options.worktrees {
        let worktrees = match std::fs::canonicalize(worktrees) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => from_here(worktrees),
            found => found?,
        };
        if is_inside(&worktrees, &canonical) {
            return Err(unsafe_location(
                "Keep the host master key outside task worktrees.",
            ));
        }
    }
    Ok(canonical)
}

/// The store, open until it is closed.
struct Opened {
    folder: PathBuf,
    vault_id: String,
    /// None once it is closed. Held while anything of it is under way, so each is whole before the next, and before the key goes.
    key: Mutex<Option<LessSafeKey>>,
}

/// The host's secrets, sealed in its profile. Cloning it shares it.
#[derive(Clone)]
pub struct Vault(Arc<Opened>);

fn loaded(options: &VaultOptions, initialize: bool) -> Hosted<Opened> {
    let directory = |path: &Path| {
        if initialize {
            private_directory(path)
        } else {
            existing_directory(path)
        }
    };
    let profile = directory(&options.profile)?;
    let folder = directory(&profile.join("secrets"))?;
    let metadata = profile.join("host-vault.json");
    let before = read(&metadata, 4096)?;
    if before.is_none() && !initialize {
        return Err(not_initialized());
    }
    if before.is_none() && std::fs::read_dir(&folder)?.next().is_some() {
        return Err(HostError::new(
            Code::CorruptVault,
            "Existing secrets have no headless vault metadata. Import them explicitly; initialization cannot replace desktop keyring encryption.",
        ));
    }
    let key_file = external_key_file(options, &profile, initialize)?;
    if before.is_none() {
        let made = KeyBytes(random::<KEY_BYTES>()?.to_vec());
        create_private(&key_file, &made.0)?;
    }
    let key = read_alone(&key_file, KEY_BYTES)?.map(KeyBytes).ok_or_else(|| {
        HostError::new(
            Code::NotInitialized,
            "The host master key is missing. Restore the original key; initialization never replaces the key of an existing vault.",
        )
    })?;
    if key.0.len() != KEY_BYTES {
        return Err(HostError::invalid(
            "The host master key must contain exactly 32 random bytes.",
        ));
    }
    let key_id = hex(digest(&SHA256, &key.0).as_ref());
    if before.is_none() {
        let made = VaultMetadata {
            version: 1,
            vault_id: hex(&random::<16>()?),
            key_id: key_id.clone(),
        };
        let made = serde_json::to_vec(&made).map_err(|_| HostError::storage())?;
        create_private(&metadata, &made)?;
    }
    let kept = read(&metadata, 4096)?.unwrap_or_default();
    let kept = VaultMetadata::read(&kept).ok_or_else(|| {
        HostError::new(
            Code::CorruptVault,
            "The encrypted host vault metadata is invalid. Restore it from a backup.",
        )
    })?;
    if kept.key_id != key_id {
        return Err(HostError::new(
            Code::WrongKey,
            "This master key does not match the encrypted host vault. Restore its original key.",
        ));
    }
    let sealing = UnboundKey::new(&AES_256_GCM, &key.0).map_err(|_| HostError::storage())?;
    Ok(Opened {
        folder,
        vault_id: kept.vault_id,
        key: Mutex::new(Some(LessSafeKey::new(sealing))),
    })
}

/// Makes the vault, and its key, where there is none yet: one that is there is only looked at.
pub async fn initialize_vault(options: VaultOptions) -> Hosted<()> {
    on_disk(move || loaded(&options, true)).await.map(drop)
}

fn unreadable() -> SecretsUnavailable {
    SecretsUnavailable {
        reason: "This encrypted secret could not be read safely. Restore it with its original host key, or sign in again.".to_owned(),
        keyring: false,
        unreadable: true,
    }
}

fn unavailable(words: &str) -> SecretsUnavailable {
    SecretsUnavailable {
        reason: words.to_owned(),
        keyring: false,
        unreadable: false,
    }
}

/// How one of the store's files couldn't be kept or read: one that isn't this account's alone is none of its.
fn on_store(error: impl Into<HostError>) -> SecretsUnavailable {
    match error.into().code {
        Code::UnsafePermissions => unreadable(),
        _ => unavailable(
            "The encrypted host secret store is unavailable. Check permissions and free disk space.",
        ),
    }
}

impl Opened {
    /// What a secret is sealed in with.
    fn sealed_with(&self, name: &str) -> Aad<Vec<u8>> {
        let said = serde_json::json!(["althar.host.secret", 1, self.vault_id, name]);
        Aad::from(said.to_string().into_bytes())
    }

    fn path_of(&self, name: &str) -> Result<PathBuf, SecretsUnavailable> {
        let is_in = |one: u8| one.is_ascii_alphanumeric() || matches!(one, b'_' | b'-');
        let bytes = name.as_bytes();
        let is_name = (1..=200).contains(&bytes.len())
            && is_in(bytes[0])
            && bytes.iter().all(|one| is_in(*one) || *one == b'.');
        if !is_name {
            return Err(unreadable());
        }
        Ok(self.folder.join(format!("{name}.json")))
    }

    fn set(&self, key: &LessSafeKey, name: &str, value: &Secret) -> Result<(), SecretsUnavailable> {
        let path = self.path_of(name)?;
        let plain = value.told().as_bytes();
        if plain.len() > MAX_SECRET_BYTES {
            return Err(unreadable());
        }
        // One there that isn't this account's alone isn't written over.
        read(&path, MAX_SEALED_BYTES).map_err(on_store)?;
        let iv = random::<12>().map_err(on_store)?;
        let mut sealed = plain.to_vec();
        let tag = key.seal_in_place_separate_tag(
            Nonce::assume_unique_for_key(iv),
            self.sealed_with(name),
            &mut sealed,
        );
        let tag = tag.map_err(|_| on_store(HostError::storage()))?;
        let envelope = Envelope {
            version: 1,
            iv: URL_SAFE_NO_PAD.encode(iv),
            tag: URL_SAFE_NO_PAD.encode(tag),
            ciphertext: URL_SAFE_NO_PAD.encode(sealed),
        };
        let envelope = serde_json::to_vec(&envelope).map_err(|_| on_store(HostError::storage()))?;
        write_private(&path, &envelope).map_err(on_store)
    }

    fn get(&self, key: &LessSafeKey, name: &str) -> Result<Option<Secret>, SecretsUnavailable> {
        let stored = read(&self.path_of(name)?, MAX_SEALED_BYTES).map_err(on_store)?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let opened = || {
            let envelope: Envelope = serde_json::from_slice(&stored).ok()?;
            // Each said the one way it can be: with bits left over, it isn't read.
            let bytes = |text: &str| URL_SAFE_NO_PAD.decode(text).ok();
            let iv: [u8; 12] = bytes(&envelope.iv)?.try_into().ok()?;
            let tag = bytes(&envelope.tag)?;
            let mut sealed = bytes(&envelope.ciphertext)?;
            if envelope.version != 1 || tag.len() != TAG_BYTES {
                return None;
            }
            sealed.extend(tag);
            let nonce = Nonce::assume_unique_for_key(iv);
            let plain = key.open_in_place(nonce, self.sealed_with(name), &mut sealed);
            let secret = std::str::from_utf8(plain.ok()?).ok().map(Secret::new);
            sealed.fill(0);
            secret
        };
        opened().map(Some).ok_or_else(unreadable)
    }
}

impl Vault {
    /// Opens a vault that is there.
    pub async fn open(options: VaultOptions) -> Hosted<Self> {
        let opened = on_disk(move || loaded(&options, false)).await?;
        Ok(Self(Arc::new(opened)))
    }

    /// Lets go of the key, once what is under way is over: whoever still has the store is refused.
    pub async fn close(&self) {
        *self.0.key.lock().await = None;
    }

    /// Does one thing with the store, off the threads that answer, one at a time. Begun, it is done, whoever asked having gone.
    async fn does<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Opened, &LessSafeKey) -> Result<T, SecretsUnavailable> + Send + 'static,
    ) -> Result<T, SecretsUnavailable> {
        let store = self.0.clone();
        on_disk(move || {
            let key = store.key.blocking_lock();
            let Some(key) = key.as_ref() else {
                return Err(unavailable("The encrypted host secret store is closed."));
            };
            existing_directory(&store.folder).map_err(on_store)?;
            work(&store, key)
        })
        .await
    }
}

impl Secrets for Vault {
    fn set<'a>(
        &'a self,
        name: &'a str,
        value: Secret,
    ) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        let name = name.to_owned();
        Box::pin(self.does(move |store, key| store.set(key, &name, &value)))
    }

    fn get<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, SecretsUnavailable>> {
        let name = name.to_owned();
        Box::pin(self.does(move |store, key| store.get(key, &name)))
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        let name = name.to_owned();
        Box::pin(self.does(move |store, _| {
            remove_private(&store.path_of(&name)?, MAX_SEALED_BYTES).map_err(on_store)
        }))
    }
}
