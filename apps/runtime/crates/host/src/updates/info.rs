//! What a release is to another (apps/host/src/updates/info.ts): its version, and what it reads of a profile.

use std::sync::LazyLock;

use althar_record::json::sha256_hex_of;
use althar_record::migrations::migrations;
use althar_wire::API_VERSION;
use serde::{Deserialize, Serialize};

use super::release::Arch;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub version: String,
    pub updater_protocol: i64,
    pub api_version: i64,
    pub storage: String,
    pub platform: String,
    pub arch: Arch,
}

impl ReleaseInfo {
    /// This release, on this computer's processor.
    pub fn here(version: &str) -> Self {
        Self {
            version: version.to_owned(),
            updater_protocol: 1,
            api_version: API_VERSION,
            storage: storage().to_owned(),
            platform: "linux".to_owned(),
            arch: Arch::here(),
        }
    }

    /// Whether a profile one of them kept is the other's as it stands.
    pub fn is_compatible(&self, other: &Self) -> bool {
        self.api_version == other.api_version && self.storage == other.storage
    }
}

/// What a profile holds, as one digest: any migration, or a change to the host's own files, moves it. Of the same words as the
/// TypeScript host's, so a move between the two is known to keep the same storage.
pub fn storage() -> &'static str {
    #[derive(Serialize)]
    struct Kept<'a> {
        key: String,
        statements: &'a [std::borrow::Cow<'static, str>],
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Storage<'a> {
        migrations: Vec<Kept<'a>>,
        host_configuration: u8,
        vault: u8,
        maintenance: u8,
    }
    static STORAGE: LazyLock<String> = LazyLock::new(|| {
        let migrations = migrations().iter().map(|one| Kept {
            key: one.key(),
            statements: &one.statements,
        });
        let storage = Storage {
            migrations: migrations.collect(),
            host_configuration: 1,
            vault: 1,
            maintenance: 1,
        };
        sha256_hex_of(&serde_json::to_vec(&storage).unwrap_or_default())
    });
    &STORAGE
}
