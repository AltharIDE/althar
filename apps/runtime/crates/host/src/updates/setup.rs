//! Turning a workspace's service into one its updates are applied to (apps/host/src/updates/setup.ts): a folder of its own for
//! the releases, apart from the workspace's data, the first of them this one, captured whole; a launcher with no downloaded
//! code in it; and the units that look for releases and carry out what is asked.

use std::fs;
use std::path::{Path, PathBuf};

use althar_kit::files::{existing_directory, private_directory, write_private};
use althar_record::json::sha256_hex_of;
use regex::Regex;
use serde::Serialize;

use super::archive::sync_tree;
use super::info::ReleaseInfo;
use super::release::{Release, https_url, release_identity};
use super::stage::check_candidate;
use super::store::{
    Config, ENTRY, Feed, PROGRAM, State, create_folders, load, overlap, point, release_folder,
    save_state, store_bootstrap, store_signed, write_json,
};
use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::{HostOptions, is_plain};
use crate::config::private::{is_inside, on_disk, read};
use crate::service::systemd;
use crate::service::unit::{Runs, ServiceCommands, install_service};
use crate::worker_port::read_workspace_id;

const MARKER: &str = "# Althar host updater v1";
/// The longest a release's public key file is.
#[cfg(unix)]
const MOST_KEY: u64 = 4096;
/// How many keys are kept at once.
const MOST_KEYS: usize = 8;

fn failed(words: &'static str) -> HostError {
    HostError::new(Code::UpdateFailed, words)
}

fn busy(words: &'static str) -> HostError {
    HostError::new(Code::UpdateBusy, words)
}

/// A release's public key, as its operator keeps it: anyone may read it, and nobody else may change which one is trusted.
#[cfg(unix)]
pub fn read_release_key(path: &Path) -> Hosted<String> {
    use std::io::Read as _;

    use rustix::fs::OFlags;
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};

    let read = || -> std::io::Result<Option<String>> {
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let mut options = fs::File::options();
        let file = options.read(true).custom_flags(flags.bits() as i32);
        let file = file.open(path)?;
        let found = file.metadata()?;
        let me = rustix::process::getuid().as_raw();
        let protected = found.is_file()
            && found.len() <= MOST_KEY
            && found.mode() & 0o022 == 0
            && (found.uid() == me || found.uid() == 0);
        let mut text = String::new();
        file.take(MOST_KEY + 1).read_to_string(&mut text)?;
        Ok(Some(text).filter(|text| protected && text.len() as u64 <= MOST_KEY))
    };
    read().ok().flatten().ok_or_else(|| {
        HostError::new(
            Code::UpdateNotConfigured,
            "Supply a regular, protected host-release public key file from an independently trusted source.",
        )
    })
}

#[cfg(not(unix))]
pub fn read_release_key(_: &Path) -> Hosted<String> {
    Err(HostError::storage())
}

/// What starts a managed installation's programs. It holds no downloaded code, and resolves one release, which never changes,
/// before it starts anything of it.
pub fn launcher(root: &str) -> String {
    let root = root.replace('\'', r"'\''");
    format!(
        r#"#!/bin/sh
set -eu
root='{root}'
export NODE_OPTIONS= NODE_PATH=
control=$(/usr/bin/readlink -f "$root/current")
case "${{1-}}" in
  update-worker)
    shift
    exec /usr/bin/flock --exclusive --no-fork "$root/update.lock" /bin/sh "$root/launcher" update-locked "$@"
    ;;
  update-locked)
    shift
    export ALTHAR_HOST_UPDATE_LOCKED="$root"
    exec "$control/node/bin/node" "$control/dist/althar-host.js" update-worker "$@"
    ;;
  serve)
    "$control/node/bin/node" "$control/dist/althar-host.js" recover-update --installation "$root" --controller-pid "$$"
    active=$(/usr/bin/readlink -f "$root/active")
    exec "$active/node/bin/node" "$active/dist/althar-host.js" "$@"
    ;;
  status|connect-stdio)
    active=$(/usr/bin/readlink -f "$root/active")
    exec "$active/node/bin/node" "$active/dist/althar-host.js" "$@"
    ;;
  *) exec "$control/node/bin/node" "$control/dist/althar-host.js" "$@" ;;
