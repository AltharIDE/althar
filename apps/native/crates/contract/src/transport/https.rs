//! A workspace on another computer, as a device paired with it reaches it (`@althar/transport-node`'s `https/`):
//!
//! 1. The device's proof, over HTTPS to the workspace's origin, pinned to the key its pairing code gave (`tls`):
//!    `POST /v1/connections/challenge` with `{ homeId, deviceId }` answers a `ClientChallenge` (one of another major API
//!    version is refused there, saying which to update); the device signs it with its Ed25519 key and sends the proof as
//!    `Authorization: Althar-Device <base64url of { challenge, signature }>`.
//! 2. A WebSocket to `wss://<origin>/v1/api` with that header (`websocket`), pumped on a thread of its own: its bytes go
//!    to [`Connection::open`] with `Handshake::Proved`, which reads the workspace's `Authenticated` and its ready, as its
//!    socket and as this device, and nothing else.
//! 3. Where the workspace's own address doesn't answer within 4 seconds, its relay names, in order: TCP to the relay
//!    region's nodes (the name past its first label, on 443), the workspace's relay name in TLS and Host, the same pin
//!    deciding. None is a downgrade: the relay is only another road.
//!
//! Pairing ([`pair`]) exchanges a code for this device's place on the workspace, its key's proof of possession signed.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_lite::FutureExt as _;

use super::connection::{Connection, Driver};
use super::device::{ClientChallenge, Sign};
use super::handshake::Handshake;
use super::http::{host_header, https_json};
use super::pairing::{PAIRING_CODE_MAX_LENGTH, PairingCode};
use super::tls::{self, Dial, paired_certificate};
use super::websocket;
use crate::generated::ClientIdentity;
use crate::{API_VERSION, ApiError};

/// A workspace as a device paired with it knows it (the contract's `HttpsWorkspaceTarget`), as homes.json keeps it: its
/// id under `homeId`, the key it had before, so a window of another release reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpsTarget {
    /// `https://host[:port]`, without a path.
    pub origin: String,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub device_id: String,
    /// The SHA-256 of the workspace's TLS key (its SPKI's DER), in hex, as its pairing code gave it.
    pub tls_key_pin: String,
    /// The workspace's certificate, base64url DER: a saved preview target may lack it, and is paired again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_certificate: Option<String>,
    /// The workspace's names at Althar's relay, in the order to try them, as it last said them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}

/// How long a workspace's own address has to answer before its relay names are tried, where it has some.
const OWN_ADDRESS_FIRST: std::time::Duration = std::time::Duration::from_secs(4);

fn repair() -> Box<ApiError> {
    ApiError::new(
        "InvalidConnection",
        "This workspace certificate or pin is invalid. Pair the workspace again.",
    )
}

/// The device's proof for a connection: its `Authorization`, from the workspace's challenge, signed.
pub async fn device_proof(
    target: &HttpsTarget,
    origin: &str,
    dial: Option<&Dial>,
    signer: &dyn Sign,
) -> Result<String, Box<ApiError>> {
    let asked = serde_json::json!({ "homeId": target.workspace_id, "deviceId": target.device_id });
    let answered = https_json(
        origin,
        &target.tls_key_pin,
        dial,
        "/v1/connections/challenge",
        Some(&asked),
        None,
    )
    .await?;
    let invalid = || {
        ApiError::new(
            "AuthenticationFailed",
            "The workspace returned an invalid device challenge.",
        )
    };
    let challenge = ClientChallenge::read(answered).ok_or_else(invalid)?;
    if challenge.workspace_id != target.workspace_id || challenge.device_id != target.device_id {
        return Err(invalid());
    }
    if challenge.api_version != API_VERSION {
        return Err(ApiError::version_mismatch(challenge.api_version));
    }
    let signature = signer.sign(&challenge.message())?;
    let proof = serde_json::json!({ "challenge": challenge, "signature": signature });
    Ok(format!(
        "Althar-Device {}",
        URL_SAFE_NO_PAD.encode(proof.to_string())
    ))
}

