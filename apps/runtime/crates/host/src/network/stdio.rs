//! The bridge a window over SSH comes in by (apps/host/src/network/stdioBridge.ts): an SSH account reaches the same socket
//! authority it already has on the server. It never starts a runtime nor says the launch's secret. For the workspace's owner
//! (`device`) it opens the socket and says nothing on it: the owner's window signs in through it with its own key, which
//! never comes here, and the workspace checks it as any device's. Until it has, only its handshake's small frames pass.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_protocol::frames::{AUTH_FRAME_LIMIT, MAX_FRAME, write_frame};
use althar_wire::{API_VERSION, wire};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

use crate::client::{Asking, ClientError, Stream, open_socket};
use crate::config::error::{Code, HostError, Hosted};

/// Whom the bridge is for.
#[derive(Clone, Copy, Debug)]
pub struct Bridged<'a> {
    pub profile: &'a str,
    /// The workspace the window expects.
    pub workspace_id: &'a str,
    /// The version of the API the window speaks.
    pub api_version: u64,
    /// The owner's device, whose window signs in itself.
    pub device: Option<&'a str>,
}

/// The next frame, where it is no longer than is taken by the time its length comes: none once no more will.
async fn next(reader: &mut (impl AsyncRead + Unpin), most: &AtomicUsize) -> io::Result<Vec<u8>> {
    let length = usize::try_from(reader.read_u32().await?).unwrap_or(usize::MAX);
    if length == 0 || length > most.load(Ordering::Acquire) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await?;
    Ok(body)
}

/// Opens the workspace's end: the socket, and what the window is told first.
async fn opened(to: Bridged<'_>) -> Result<(Stream, Value), ClientError> {
    if i64::try_from(to.api_version) != Ok(API_VERSION) {
        return Err(ClientError::another_version());
    }
    let (stream, endpoint) = open_socket(to.profile, Some(to.workspace_id)).await?;
    if to.device.is_some() {
        return Ok((stream, json!({ "type": "BridgeOpened", "protocol": 1 })));
    }
    let Asking {
        stream, identity, ..
    } = Asking::begin(stream, &endpoint).await?;
    let ready = json!({ "type": "Authenticated", "identity": identity, "apiVersion": API_VERSION });
    Ok((stream, ready))
}

async fn say(out: &mut (impl AsyncWrite + Unpin), message: &Value) -> io::Result<()> {
    let body = wire::encode_json(message).map_err(io::Error::other)?;
    write_frame(out, &body).await
}

/// Carries what a window says over `input` and hears over `output` to the workspace and back, until either end closes.
pub async fn serve_stdio(
    to: Bridged<'_>,
    (input, output): (impl AsyncRead + Unpin, impl AsyncWrite + Unpin),
) -> Hosted<()> {
    let (mut input, mut output) = (input, output);
    let (stream, first) = match opened(to).await {
        Ok(opened) => opened,
        Err(error) => {
            let reason = error.reason.unwrap_or("HostUnavailable");
            let mut rejected = json!({ "type": "BridgeRejected", "protocol": 1, "reason": reason });
            // The API version this host serves, so the window says which to update.
            if reason == "ApiVersionMismatch" {
                rejected["apiVersion"] = API_VERSION.into();
            }
            let _ = say(&mut output, &rejected).await;
            return Err(HostError::new(
                Code::HostUnavailable,
                "The host could not open this SSH API connection. Check its service, expected workspace and API version.",
            ));
        }
    };
    // Gone before it was told, it is gone.
    if say(&mut output, &first).await.is_err() {
        return Ok(());
    }
    let (mut from_workspace, mut to_workspace) = tokio::io::split(stream);
    let signed_in = to.device.is_none();
    let most = AtomicUsize::new(if signed_in {
        MAX_FRAME
    } else {
        AUTH_FRAME_LIMIT
    });
    let inwards = async {
        while let Ok(body) = next(&mut input, &most).await {
            if wire::decode_json(&body).is_err()
                || write_frame(&mut to_workspace, &body).await.is_err()
            {
                break;
            }
        }
        let _ = to_workspace.shutdown().await;
    };
    let outwards = async {
        let mut signed_in = signed_in;
        while let Ok(body) = next(&mut from_workspace, &most).await {
            let Ok(said) = wire::decode_json(&body) else {
                break;
            };
            // Once the workspace says the owner's window signed in, as that device, whole messages pass.
            if !signed_in
                && said["type"] == "Authenticated"
                && said["identity"]["deviceId"].as_str() == to.device
            {
                signed_in = true;
                most.store(MAX_FRAME, Ordering::Release);
            }
            if write_frame(&mut output, &body).await.is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = inwards => {}
        () = outwards => {}
    }
    Ok(())
}
