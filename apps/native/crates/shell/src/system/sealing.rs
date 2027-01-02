//! The runtime's secrets, such as a code host's token, sealed and opened with the system's keyring as the runtime asks
//! (`seal`, `open`), as Electron's main does with `safeStorage` (apps/desktop/src/main/system/sealing.ts, keyring.ts):
//! the runtime keeps them sealed and never holds the key. Sealed as Electron seals ([`oscrypt`](super::oscrypt)), with
//! the key Electron's Althar keeps, so a person moving from the Electron app keeps their sign-ins, and back.
//!
//! - **Linux**: the password Chromium keeps in the Secret Service (gnome-keyring, KWallet, KeePassXC), labelled
//!   "Chromium Safe Storage", by `application` = `Althar` under the schema `chrome_libsecret_os_crypt_password_v2`,
//!   made the first time as Chromium makes it; sealed `v11`. Where there is no Secret Service it fails as a missing
//!   keyring, never falling back to plain text, as Althar's Electron refuses `basic_text`. In a Flatpak it is sealed `v12`
//!   with the Secret portal's key for the app ([`secret_portal`](super::secret_portal)), and only where there is none
//!   with the keyring's. A `v10`, Chromium's fixed key, is never opened. Started with `--password-store=kwallet`, KWallet
//!   is asked by its own calls ([`kwallet`](super::kwallet)), as Electron asks it then.
//! - **macOS** (unverified, no runner): the Keychain's generic password, service `Althar Safe Storage`, account
//!   `Althar Key`, sealed `v10` with 1003 rounds. Which account name Electron 44 uses wasn't confirmed on a Mac.
//! - **Windows** (unverified, no runner, not compiled here): the AES-256 key in Electron's `Local State` in the
//!   window's data folder, sealed by DPAPI, and AES-256-GCM; sealed `v10`.
//!
//! The keyring may ask the person (to unlock it), so asks are answered on a thread of their own, in order, never the
//! window's ([`Sealing`]). It asks once, though the runtime's secrets and the workspaces' keys are opened on two threads
//! ([`Shared`]), and not over the window as it opens ([`keyring_asks`](super::keyring_asks)).

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::sync::OnceLock;
use std::sync::mpsc;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::keyring_asks;
use super::oscrypt::{self, Format};
use crate::runtime::{Hidden, Sealed};

/// The name Electron's Althar gives `safeStorage` (`app.setName('Althar')`), which names its key in the keyring.
pub const APP_NAME: &str = "Althar";

/// Why a seal or an open failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No keyring or keychain to seal with, or it refused: what the person can put right.
    NoKeyring(String),
    /// In a Flatpak: no Secret portal gave the app its key, and no keyring stands in for it.
    NoPortalKey(String),
    /// The keyring answered, but its key doesn't open this: the sign-in is made again.
    Unreadable,
}

/// A keyring to seal with: the platform's own, or a test's.
pub trait Keyring: Send {
    /// Seals a secret, as bytes Electron's `safeStorage` would have made.
    fn seal(&mut self, plain: &str) -> Result<Vec<u8>, Failure>;
    /// Opens a secret either app sealed.
    fn open(&mut self, sealed: &[u8]) -> Result<String, Failure>;
}

/// What the window says when secrets can't be sealed here: on Linux, what to install; elsewhere, that the keychain is
/// missing.
pub fn keyring_unavailable() -> String {
    let said = althar_words::words().main.app.keyring;
    if cfg!(target_os = "linux") {
        said.no_keyring
    } else {
        said.no_keychain
    }
    .to_owned()
}

fn no_portal_key() -> String {
    (althar_words::words().main.app.keyring.no_portal_key).to_owned()
}

/// The answer the runtime is given: the sealed value in base64, or the opened one, or why not with its marks.
pub fn answer(keyring: &mut dyn Keyring, sealing: bool, value: &str) -> Sealed {
    let result = if sealing {
        keyring.seal(value).map(|sealed| STANDARD.encode(sealed))
    } else {
        match STANDARD.decode(value) {
            Ok(sealed) => keyring.open(&sealed),
            Err(_) => Err(Failure::Unreadable),
        }
    };
    match result {
        Ok(value) => Sealed {
            value: Some(Hidden(value)),
            ..Sealed::default()
        },
        Err(Failure::NoKeyring(_)) => Sealed {
            error: Some(keyring_unavailable()),
            keyring: true,
            ..Sealed::default()
        },
        Err(Failure::NoPortalKey(_)) => Sealed {
            error: Some(no_portal_key()),
            keyring: true,
            ..Sealed::default()
        },
        // A seal no key here opens: marked so the runtime has the sign-in made again rather than report the keychain
        // away, as Electron's main marks it.
        Err(Failure::Unreadable) => Sealed {
            error: Some(
                althar_words::words()
                    .main
                    .app
                    .keyring
                    .portal_unopened
                    .to_owned(),
            ),
            keyring: true,
            unreadable: true,
            ..Sealed::default()
        },
    }
}