/// A connection at one address: the origin's own, or a relay name's through its region's nodes.
/// How long a connection may take to be joined, as the `ws` handshake had: one that says nothing would open for ever.
const JOINS_WITHIN: Duration = Duration::from_secs(10);

async fn open_at(
    target: &HttpsTarget,
    origin: &str,
    dial: Option<&Dial>,
    signer: &dyn Sign,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    let certificate = target.tls_certificate.as_deref().ok_or_else(repair)?;
    paired_certificate(certificate, &target.tls_key_pin).ok_or_else(repair)?;
    let authorization = device_proof(target, origin, dial, signer).await?;
    let host = host_header(origin).ok_or_else(repair)?;
    let joining = async {
        let mut socket = tls::connect(origin, &target.tls_key_pin, dial).await?;
        let read = websocket::upgrade(&mut socket, &host, "/v1/api", &authorization).await?;
        Ok((socket, read))
    };
    let silent = async {
        async_io::Timer::after(JOINS_WITHIN).await;
        Err(ApiError::new(
            "HostUnavailable",
            "The workspace did not answer in time.",
        ))
    };
    let (socket, read) = joining.or(silent).await?;
    let (pumped, connection_end) = websocket::duplex();
    std::thread::Builder::new()
        .name("althar-workspace-socket".into())
        .spawn(move || async_io::block_on(websocket::pump(socket, read, pumped)))
        .map_err(|error| {
            ApiError::new("HostUnavailable", "The connection couldn't be run.")
                .with_detail(error.to_string())
        })?;
    let handshake = Handshake::Proved {
        workspace_id: target.workspace_id.clone(),
        device_id: target.device_id.clone(),
    };
    let (connection, driver, identity) =
        Connection::open(connection_end.clone(), connection_end, handshake)
            .await
            .map_err(|error| match error.reason.as_str() {
                "ApiVersionMismatch" => error,
                _ => ApiError::new(
                    "AuthenticationFailed",
                    "The workspace did not confirm the authenticated device.",
                ),
            })?;
    let identity = identity.ok_or_else(ApiError::authentication_failed)?;
    Ok((connection, driver, identity))
}

/// Where a relay name's nodes are: its region's, the name past its first label, on 443.
pub fn relay_nodes(name: &str) -> Dial {
    Dial {
        host: name
            .split_once('.')
            .map_or(name, |(_, region)| region)
            .to_owned(),
        port: 443,
    }
}

/// Connects to a paired workspace, signing as this device: at its own address first, then, where that doesn't answer
/// within a few seconds, through each of its relay names in turn (`openWorkspaceConnection`).
pub async fn open(
    target: &HttpsTarget,
    signer: &dyn Sign,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    open_with(target, signer, &relay_nodes).await
}

/// [`open`], with where a relay name's nodes are said: its region's on 443, or a test's relay elsewhere.
pub async fn open_with(
    target: &HttpsTarget,
    signer: &dyn Sign,
    nodes: &dyn Fn(&str) -> Dial,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    let relays = target.relays.clone().unwrap_or_default();
    if relays.is_empty() {
        return open_at(target, &target.origin, None, signer).await;
    }
    let direct = open_at(target, &target.origin, None, signer)
        .or(async {
            async_io::Timer::after(OWN_ADDRESS_FIRST).await;
            Err(ApiError::new(
                "HostUnavailable",
                "The workspace didn’t answer at its own address.",
            ))
        })
        .await;
    let mut tried = direct;
    for name in relays {
        if tried.is_ok() {
            break;
        }
        tried = open_at(
            target,
            &format!("https://{name}"),
            Some(&nodes(&name)),
            signer,
        )
        .await;
    }
    tried
}

fn approval_unavailable(message: &str) -> Box<ApiError> {
    ApiError::new("ApprovalUnavailable", message)
}

