/*
 * A phone's approval keys (ADR-119): each an approver of a paired device, enrolled with its P-256 key's public half and
 * how enrollment proved it is kept (where the key lives, what unlocks it, what its attestation showed), and let approve
 * once the workspace's owner confirms it. A device has one approver at a time; one revoked stays, with its key, so the
 * key is never taken again. Revoking a device revokes its approvers.
 */
const timestamp = "'[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9].[0-9][0-9][0-9]Z'"
export const statements: ReadonlyArray<string> = [
  `CREATE TABLE approvers (
    id TEXT PRIMARY KEY NOT NULL CHECK (substr(id, 1, 4) = 'apr_' AND length(id) = 36 AND substr(id, 5) NOT GLOB '*[^0-9a-f]*'),
    device_id TEXT NOT NULL REFERENCES client_devices (device_id),
    public_key TEXT NOT NULL UNIQUE CHECK (length(public_key) BETWEEN 1 AND 256 AND public_key NOT GLOB '*[^A-Za-z0-9_-]*'),
    algorithm TEXT NOT NULL CHECK (algorithm = 'ES256'),
    platform TEXT NOT NULL CHECK (platform IN ('ios', 'android')),
    protection TEXT NOT NULL CHECK (protection IN ('strongbox', 'tee', 'secure_enclave', 'software')),
    unlock TEXT NOT NULL CHECK (unlock IN ('biometric', 'passcode')),
    attestation TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(attestation)),
    enrolled_at TEXT NOT NULL CHECK (enrolled_at GLOB ${timestamp}),
    enrolled_by TEXT NOT NULL REFERENCES devices (id),
    confirmed_at TEXT CHECK (confirmed_at GLOB ${timestamp}),
    revoked_at TEXT CHECK (revoked_at GLOB ${timestamp}),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1)
  ) STRICT`,
  `CREATE UNIQUE INDEX approvers_one_per_device ON approvers (device_id) WHERE revoked_at IS NULL`,
]
