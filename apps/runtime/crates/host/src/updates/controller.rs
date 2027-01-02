//! Applying an update, and recovering from one (apps/host/src/updates/controller.ts). Each step is in the journal before it is
//! taken, so whatever stops it, a loss of power among them, the next start knows what to put back. Once a release may have
//! served a client, the workspace's data is never rewound.

use std::fs;
use std::path::Path;
use std::time::Duration;

use althar_kit::clock::{Clock as _, SystemClock, iso_of_millis};
use serde::Serialize;
use serde_json::Value;

use super::fetch::Fetches;
use super::info::ReleaseInfo;
use super::release::{ReleasePolicy, verify_release};
use super::retention::prune;
use super::stage::{check_candidate, run_release, stage, went_wrong};
use super::store::{
    Check, Installation, Installed, Outcome, PROGRAM, Phase, Receipt, Request, Stamp, State,
    Transaction, end_request, ids_in, is_alive, keep_receipt, last_results, load, make_request,
    new_id, point, read_receipt, read_request, read_state, save_state, stamp_of, write_json,
};
use crate::config::error::{Code, HostError, Hosted};
use crate::service::systemd::{kick, start, stop};

fn failed(words: &'static str) -> HostError {
    HostError::new(Code::UpdateFailed, words)
}

fn busy(words: &'static str) -> HostError {
    HostError::new(Code::UpdateBusy, words)
}

fn needs_recovery(words: &'static str) -> HostError {
    HostError::new(Code::UpdateRecoveryRequired, words)
}

/// What a release printed, as JSON.
fn read(said: &str) -> Hosted<Value> {
    serde_json::from_str(said).map_err(|_| went_wrong())
}

impl Installation {
    fn save(&self, state: &State) -> Hosted<()> {
        save_state(&self.root, state)
    }

    /// The state with its update at `phase`.
    fn at(&self, transaction: &Transaction, phase: Phase) -> State {
        State {
            transaction: Some(Transaction {
                phase,
                ..transaction.clone()
            }),
            ..self.state.clone()
        }
    }

    /// Back to the release before, the new one marked as having failed.
    fn pin(&self, transaction: &Transaction) -> Hosted<()> {
        let from = &transaction.from;
        point(&self.root, "active", from)?;
        self.save(&State {
            current: from.clone(),
            active: from.clone(),
            failed: Some(transaction.to.clone()),
            transaction: None,
            ..self.state.clone()
        })?;
        point(&self.root, "current", from)?;
        self.release_database(Some(&transaction.id))
    }

    /// Puts back what an update left. Its copy of the database is put back only where its release never started; once it may
    /// have acted, one that keeps the same data goes back without it, and any other waits for a corrected release.
    async fn recover(&self) -> Hosted<()> {
        let Some(transaction) = &self.state.transaction else {
            return Ok(());
        };
        let phase = transaction.phase;
        if phase != Phase::Prepared && self.assert_reserved(transaction).is_err() {
            self.save(&self.at(transaction, Phase::RecoveryRequired))?;
            return Err(needs_recovery(
                "The update lost its database reservation. Data is retained; automatic restoration has been refused.",
            ));
        }
        if phase == Phase::Migrating {
            self.restore(transaction).await?;
        }
        let stands = !transaction.recoverable
            || (phase == Phase::Starting && !transaction.compatible)
            || phase == Phase::RecoveryRequired;
        if stands {
            self.save(&State {
                failed: Some(transaction.to.clone()),
                ..self.at(transaction, Phase::RecoveryRequired)
            })?;
            return Err(needs_recovery(
                "The new host did not become ready after an incompatible update. Its data has been preserved. Install a corrected release; do not start the old code against this database.",
            ));
        }
        self.pin(transaction)
    }

    /// That a release signed before is still one to install now.
    fn is_fresh(&self, envelope: &[u8], installed_version: &str) -> Hosted<()> {
        let policy = ReleasePolicy {
            keys: &self.config.keys,
            arch: super::release::Arch::here(),
            now: SystemClock.now_millis(),
            minimum_sequence: self.state.sequence.saturating_sub(1),
            installed_version,
        };
        verify_release(envelope, &policy).map(drop)
    }

