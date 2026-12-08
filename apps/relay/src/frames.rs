//! The link's frames (PROTOCOL.md §3.1): a four-byte big-endian length, then that many bytes of UTF-8 JSON, at most
//! 65,536 of them. They carry the hello and the welcome before HTTP/2 starts, and the control stream's messages
//! after.
//!
//! What a home sends is read into the shapes below; what the relay sends is written from them. Fields a home adds
//! that the relay doesn't know are ignored, as they sign nothing; an unknown `type` closes the link before HTTP/2
//! and is ignored on the control stream, so either side can add messages.

use std::{fmt, io};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt};

/// The 14 bytes a home sends before its hello.
pub const PREAMBLE: &[u8; 14] = b"ALTHAR-LINK/1\n";
/// The longest frame, its length prefix aside.
pub const MAX_FRAME: usize = 65_536;
/// The longest list of protocol versions a hello may offer.
const MAX_PROTOCOLS: usize = 16;
/// The longest `software` kept, for logs.
const MAX_SOFTWARE: usize = 64;

/// Why a frame couldn't be read.
#[derive(Debug, Error)]
pub enum FrameError {
    /// Longer than [`MAX_FRAME`].
    #[error("a frame of {0} bytes is longer than allowed")]
    TooLong(usize),
    /// Not the JSON the protocol has there.
    #[error("malformed frame")]
    Malformed,
    /// The other side closed first.
    #[error("closed before a whole frame")]
    Closed,
    /// Reading failed.
    #[error("reading a frame failed: {0}")]
    Io(io::Error),
}

/// Reads one frame's payload.
pub async fn read<R: AsyncRead + Unpin>(io: &mut R) -> Result<Vec<u8>, FrameError> {
    let mut length = [0u8; 4];
    read_exact(io, &mut length).await?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(FrameError::TooLong(length));
    }
    let mut payload = vec![0u8; length];
    read_exact(io, &mut payload).await?;
    Ok(payload)
}

/// Reads the 14-byte preamble, and nothing past it.
pub async fn read_preamble<R: AsyncRead + Unpin>(io: &mut R) -> Result<(), FrameError> {
    let mut preamble = [0u8; 14];
    read_exact(io, &mut preamble).await?;
    if &preamble != PREAMBLE {
        return Err(FrameError::Malformed);
    }
    Ok(())
}

async fn read_exact<R: AsyncRead + Unpin>(io: &mut R, buffer: &mut [u8]) -> Result<(), FrameError> {
    match io.read_exact(buffer).await {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Err(FrameError::Closed),
        Err(error) => Err(FrameError::Io(error)),
    }
}

/// Why a link is refused, as the `refused` frame names it (§3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Refusal {
    /// The hello's protocols don't include 1.
    Protocol,
    /// The pass is malformed, its signing key unknown, or its signature bad.
    Pass,
    /// The pass's window has ended.
    Expired,
    /// The trust bundle revokes the pass.
    Revoked,
    /// The pass doesn't list this node's region.
    Region,
    /// The proof isn't the pass's key's over this TLS session.
    Proof,
    /// This node holds no current trust bundle.
    Trust,
    /// This node holds as many links as it may.
    Busy,
}

impl Refusal {
    /// Every reason, in the protocol's order, for metrics.
    pub const ALL: [Self; 8] = [
        Self::Protocol,
        Self::Pass,
        Self::Expired,
        Self::Revoked,
        Self::Region,
        Self::Proof,
        Self::Trust,
        Self::Busy,
    ];

