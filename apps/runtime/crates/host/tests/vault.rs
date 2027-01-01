//! The host's encrypted secrets, and where it keeps its workspace, as the TypeScript's own tests hold them
//! (apps/host/tests/service/vault.test.ts, tests/config/configuration.test.ts), and a vault the TypeScript sealed.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

use althar_kit::files::{private_temp, write_private};
use althar_rt_host::config::configuration::configured_home;
use althar_rt_host::config::error::Code;
use althar_rt_host::config::options::{HostOptions, parse_options};
use althar_rt_host::service::vault::{Vault, VaultOptions, initialize_vault};
use althar_rt_place::secrets::{Secrets, SecretsUnavailable};
use althar_web::Secret;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tempfile::TempDir;

struct At {
    _root: TempDir,
    options: VaultOptions,
}

impl At {
    fn new() -> Self {
        let root = private_temp("althar-host-test-").unwrap();
        let options = VaultOptions {
            profile: root.path().join("profile"),
            key_file: root.path().join("credentials/master-key"),
            worktrees: None,
        };
        Self {
            _root: root,
            options,
        }
    }

    async fn made() -> Self {
        let at = Self::new();
        at.initialize().await.unwrap();
        at
    }

    async fn initialize(&self) -> Result<(), Code> {
        refusal(initialize_vault(self.options.clone()).await)
    }

    async fn open(&self) -> Vault {
        Vault::open(self.options.clone()).await.unwrap()
    }

    async fn refused(&self) -> Code {
        refused_open(self.options.clone()).await
    }

    fn secret(&self, file: &str) -> PathBuf {
        self.options.profile.join("secrets").join(file)
    }