    /// Readies the staged release to start: the workspace's database reserved and copied, then migrated by the release itself,
    /// with nothing else of it running. What stops it puts everything back.
    async fn activate(
        &self,
        controller: Stamp,
        stop_service: bool,
        allow_incompatible: bool,
        id: String,
    ) -> Hosted<Installed> {
        let to = self.state.staged.as_ref();
        let to = to.ok_or_else(|| failed("No verified host release is staged."))?;
        let (from, to) = (self.release(&self.state.current)?, self.release(to)?);
        let signed = to.signed.as_ref().ok_or_else(|| {
            failed("Only authenticated published releases can be activated as updates.")
        })?;
        self.is_fresh(&signed.envelope, &from.info.version)?;
        let recovers = self.state.needs_recovery();
        let compatible = from.info.is_compatible(&to.info) && !recovers;
        if !compatible && !allow_incompatible {
            let (theirs, ours) = (to.info.api_version, from.info.api_version);
            let words = if theirs != ours {
                format!(
                    "This release serves API version {theirs}, and this workspace serves {ours}: its clients must update too. Apply it with --allow-incompatible once they have."
                )
            } else if from.info.storage != to.info.storage {
                "This release moves the workspace’s data to a new format. A snapshot is kept, but the workspace can’t go back to its current release after. Apply it with --allow-incompatible.".to_owned()
            } else {
                "An earlier update needs recovery. Apply a corrected release with --allow-incompatible.".to_owned()
            };
            return Err(HostError::new(Code::UpdateIncompatible, words));
        }
        check_candidate(&to.folder, &to.info).await?;
        let transaction = Transaction {
            id,
            from: from.id,
            to: to.id.clone(),
            phase: Phase::Prepared,
            compatible,
            recoverable: !recovers,
            controller,
        };
        self.save(&self.at(&transaction, Phase::Prepared))?;
        let service = &self.config.service_name;
        let Err(error) = self.migrate(&transaction, &to, stop_service).await else {
            return Ok(to);
        };
        load(&self.root)?.recover().await?;
        if stop_service {
            start(service).await?;
        }
        Err(error)
    }

    async fn migrate(
        &self,
        transaction: &Transaction,
        to: &Installed,
        stop_service: bool,
    ) -> Hosted<()> {
        self.reserve(transaction)?;
        if stop_service {
            stop(&self.config.service_name).await?;
        }
        self.save(&self.at(transaction, Phase::Stopped))?;
        self.snapshot(&transaction.id).await?;
        self.save(&self.at(transaction, Phase::Migrating))?;
        let root = self.root.to_string_lossy();
        let args = ["prepare-update", "--installation", &root, "--json"];
        let said = read(&run_release(&to.folder, &args).await?)?;
        // What a release prints is read by the updater of another: the workspace's id keeps its key from before.
        if said["homeId"] != self.config.workspace_id.as_str() {
            let words = "The candidate did not validate the expected workspace during migration.";
            return Err(failed(words));
        }
        self.save(&State {
            active: to.id.clone(),
            ..self.at(transaction, Phase::Starting)
        })?;
        point(&self.root, "active", &to.id)
    }
}

/// Before every start of a managed service: what an abandoned update left is put back first, and a compatible release that is
/// staged is taken up, where its operator has it so. `controller` is the service's own process.
pub async fn recover_before_start(root: &Path, controller: Stamp) -> Hosted<()> {
    let mut installation = load(root)?;
    if let Some(transaction) = &installation.state.transaction {
        if is_alive(&transaction.controller) {
            return match transaction.phase {
                Phase::Starting => Ok(()),
                _ => Err(busy(
                    "An update owns this workspace. It is not ready for the service to start yet.",
                )),
            };
        }
        installation.recover().await?;
        installation = load(root)?;
    }
    let state = &installation.state;
    point(root, "current", &state.current)?;
    point(root, "active", &state.current)?;
    let staged = state.staged.as_ref();
    let staged = staged.filter(|staged| Some(*staged) != state.failed.as_ref());
    let Some(staged) = staged.filter(|_| installation.config.automatic) else {
        return Ok(());
    };
    let (from, to) = (
        installation.release(&state.current)?,
        installation.release(staged)?,
    );
    let Some(signed) = to.signed.filter(|_| from.info.is_compatible(&to.info)) else {
        return Ok(());
    };
    // One that ran out never keeps the host known to be good from starting.
    if installation
        .is_fresh(&signed.envelope, &from.info.version)
        .is_err()
    {
        return Ok(());
    }
    let activated = installation.activate(controller, false, false, new_id()?);
    activated.await.map(drop)
}