/// A new password for the keyring, as Chromium makes one: sixteen random bytes, in base64. Windows' DPAPI keeps none.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn new_password() -> String {
    STANDARD.encode(uuid::Uuid::new_v4().as_bytes())
}

/// Where a keyring's password is kept.
pub trait Passwords: Send {
    /// The password kept for the app, made and kept first where `make` says and there is none.
    fn password(&mut self, make: bool) -> Result<Option<String>, Failure>;
}

/// A keyring whose key Chromium makes from a password: Linux's and a Mac's.
pub struct PasswordKeyring<P> {
    passwords: P,
    tag: &'static [u8; 3],
    rounds: u32,
    key: Option<[u8; 16]>,
    /// When the keyring last refused, and why: the person may have closed its question.
    refused: Option<(Instant, String)>,
}

/// The app's one keyring, where asking it may ask the person: whoever needs it second waits for the first's answer, and
/// has that, a refusal too, rather than put the question again.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
#[derive(Clone)]
struct Shared(Arc<Mutex<Box<dyn Keyring>>>);

#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Shared {
    fn new(keyring: Box<dyn Keyring>) -> Shared {
        Shared(Arc::new(Mutex::new(keyring)))
    }

    /// This app's, made as it is first needed.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn here(make: impl FnOnce() -> Box<dyn Keyring>) -> Shared {
        static HERE: OnceLock<Shared> = OnceLock::new();
        HERE.get_or_init(|| Shared::new(make())).clone()
    }

    fn held(&self) -> MutexGuard<'_, Box<dyn Keyring>> {
        self.0.lock().unwrap_or_else(|held| held.into_inner())
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl Keyring for Shared {
    fn seal(&mut self, plain: &str) -> Result<Vec<u8>, Failure> {
        self.held().seal(plain)
    }

    fn open(&mut self, sealed: &[u8]) -> Result<String, Failure> {
        self.held().open(sealed)
    }
}

/// How long a keyring that refused isn't asked again for what opens by itself, as each question would be the person's to
/// close again. What they do themselves, saving a sign-in, asks at once.
const ASKS_AGAIN: Duration = Duration::from_secs(5 * 60);

impl<P: Passwords> PasswordKeyring<P> {
    pub fn new(passwords: P, tag: &'static [u8; 3], rounds: u32) -> PasswordKeyring<P> {
        PasswordKeyring {
            passwords,
            tag,
            rounds,
            key: None,
            refused: None,
        }
    }

    /// The key, kept for the app's life once read, as Chromium keeps it.
    fn key(&mut self, make: bool) -> Result<Option<[u8; 16]>, Failure> {
        if self.key.is_some() {
            return Ok(self.key);
        }
        if let Some((at, why)) = &self.refused
            && !make
            && at.elapsed() < ASKS_AGAIN
        {
            return Err(Failure::NoKeyring(why.clone()));
        }
        self.refused = None;
        match self.passwords.password(make) {
            Ok(password) => {
                self.key =
                    password.map(|password| oscrypt::key_from(password.as_bytes(), self.rounds));
                Ok(self.key)
            }
            Err(failure) => {
                if let Failure::NoKeyring(why) = &failure {
                    self.refused = Some((Instant::now(), why.clone()));
                }
                Err(failure)
            }
        }
    }
}

impl<P: Passwords> Keyring for PasswordKeyring<P> {
    fn seal(&mut self, plain: &str) -> Result<Vec<u8>, Failure> {
        let key = self
            .key(true)?
            .ok_or_else(|| Failure::NoKeyring("no password was kept".into()))?;
        Ok(oscrypt::seal(self.tag, &key, plain.as_bytes()))
    }

