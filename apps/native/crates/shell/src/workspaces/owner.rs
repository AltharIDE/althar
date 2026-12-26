//! The person's window made the owner of a workspace over SSH, as Electron's `apps/desktop/src/main/workspaces/owner.ts`
//! does it: as a workspace is installed or updated, the window offers it a key of its own, made for that workspace, and the
//! workspace's `claim-owner --json` enrolls it while no agent runs, or says it is its owner's already. A workspace with
//! another owner, or of a release from before owners, refuses, and the window goes on as the SSH account's socket: the
//! refusal is only logged, and neither a setup nor an update waits on it.
//!
//! Not as in the TS: running ssh is a port (`run`, given the arguments and how to run them, as the TS's is) and the keys
//! are [`OwnerKeys`], which [`ConnectionKeys`] is, so a test gives its own. The TS's `AbortSignal` is a [`Cancel`], and
//! `claim` blocks on the thread that asks, never the window's. The log lines are literals, as in the TS (the words have
//! none for them); the result's schema is read by hand (`home_`/`dev_` and 32 hex digits, and a boolean).

use althar_contract::transport::ssh::{SshTarget, is_identity, ssh_claim_arguments};
use std::time::Duration;

use super::credentials::{ConnectionKeys, OwnerOffer};
use super::run::{Cancel, Ran, RunOptions};

/// What the window's claim needs of its keys: the key it offers a workspace, and its note that the workspace took it.
pub trait OwnerKeys {
    fn owner_key(&self, workspace_id: &str) -> Result<OwnerOffer, String>;
    fn owner_taken(
        &self,
        workspace_id: &str,
        public_key: &str,
        device_id: &str,
    ) -> Result<(), String>;
}

impl OwnerKeys for ConnectionKeys {
    fn owner_key(&self, workspace_id: &str) -> Result<OwnerOffer, String> {
        ConnectionKeys::owner_key(self, workspace_id)
    }
    fn owner_taken(
        &self,
        workspace_id: &str,
        public_key: &str,
        device_id: &str,
    ) -> Result<(), String> {
        ConnectionKeys::owner_taken(self, workspace_id, public_key, device_id)
    }
}

/// Runs the ssh the window's connection runs, by its arguments, so the claim reaches the workspace as the window does.
pub type RunSsh<'a> = &'a dyn Fn(&[String], RunOptions<'_>) -> Ran;

/// As long as the workspace's service takes to stop and start again, and a little more.
const LONGEST: Duration = Duration::from_secs(3 * 60);

/// What `claim-owner --json` says: the workspace, by its id under its key from before, and the owner's device there.
struct Claimed {
    home_id: String,
    device_id: String,
    enrolled: bool,
}

/// Its result, its last line of JSON.
fn claimed_in(stdout: &str) -> Option<Claimed> {
    stdout.split('\n').rev().find_map(|line| {
        let value: serde_json::Value = serde_json::from_str(line).ok()?;
        let home_id = value
            .get("homeId")?
            .as_str()
            .filter(|id| is_identity(id, "home"))?;
        let device_id = value
            .get("deviceId")?
            .as_str()
            .filter(|id| is_identity(id, "dev"))?;
        let enrolled = value.get("enrolled")?.as_bool()?;
        Some(Claimed {
            home_id: home_id.to_owned(),
            device_id: device_id.to_owned(),
            enrolled,
        })
    })
}

/// The last `units` UTF-16 units of the text, as `slice(-units)` keeps them.
fn tail(text: &str, units: usize) -> String {
    let all: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16_lossy(&all[all.len().saturating_sub(units)..])
}

pub struct WorkspaceOwners<'a> {
    pub credentials: &'a dyn OwnerKeys,
    pub run: RunSsh<'a>,
    /// This computer's, as the workspace lists its owner's device.
    pub name: String,
    pub log: &'a dyn Fn(&str),
}

impl WorkspaceOwners<'_> {
    /// Makes this window the workspace's owner where the workspace takes it; whether it is. It never fails.
    pub fn claim(&self, target: &SshTarget, workspace_id: &str, cancel: &Cancel) -> bool {
        match self.try_claim(target, workspace_id, cancel) {
            Ok(taken) => taken,
            Err(message) => {
                (self.log)(&format!(
                    "This window couldn’t claim {workspace_id}: {message}"
                ));
                false
            }
        }
    }

    fn try_claim(
        &self,
        target: &SshTarget,
        workspace_id: &str,
        cancel: &Cancel,
    ) -> Result<bool, String> {
        let key = self.credentials.owner_key(workspace_id)?;
        let args =
            ssh_claim_arguments(target, &key.public_key, &self.name).map_err(|e| e.message)?;
        let ran = (self.run)(&args, RunOptions::new(cancel.clone(), LONGEST));
        // A deadline is the TS's null exit code.
        let code = if ran.timed_out { None } else { ran.code };
        let claimed = if code == Some(0) {
            claimed_in(&ran.stdout)
        } else {
            None
        };
        let Some(claimed) = claimed else {
            (self.log)(&format!(
                "{} didn’t take this window as its workspace’s owner (exit {}): {}",
                target.target,
                code.map_or("timed out".to_owned(), |code| code.to_string()),
                tail(ran.stderr.trim(), 1_000)
            ));
            return Ok(false);
        };
        // The workspace the window reaches must be the one it means: a key is never taken as another's owner.
        if claimed.home_id != workspace_id {
            (self.log)(&format!(
                "{} answered as another workspace than {workspace_id} when this window claimed it.",
                target.target
            ));
            return Ok(false);
        }
        self.credentials
            .owner_taken(workspace_id, &key.public_key, &claimed.device_id)?;
        if claimed.enrolled {
            (self.log)(&format!(
                "This window is now the owner of {workspace_id}, as {}.",
                claimed.device_id
            ));
        }
        Ok(true)
    }
}