/// Starts the service on the release made ready, and waits until it has answered as it: its version.
async fn starts(root: &Path, installation: &Installation, to: &Installed) -> Hosted<()> {
    start(&installation.config.service_name).await?;
    let args = [
        "status",
        "--profile",
        &installation.config.profile,
        "--wait",
        "--json",
    ];
    let said = read(&run_release(&to.folder, &args).await?)?;
    let ready = said["state"] == "ready"
        && said["homeId"] == installation.config.workspace_id.as_str()
        && said["version"] == to.info.version.as_str();
    if !ready {
        return Err(failed(
            "The candidate did not pass authenticated API readiness.",
        ));
    }
    let settled = read_state(root)?;
    if settled.transaction.is_some() || settled.current != to.id {
        return Err(failed("The candidate did not commit its verified startup."));
    }
    Ok(())
}

/// Applies the staged release, its operator having asked: the service and its agents stop, then start on it.
async fn apply(root: &Path, allow_incompatible: bool, id: &str) -> Hosted<String> {
    let mut installation = load(root)?;
    if let Some(transaction) = &installation.state.transaction
        && transaction.phase != Phase::RecoveryRequired
    {
        if is_alive(&transaction.controller) {
            return Err(busy("Another update is already controlling this host."));
        }
        installation.recover().await?;
        installation = load(root)?;
    }
    let controller = stamp_of(i64::from(std::process::id()))
        .ok_or_else(|| failed("The updater process could not be identified for crash recovery."))?;
    let activated = installation.activate(controller, true, allow_incompatible, id.to_owned());
    let to = activated.await?;
    let Err(error) = starts(root, &installation, &to).await else {
        return Ok(to.info.version);
    };
    let now = load(root)?;
    // The release commits only once its own API answered it. One confirmed to run is never rewound.
    if now.state.transaction.is_none() && now.state.current == to.id {
        return Err(error);
    }
    let service = &installation.config.service_name;
    stop(service).await?;
    now.recover().await?;
    start(service).await?;
    Err(error)
}

/// What a host that serves says of itself once its own API has answered it, before systemd hears that it is ready: from here on
/// its release is the installation's.
pub fn commit_ready(root: &Path, workspace_id: &str, info: &ReleaseInfo) -> Hosted<()> {
    let installation = load(root)?;
    if workspace_id != installation.config.workspace_id {
        return Err(needs_recovery(
            "This service opened a different workspace than its managed installation.",
        ));
    }
    let release = installation.release(&installation.state.active)?;
    if release.info.version != info.version || !release.info.is_compatible(info) {
        return Err(needs_recovery(
            "The running host does not match its selected release.",
        ));
    }
    let Some(transaction) = &installation.state.transaction else {
        return installation.release_database(None);
    };
    if transaction.phase != Phase::Starting || transaction.to != release.id {
        return Err(busy(
            "The updater has not authorized this release to serve the workspace.",
        ));
    }
    installation.assert_reserved(transaction)?;
    installation.save(&State {
        current: release.id.clone(),
        active: release.id.clone(),
        staged: None,
        failed: None,
        transaction: None,
        ..installation.state.clone()
    })?;
    point(root, "current", &release.id)?;
    point(root, "active", &release.id)?;
    installation.release_database(Some(&transaction.id))
}

/// What a program opens a managed workspace for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Serve,
    /// To migrate its database alone.
    Prepare,
}

/// That this program, of the release at `running`, is the one the installation's journal lets open its workspace.
pub fn assert_managed(
    root: &Path,
    running: &Path,
    info: &ReleaseInfo,
    purpose: Purpose,
) -> Hosted<Installation> {
    let installation = load(root)?;
    let under_way = installation.state.transaction.as_ref();
    if installation.state.needs_recovery() {
        return Err(needs_recovery(
            "The managed workspace requires update recovery. Install a corrected release before starting it.",
        ));
    }
    let phase = under_way.map(|under_way| under_way.phase);
    let allowed = match purpose {
        Purpose::Prepare => phase == Some(Phase::Migrating),
        Purpose::Serve => matches!(phase, None | Some(Phase::Starting)),
    };
    let selected = match (purpose, under_way) {
        (Purpose::Prepare, Some(under_way)) => &under_way.to,
        _ => &installation.state.active,
    };
    if !allowed {
        return Err(busy(
            "The update journal has not authorized this program to open the workspace.",
        ));
    }
    let release = installation.release(selected)?;
    let program = |folder: &Path| fs::canonicalize(folder.join(PROGRAM)).ok();
    let same = program(running).is_some() && program(running) == program(&release.folder);
    if !same || release.info.version != info.version || !release.info.is_compatible(info) {
        return Err(needs_recovery(
            "Start this workspace through its managed service and selected release.",
        ));
    }
    Ok(installation)
}