    fn secrets(&self) -> Vec<String> {
        let found = fs::read_dir(self.options.profile.join("secrets")).unwrap();
        found
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

fn refusal<T>(made: Result<T, althar_rt_host::config::error::HostError>) -> Result<T, Code> {
    made.map_err(|error| error.code)
}

async fn refused_open(options: VaultOptions) -> Code {
    refusal(Vault::open(options).await.map(drop)).unwrap_err()
}

async fn get(vault: &Vault, name: &str) -> Result<Option<String>, SecretsUnavailable> {
    let found = vault.get(name).await?;
    Ok(found.map(|found| found.told().to_owned()))
}

async fn set(vault: &Vault, name: &str, value: &str) -> Result<(), SecretsUnavailable> {
    vault.set(name, Secret::new(value)).await
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[tokio::test]
async fn only_ciphertext_is_in_the_profile_and_a_vault_is_made_once() {
    let at = At::made().await;
    let key = &at.options.key_file;
    let original = fs::read(key).unwrap();
    let offline = key.with_extension("offline");
    fs::rename(key, &offline).unwrap();
    assert_eq!(at.initialize().await, Err(Code::NotInitialized));
    assert!(!key.exists());
    fs::rename(&offline, key).unwrap();

    let vault = at.open().await;
    assert_eq!(get(&vault, "connection.one").await.unwrap(), None);
    set(&vault, "connection.one", "made-up-for-a-test")
        .await
        .unwrap();
    let found = get(&vault, "connection.one").await.unwrap();
    assert_eq!(found.as_deref(), Some("made-up-for-a-test"));
    vault.close().await;
    let sealed = fs::read_to_string(at.secret("connection.one.json")).unwrap();
    assert!(!sealed.contains("made-up-for-a-test"));

    at.initialize().await.unwrap();
    assert_eq!(fs::read(key).unwrap(), original);
    let vault = at.open().await;
    let found = get(&vault, "connection.one").await.unwrap();
    assert_eq!(found.as_deref(), Some("made-up-for-a-test"));
    vault.remove("connection.one").await.unwrap();
    vault.remove("connection.one").await.unwrap();
    assert_eq!(get(&vault, "connection.one").await.unwrap(), None);
    assert!(at.secrets().is_empty());
}

#[tokio::test]
async fn a_missing_or_different_key_is_refused_and_replaces_nothing() {
    let at = At::new();
    assert_eq!(at.refused().await, Code::NotInitialized);
    at.initialize().await.unwrap();
    set(&at.open().await, "one", "keep me").await.unwrap();
    let key = &at.options.key_file;
    let original = fs::read(key).unwrap();
    fs::write(key, [7; 32]).unwrap();
    assert_eq!(at.refused().await, Code::WrongKey);
    assert_eq!(at.initialize().await, Err(Code::WrongKey));
    fs::write(key, original).unwrap();
    let found = get(&at.open().await, "one").await.unwrap();
    assert_eq!(found.as_deref(), Some("keep me"));
}

#[tokio::test]
async fn a_secret_is_read_by_its_own_name_and_whole() {
    let at = At::made().await;
    let vault = at.open().await;
    set(&vault, "one", "keep me").await.unwrap();
    let sealed = fs::read_to_string(at.secret("one.json")).unwrap();
    fs::copy(at.secret("one.json"), at.secret("two.json")).unwrap();
    assert!(get(&vault, "two").await.unwrap_err().unreadable);

    // Any part of it changed, or said another way, isn't read.
    let sealed: serde_json::Value = serde_json::from_str(&sealed).unwrap();
    for (part, value) in [
        ("version", json!(2)),
        ("iv", json!("!bad")),
        ("iv", json!("AAAAAAAAAAAAAAA")),
        ("iv", json!(format!("{}=", sealed["iv"].as_str().unwrap()))),
        ("tag", json!("")),
        ("tag", json!("AAAAAAAAAAAAAAAAAAAAAA")),
        ("ciphertext", json!("")),
    ] {
        let mut changed = sealed.clone();
        changed[part] = value;
        fs::write(at.secret("one.json"), changed.to_string()).unwrap();
        assert!(get(&vault, "one").await.unwrap_err().unreadable, "{part}");
    }
    fs::write(at.secret("one.json"), r#"{"version":999}"#).unwrap();
    assert!(get(&vault, "one").await.unwrap_err().unreadable);

    for name in ["../escape", "", ".hidden", "a/b", &"x".repeat(201)] {
        assert!(set(&vault, name, "value").await.unwrap_err().unreadable);
    }
    let large = "x".repeat(1_048_577);
    assert!(set(&vault, "large", &large).await.unwrap_err().unreadable);
    set(&vault, "large", &large[1..]).await.unwrap();
    assert_eq!(get(&vault, "large").await.unwrap().unwrap(), large[1..]);

    let secrets = at.options.profile.join("secrets");
    fs::rename(&secrets, at.options.profile.join("secrets.offline")).unwrap();
    assert!(!get(&vault, "one").await.unwrap_err().unreadable);
}

#[tokio::test]
async fn an_exposed_key_a_link_and_a_key_kept_with_the_profile_are_refused() {
    let at = At::made().await;
    mode(&at.options.key_file, 0o644);
    assert_eq!(at.refused().await, Code::UnsafePermissions);
    mode(&at.options.key_file, 0o600);
    let linked = at.options.profile.join("linked-key");
    symlink(&at.options.key_file, &linked).unwrap();
    let options = VaultOptions {
        key_file: linked,
        ..at.options.clone()
    };
    assert_eq!(refused_open(options).await, Code::UnsafeKeyLocation);
    let vault = at.open().await;
    symlink(&at.options.key_file, at.secret("link.json")).unwrap();
    assert!(get(&vault, "link").await.unwrap_err().unreadable);
    assert!(vault.remove("link").await.unwrap_err().unreadable);
    assert!(set(&vault, "link", "over it").await.unwrap_err().unreadable);
    assert_eq!(fs::read(&at.options.key_file).unwrap().len(), 32);
}

#[tokio::test]
async fn what_is_asked_at_once_is_done_in_turn_and_nothing_once_it_is_closed() {
    let at = At::made().await;
    let vault = at.open().await;
    let all = (0..12).map(|one| {
        let vault = vault.clone();
        async move { set(&vault, "shared", &format!("value-{one}")).await }
    });
    for done in futures_util::future::join_all(all).await {
        done.unwrap();
    }
    let found = get(&vault, "shared").await.unwrap().unwrap();
    assert!(found.starts_with("value-"));
    assert_eq!(at.secrets(), ["shared.json"]);
    vault.close().await;
    let refused = set(&vault, "shared", "lost").await.unwrap_err();
    assert!(refused.reason.contains("closed"));
    let again = get(&at.open().await, "shared").await.unwrap().unwrap();
    assert_eq!(again, found);
}

#[tokio::test]
async fn a_malformed_key_and_damaged_metadata_are_refused_and_so_is_a_desktop_s_store() {
    let at = At::made().await;
    let key = fs::read(&at.options.key_file).unwrap();
    fs::write(&at.options.key_file, &key[..31]).unwrap();
    assert_eq!(at.refused().await, Code::InvalidConfig);
    fs::write(&at.options.key_file, &key).unwrap();
    fs::write(at.options.profile.join("host-vault.json"), "{}").unwrap();
    assert_eq!(at.initialize().await, Err(Code::CorruptVault));
    assert_eq!(fs::read(&at.options.key_file).unwrap(), key);

    let desktop = At::new();
    let secrets = desktop.options.profile.join("secrets");
    fs::create_dir_all(&secrets).unwrap();
    mode(&desktop.options.profile, 0o700);
    mode(&secrets, 0o700);
    write_private(&secrets.join("old.json"), b"a desktop's ciphertext").unwrap();
    assert_eq!(desktop.initialize().await, Err(Code::CorruptVault));
    assert!(!desktop.options.key_file.exists());
}

#[tokio::test]
async fn a_key_is_kept_out_of_the_worktrees_and_the_profile_by_any_name_of_theirs() {
    let at = At::new();
    let elsewhere = private_temp("althar-host-test-").unwrap();
    let worktrees = elsewhere.path().join("worktrees");
    fs::create_dir(&worktrees).unwrap();
    mode(&worktrees, 0o700);
    let linked = elsewhere.path().join("linked");
    symlink(&worktrees, &linked).unwrap();
    for named in [worktrees.clone(), linked] {
        let options = VaultOptions {
            worktrees: Some(named),
            key_file: worktrees.join("key"),
            ..at.options.clone()
        };
        let made = refusal(initialize_vault(options).await);
        assert_eq!(made, Err(Code::UnsafeKeyLocation));
    }
    let alias = elsewhere.path().join("profile-link");
    symlink(&at.options.profile, &alias).unwrap();
    at.initialize().await.unwrap();
    let options = VaultOptions {
        key_file: alias.join("key"),
        ..at.options.clone()
    };
    assert_eq!(refused_open(options).await, Code::UnsafeKeyLocation);
}

fn host(root: &Path) -> HostOptions {
    let profile = root.join("profile").to_string_lossy().into_owned();
    let worktrees = root.join("volume").to_string_lossy().into_owned();
    let args = ["init", "--profile", &profile, "--worktrees", &worktrees];
    parse_options(&args.map(str::to_owned), |_| None, &root.to_string_lossy()).unwrap()
}

async fn unconfigured(options: &HostOptions) -> Code {
    refusal(configured_home(options, false).await).unwrap_err()
}

#[tokio::test]
async fn a_host_keeps_to_the_worktrees_it_was_given_and_never_makes_a_missing_disk() {
    let root = private_temp("althar-host-test-").unwrap();
    let options = host(root.path());
    let first = configured_home(&options, true).await.unwrap();
    let kept = Path::new(&options.profile).join("host.json");
    let stored = fs::read_to_string(&kept).unwrap();
    let worktrees = format!("{}/worktrees", options.profile);
    let defaults = HostOptions {
        worktrees_explicit: false,
        worktrees: worktrees.clone(),
        ..options.clone()
    };
    let again = configured_home(&defaults, false).await.unwrap();
    assert_eq!(again.worktrees, first.worktrees);
    configured_home(&defaults, true).await.unwrap();
    assert_eq!(fs::read_to_string(&kept).unwrap(), stored);
    fs::rename(&options.worktrees, root.path().join("offline")).unwrap();
    assert_eq!(unconfigured(&defaults).await, Code::NotInitialized);
    assert!(!Path::new(&options.worktrees).exists());
    assert!(!Path::new(&worktrees).exists());
}

#[tokio::test]
async fn another_folder_for_the_worktrees_and_a_damaged_configuration_are_refused() {
    let root = private_temp("althar-host-test-").unwrap();
    let options = host(root.path());
    configured_home(&options, true).await.unwrap();
    let other = root.path().join("other");
    fs::create_dir(&other).unwrap();
    mode(&other, 0o700);
    let moved = HostOptions {
        worktrees: other.to_string_lossy().into_owned(),
        ..options.clone()
    };
    assert_eq!(unconfigured(&moved).await, Code::InvalidConfig);
    for stored in [
        "{",
        r#"{"version":2}"#,
        r#"{"version":1,"worktrees":"../relative"}"#,
        r#"{"version":1,"worktrees":"/bad\npath"}"#,
    ] {
        fs::write(Path::new(&options.profile).join("host.json"), stored).unwrap();
        assert_eq!(unconfigured(&options).await, Code::InvalidConfig);
    }
}

#[tokio::test]
async fn a_profile_that_was_never_initialized_is_not_made_by_serving_it() {
    let root = private_temp("althar-host-test-").unwrap();
    let options = host(root.path());
    fs::create_dir(&options.profile).unwrap();
    mode(Path::new(&options.profile), 0o700);
    assert_eq!(unconfigured(&options).await, Code::NotInitialized);
    assert!(!Path::new(&options.profile).join("host.json").exists());
}

/// A vault as one of the two programs sealed it: its key in hexadecimal, its files by their paths in the profile, and what
/// was sealed in it.
#[derive(Deserialize, Serialize)]
struct Sealed {
    key: String,
    files: BTreeMap<String, String>,
    secrets: BTreeMap<String, String>,
}

fn vector(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(name)
}

async fn sealed_here(secrets: BTreeMap<String, String>) -> Sealed {
    let at = At::made().await;
    let vault = at.open().await;
    for (name, value) in &secrets {
        set(&vault, name, value).await.unwrap();
    }
    let kept = at
        .secrets()
        .into_iter()
        .map(|name| format!("secrets/{name}"));
    let files = std::iter::once("host-vault.json".to_owned()).chain(kept);
    Sealed {
        key: fs::read(&at.options.key_file)
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        files: files
            .map(|path| {
                let text = fs::read_to_string(at.options.profile.join(&path)).unwrap();
                (path, text)
            })
            .collect(),
        secrets,
    }
}

/// Each program opens what the other sealed: the TypeScript's `vault.json` here, and this one's `vaultOfRust.json` there
/// (apps/host/tests/vectors/vaultVectors.test.ts), made with ALTHAR_WRITE_VECTORS=1.
#[tokio::test]
async fn a_vault_either_program_sealed_is_opened() {
    let of_typescript = fs::read_to_string(vector("vault.json")).unwrap();
    let of_typescript: Sealed = serde_json::from_str(&of_typescript).unwrap();
    if std::env::var("ALTHAR_WRITE_VECTORS").as_deref() == Ok("1") {
        let made = sealed_here(of_typescript.secrets.clone()).await;
        let made = serde_json::to_string_pretty(&made).unwrap();
        fs::write(vector("vaultOfRust.json"), format!("{made}\n")).unwrap();
    }
    let of_rust = fs::read_to_string(vector("vaultOfRust.json")).unwrap();
    for sealed in [of_typescript, serde_json::from_str(&of_rust).unwrap()] {
        let at = At::new();
        for folder in [
            at.options.profile.clone(),
            at.options.profile.join("secrets"),
            at.options.key_file.parent().unwrap().to_owned(),
        ] {
            fs::create_dir(&folder).unwrap();
            mode(&folder, 0o700);
        }
        let key: Vec<u8> = (0..sealed.key.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&sealed.key[at..at + 2], 16).unwrap())
            .collect();
        write_private(&at.options.key_file, &key).unwrap();
        for (path, text) in &sealed.files {
            write_private(&at.options.profile.join(path), text.as_bytes()).unwrap();
        }
        let vault = at.open().await;
        assert_eq!(sealed.secrets.len(), 3);
        for (name, value) in &sealed.secrets {
            assert_eq!(get(&vault, name).await.unwrap().as_ref(), Some(value));
        }
    }
}
