//! What a managed installation keeps (apps/host/src/updates/store.ts): who it is for, which release runs, those it has, and the
//! journal of the update under way, in files any release of either host's updater reads. Each is replaced whole.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::files::{
    PrivateFileError, create_private, existing_directory, private_directory, write_private,
};
use althar_record::json::sha256_hex_of;
use althar_record::rusqlite::backup::Backup;
use althar_record::rusqlite::{Connection, OpenFlags};
use althar_rt_reach::encoded::{base64url, hex, is_hex, is_id};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::archive::sync_folder;
use super::info::ReleaseInfo;
use super::release::{Arch, Release, authenticate_release, https_url, release_identity};
use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::is_name;
use crate::config::private::{is_inside, on_disk, read};
use crate::worker_port::read_workspace_id;

/// The longest any of its files is.
const MOST: usize = 131_072;
/// The program every release is started by, whichever host it carries.
pub const ENTRY: &str = "dist/althar-host.js";
/// The Rust host, in a release that carries it: what its entry becomes.
pub const PROGRAM: &str = "bin/althar-runtime";

/// Where its releases are published.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Feed {
    GitHub { repository: String },
    Manifest { url: String },
}

/// `updates.json`: the workspace's id under the key it had first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub format: u8,
    pub profile: String,
    pub worktrees: String,
    #[serde(rename = "homeId")]
    pub workspace_id: String,
    pub service_name: String,
    pub keys: Vec<String>,
    pub feed: Feed,
    pub automatic: bool,
    pub bootstrap: String,
}

/// A process, which no other is: its pid, and when it began since which start of this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub pid: i64,
    pub boot: String,
    pub started: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Prepared,
    Stopped,
    Migrating,
    Starting,
    RecoveryRequired,
}

/// The update under way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: String,
    pub from: String,
    pub to: String,
    pub phase: Phase,
    pub compatible: bool,
    pub recoverable: bool,
    pub controller: Stamp,
}

/// `state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub format: u8,
    pub current: String,
    pub active: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    pub sequence: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transaction: Option<Transaction>,
}

impl State {
    /// Whether an earlier update left it to a corrected release.
    pub fn needs_recovery(&self) -> bool {
        let phase = self.transaction.as_ref().map(|under_way| under_way.phase);
        phase == Some(Phase::RecoveryRequired)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Checking,
    Staged,
    Current,
    Applied,
    Failed,
    RecoveryRequired,
}

/// What a request for an update came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub state: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
}

impl Receipt {
    pub fn of(id: &str, state: Outcome) -> Self {
        Self {
            id: id.to_owned(),
            state,
            version: None,
            message: None,
            release: None,
        }
    }
}

/// What the last look for a release came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub state: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub apply: bool,
    pub allow_incompatible: bool,
    pub created_at: String,
}

/// How a release is known: signed, or the one the installation was made from.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Record {
    #[serde(rename_all = "camelCase")]
    Bootstrap {
        info: ReleaseInfo,
        entry_digest: String,
        /// Of the Rust host its entry becomes; none for a TypeScript one, which is its entry.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        program_digest: Option<String>,
    },
    Signed {
        envelope: String,
    },
}

#[derive(Clone, Debug)]
pub struct Installation {
    pub root: PathBuf,
    pub config: Config,
    pub state: State,
}

#[derive(Clone, Debug)]
pub struct Installed {
    pub id: String,
    pub folder: PathBuf,
    pub info: ReleaseInfo,
    pub signed: Option<Release>,
}

pub(super) fn corrupt() -> HostError {
    HostError::new(
        Code::UpdateRecoveryRequired,
        "The private update configuration or journal is invalid. Keep the service stopped and restore its update metadata before proceeding.",
    )
}

pub fn is_hash(text: &str) -> bool {
    is_hex(text, 64)
}

pub fn is_identifier(text: &str) -> bool {
    is_hex(text, 32)
}

/// An id of an update's own.
pub fn new_id() -> Hosted<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| HostError::storage())?;
    Ok(hex(&bytes))
}