esac
"#
    )
}

/// A word as systemd reads it whole.
fn quoted(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('%', "%%"))
}

/// The updater's units, each by what its name ends with.
fn units(name: &str, root: &str) -> Hosted<[(&'static str, String); 3]> {
    if root.contains('\\') || !is_plain(root) {
        let words =
            "The managed program directory cannot contain backslashes or control characters.";
        return Err(failed(words));
    }
    let (starts, at) = (quoted(&format!("{root}/launcher")), quoted(root));
    let service = format!(
        r#"{MARKER}
[Unit]
Description=Check, stage or explicitly apply Althar host releases
StartLimitIntervalSec=60
StartLimitBurst=3

[Service]
Type=oneshot
ExecStart=:/bin/sh {starts} "update-worker" "--installation" {at}
UMask=0077
NoNewPrivileges=true
ProtectSystem=full
RestrictSUIDSGID=true
TimeoutStartSec=15min
TimeoutStopSec=90s
KillMode=control-group
Restart=on-failure
RestartSec=10s
"#
    );
    let timer = format!(
        "{MARKER}
[Unit]
Description=Prepare verified Althar host updates

[Timer]
OnBootSec=5min
OnUnitInactiveSec=1h
RandomizedDelaySec=10min
Unit={name}-update.service
Persistent=true

[Install]
WantedBy=timers.target
"
    );
    // A path alone, not a command's quoted words. Its last part keeps a space at the folder's end from being read as none.
    let requests = format!("{root}/requests/*.json").replace('%', "%%");
    let path = format!(
        "{MARKER}
[Unit]
Description=Process explicit Althar host update requests

[Path]
PathExistsGlob={requests}
Unit={name}-update.service

[Install]
WantedBy=default.target
"
    );
    Ok([("service", service), ("timer", timer), ("path", path)])
}

/// What an installation is made with.
pub struct Setup<'a> {
    /// The release this runs from, captured as the installation's first.
    pub running: &'a Path,
    pub info: &'a ReleaseInfo,
    /// The release it is, where the one this runs from was verified as it came.
    pub signed: Option<&'a Release>,
    /// The `PATH` its agents are found on.
    pub path: &'a str,
    /// Asks systemd for the workspace's own unit, and for the updater's.
    pub run: &'a Runs,
    pub asks: &'a Runs,
}

/// An installation its updates are applied to.
#[derive(Debug, Serialize)]
pub struct Configured {
    pub root: String,
    pub automatic: bool,
}

/// Whether the workspace's unit already starts through the installation's launcher, as this release writes one.
fn starts_managed(unit: Option<&[u8]>, root: &str) -> bool {
    let unit = unit.map(String::from_utf8_lossy).unwrap_or_default();
    let old = Regex::new("(?m)^LoadCredential(?:Encrypted)?=\"");
    unit.contains(&quoted(&format!("{root}/launcher"))) && !old.is_ok_and(|old| old.is_match(&unit))
}

async fn put_units(options: &HostOptions, setup: &Setup<'_>) -> Hosted<()> {
    let (name, root) = (&options.service_name, &options.update_root);
    let folder = PathBuf::from(&options.unit_directory);
    let unit = read(&folder.join(format!("{name}.service")), 65_536)?;
    if !starts_managed(unit.as_deref(), root) {
        let options = HostOptions {
            installation: Some(root.clone()),
            start: false,
            ..options.clone()
        };
        let commands = ServiceCommands {
            // Its installation's launcher is what it starts.
            program: Vec::new(),
            path: setup.path.to_owned(),
            run: setup.run,
        };
        install_service(&options, commands).await?;
    }
    let units = units(name, root)?;
    private_directory(&folder)?;
    let at = |end: &str| folder.join(format!("{name}-update.{end}"));
    let own = format!("{MARKER}\n");
    for (end, _) in &units {
        let previous = read(&at(end), 65_536)?;
        if previous.is_some_and(|previous| !previous.starts_with(own.as_bytes())) {
            let words = "An updater unit already exists and is not managed by Althar.";
            return Err(failed(words));
        }
    }
    for (end, unit) in &units {
        write_private(&at(end), unit.as_bytes())?;
    }
    let systemctl = |args: &[&str]| {
        let args = std::iter::once("--user").chain(args.iter().copied());
        (setup.asks)("systemctl", args.map(str::to_owned).collect(), Vec::new())
    };
    systemctl(&["daemon-reload"]).await?;
    let (timer, path) = (
        format!("{name}-update.timer"),
        format!("{name}-update.path"),
    );
    systemctl(&["enable", "--now", &timer, &path]).await?;
    if options.start {
        systemctl(&["enable", "--now", &format!("{name}.service")]).await?;
    }
    Ok(())
}