    fn open(&mut self, sealed: &[u8]) -> Result<String, Failure> {
        // Only what this keyring's own key seals: never Chromium's fixed key, nor the portal's.
        if sealed.get(..3) != Some(&self.tag[..]) || oscrypt::format_of(sealed) == Format::Other {
            return Err(Failure::Unreadable);
        }
        let key = self.key(false)?.ok_or(Failure::Unreadable)?;
        let plain = oscrypt::open(&key, sealed).ok_or(Failure::Unreadable)?;
        String::from_utf8(plain).map_err(|_| Failure::Unreadable)
    }
}

/// The Secret Service's password for the app, as Chromium's `KeyStorageLibsecret` keeps it.
#[cfg(target_os = "linux")]
pub struct SecretService {
    app: String,
}

#[cfg(target_os = "linux")]
impl SecretService {
    pub const SCHEMA: &str = "chrome_libsecret_os_crypt_password_v2";
    pub const LABEL: &str = "Chromium Safe Storage";

    pub fn new(app: &str) -> SecretService {
        SecretService {
            app: app.to_owned(),
        }
    }

    async fn find(&self, make: bool) -> Result<Option<String>, oo7::dbus::Error> {
        let service = oo7::dbus::Service::new().await?;
        let wanted = [("application", self.app.as_str())];
        for collection in service.collections().await? {
            for item in collection.search_items(&wanted).await? {
                // One of another schema that happens to name the app isn't Chromium's.
                let attributes = item.attributes().await?;
                if attributes
                    .get("xdg:schema")
                    .is_some_and(|schema| schema != Self::SCHEMA)
                {
                    continue;
                }
                if item.is_locked().await? {
                    // What the person asks for themselves is asked at once.
                    if !make {
                        keyring_asks::wait();
                    }
                    item.unlock(None).await?;
                }
                let secret = item.secret().await?;
                return Ok(Some(String::from_utf8_lossy(&secret).into_owned()));
            }
        }
        if !make {
            return Ok(None);
        }
        let password = new_password();
        let collection = service.default_collection().await?;
        if collection.is_locked().await? {
            collection.unlock(None).await?;
        }
        let attributes = [
            ("application", self.app.as_str()),
            ("xdg:schema", Self::SCHEMA),
        ];
        collection
            .create_item(
                Self::LABEL,
                &attributes,
                oo7::Secret::text(&password),
                true,
                None,
            )
            .await?;
        Ok(Some(password))
    }
}

#[cfg(target_os = "linux")]
impl Passwords for SecretService {
    fn password(&mut self, make: bool) -> Result<Option<String>, Failure> {
        zbus::block_on(self.find(make)).map_err(|error| Failure::NoKeyring(error.to_string()))
    }
}

/// The platform's own keyring. `window` is the window's data folder, Electron's user data, where Windows keeps its
/// `Local State`.
#[cfg(target_os = "linux")]
pub fn system_keyring(_window: &std::path::Path) -> Box<dyn Keyring> {
    if std::env::var_os("FLATPAK_ID").is_some() {
        return Box::new(PortalKeyring::new());
    }
    if let Some(kwallet) = super::kwallet::KWallet::asked(crate::arguments().into_iter()) {
        return Box::new(PasswordKeyring::new(kwallet, b"v11", oscrypt::LINUX_ROUNDS));
    }
    Box::new(Shared::here(|| Box::new(secret_service())))
}

#[cfg(target_os = "linux")]
fn secret_service() -> PasswordKeyring<SecretService> {
    PasswordKeyring::new(SecretService::new(APP_NAME), b"v11", oscrypt::LINUX_ROUNDS)
}

/// A Flatpak's keyring (keyring.ts, `sealWithPortal`): the Secret portal's key for the app, and the session's keyring
/// where the portal gives none. What the portal's key sealed only it opens.
#[cfg(target_os = "linux")]
pub struct PortalKeyring<P = SecretService> {
    ask: fn() -> Result<[u8; 32], Failure>,
    /// The portal's key, kept for the app's life once it is given.
    key: Option<[u8; 32]>,
    session: PasswordKeyring<P>,
}

#[cfg(target_os = "linux")]
impl PortalKeyring {
    pub fn new() -> PortalKeyring {
        PortalKeyring {
            ask: super::secret_portal::key,
            key: None,
            session: secret_service(),
        }
    }
}

#[cfg(target_os = "linux")]
impl Default for PortalKeyring {
    fn default() -> PortalKeyring {
        PortalKeyring::new()
    }
}

