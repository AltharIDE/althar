//! What a client says of who may reach the workspace being refused (`workspace`, packages/words/src/en/errors/
//! workspace.ts): a device, a pairing, phones let in, the relay, an approval.

use althar_kit::errors::{
    ApprovalRefusedWhy, ApproverRefusedWhy, CloudRefusedWhy, ConnectionRefusedWhy,
    DeviceRefusedWhy, ErrorCode as Code, FolderSnapshotRefusedWhy, ForbiddenWhy, PairingRefusedWhy,
    PhonesRefusedWhy, RelayRefusedWhy,
};
use althar_rt_reach::relay::reaches::Problem;
use althar_words::words;

/// What stands in the relay's way, in a line.
pub fn relay_problem(problem: &Problem) -> String {
    let words = words();
    let relay = words.main.processes.relay;
    let workspace = words.errors.workspace;
    let said = match problem {
        Problem::CloudUnreached => relay.cloud_unreached,
        Problem::RelayUnreached => relay.relay_unreached,
        Problem::Refused => relay.refused,
        Problem::AnotherAccount => relay.another_account,
        Problem::TooManyComputers => relay.too_many_computers,
        Problem::TooManyKeys => relay.too_many_keys,
        Problem::KeysPaused => relay.keys_paused,
        Problem::Certificate => workspace.phones_refused.certificate,
        Problem::Key => workspace.relay_refused.key,
        Problem::Said(words) => words,
    };
    said.to_owned()
}

/// The words of such a code; none for any other, or for one only this workspace has the words of.
pub fn code_words(code: &Code) -> Option<String> {
    let errors = words().errors;
    let workspace = errors.workspace;
    let said = match code {
        Code::Forbidden { why } => {
            let table = &errors.general.codes.forbidden;
            match why {
                ForbiddenWhy::Admin => table.admin,
                ForbiddenWhy::Goals => table.goals,
                ForbiddenWhy::Network => table.network,
                ForbiddenWhy::Unknown => return None,
            }
        }
        Code::CloudRefused { why, handle } => {
            let table = &workspace.cloud_refused;
            match why {
                CloudRefusedWhy::Unreachable => table.unreachable,
                CloudRefusedWhy::SignedOut => table.signed_out,
                CloudRefusedWhy::NameMalformed => table.name_malformed,
                CloudRefusedWhy::HandleMalformed => table.handle_malformed,
                CloudRefusedWhy::HandleTaken => return Some(table.handle_taken(handle.as_deref())),
                CloudRefusedWhy::PictureUnreadable => table.picture_unreadable,
                CloudRefusedWhy::PictureTooLarge => table.picture_too_large,
                CloudRefusedWhy::Confirm => table.confirm,
                CloudRefusedWhy::SignInAgain => table.sign_in_again,
                CloudRefusedWhy::SoleOwner => table.sole_owner,
                CloudRefusedWhy::Gone => table.gone,
                CloudRefusedWhy::AnotherAccount => table.another_account,
                CloudRefusedWhy::Refused => table.refused,
                CloudRefusedWhy::Unknown => return None,
            }
        }
        Code::WorkspaceLacks { .. } => errors.general.codes.workspace_lacks,
        Code::DeviceRefused { why } => {
            let table = &workspace.device_refused;
            match why {
                DeviceRefusedWhy::Unauthenticated => table.unauthenticated,
                DeviceRefusedWhy::ConnectionUnauthenticated => table.connection_unauthenticated,
                DeviceRefusedWhy::Revoked => table.revoked,
                DeviceRefusedWhy::KeyTaken => table.key_taken,
                DeviceRefusedWhy::TooMany => table.too_many,
                DeviceRefusedWhy::NotFound => table.not_found,
                DeviceRefusedWhy::NotAConnection => table.not_a_connection,
                DeviceRefusedWhy::Unreadable => table.unreadable,
                DeviceRefusedWhy::BadRequest => table.bad_request,
                DeviceRefusedWhy::Unknown => return None,
            }
        }
        Code::ConnectionRefused { why } => {
            let table = &workspace.connection_refused;
            match why {
                ConnectionRefusedWhy::Refused => table.refused,
                ConnectionRefusedWhy::NoSocket => table.no_socket,
                ConnectionRefusedWhy::Unknown => return None,
            }
        }
        Code::PairingRefused { why } => {
            let table = &workspace.pairing_refused;
            match why {
                PairingRefusedWhy::Code => table.code,
                PairingRefusedWhy::TooMany => table.too_many,
                PairingRefusedWhy::Unreachable => table.unreachable,
                PairingRefusedWhy::Unknown => return None,
            }
        }
        Code::PhonesRefused { why } => {
            let table = &workspace.phones_refused;
            match why {
                PhonesRefusedWhy::Unsaved => table.unsaved,
                PhonesRefusedWhy::Certificate => table.certificate,
                PhonesRefusedWhy::ShutUnsaved => table.shut_unsaved,
                PhonesRefusedWhy::PortTaken | PhonesRefusedWhy::Unknown => return None,
            }
        }
        Code::RelayRefused { why } => {
            let table = &workspace.relay_refused;
            match why {
                RelayRefusedWhy::Unsaved => table.unsaved,
                RelayRefusedWhy::Key => table.key,
                RelayRefusedWhy::Unknown => return None,
            }
        }
        Code::ApprovalRefused { why } => {
            let table = &workspace.approval_refused;
            match why {
                ApprovalRefusedWhy::Unverified => table.unverified,
                ApprovalRefusedWhy::Unavailable => table.unavailable,
                ApprovalRefusedWhy::KeyRefused => table.key_refused,
                ApprovalRefusedWhy::Mismatch => table.mismatch,
                ApprovalRefusedWhy::NotNeeded => table.not_needed,
                ApprovalRefusedWhy::Unknown => return None,
            }
        }
        Code::FolderSnapshotRefused { why } => {
            let table = &workspace.folder_snapshot_refused;
            match why {
                FolderSnapshotRefusedWhy::Downloading => table.downloading,
                FolderSnapshotRefusedWhy::Unavailable => table.unavailable,
                FolderSnapshotRefusedWhy::Unstaged => table.unstaged,
                FolderSnapshotRefusedWhy::Moved => table.moved,
                FolderSnapshotRefusedWhy::Unverified => table.unverified,
                FolderSnapshotRefusedWhy::Behind
                | FolderSnapshotRefusedWhy::WorkerSaid
                | FolderSnapshotRefusedWhy::Unknown => return None,
            }
        }
        Code::ApprovalRequired => workspace.approval_required,
        Code::ApprovalExpired => workspace.approval_expired,
        Code::ApprovalStale { .. } => workspace.approval_stale,
        Code::ApprovalNotEnrolled => workspace.approval_not_enrolled,
        Code::ApproverRefused { why } => {
            let table = &workspace.approver_refused;
            match why {
                ApproverRefusedWhy::Enrollment => table.enrollment,
                ApproverRefusedWhy::OtherDevice => table.other_device,
                ApproverRefusedWhy::Device => table.device,
                ApproverRefusedWhy::Proof => table.proof,
                ApproverRefusedWhy::KeyTaken => table.key_taken,
                ApproverRefusedWhy::Attestation => table.attestation,
                ApproverRefusedWhy::AttestationUnavailable => table.attestation_unavailable,
                ApproverRefusedWhy::NotFound => table.not_found,
                ApproverRefusedWhy::Revoked => table.revoked,
                ApproverRefusedWhy::Unknown => return None,
            }
        }
        _ => return None,
    };
    Some(said.to_owned())
}