/// Copies a part of a release, whole: files and folders alone, as every release holds.
fn copied(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(above) = to.parent() {
        fs::create_dir_all(above)?;
    }
    if !fs::metadata(from)?.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let to = to.join(entry.file_name());
        if kind.is_dir() {
            copied(&entry.path(), &to)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to)?;
        } else {
            return Err(std::io::Error::other("neither a file nor a folder"));
        }
    }
    Ok(())
}

/// Captures the release this runs from: what every release has, and the worker it may carry.
fn capture(running: &Path, to: &Path) -> std::io::Result<()> {
    if to.exists() {
        fs::remove_dir_all(to)?;
    }
    private_directory(to).map_err(std::io::Error::other)?;
    for part in [
        "dist",
        PROGRAM,
        "node/bin/node",
        "node/LICENSE",
        "node_modules",
        "package.json",
        "LICENSE",
        "THIRD_PARTY_NOTICES.txt",
    ] {
        copied(&running.join(part), &to.join(part))?;
    }
    for part in ["althar-worker", "tools"] {
        if running.join(part).exists() {
            copied(&running.join(part), &to.join(part))?;
        }
    }
    sync_tree(to)
}

/// The keys, each once by the key it is.
fn each_once(keys: Vec<String>) -> Hosted<Vec<String>> {
    let mut once: Vec<(String, String)> = Vec::new();
    for key in keys {
        let id = release_identity(&key)?;
        match once.iter_mut().find(|(known, _)| *known == id) {
            Some((_, known)) => *known = key,
            None => once.push((id, key)),
        }
    }
    if once.len() > MOST_KEYS {
        let words = "At most eight release verification keys can be retained.";
        return Err(failed(words));
    }
    Ok(once.into_iter().map(|(_, key)| key).collect())
}

fn feed_of(url: &str) -> Hosted<Feed> {
    let url = https_url(url)?.to_string();
    Ok(Feed::Manifest { url })
}

/// Changes what an installation is configured with: keys are added, as releases it keeps may be signed by those before.
fn reconfigure(root: &Path, given: &HostOptions, keys: Vec<String>) -> Hosted<bool> {
    let installation = load(root)?;
    let mut config = installation.config;
    let same = config.profile == given.profile
        && config.worktrees == given.worktrees
        && config.service_name == given.service_name;
    if !same {
        let words = "This program directory already belongs to another workspace or service.";
        return Err(failed(words));
    }
    config.keys = each_once([config.keys, keys].concat())?;
    config.automatic = given.automatic_updates.unwrap_or(config.automatic);
    if let Some(feed) = &given.update_feed {
        config.feed = feed_of(feed)?;
    }
    write_json(&root.join("updates.json"), &config)?;
    Ok(config.automatic)
}

/// What the first release is known by where nobody signed it here: what it says of itself, and its code.
fn bootstrap_id(info: &ReleaseInfo, running: &Path) -> Hosted<String> {
    let mut known = serde_json::to_vec(info).map_err(|_| HostError::storage())?;
    known.extend(fs::read(running.join(ENTRY))?);
    known.extend(fs::read(running.join(PROGRAM))?);
    Ok(sha256_hex_of(&known))
}

