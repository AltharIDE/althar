//! How the host fails (apps/host/src/config/errors.ts): a code, which says what the command ends with, and words its operator
//! reads.

use std::borrow::Cow;

use althar_kit::files::PrivateFileError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    NotInitialized,
    UnsafePermissions,
    UnsafeKeyLocation,
    WrongKey,
    CorruptVault,
    StorageUnavailable,
    InvalidConfig,
    UnsupportedPlatform,
    HostUnavailable,
    ServiceUnavailable,
    UpdateUnavailable,
    ReleaseRejected,
    UpdateBusy,
    UpdateIncompatible,
    UpdateRecoveryRequired,
    UpdateFailed,
    UpdateNotConfigured,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct HostError {
    pub code: Code,
    pub message: Cow<'static, str>,
}

pub type Hosted<T> = Result<T, HostError>;

impl HostError {
    pub fn new(code: Code, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// An option, or something the host keeps, that isn't right.
    pub fn invalid(message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(Code::InvalidConfig, message)
    }

    /// What the disk wouldn't do: what failed is never said, as it may name what nobody else should read.
    pub fn storage() -> Self {
        Self::new(
            Code::StorageUnavailable,
            "Althar could not access its private host files. Check ownership, permissions and free disk space.",
        )
    }

    /// What the command ends with: wrong as it was asked (64), not to be tried again as it stands (78), or to be tried again (75).
    pub fn exit_code(&self) -> u8 {
        match self.code {
            Code::InvalidConfig => 64,
            Code::NotInitialized
            | Code::UnsafePermissions
            | Code::UnsafeKeyLocation
            | Code::WrongKey
            | Code::CorruptVault
            | Code::UnsupportedPlatform
            | Code::UpdateRecoveryRequired
            | Code::UpdateNotConfigured
            | Code::ReleaseRejected => 78,
            Code::StorageUnavailable
            | Code::HostUnavailable
            | Code::ServiceUnavailable
            | Code::UpdateUnavailable
            | Code::UpdateBusy
            | Code::UpdateIncompatible
            | Code::UpdateFailed => 75,
        }
    }
}

impl From<std::io::Error> for HostError {
    fn from(_: std::io::Error) -> Self {
        Self::storage()
    }
}

impl From<PrivateFileError> for HostError {
    fn from(error: PrivateFileError) -> Self {
        match error {
            PrivateFileError::Unsafe => Self::new(Code::UnsafePermissions, error.to_string()),
            PrivateFileError::TooLong => Self::new(Code::CorruptVault, error.to_string()),
            PrivateFileError::System(error) if error.kind() == std::io::ErrorKind::NotFound => {
                not_initialized()
            }
            PrivateFileError::System(_) => Self::storage(),
        }
    }
}

/// Nothing was made here yet.
pub fn not_initialized() -> HostError {
    let words = "This host has not been initialized. Run althar-host init first.";
    HostError::new(Code::NotInitialized, words)
}