/// The page a workspace's answer names, where it's of the shape asked (`/<page>#` and 43 base64url characters): its
/// address on the origin.
fn page_of(answer: &serde_json::Value, origin: &str, page: &str) -> Option<String> {
    let path = answer.get("path")?.as_str()?;
    let code = path.strip_prefix(page)?.strip_prefix('#')?;
    let shaped = code.len() == 43
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    shaped.then(|| format!("{origin}{path}"))
}

/// A security key's enrollment, prepared on a paired workspace (`prepareApprovalKeyEnrollment`): the page the person
/// opens in their browser to enroll it.
pub async fn prepare_approval_key_enrollment(
    target: &HttpsTarget,
    signer: &dyn Sign,
) -> Result<String, Box<ApiError>> {
    let unavailable = || {
        approval_unavailable(
            "The workspace could not start security key setup. Check that the administrator enabled it.",
        )
    };
    let authorization = device_proof(target, &target.origin, None, signer)
        .await
        .map_err(|_| unavailable())?;
    let answer = https_json(
        &target.origin,
        &target.tls_key_pin,
        None,
        "/v1/approval-keys",
        Some(&serde_json::json!({})),
        Some(&authorization),
    )
    .await
    .map_err(|_| unavailable())?;
    page_of(&answer, &target.origin, "/enroll-approval-key").ok_or_else(unavailable)
}

/// A security-key confirmation of a permission answer, prepared on a paired workspace (`preparePermissionApproval`),
/// without granting the device's key authority to answer it: the page the person opens in their browser, and its code,
/// which [`approval_answered`] waits on.
pub async fn prepare_permission_approval(
    target: &HttpsTarget,
    signer: &dyn Sign,
    action: &serde_json::Value,
) -> Result<(String, String), Box<ApiError>> {
    let unavailable =
        || approval_unavailable("This workspace could not open a security-key confirmation.");
    let authorization = device_proof(target, &target.origin, None, signer)
        .await
        .map_err(|_| unavailable())?;
    let answer = https_json(
        &target.origin,
        &target.tls_key_pin,
        None,
        "/v1/permission-approvals",
        Some(action),
        Some(&authorization),
    )
    .await
    .map_err(|_| unavailable())?;
    let url = page_of(&answer, &target.origin, "/approve-permission").ok_or_else(unavailable)?;
    let code = url
        .rsplit_once('#')
        .map(|(_, code)| code.to_owned())
        .ok_or_else(unavailable)?;
    Ok((url, code))
}

/// How often a confirmation's result is asked, and how long the person has.
const APPROVAL_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
const APPROVAL_WITHIN: std::time::Duration = std::time::Duration::from_secs(90);

/// Waits for the person's answer to a confirmation, by its code: done once it's accepted, refused where it isn't, or
/// where 90 seconds pass.
pub async fn approval_answered(target: &HttpsTarget, code: &str) -> Result<(), Box<ApiError>> {
    let gone = || {
        approval_unavailable(
            "The security-key confirmation did not go through. Reopen the request.",
        )
    };
    let certificate = target
        .tls_certificate
        .as_deref()
        .ok_or_else(|| approval_unavailable("Pair this workspace again."))?;
    paired_certificate(certificate, &target.tls_key_pin).ok_or_else(gone)?;
    let asking = async {
        loop {
            let answer = https_json(
                &target.origin,
                &target.tls_key_pin,
                None,
                "/v1/permission-approvals/result",
                Some(&serde_json::json!({ "code": code })),
                None,
            )
            .await
            .map_err(|_| gone())?;
            match answer.get("state").and_then(serde_json::Value::as_str) {
                Some("accepted") => return Ok(()),
                Some("refused") => {
                    return Err(approval_unavailable(
                        "The workspace refused this confirmation.",
                    ));
                }
                Some("pending") => {
                    async_io::Timer::after(APPROVAL_EVERY).await;
                }
                _ => return Err(gone()),
            }
        }
    };
    asking
        .or(async {
            async_io::Timer::after(APPROVAL_WITHIN).await;
            Err(gone())
        })
        .await
}

fn invalid_code() -> Box<ApiError> {
    ApiError::new(
        "InvalidConnection",
        "Use a new pairing code from the host. This code is invalid or expired.",
    )
}