    /// The reason as the protocol writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Protocol => "protocol",
            Self::Pass => "pass",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::Region => "region",
            Self::Proof => "proof",
            Self::Trust => "trust",
            Self::Busy => "busy",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A frame the relay sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RelayMessage {
    /// The link is accepted.
    Welcome {
        /// The protocol version the link speaks.
        protocol: u32,
        /// The link's id.
        link: String,
        /// This node's name.
        node: String,
        /// How often each side sends an HTTP/2 PING.
        #[serde(rename = "pingSeconds")]
        ping_seconds: u64,
    },
    /// The link is refused, or closed for this reason.
    Refused {
        /// Why.
        reason: Refusal,
    },
    /// The pass ends within six hours and no renewal has arrived.
    Expiring {
        /// When it ends.
        #[serde(rename = "notAfter")]
        not_after: String,
    },
    /// This node is going away: link again elsewhere now.
    Draining,
    /// A newer link for this home has authenticated; this one closes.
    Displaced {
        /// When the newer link authenticated.
        at: String,
    },
}

impl RelayMessage {
    /// The message as a frame, length prefix and all.
    pub fn frame(&self) -> Vec<u8> {
        // Every variant is plain fields and strings, which serde_json always writes.
        let payload = serde_json::to_vec(self).unwrap_or_default();
        let mut frame = Vec::with_capacity(4 + payload.len());
        frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        frame.extend_from_slice(&payload);
        frame
    }
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct HelloWire {
    protocols: Vec<u64>,
    pass: Box<RawValue>,
    proof: String,
    #[serde(default)]
    software: Option<String>,
}

#[derive(Deserialize)]
struct PassMessageWire {
    pass: Box<RawValue>,
}

/// A home's hello (§3.2).
#[derive(Debug)]
pub struct Hello {
    /// The protocol versions it speaks.
    pub protocols: Vec<u64>,
    /// Its signed pass, as sent, for [`crate::pass::SignedPass::from_json`].
    pub pass: Box<RawValue>,
    /// Its proof, in unpadded base64url.
    pub proof: String,
    /// What it says it runs, cut to a length fit for a log line.
    pub software: Option<String>,
}

impl Hello {
    /// Reads a hello frame's payload.
    pub fn from_payload(payload: &[u8]) -> Result<Self, FrameError> {
        let envelope: Envelope =
            serde_json::from_slice(payload).map_err(|_| FrameError::Malformed)?;
        if envelope.kind != "hello" {
            return Err(FrameError::Malformed);
        }
        let wire: HelloWire = serde_json::from_slice(payload).map_err(|_| FrameError::Malformed)?;
        if wire.protocols.len() > MAX_PROTOCOLS {
            return Err(FrameError::Malformed);
        }
        Ok(Self {
            protocols: wire.protocols,
            pass: wire.pass,
            proof: wire.proof,
            software: wire.software.map(|text| printable(&text, MAX_SOFTWARE)),
        })
    }
}

/// A message a home sends on the control stream.
#[derive(Debug)]
pub enum HomeMessage {
    /// A renewed pass, as sent.
    Pass(Box<RawValue>),
    /// A message this relay doesn't know, which it ignores.
    Unknown(String),
}

impl HomeMessage {
    /// Reads a control frame's payload.
    pub fn from_payload(payload: &[u8]) -> Result<Self, FrameError> {
        let envelope: Envelope =
            serde_json::from_slice(payload).map_err(|_| FrameError::Malformed)?;
        match envelope.kind.as_str() {
            "pass" => {
                let wire: PassMessageWire =
                    serde_json::from_slice(payload).map_err(|_| FrameError::Malformed)?;
                Ok(Self::Pass(wire.pass))
            }
            _ => Ok(Self::Unknown(printable(&envelope.kind, 32))),
        }
    }
}

/// `text` cut to `limit` characters, with anything but printable ASCII replaced, so it is safe in a log line.
pub fn printable(text: &str, limit: usize) -> String {
    text.chars()
        .take(limit)
        .map(|character| {
            if character.is_ascii_graphic() || character == ' ' {
                character
            } else {
                '?'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_frames_to_their_bound() {
        let welcome = RelayMessage::Welcome {
            protocol: 1,
            link: "lnk_0123456789abcdef0123456789abcdef".into(),
            node: "eu-2".into(),
            ping_seconds: 15,
        };
        let frame = welcome.frame();
        let mut io: &[u8] = &frame;
        let payload = read(&mut io).await.unwrap_or_default();
        assert_eq!(
            String::from_utf8_lossy(&payload),
            r#"{"type":"welcome","protocol":1,"link":"lnk_0123456789abcdef0123456789abcdef","node":"eu-2","pingSeconds":15}"#
        );
        let mut longest = (MAX_FRAME as u32).to_be_bytes().to_vec();
        longest.resize(4 + MAX_FRAME, b' ');
        let mut io: &[u8] = &longest;
        assert_eq!(
            read(&mut io).await.map(|payload| payload.len()).ok(),
            Some(MAX_FRAME)
        );
        let mut io: &[u8] = &(MAX_FRAME as u32 + 1).to_be_bytes();
        assert!(matches!(
            read(&mut io).await,
            Err(FrameError::TooLong(65_537))
        ));
        let mut io: &[u8] = &[0, 0, 0, 5, b'{'];
        assert!(matches!(read(&mut io).await, Err(FrameError::Closed)));
        let mut io: &[u8] = b"ALTHAR-LINK/1\nrest";
        assert!(read_preamble(&mut io).await.is_ok());
        assert_eq!(io, b"rest");
        let mut io: &[u8] = b"ALTHAR-LINK/2\n";
        assert!(matches!(
            read_preamble(&mut io).await,
            Err(FrameError::Malformed)
        ));
    }

    #[test]
    fn writes_every_relay_message_as_the_protocol_has_it() {
        let cases = [
            (
                RelayMessage::Refused {
                    reason: Refusal::Trust,
                },
                r#"{"type":"refused","reason":"trust"}"#,
            ),
            (
                RelayMessage::Expiring {
                    not_after: "2026-12-03T14:20:00.000Z".into(),
                },
                r#"{"type":"expiring","notAfter":"2026-12-03T14:20:00.000Z"}"#,
            ),
            (RelayMessage::Draining, r#"{"type":"draining"}"#),
            (
                RelayMessage::Displaced {
                    at: "2026-12-01T09:00:00.000Z".into(),
                },
                r#"{"type":"displaced","at":"2026-12-01T09:00:00.000Z"}"#,
            ),
        ];
        for (message, json) in cases {
            assert_eq!(&message.frame()[4..], json.as_bytes());
        }
        let reasons: Vec<&str> = Refusal::ALL.iter().map(|reason| reason.as_str()).collect();
        assert_eq!(
            reasons,
            [
                "protocol", "pass", "expired", "revoked", "region", "proof", "trust", "busy"
            ]
        );
    }

    #[test]
    fn reads_a_hello_and_refuses_anything_else() {
        let hello = Hello::from_payload(
            br#"{"type":"hello","protocols":[1,2],"pass":{"a":1},"proof":"AA","software":"althar 0.11.0\n\u0007","later":true}"#,
        );
        let Ok(hello) = hello else {
            panic!("a hello reads");
        };
        assert_eq!(hello.protocols, [1, 2]);
        assert_eq!(hello.pass.get(), r#"{"a":1}"#);
        assert_eq!(hello.software.as_deref(), Some("althar 0.11.0??"));
        for payload in [
            &br#"{"type":"welcome","protocols":[1],"pass":{},"proof":""}"#[..],
            br#"{"protocols":[1],"pass":{},"proof":""}"#,
            br#"{"type":"hello","protocols":[1.5],"pass":{},"proof":""}"#,
            br#"{"type":"hello","protocols":[1],"proof":""}"#,
            br#"{"type":"hello","protocols":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"pass":{},"proof":""}"#,
            b"not json",
            b"",
        ] {
            assert!(Hello::from_payload(payload).is_err(), "{}", String::from_utf8_lossy(payload));
        }
    }

    #[test]
    fn reads_control_messages_and_passes_over_unknown_ones() {
        let message = HomeMessage::from_payload(br#"{"type":"pass","pass":{"pass":{}}}"#);
        assert!(matches!(message, Ok(HomeMessage::Pass(pass)) if pass.get() == r#"{"pass":{}}"#));
        let unknown = HomeMessage::from_payload(br#"{"type":"stats","links":3}"#);
        assert!(matches!(unknown, Ok(HomeMessage::Unknown(kind)) if kind == "stats"));
        assert!(HomeMessage::from_payload(br#"{"type":"pass"}"#).is_err());
        assert!(HomeMessage::from_payload(br#"{"kind":"pass"}"#).is_err());
        assert!(HomeMessage::from_payload(b"[]").is_err());
    }
}
