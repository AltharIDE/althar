//! The profile's private socket, as `@althar/transport-node`'s `openLocalConnection` reaches it: the profile's
//! `api/endpoint.json` says where it is, which workspace listens there, the API version it speaks and the launch's
//! secret, which the Hello says back. Nothing but the person may have written the description: it's refused unless the
//! profile and its `api` folder are theirs and closed to others, and the file is theirs, unlinked elsewhere and small.

use std::path::{Path, PathBuf};

#[cfg(unix)]
use serde::Deserialize;

// What only reading a description and opening its socket use is Unix's for now: on Windows a profile's socket is a
// named pipe, which this client doesn't open yet (`read_endpoint`, `open`).
use super::connection::{Connection, Driver};
#[cfg(unix)]
use super::handshake::Handshake;
#[cfg(unix)]
use crate::API_VERSION;
use crate::ApiError;
use crate::generated::ClientIdentity;

/// The longest description a profile may have.
#[cfg(unix)]
const MAX_ENDPOINT: u64 = 16_384;

/// Where a profile's workspace listens, as its description says.
#[derive(Clone)]
pub struct LocalEndpoint {
    pub workspace_id: String,
    pub api_version: i64,
    pub address: PathBuf,
    #[cfg_attr(
        not(unix),
        expect(
            dead_code,
            reason = "said back in the Hello, once a profile's named pipe is opened here"
        )
    )]
    secret: String,
    /// The pairing settings of the process that listens there, where it has some.
    pub network_fingerprint: Option<String>,
}

impl std::fmt::Debug for LocalEndpoint {
    /// Never the secret.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LocalEndpoint")
            .field("workspace_id", &self.workspace_id)
            .field("api_version", &self.api_version)
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

/// The description as written: the workspace's id keeps the key `homeId` it had in protocol 1, so a client of any
/// release reads the version it serves.
#[cfg(unix)]
#[derive(Deserialize)]
struct Described {
    protocol: i64,
    #[serde(rename = "homeId")]
    workspace_id: String,
    #[serde(rename = "apiVersion")]
    api_version: i64,
    address: String,
    secret: String,
    #[serde(rename = "networkFingerprint")]
    network_fingerprint: Option<String>,
}

#[cfg(unix)]
fn hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Reads a profile's description, refusing one anyone else could have written, one of another workspace than
/// `expected_home`, and one of another API version.
#[cfg(unix)]
pub fn read_endpoint(
    profile: &Path,
    expected_home: Option<&str>,
) -> Result<LocalEndpoint, Box<ApiError>> {
    use std::io::Read as _;
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};

    let unsafe_endpoint = |_| ApiError::unsafe_endpoint();
    if !profile.is_absolute() {
        return Err(ApiError::unsafe_endpoint());
    }
    // SAFETY: getuid has no preconditions and can't fail.
    let me = unsafe { libc::getuid() };
    for (directory, others) in [(profile.to_path_buf(), 0o022), (profile.join("api"), 0o077)] {
        let stat = match std::fs::symlink_metadata(&directory) {
            Ok(stat) => stat,
            // A profile that isn't there is one mistyped; an api folder that isn't, one nothing listens on.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && directory != profile => {
                return Err(ApiError::not_listening());
            }
            Err(_) => return Err(ApiError::unsafe_endpoint()),
        };
        if !stat.is_dir() || stat.mode() & others != 0 || stat.uid() != me {
            return Err(ApiError::unsafe_endpoint());
        }
    }
    let path = profile.join("api/endpoint.json");
    let mut file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::not_listening());
        }
        Err(_) => return Err(ApiError::unsafe_endpoint()),
    };
    let stat = file.metadata().map_err(unsafe_endpoint)?;
    if !stat.is_file()
        || stat.nlink() != 1
        || stat.len() > MAX_ENDPOINT
        || stat.mode() & 0o077 != 0
        || stat.uid() != me
    {
        return Err(ApiError::unsafe_endpoint());
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_ENDPOINT + 1)
        .read_to_end(&mut bytes)
        .map_err(unsafe_endpoint)?;
    if bytes.len() as u64 > MAX_ENDPOINT {
        return Err(ApiError::unsafe_endpoint());
    }
    let described: Described =
        serde_json::from_slice(&bytes).map_err(|_| ApiError::unsafe_endpoint())?;
    let address = PathBuf::from(&described.address);
    let workspace = described
        .workspace_id
        .strip_prefix("home_")
        .is_some_and(|id| hex(id, 32));
    let fingerprint = described
        .network_fingerprint
        .as_deref()
        .is_none_or(|print| hex(print, 64));
    if described.protocol != 1
        || !workspace
        || !hex(&described.secret, 64)
        || !fingerprint
        || !address.is_absolute()
        || described.address.contains('\0')
    {
        return Err(ApiError::unsafe_endpoint());
    }
    if described.api_version != API_VERSION {
        return Err(ApiError::version_mismatch(described.api_version));
    }
    if expected_home.is_some_and(|home| home != described.workspace_id) {
        return Err(ApiError::home_mismatch());
    }
    Ok(LocalEndpoint {
        workspace_id: described.workspace_id,
        api_version: described.api_version,
        address,
        secret: described.secret,
        network_fingerprint: described.network_fingerprint,
    })
}

/// A profile's socket is a named pipe on Windows, which this client doesn't open yet.
#[cfg(not(unix))]
pub fn read_endpoint(
    _profile: &Path,
    _expected_home: Option<&str>,
) -> Result<LocalEndpoint, Box<ApiError>> {
    Err(ApiError::not_listening().with_detail("a profile's socket isn't opened on this system yet"))
}

/// Connects to a profile's workspace and signs in with its secret: the connection, its driver, and who the workspace
/// took it for (the person, with a socket's rights).
#[cfg(unix)]
pub async fn open(
    profile: &Path,
    expected_home: Option<&str>,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    let endpoint = read_endpoint(profile, expected_home)?;
    let socket = match async_net::unix::UnixStream::connect(&endpoint.address).await {
        Ok(socket) => socket,
        // A description a crashed launch left names a socket that is gone: nothing listens, as where there's none.
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Err(ApiError::not_listening());
        }
        Err(error) => return Err(ApiError::not_listening().with_detail(error.to_string())),
    };
    let handshake = Handshake::Secret {
        workspace_id: endpoint.workspace_id.clone(),
        secret: endpoint.secret.clone(),
    };
    let (connection, driver, identity) =
        Connection::open(socket.clone(), socket, handshake).await?;
    let identity = identity.ok_or_else(ApiError::authentication_failed)?;
    Ok((connection, driver, identity))
}

#[cfg(not(unix))]
pub async fn open(
    profile: &Path,
    expected_home: Option<&str>,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    read_endpoint(profile, expected_home).map(|_| unreachable!())
}