fn read_kept<T: DeserializeOwned>(path: &Path) -> Hosted<T> {
    let kept = read(path, MOST).ok().flatten().ok_or_else(corrupt)?;
    serde_json::from_slice(&kept).map_err(|_| corrupt())
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Hosted<()> {
    let text = serde_json::to_vec(value).map_err(|_| HostError::storage())?;
    Ok(write_private(path, &text)?)
}

fn create_json(path: &Path, value: &impl Serialize) -> Hosted<()> {
    let text = serde_json::to_vec(value).map_err(|_| HostError::storage())?;
    Ok(create_private(path, &text).map(drop)?)
}

pub fn save_state(root: &Path, state: &State) -> Hosted<()> {
    write_json(&root.join("state.json"), state)
}

pub fn read_state(root: &Path) -> Hosted<State> {
    let state: State = read_kept(&root.join("state.json"))?;
    let named = [&state.staged, &state.failed, &state.seen];
    let hashes = named.into_iter().flatten().all(|id| is_hash(id))
        && is_hash(&state.current)
        && is_hash(&state.active);
    let under_way = state.transaction.as_ref().is_none_or(|under_way| {
        is_identifier(&under_way.id) && is_hash(&under_way.from) && is_hash(&under_way.to)
    });
    match state.format == 1 && hashes && under_way {
        true => Ok(state),
        false => Err(corrupt()),
    }
}

/// Whether one of two folders is the other, or is in it.
pub fn overlap(one: &Path, other: &Path) -> bool {
    is_inside(one, other) || is_inside(other, one)
}

fn is_repository(name: &str) -> bool {
    let part = |part: &str| {
        !matches!(part, "" | "." | "..")
            && (part.bytes())
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    };
    name.split('/').count() == 2 && name.split('/').all(part)
}

fn is_sound(config: &Config) -> Hosted<bool> {
    for key in &config.keys {
        release_identity(key)?;
    }
    let published = match &config.feed {
        Feed::Manifest { url } => https_url(url).map(|_| true)?,
        Feed::GitHub { repository } => is_repository(repository),
    };
    Ok(published
        && config.format == 1
        && [&config.profile, &config.worktrees]
            .iter()
            .all(|path| path.starts_with('/'))
        && is_id(&config.workspace_id, "home")
        && is_name(&config.service_name, 60)
        && (1..=8).contains(&config.keys.len())
        && is_hash(&config.bootstrap))
}

/// The installation at a folder, whole: nothing of it is used otherwise.
pub fn load(root: &Path) -> Hosted<Installation> {
    let canonical = existing_directory(root).map_err(|error| match error {
        PrivateFileError::System(error) if error.kind() == std::io::ErrorKind::NotFound => {
            HostError::new(
                Code::UpdateNotConfigured,
                "Configure a managed installation with configure-updates before checking or applying releases.",
            )
        }
        error => error.into(),
    })?;
    let config: Config = read_kept(&canonical.join("updates.json"))?;
    let apart = !overlap(&canonical, Path::new(&config.profile))
        && !overlap(&canonical, Path::new(&config.worktrees));
    if !is_sound(&config)? || canonical != root || !apart {
        return Err(corrupt());
    }
    let state = read_state(&canonical)?;
    Ok(Installation {
        root: canonical,
        config,
        state,
    })
}

/// Makes an installation's folders where they aren't there yet: where it really is.
pub fn create_folders(root: &Path) -> Hosted<PathBuf> {
    let root = private_directory(root)?;
    for name in ["releases", "records", "snapshots", "requests", "receipts"] {
        private_directory(&root.join(name))?;
    }
    create_private(&root.join("update.lock"), b"")?;
    Ok(root)
}

pub fn release_folder(root: &Path, id: &str) -> Hosted<PathBuf> {
    match is_hash(id) {
        true => Ok(root.join("releases").join(id)),
        false => Err(corrupt()),
    }
}

fn record_of(root: &Path, id: &str) -> PathBuf {
    root.join("records").join(format!("{id}.json"))
}

fn digest_of(file: &Path) -> Hosted<String> {
    Ok(sha256_hex_of(&fs::read(file)?))
}

/// What a release's program is known by, beside its entry, where it has one.
pub fn program_digest(folder: &Path) -> Hosted<Option<String>> {
    let program = folder.join(PROGRAM);
    program.exists().then(|| digest_of(&program)).transpose()
}

impl Installation {
    /// A release it has, whose record says what it is: signed by a key it pins, or the one it was made from, unchanged.
    pub fn release(&self, id: &str) -> Hosted<Installed> {
        let folder = release_folder(&self.root, id)?;
        existing_directory(&folder)?;
        let record = read_kept(&record_of(&self.root, id))?;
        let (info, signed) = match record {
            Record::Bootstrap {
                info,
                entry_digest,
                program_digest: program,
            } => {
                let same = id == self.config.bootstrap
                    && digest_of(&folder.join(ENTRY))? == entry_digest
                    && program_digest(&folder)? == program;
                if !same {
                    return Err(corrupt());
                }
                (info, None)
            }
            Record::Signed { envelope } => {
                let bytes = URL_SAFE_NO_PAD.decode(envelope).map_err(|_| corrupt())?;
                let signed = authenticate_release(&bytes, &self.config.keys, Arch::here())?;
                if signed.id != id {
                    return Err(corrupt());
                }
                (signed.manifest.info(), Some(signed))
            }
        };
        Ok(Installed {
            id: id.to_owned(),
            folder,
            info,
            signed,
        })
    }
}

pub fn store_bootstrap(root: &Path, id: &str, info: &ReleaseInfo) -> Hosted<()> {
    let folder = release_folder(root, id)?;
    let record = Record::Bootstrap {
        info: info.clone(),
        entry_digest: digest_of(&folder.join(ENTRY))?,
        program_digest: program_digest(&folder)?,
    };
    create_json(&record_of(root, id), &record)
}

pub fn store_signed(root: &Path, release: &Release) -> Hosted<()> {
    let envelope = base64url(&release.envelope);
    create_json(&record_of(root, &release.id), &Record::Signed { envelope })
}

/// Forgets a release nothing refers to.
pub fn forget(root: &Path, id: &str) -> Hosted<()> {
    let _ = fs::remove_dir_all(release_folder(root, id)?);
    let _ = fs::remove_file(record_of(root, id));
    Ok(())
}

/// Points one of its links, `current` or `active`, at a release, at once.
#[cfg(unix)]
pub fn point(root: &Path, name: &str, id: &str) -> Hosted<()> {
    release_folder(root, id)?;
    let link = root.join(format!(".{name}-{}", new_id()?));
    std::os::unix::fs::symlink(format!("releases/{id}"), &link)?;
    let pointed = fs::rename(&link, root.join(name)).and_then(|()| sync_folder(root));
    let _ = fs::remove_file(link);
    Ok(pointed?)
}

#[cfg(not(unix))]
pub fn point(_: &Path, _: &str, _: &str) -> Hosted<()> {
    Err(HostError::storage())
}

/// A process as it stands now; none where there is none by this pid.
pub fn stamp_of(pid: i64) -> Option<Stamp> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, after) = stat.rsplit_once(") ")?;
    let started = after.split(' ').nth(19)?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    let is_number = !started.is_empty() && started.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| Stamp {
        pid,
        boot: boot.trim().to_owned(),
        started: started.to_owned(),
    })
}