/// What an update's failure is, as its receipt says it.
fn failure_of(id: &str, error: HostError) -> Receipt {
    let state = match error.code {
        Code::UpdateRecoveryRequired => Outcome::RecoveryRequired,
        _ => Outcome::Failed,
    };
    Receipt {
        message: Some(error.message.into_owned()),
        ..Receipt::of(id, state)
    }
}

async fn carried_out(root: &Path, request: &Request, fetches: &dyn Fetches) -> Hosted<Receipt> {
    if !request.apply || load(root)?.state.staged.is_none() {
        stage(root, fetches).await?;
    }
    let installation = load(root)?;
    let (id, state) = (&request.id, &installation.state);
    let outcome = match &state.staged {
        Some(staged) if request.apply => {
            let selected = Receipt {
                release: Some(staged.clone()),
                ..Receipt::of(id, Outcome::Checking)
            };
            keep_receipt(root, &selected)?;
            let version = apply(root, request.allow_incompatible, id).await?;
            (Outcome::Applied, version)
        }
        Some(staged) => (Outcome::Staged, installation.release(staged)?.info.version),
        None => (
            Outcome::Current,
            installation.release(&state.current)?.info.version,
        ),
    };
    Ok(Receipt {
        version: Some(outcome.1),
        ..Receipt::of(id, outcome.0)
    })
}

async fn carry_out(root: &Path, request: &Request, fetches: &dyn Fetches) -> Hosted<()> {
    keep_receipt(root, &Receipt::of(&request.id, Outcome::Checking))?;
    let done = carried_out(root, request, fetches).await;
    let receipt = done.unwrap_or_else(|error| failure_of(&request.id, error));
    keep_receipt(root, &receipt)?;
    end_request(root, &request.id)
}

/// Puts back what an updater that is gone left, with the service stopped meanwhile.
async fn recover_abandoned(root: &Path, before: &Installation, abandoned: &str) -> Hosted<()> {
    let service = &before.config.service_name;
    stop(service).await?;
    let recovered = match before.recover().await {
        Ok(()) => start(service).await,
        recovered => recovered,
    };
    let receipt = match recovered {
        Ok(()) => Receipt {
            message: Some("The update controller was interrupted. Recovery completed; request a new update explicitly to retry.".to_owned()),
            ..Receipt::of(abandoned, Outcome::Failed)
        },
        Err(error) => Receipt {
            message: Some(error.message.into_owned()),
            ..Receipt::of(abandoned, Outcome::RecoveryRequired)
        },
    };
    keep_receipt(root, &receipt)?;
    end_request(root, abandoned)
}

/// What the updater's service does each time it starts, holding the installation's lock: recovers what another left, carries
/// out each request, and looks for a release. It never stops the workspace but for a request to apply one.
pub async fn run_queue(root: &Path, fetches: &dyn Fetches) -> Hosted<()> {
    // What is left to let go of never fails an update.
    let _ = prune(root);
    let before = load(root)?;
    if let Some(abandoned) = &before.state.transaction {
        if is_alive(&abandoned.controller) {
            return Ok(());
        }
        recover_abandoned(root, &before, &abandoned.id).await?;
    }
    loop {
        let ids = ids_in(root, "requests", ".json")?;
        if ids.is_empty() {
            break;
        }
        for id in ids {
            let request = read_request(root, &id)?;
            let recorded = read_receipt(root, &request.id)?;
            let now = read_state(root)?;
            if recorded.state != Outcome::Checking {
                end_request(root, &id)?;
                continue;
            }
            let over = recorded.release.filter(|release| {
                let known = *release == now.current || Some(release) == now.failed.as_ref();
                now.transaction.is_none() && known
            });
            let Some(release) = over else {
                carry_out(root, &request, fetches).await?;
                continue;
            };
            let version = Some(before.release(&release)?.info.version);
            let receipt = match release == now.current {
                true => Receipt::of(&request.id, Outcome::Applied),
                false => Receipt {
                    message: Some("This interrupted update already failed and was recovered. Request a new update explicitly to retry.".to_owned()),
                    ..Receipt::of(&request.id, Outcome::Failed)
                },
            };
            keep_receipt(root, &Receipt { version, ..receipt })?;
            end_request(root, &id)?;
        }
    }
    let staged = stage(root, fetches).await;
    let at = iso_of_millis(SystemClock.now_millis());
    let check = match staged {
        Ok((state, version)) => Check {
            state,
            version: Some(version),
            at,
            message: None,
        },
        Err(error) => Check {
            state: Outcome::Failed,
            version: None,
            at,
            message: Some(error.message.into_owned()),
        },
    };
    write_json(&root.join("last-check.json"), &check)?;
    let _ = prune(root);
    Ok(())
}

