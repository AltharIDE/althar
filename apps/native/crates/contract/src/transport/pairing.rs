//! Pairing a device with a workspace by the code its operator made (`@althar/transport-node`'s `https/pairing.ts`): the
//! code read, and the exchange that registers the device's key there, over HTTPS pinned to the key the code names.

use serde::{Deserialize, Serialize};

/// The longest pairing code taken.
pub const PAIRING_CODE_MAX_LENGTH: usize = 12 * 1024;
/// The longest certificate a code may carry, in bytes.
pub const TLS_CERTIFICATE_MAX_BYTES: usize = 4096;

/// What a pairing code carries (the contract's `PairingCode`): its workspace, under `homeId`, the API it speaks, where
/// it answers and the key its TLS is pinned to, with its certificate; the one-use token; when it runs out (milliseconds
/// since the epoch); and its relay names, where it has some.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    pub protocol: i64,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub api_version: i64,
    pub origin: String,
    pub tls_key_pin: String,
    pub tls_certificate: String,
    pub token: String,
    pub expires_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}