/// Whether the very process still runs.
pub fn is_alive(stamp: &Stamp) -> bool {
    stamp_of(stamp.pid).as_ref() == Some(stamp)
}

fn made_last(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    fs::File::open(path)?.sync_all()
}

impl Installation {
    fn database(&self) -> PathBuf {
        Path::new(&self.config.profile).join("althar.sqlite")
    }

    fn snapshot_at(&self, id: &str) -> Hosted<PathBuf> {
        match is_identifier(id) {
            true => Ok(self.root.join("snapshots").join(format!("{id}.sqlite"))),
            false => Err(corrupt()),
        }
    }

    /// Copies the stopped workspace's database, whole, before an update's release may change it.
    pub async fn snapshot(&self, id: &str) -> Hosted<()> {
        let (from, to) = (self.database(), self.snapshot_at(id)?);
        let (workspace, folder) = (
            self.config.workspace_id.clone(),
            self.root.join("snapshots"),
        );
        on_disk(move || {
            if read_workspace_id(&from)? != workspace {
                return Err(corrupt());
            }
            let copied = || -> althar_record::rusqlite::Result<()> {
                let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                let source = Connection::open_with_flags(&from, flags)?;
                let mut copy = Connection::open(&to)?;
                let backup = Backup::new(&source, &mut copy)?;
                backup.run_to_completion(100, Duration::ZERO, None)
            };
            copied().map_err(|_| HostError::storage())?;
            made_last(&to)?;
            Ok(sync_folder(&folder)?)
        })
        .await
    }

