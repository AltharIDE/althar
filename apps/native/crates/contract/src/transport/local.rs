//! The profile's private socket, as `@althar/transport-node`'s `openLocalConnection` reaches it: the profile's
//! `api/endpoint.json` says where it is, which workspace listens there, the API version it speaks and the launch's
//! secret, which the Hello says back. Nothing but the person may have written the description: it's refused unless the
//! profile and its `api` folder are theirs and closed to others, and the file is theirs, unlinked elsewhere and small.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::connection::{Connection, Driver};
use super::handshake::Handshake;
use crate::API_VERSION;
use crate::ApiError;
use crate::generated::ClientIdentity;

/// The longest description a profile may have.
const MAX_ENDPOINT: u64 = 16_384;

/// Where a profile's workspace listens, as its description says.
#[derive(Clone)]
pub struct LocalEndpoint {
    pub workspace_id: String,
    pub api_version: i64,
    pub address: PathBuf,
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
    described(&bytes, expected_home)
}

/// What a description says, refusing one that isn't whole, one of another workspace than `expected_home`, and one of
/// another API version.
fn described(bytes: &[u8], expected_home: Option<&str>) -> Result<LocalEndpoint, Box<ApiError>> {
    let described: Described =
        serde_json::from_slice(bytes).map_err(|_| ApiError::unsafe_endpoint())?;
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

/// As on Unix, but for who may write it: Windows says that by the profile's own access, which its folder has from the
/// person's.
#[cfg(not(unix))]
pub fn read_endpoint(
    profile: &Path,
    expected_home: Option<&str>,
) -> Result<LocalEndpoint, Box<ApiError>> {
    if !profile.is_absolute() {
        return Err(ApiError::unsafe_endpoint());
    }
    let refused = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound => ApiError::not_listening(),
        _ => ApiError::unsafe_endpoint(),
    };
    // A profile that isn't there is one mistyped; an api folder that isn't, one nothing listens on.
    let folder = std::fs::symlink_metadata(profile).map_err(|_| ApiError::unsafe_endpoint())?;
    let api = std::fs::symlink_metadata(profile.join("api")).map_err(refused)?;
    let path = profile.join("api").join("endpoint.json");
    let file = std::fs::symlink_metadata(&path).map_err(refused)?;
    if !folder.is_dir() || !api.is_dir() || !file.is_file() || file.len() > MAX_ENDPOINT {
        return Err(ApiError::unsafe_endpoint());
    }
    described(&std::fs::read(&path).map_err(refused)?, expected_home)
}

impl LocalEndpoint {
    /// How a client says it may come in there, for one that opens the connection itself: on Windows it is a named pipe,
    /// which this crate opens none of.
    pub fn handshake(&self) -> Handshake {
        Handshake::Secret {
            workspace_id: self.workspace_id.clone(),
            secret: self.secret.clone(),
        }
    }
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
    let (connection, driver, identity) =
        Connection::open(socket.clone(), socket, endpoint.handshake()).await?;
    let identity = identity.ok_or_else(ApiError::authentication_failed)?;
    Ok((connection, driver, identity))
}

/// A named pipe, which this client opens none of: one that can does, and says who it is with [`LocalEndpoint::handshake`].
#[cfg(not(unix))]
pub async fn open(
    profile: &Path,
    expected_home: Option<&str>,
) -> Result<(Connection, Driver, ClientIdentity), Box<ApiError>> {
    read_endpoint(profile, expected_home)?;
    Err(ApiError::not_listening().with_detail("a profile's named pipe isn't opened here"))
}