/// A pairing code, or a pairing link with the code after its # (as the Mac's QR carries it): read, its certificate
/// checked against its pin (`decodePairingCode`). A code from a workspace of another major version is a good code: it
/// says which to update, not that it is wrong.
pub fn decode_pairing_code(pasted: &str) -> Result<PairingCode, Box<ApiError>> {
    let text = pasted.trim();
    let mut given = text.to_owned();
    for base in ["https://althar.ai/pair", "althar://pair"] {
        if text.starts_with(&format!("{base}#")) || text.starts_with(&format!("{base}/#")) {
            let fragment = &text[text.find('#').map_or(0, |at| at + 1)..];
            let numbered = fragment.split_once('.').is_some_and(|(number, _)| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
            if numbered {
                given = format!("althar-pairing{fragment}");
            }
        }
    }
    let encoded = given
        .strip_prefix("althar-pairing1.")
        .filter(|encoded| {
            given.len() <= PAIRING_CODE_MAX_LENGTH
                && !encoded.is_empty()
                && encoded
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
        .ok_or_else(invalid_code)?;
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| invalid_code())?;
    if URL_SAFE_NO_PAD.encode(&bytes) != encoded {
        return Err(invalid_code());
    }
    let code: PairingCode = serde_json::from_slice(&bytes).map_err(|_| invalid_code())?;
    if code.api_version != API_VERSION {
        return Err(ApiError::version_mismatch(code.api_version));
    }
    let shaped = code.protocol == 1
        && super::ssh::is_identity(&code.workspace_id, "home")
        && tls::host_and_port(&code.origin).is_some()
        && code.tls_key_pin.len() == 64;
    if !shaped || paired_certificate(&code.tls_certificate, &code.tls_key_pin).is_none() {
        return Err(invalid_code());
    }
    Ok(code)
}

/// What a device signs to prove it holds its key as it pairs (`pairingRegistrationMessage`).
pub fn pairing_message(workspace_id: &str, token: &str, name: &str, public_key: &str) -> String {
    serde_json::json!([
        "althar.device.pairing",
        1,
        workspace_id,
        token,
        name,
        public_key
    ])
    .to_string()
}

/// Exchanges a pairing code for this device's place on its workspace (`completeDevicePairing`): the target it is
/// reached by from now. `now` is in milliseconds since the epoch; a code run out is refused before anything is sent.
pub async fn pair(
    code: &PairingCode,
    public_key: &str,
    signer: &dyn Sign,
    name: &str,
    now: i64,
) -> Result<HttpsTarget, Box<ApiError>> {
    if code.expires_at <= now {
        return Err(invalid_code());
    }
    let signature = signer
        .sign(&pairing_message(
            &code.workspace_id,
            &code.token,
            name,
            public_key,
        ))
        .map_err(|_| invalid_code())?;
    let registration = serde_json::json!({
        "homeId": code.workspace_id,
        "token": code.token,
        "name": name,
        "publicKey": public_key,
        "signature": signature,
    });
    let result = https_json(
        &code.origin,
        &code.tls_key_pin,
        None,
        "/v1/pairing/complete",
        Some(&registration),
        None,
    )
    .await
    .map_err(|_| invalid_code())?;
    let device = &result["device"];
    let device_id = device["deviceId"]
        .as_str()
        .filter(|id| super::ssh::is_identity(id, "dev"));
    let good = result["homeId"] == code.workspace_id
        && result["apiVersion"] == API_VERSION
        && device["role"] == "socket"
        && device["publicKey"] == public_key
        && device["revokedAt"].is_null();
    let (Some(device_id), true) = (device_id, good) else {
        return Err(invalid_code());
    };
    Ok(HttpsTarget {
        origin: code.origin.clone(),
        workspace_id: code.workspace_id.clone(),
        device_id: device_id.to_owned(),
        tls_key_pin: code.tls_key_pin.clone(),
        tls_certificate: Some(code.tls_certificate.clone()),
        relays: code.relays.clone(),
    })
}