    /// Puts the copy back. Only before the update's release has ever started: nothing it did for a client is erased.
    pub async fn restore(&self, transaction: &Transaction) -> Hosted<()> {
        if !matches!(transaction.phase, Phase::Stopped | Phase::Migrating) {
            return Err(corrupt());
        }
        let (from, to) = (self.snapshot_at(&transaction.id)?, self.database());
        let workspace = self.config.workspace_id.clone();
        on_disk(move || {
            if read_workspace_id(&from)? != workspace {
                return Err(corrupt());
            }
            let beside = |end: &str| {
                let mut path = to.as_os_str().to_owned();
                path.push(end);
                PathBuf::from(path)
            };
            let copy = beside(&format!(".{}.restore", new_id()?));
            let put = || -> std::io::Result<()> {
                let mut new = fs::File::create_new(&copy)?;
                std::io::copy(&mut fs::File::open(&from)?, &mut new)?;
                made_last(&copy)?;
                fs::rename(&copy, &to)?;
                for end in ["-wal", "-shm"] {
                    match fs::remove_file(beside(end)) {
                        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                            return Err(error);
                        }
                        _ => {}
                    }
                }
                sync_folder(to.parent().unwrap_or(&to))
            };
            let put = put();
            let _ = fs::remove_file(&copy);
            Ok(put?)
        })
        .await
    }
}

fn file_of(root: &Path, kind: &str, id: &str) -> Hosted<PathBuf> {
    match is_identifier(id) {
        true => Ok(root.join(kind).join(format!("{id}.json"))),
        false => Err(corrupt()),
    }
}

/// Keeps what a request came to, and as the last of them once it is over.
pub fn keep_receipt(root: &Path, receipt: &Receipt) -> Hosted<()> {
    write_json(&file_of(root, "receipts", &receipt.id)?, receipt)?;
    match receipt.state {
        Outcome::Checking => Ok(()),
        _ => write_json(&root.join("last-result.json"), receipt),
    }
}

pub fn read_receipt(root: &Path, id: &str) -> Hosted<Receipt> {
    read_kept(&file_of(root, "receipts", id)?)
}

pub fn read_request(root: &Path, id: &str) -> Hosted<Request> {
    let request: Request = read_kept(&file_of(root, "requests", id)?)?;
    let whole = is_identifier(&request.id);
    whole.then_some(request).ok_or_else(corrupt)
}

pub fn make_request(root: &Path, request: &Request) -> Hosted<()> {
    create_json(&file_of(root, "requests", &request.id)?, request)
}

pub fn end_request(root: &Path, id: &str) -> Hosted<()> {
    let _ = fs::remove_file(file_of(root, "requests", id)?);
    Ok(())
}

/// The ids of the files of one of its folders, in order.
pub fn ids_in(root: &Path, kind: &str, end: &str) -> Hosted<Vec<String>> {
    let all = fs::read_dir(root.join(kind))?.collect::<Result<Vec<_>, _>>()?;
    let names = all
        .into_iter()
        .filter_map(|entry| entry.file_name().into_string().ok());
    let ids = names.filter_map(|name| Some(name.strip_suffix(end)?.to_owned()));
    let mut ids: Vec<String> = ids.filter(|id| is_identifier(id)).collect();
    ids.sort();
    Ok(ids)
}

/// What the last request, and the last look for a release, came to; none where there was none yet.
pub fn last_results(root: &Path) -> Hosted<(Option<Receipt>, Option<Check>)> {
    fn kept<T: DeserializeOwned>(path: &Path) -> Hosted<Option<T>> {
        let there = read(path, MOST)?.is_some();
        there.then(|| read_kept(path)).transpose()
    }
    Ok((
        kept(&root.join("last-result.json"))?,
        kept(&root.join("last-check.json"))?,
    ))
}