#[cfg(target_os = "linux")]
impl<P> PortalKeyring<P> {
    fn key(&mut self) -> Result<[u8; 32], Failure> {
        if let Some(key) = self.key {
            return Ok(key);
        }
        let key = (self.ask)()?;
        self.key = Some(key);
        Ok(key)
    }
}

#[cfg(target_os = "linux")]
impl<P: Passwords> Keyring for PortalKeyring<P> {
    fn seal(&mut self, plain: &str) -> Result<Vec<u8>, Failure> {
        let missing = match self.key() {
            Ok(key) => {
                return oscrypt::seal_gcm(b"v12", &key, plain.as_bytes())
                    .ok_or(Failure::Unreadable);
            }
            Err(missing) => missing,
        };
        match self.session.seal(plain) {
            Err(Failure::NoKeyring(_)) => Err(missing),
            sealed => sealed,
        }
    }

    fn open(&mut self, sealed: &[u8]) -> Result<String, Failure> {
        if oscrypt::format_of(sealed) != Format::V12 {
            return self.session.open(sealed);
        }
        let key = self.key().map_err(|_| Failure::Unreadable)?;
        let plain = oscrypt::open_gcm(&key, sealed).ok_or(Failure::Unreadable)?;
        String::from_utf8(plain).map_err(|_| Failure::Unreadable)
    }
}

/// `errSecItemNotFound`: the Keychain keeps no password by that name yet.
#[cfg(target_os = "macos")]
const NOT_KEPT: i32 = -25300;

/// The Keychain's password for the app: pairing.spec.ts tries it on a Mac.
#[cfg(target_os = "macos")]
pub struct Keychain {
    service: String,
    account: String,
}

#[cfg(target_os = "macos")]
impl Passwords for Keychain {
    fn password(&mut self, make: bool) -> Result<Option<String>, Failure> {
        use security_framework::os::macos::keychain::SecKeychain;
        use security_framework::passwords::{get_generic_password, set_generic_password};
        let read = || get_generic_password(&self.service, &self.account);
        // First with no dialog: only where the Keychain won't answer without one does it wait to be put, unless the
        // person asked for this themselves.
        let quietly = SecKeychain::disable_user_interaction()
            .ok()
            .map(|_quiet| read());
        let read = match quietly {
            Some(read)
                if read
                    .as_ref()
                    .map_or_else(|error| error.code() == NOT_KEPT, |_| true) =>
            {
                read
            }
            _ => {
                if !make {
                    keyring_asks::wait();
                }
                read()
            }
        };
        match read {
            Ok(password) => Ok(Some(String::from_utf8_lossy(&password).into_owned())),
            Err(error) if error.code() == NOT_KEPT => {
                if !make {
                    return Ok(None);
                }
                let password = new_password();
                set_generic_password(&self.service, &self.account, password.as_bytes())
                    .map_err(|error| Failure::NoKeyring(error.to_string()))?;
                Ok(Some(password))
            }
            Err(error) => Err(Failure::NoKeyring(error.to_string())),
        }
    }
}

/// The mock Keychain Playwright gives the Electron app (`use-mock-keychain`), for the native one under the specs' driver:
/// a spec's home holds no keychain, and a Mac asks about that in a dialog nobody answers. Its password is Chromium's, so
/// either app opens what the other sealed. A spec of the real one says so (`ALTHAR_NATIVE_KEYRING`), as in Electron, and
/// no release has it.
#[cfg(all(target_os = "macos", feature = "test-hooks"))]
struct MockKeychain;

#[cfg(all(target_os = "macos", feature = "test-hooks"))]
impl MockKeychain {
    fn wanted() -> bool {
        std::env::var_os("ALTHAR_DRIVER").is_some()
            && std::env::var_os("ALTHAR_NATIVE_KEYRING").is_none_or(|real| real != "1")
    }
}

#[cfg(all(target_os = "macos", feature = "test-hooks"))]
impl Passwords for MockKeychain {
    fn password(&mut self, _make: bool) -> Result<Option<String>, Failure> {
        Ok(Some("mock_password".to_owned()))
    }
}