/// Asks the updater's service for an update, and starts it: the request's id.
pub async fn request(root: &Path, apply: bool, allow_incompatible: bool) -> Hosted<String> {
    let installation = load(root)?;
    let id = new_id()?;
    keep_receipt(root, &Receipt::of(&id, Outcome::Checking))?;
    let request = Request {
        id: id.clone(),
        apply,
        allow_incompatible,
        created_at: iso_of_millis(SystemClock.now_millis()),
    };
    make_request(root, &request)?;
    kick(&installation.config.service_name).await?;
    Ok(id)
}

/// How long a request is waited for.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15 * 60);

/// What a request came to, once it is over.
pub async fn outcome_of(root: &Path, id: &str) -> Hosted<Receipt> {
    let over = async {
        loop {
            let receipt = read_receipt(root, id)?;
            if receipt.state != Outcome::Checking {
                return Ok(receipt);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    let receipt = tokio::time::timeout(ANSWERS_WITHIN, over).await;
    let receipt = receipt.unwrap_or_else(|_| {
        Err(failed("The update is still running independently of this command. Inspect update-status and the updater service journal."))
    })?;
    let code = match receipt.state {
        Outcome::Failed => Code::UpdateFailed,
        Outcome::RecoveryRequired => Code::UpdateRecoveryRequired,
        _ => return Ok(receipt),
    };
    let unsaid = || "Inspect the updater service journal.".to_owned();
    Err(HostError::new(code, receipt.message.unwrap_or_else(unsaid)))
}

/// Where an installation stands, as its operator reads it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    last_result: Option<Receipt>,
    last_check: Option<Check>,
    pub version: String,
    pub staged: Option<String>,
    pub automatic: &'static str,
    pub recovery_required: bool,
}

pub fn status(root: &Path) -> Hosted<Status> {
    let installation = load(root)?;
    let state = &installation.state;
    let current = installation.release(&state.current)?;
    let staged = state
        .staged
        .as_ref()
        .map(|staged| installation.release(staged));
    let (last_result, last_check) = last_results(root)?;
    Ok(Status {
        last_result,
        last_check,
        version: current.info.version,
        staged: staged.transpose()?.map(|staged| staged.info.version),
        automatic: if installation.config.automatic {
            "on-start"
        } else {
            "manual"
        },
        recovery_required: state.needs_recovery(),
    })
}

/// What a managed service's launch asks first: that no update is half way, or that what one left is put back, by the program
/// `locked` runs while it holds the installation's lock.
pub async fn recover(root: &Path, locked: impl AsyncFnOnce() -> Hosted<()>) -> Hosted<()> {
    let state = load(root)?.state;
    if let Some(transaction) = &state.transaction {
        if transaction.phase == Phase::RecoveryRequired {
            return Err(needs_recovery(
                "The managed workspace requires a corrected release before it can start.",
            ));
        }
        if is_alive(&transaction.controller) {
            return match transaction.phase {
                Phase::Starting => Ok(()),
                _ => Err(busy(
                    "The update controller is still preparing this workspace.",
                )),
            };
        }
    }
    locked().await?;
    let pending = load(root)?.state.transaction;
    let stands =
        |pending: &Transaction| pending.phase == Phase::Starting && is_alive(&pending.controller);
    if pending.as_ref().is_some_and(|pending| !stands(pending)) {
        return Err(needs_recovery(
            "The update transaction must be recovered before this workspace starts.",
        ));
    }
    Ok(())
}