/// Makes an installation of the release this runs from, for a workspace that is stopped.
async fn install(
    root: &Path,
    given: &HostOptions,
    keys: Vec<String>,
    setup: &Setup<'_>,
) -> Hosted<bool> {
    if keys.is_empty() {
        return Err(HostError::new(
            Code::UpdateNotConfigured,
            "Supply --release-key with the independently trusted Ed25519 host-release public key.",
        ));
    }
    if systemd::is_active(&given.service_name).await {
        return Err(busy(
            "Stop the existing host after its work finishes before converting it to a managed installation.",
        ));
    }
    let database = Path::new(&given.profile).join("althar.sqlite");
    let workspace_id = read_workspace_id(&database)?;
    let id = match setup.signed {
        Some(signed) => signed.id.clone(),
        None => bootstrap_id(setup.info, setup.running).unwrap_or_default(),
    };
    let incomplete = || {
        failed(
            "The initial host could not be captured completely, including Node’s LICENSE and its locked adapters. Use an official Node distribution and a built host with dependencies installed.",
        )
    };
    let target = release_folder(root, &id).map_err(|_| incomplete())?;
    let (from, to) = (setup.running.to_owned(), target.clone());
    let captured = on_disk(move || capture(&from, &to)).await;
    captured.map_err(|_| incomplete())?;
    if systemd::is_active(&given.service_name).await
        || read_workspace_id(&database)? != workspace_id
    {
        return Err(busy(
            "The workspace started while its installation was being prepared. Stop it before completing setup.",
        ));
    }
    check_candidate(&target, setup.info).await?;
    let config = Config {
        format: 1,
        profile: given.profile.clone(),
        worktrees: given.worktrees.clone(),
        workspace_id,
        service_name: given.service_name.clone(),
        keys,
        feed: match &given.update_feed {
            Some(feed) => feed_of(feed)?,
            None => Feed::GitHub {
                repository: "AltharIDE/althar".to_owned(),
            },
        },
        automatic: given.automatic_updates.unwrap_or(false),
        bootstrap: id.clone(),
    };
    match setup.signed {
        Some(signed) => store_signed(root, signed)?,
        None => store_bootstrap(root, &id, setup.info)?,
    }
    let state = State {
        format: 1,
        current: id.clone(),
        active: id.clone(),
        staged: None,
        failed: None,
        sequence: setup.signed.map_or(0, |signed| signed.manifest.sequence),
        seen: None,
        transaction: None,
    };
    save_state(root, &state)?;
    point(root, "current", &id)?;
    point(root, "active", &id)?;
    write_private(
        &root.join("launcher"),
        launcher(&root.to_string_lossy()).as_bytes(),
    )?;
    write_json(&root.join("updates.json"), &config)?;
    Ok(config.automatic)
}

/// Configures a workspace's updates: makes its installation, or changes what one it has is configured with. `options` are its
/// own, with the paths it keeps its workspace at.
pub async fn configure_updates(options: &HostOptions, setup: &Setup<'_>) -> Hosted<Configured> {
    let profile = existing_directory(Path::new(&options.profile))?;
    let worktrees = existing_directory(Path::new(&options.worktrees))?;
    let asked = Path::new(&options.update_root);
    if overlap(asked, &profile) || overlap(asked, &worktrees) {
        return Err(failed(
            "Keep the program installation separate from the workspace profile and worktrees.",
        ));
    }
    let root = create_folders(asked)?;
    let sealed = options.encrypted_credential.iter();
    let mut credentials = sealed.chain([&options.key_file]);
    let said = root.to_string_lossy().into_owned();
    if said.contains('\\')
        || overlap(&root, &profile)
        || overlap(&root, &worktrees)
        || credentials.any(|file| is_inside(&root, Path::new(file)))
    {
        return Err(failed(
            "Keep the program installation separate from the workspace profile, worktrees and credential files.",
        ));
    }
    let existing = read(&root.join("updates.json"), 131_072)?;
    let keys = options.release_keys.iter();
    let keys: Hosted<Vec<String>> = keys.map(|key| read_release_key(Path::new(key))).collect();
    let keys = each_once(keys?)?;
    let options = HostOptions {
        profile: profile.to_string_lossy().into_owned(),
        worktrees: worktrees.to_string_lossy().into_owned(),
        update_root: said.clone(),
        ..options.clone()
    };
    let automatic = match existing {
        Some(_) => reconfigure(&root, &options, keys)?,
        None => install(&root, &options, keys, setup).await?,
    };
    put_units(&options, setup).await?;
    Ok(Configured {
        root: said,
        automatic,
    })
}
