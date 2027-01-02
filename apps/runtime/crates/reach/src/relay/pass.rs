//! A relay pass (packages/contracts/src/workspaces/relayPass.ts; PROTOCOL.md, section 5): Althar Cloud's signed statement that
//! a workspace may hold its relay names, with the key its link proves. The relay checks the cloud's signature; the workspace,
//! that a pass is its own and for its key, and sends it on as it came.

use althar_kit::js::date_parse;
use althar_relay::names::{HomeId, valid_region};
use althar_relay::pass::valid_serial;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::Value;

use super::link::LinkError;
use crate::encoded::{base64url, exactly, is_id, whole};

/// What a link's proof signs first, before its TLS session's own keying material.
const PROOF: &[u8] = b"althar.relay-link.v1\n";

/// A workspace's relay key: the private half never leaves it.
pub struct RelayKey {
    pair: Ed25519KeyPair,
    public_key: String,
}

impl std::fmt::Debug for RelayKey {
    /// Never the private half.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "RelayKey({})", self.public_key)
    }
}

impl RelayKey {
    /// The key of a seed of 32 bytes; none of any other, or of one whose key proves nothing.
    pub fn of(seed: &[u8]) -> Option<Self> {
        let pair = Ed25519KeyPair::from_seed_unchecked(seed).ok()?;
        let public_key = base64url(pair.public_key().as_ref());
        althar_relay::keys::public_key(&public_key)?;
        Some(Self { pair, public_key })
    }

    /// Its public half, as a pass names it.
    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    /// The proof a hello carries: its signature over the TLS session's keying material, good on no other connection.
    pub(crate) fn proof(&self, exported: &[u8]) -> String {
        base64url(self.pair.sign(&[PROOF, exported].concat()).as_ref())
    }
}

/// What of a pass the workspace goes by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    /// Where the workspace may link, in the order its clients try them.
    pub regions: Vec<String>,
    pub serial: String,
}

/// A pass that is this workspace's, and when it was issued, starts and ends, in milliseconds since the epoch.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub pass: Pass,
    pub issued_at: i64,
    pub not_before: i64,
    pub not_after: i64,
}

/// Whether text is an instant as the protocol writes every one: UTC, whole seconds or three places of them.
pub(crate) fn is_instant(text: &str) -> bool {
    let shaped = |shape: &str| {
        text.len() == shape.len()
            && (text.bytes().zip(shape.bytes())).all(|(byte, shape)| match shape {
                b'0' => byte.is_ascii_digit(),
                shape => byte == shape,
            })
    };
    shaped("0000-00-00T00:00:00Z") || shaped("0000-00-00T00:00:00.000Z")
}

/// Reads a pass for a workspace and its key, whenever it is for (`readRelayPass`).
pub fn read_pass(given: &Value, workspace_id: &str, key: &str) -> Result<Read, LinkError> {
    let read = shaped(given).ok_or(LinkError::Malformed)?;
    let pass = &given["pass"];
    if pass["home"] != workspace_id {
        return Err(LinkError::OtherWorkspace);
    }
    if pass["key"] != key {
        return Err(LinkError::OtherKey);
    }
    Ok(read)
}

/// Reads a pass whosever it is, and the key it is for: for a host that only keeps it, which the running workspace holds to its
/// own.
pub fn read_any(given: &Value) -> Option<(Read, &str)> {
    let read = shaped(given)?;
    Some((read, given["pass"]["key"].as_str()?))
}

fn shaped(given: &Value) -> Option<Read> {
    let pass = &given["pass"];
    let text = |of: &Value, name: &str| of[name].as_str().map(str::to_owned);
    let kid = text(given, "kid").filter(|kid| (1..=256).contains(&kid.len()));
    kid.filter(|kid| kid.bytes().all(|byte| matches!(byte, b' '..=b'~')))?;
    // As the relay reads it; the cloud's own to check.
    text(given, "sig").filter(|sig| sig.len() == 86 && sig.bytes().all(is_base64url))?;
    HomeId::from_id(pass["home"].as_str()?)?;
    pass["key"]
        .as_str()
        .filter(|key| exactly::<32>(key).is_some())?;
    let owner = &pass["owner"];
    let whose = match owner["kind"].as_str()? {
        "person" => "act",
        "organization" => "org",
        _ => return None,
    };
    owner["id"].as_str().filter(|id| is_id(id, whose))?;
    let regions = pass["regions"].as_array()?.iter();
    let regions: Option<Vec<String>> = (regions.map(Value::as_str))
        .map(|region| {
            region
                .filter(|region| valid_region(region))
                .map(str::to_owned)
        })
        .collect();
    let regions = regions.filter(|regions| (1..=8).contains(&regions.len()))?;
    let twice = |at: usize| {
        regions
            .iter()
            .skip(at + 1)
            .any(|other| *other == regions[at])
    };
    if whole(&pass["v"]) != Some(1) || (0..regions.len()).any(twice) {
        return None;
    }
    let at = |name: &str| date_parse(pass[name].as_str().filter(|at| is_instant(at))?);
    let read = Read {
        issued_at: at("issuedAt")?,
        not_before: at("notBefore")?,
        not_after: at("notAfter")?,
        pass: Pass {
            serial: text(pass, "serial").filter(|serial| valid_serial(serial))?,
            regions,
        },
    };
    (read.not_before < read.not_after && read.issued_at < read.not_after).then_some(read)
}

fn is_base64url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}