#[cfg(target_os = "macos")]
pub fn system_keyring(_window: &std::path::Path) -> Box<dyn Keyring> {
    #[cfg(feature = "test-hooks")]
    if MockKeychain::wanted() {
        return Box::new(PasswordKeyring::new(
            MockKeychain,
            b"v10",
            oscrypt::MAC_ROUNDS,
        ));
    }
    let passwords = Keychain {
        service: format!("{APP_NAME} Safe Storage"),
        account: format!("{APP_NAME} Key"),
    };
    Box::new(Shared::here(|| {
        Box::new(PasswordKeyring::new(passwords, b"v10", oscrypt::MAC_ROUNDS))
    }))
}

#[cfg(windows)]
pub use local_state::system_keyring;

/// Windows: the key Electron keeps in `Local State`, sealed by DPAPI, and AES-256-GCM, as Chromium's
/// `os_crypt_win.cc`: pairing.spec.ts tries it on Windows.
#[cfg(windows)]
mod local_state {
    use std::path::{Path, PathBuf};

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData,
    };

    use super::{Failure, Keyring, oscrypt};

    const DPAPI: &[u8] = b"DPAPI";

    fn dpapi(protect: bool, data: &[u8]) -> Option<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: both blobs live across the call; the output is the system's, copied and then freed.
        let done = unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    &mut output,
                )
            }
        };
        if done == 0 {
            return None;
        }
        // SAFETY: the system wrote `cbData` bytes at `pbData`, which are copied before it is freed.
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
        unsafe { LocalFree(output.pbData as _) };
        Some(bytes)
    }

    struct LocalState {
        file: PathBuf,
        key: Option<[u8; 32]>,
    }

    impl LocalState {
        fn key(&mut self, make: bool) -> Result<Option<[u8; 32]>, Failure> {
            if let Some(key) = self.key {
                return Ok(Some(key));
            }
            let text = match althar_client::kept::read(&self.file) {
                Ok(kept) => String::from_utf8_lossy(&kept.unwrap_or_default()).into_owned(),
                // Held for a moment, as by what looks for viruses: never taken for one that isn't there, whose key would be
                // made anew over the one that opens every secret kept.
                Err(error) => return Err(Failure::NoKeyring(error.to_string())),
            };
            let read = (serde_json::from_str(&text).ok()).filter(serde_json::Value::is_object);
            if read.is_none() && make && !text.is_empty() {
                // Damaged, and the key may be in it still: put beside, never written over.
                althar_client::kept::put_aside(&self.file)
                    .map_err(|error| Failure::NoKeyring(error.to_string()))?;
            }
            let mut state: serde_json::Value = read.unwrap_or_else(|| serde_json::json!({}));
            if let Some(kept) = state["os_crypt"]["encrypted_key"].as_str() {
                let opened: Option<[u8; 32]> = (STANDARD.decode(kept).ok())
                    .and_then(|sealed| dpapi(false, sealed.strip_prefix(DPAPI)?))
                    .and_then(|opened| opened.try_into().ok());
                if opened.is_some() {
                    self.key = opened;
                    return Ok(self.key);
                }
                if !make {
                    return Err(Failure::Unreadable);
                }
                // Windows can't open it, as after its password was reset: a new sign-in is sealed by a new key, or none could
                // be kept again. The old one stays beside it.
                state["os_crypt"]["unopened_key"] = serde_json::Value::from(kept.to_owned());
            }
            if !make {
                return Ok(None);
            }
            let mut key = [0u8; 32];
            key[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            key[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            let sealed =
                dpapi(true, &key).ok_or_else(|| Failure::NoKeyring("DPAPI refused".into()))?;
            let mut kept = DPAPI.to_vec();
            kept.extend(sealed);
            state["os_crypt"]["encrypted_key"] = serde_json::Value::from(STANDARD.encode(kept));
            // Whole or not at all, and on the disk: half of it would lose the key, and every secret sealed with it.
            althar_client::kept::write(&self.file, state.to_string().as_bytes())
                .map_err(|error| Failure::NoKeyring(error.to_string()))?;
            self.key = Some(key);
            Ok(self.key)
        }
    }

    impl Keyring for LocalState {
        fn seal(&mut self, plain: &str) -> Result<Vec<u8>, Failure> {
            let key = self
                .key(true)?
                .ok_or_else(|| Failure::NoKeyring("no key".into()))?;
            oscrypt::seal_gcm(b"v10", &key, plain.as_bytes()).ok_or(Failure::Unreadable)
        }

        fn open(&mut self, sealed: &[u8]) -> Result<String, Failure> {
            if oscrypt::format_of(sealed) != oscrypt::Format::V10 {
                return Err(Failure::Unreadable);
            }
            let key = self.key(false)?.ok_or(Failure::Unreadable)?;
            let plain = oscrypt::open_gcm(&key, sealed).ok_or(Failure::Unreadable)?;
            String::from_utf8(plain).map_err(|_| Failure::Unreadable)
        }
    }

    pub fn system_keyring(window: &Path) -> Box<dyn Keyring> {
        Box::new(LocalState {
            file: window.join("Local State"),
            key: None,
        })
    }
}

/// An ask of the runtime's: whose request, seal or open, and what.
struct Ask {
    request_id: String,
    sealing: bool,
    value: Hidden,
}

/// Answers the runtime's seals and opens on a thread of its own, in the order they came, each answer handed to
/// `answered` there.
pub struct Sealing {
    asks: mpsc::Sender<Ask>,
}

impl Sealing {
    pub fn start(
        mut keyring: Box<dyn Keyring>,
        answered: impl Fn(String, Sealed) + Send + 'static,
    ) -> std::io::Result<Sealing> {
        let (asks, asked) = mpsc::channel::<Ask>();
        std::thread::Builder::new()
            .name("althar-keyring".into())
            .spawn(move || {
                while let Ok(ask) = asked.recv() {
                    let sealed = answer(keyring.as_mut(), ask.sealing, &ask.value.0);
                    answered(ask.request_id, sealed);
                }
            })?;
        Ok(Sealing { asks })
    }

    /// Seals (`sealing`) or opens a secret for the runtime.
    pub fn ask(&self, request_id: String, sealing: bool, value: Hidden) {
        let _ = self.asks.send(Ask {
            request_id,
            sealing,
            value,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keyring that keeps its password in memory, or has none to give.
    struct Memory(Option<String>, bool);

    impl Passwords for Memory {
        fn password(&mut self, make: bool) -> Result<Option<String>, Failure> {
            if !self.1 {
                return Err(Failure::NoKeyring("no Secret Service".into()));
            }
            if self.0.is_none() && make {
                self.0 = Some(new_password());
            }
            Ok(self.0.clone())
        }
    }

    #[test]
    fn a_keyring_that_refused_is_asked_again_only_by_the_person_for_a_while() {
        struct Closed(std::sync::Arc<std::sync::atomic::AtomicU32>);
        impl Passwords for Closed {
            fn password(&mut self, _: bool) -> Result<Option<String>, Failure> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err(Failure::NoKeyring("the prompt was closed".into()))
            }
        }
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut keyring = PasswordKeyring::new(Closed(asked.clone()), b"v11", 1);
        let sealed = oscrypt::seal(b"v11", &[0; 16], b"token");
        for _ in 0..3 {
            assert!(matches!(keyring.open(&sealed), Err(Failure::NoKeyring(_))));
        }
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(keyring.seal("a new sign-in").is_err());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn two_that_need_the_keyring_put_its_question_once() {
        use std::sync::atomic::{AtomicU32, Ordering};
        /// A keyring whose question stays open a moment, as the person's answer takes; `Err` where they close it.
        struct Asked(std::sync::Arc<AtomicU32>, Result<(), ()>);
        impl Passwords for Asked {
            fn password(&mut self, _: bool) -> Result<Option<String>, Failure> {
                self.0.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                let closed = |()| Failure::NoKeyring("closed".into());
                self.1.map(|()| Some("a password".into())).map_err(closed)
            }
        }
        let key = oscrypt::key_from(b"a password", oscrypt::LINUX_ROUNDS);
        let sealed = oscrypt::seal(b"v11", &key, b"the token");
        for (answer, opened) in [
            (Ok(()), Ok("the token".to_owned())),
            (Err(()), Err(Failure::NoKeyring("closed".into()))),
        ] {
            let asked = std::sync::Arc::new(AtomicU32::new(0));
            let keyring =
                PasswordKeyring::new(Asked(asked.clone(), answer), b"v11", oscrypt::LINUX_ROUNDS);
            let shared = Shared::new(Box::new(keyring));
            let both = [shared.clone(), shared].map(|mut one| {
                let sealed = sealed.clone();
                std::thread::spawn(move || one.open(&sealed))
            });
            for one in both {
                assert_eq!(one.join().unwrap(), opened);
            }
            assert_eq!(asked.load(Ordering::SeqCst), 1);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_flatpak_seals_with_the_portals_key_and_with_the_keyrings_only_without_it() {
        let flatpak = |ask, session: Memory| PortalKeyring {
            ask,
            key: None,
            session: PasswordKeyring::new(session, b"v11", 1),
        };
        let given = || Ok([7; 32]);
        let none = || Err(Failure::NoPortalKey("no portal".into()));
        let password = || Memory(Some("PDvhjyCm/eOIjoXCsEkfgQ==".into()), true);
        // The portal's key first, though there is a keyring; what an earlier run sealed with that opens still.
        let mut both = flatpak(given, password());
        let sealed = answer(&mut both, true, "a").value.unwrap().0;
        assert!(STANDARD.decode(&sealed).unwrap().starts_with(b"v12"));
        assert_eq!(answer(&mut both, false, &sealed).value.unwrap().0, "a");
        let earlier = answer(&mut both, false, "djExRPOGOh0EeqrHbiN4HftxWQ==");
        assert_eq!(earlier.value.unwrap().0, "the token");
        // The keyring's where the portal gives none, which can't open what the portal's sealed.
        let mut session = flatpak(none, password());
        let by_keyring = answer(&mut session, true, "a").value.unwrap().0;
        assert!(STANDARD.decode(&by_keyring).unwrap().starts_with(b"v11"));
        assert!(answer(&mut session, false, &sealed).unreadable);
        // Neither: said in the Flatpak's words, and nothing kept in plain text.
        let refused = answer(&mut flatpak(none, Memory(None, false)), true, "a");
        assert_eq!(refused.error, Some(no_portal_key()));
        assert!(refused.value.is_none() && refused.keyring && !refused.unreadable);
    }

    #[test]
    fn seals_and_opens_with_the_keyrings_password_and_says_why_not_with_its_marks() {
        let mut keyring = PasswordKeyring::new(
            Memory(Some("PDvhjyCm/eOIjoXCsEkfgQ==".into()), true),
            b"v11",
            1,
        );
        let opened = answer(&mut keyring, false, "djExRPOGOh0EeqrHbiN4HftxWQ==");
        assert_eq!(opened.value, Some(Hidden("the token".into())));
        let sealed = answer(&mut keyring, true, "another").value.unwrap();
        assert_eq!(
            answer(&mut keyring, false, &sealed.0).value,
            Some(Hidden("another".into()))
        );
        // Chromium's fixed key (v10) and the portal's (v12) are never opened here: the sign-in is made again.
        let fixed = STANDARD.encode(oscrypt::seal(
            b"v10",
            &oscrypt::key_from(b"peanuts", 1),
            b"x",
        ));
        let refused = answer(&mut keyring, false, &fixed);
        assert!(refused.value.is_none() && refused.keyring && refused.unreadable);
        assert!(answer(&mut keyring, false, &STANDARD.encode(b"v12whatever")).unreadable);
        // No Secret Service: a missing keyring, never plain text.
        let mut missing = PasswordKeyring::new(Memory(None, false), b"v11", 1);
        let refused = answer(&mut missing, true, "secret");
        assert_eq!(refused.error, Some(keyring_unavailable()));
        assert!(refused.keyring && !refused.unreadable && refused.value.is_none());
        // A keyring that has no password yet opens nothing, and makes one only to seal.
        let mut fresh = PasswordKeyring::new(Memory(None, true), b"v11", 1);
        assert!(answer(&mut fresh, false, "djExRPOGOh0EeqrHbiN4HftxWQ==").unreadable);
        assert!(answer(&mut fresh, true, "x").value.is_some());
    }

    #[test]
    fn answers_on_a_thread_of_its_own_in_order() {
        let (told, heard) = mpsc::channel();
        let sealing = Sealing::start(
            Box::new(PasswordKeyring::new(Memory(None, true), b"v11", 1)),
            move |request_id, sealed| told.send((request_id, sealed)).unwrap(),
        )
        .unwrap();
        sealing.ask("a".into(), true, Hidden("one".into()));
        sealing.ask("b".into(), false, Hidden("!!".into()));
        let (first, sealed) = heard.recv().unwrap();
        assert_eq!(first, "a");
        assert!(sealed.value.is_some());
        let (second, opened) = heard.recv().unwrap();
        assert_eq!(second, "b");
        assert!(opened.unreadable);
    }
}
