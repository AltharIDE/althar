//! Looking for a release and having it ready (apps/host/src/updates/stage.ts): neither stops the workspace nor changes what it
//! runs. Whoever asks holds the installation's lock.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use althar_kit::clock::{Clock as _, SystemClock};
use althar_kit::files::private_directory;
use serde::Deserialize;

use super::archive::{extract_release, sync_folder};
use super::fetch::{Fetches, download_release, update_bytes};
use super::info::ReleaseInfo;
use super::release::{
    Arch, MAX_MANIFEST_BYTES, ReleasePolicy, authenticate_release, compare_versions, verify_release,
};
use super::store::{
    ENTRY, Feed, Installation, Outcome, forget, load, new_id, release_folder, save_state,
    store_signed,
};
use crate::config::error::{Code, HostError, Hosted};
use crate::config::private::on_disk;
use crate::service::systemd::execute;

/// The longest a page of a repository's releases is.
const MOST_PAGE: u64 = 2_097_152;

#[derive(Deserialize)]
struct Published {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

fn unavailable() -> HostError {
    HostError::new(
        Code::UpdateUnavailable,
        "No authenticated host release is available from the configured update source. The installed host is unchanged.",
    )
}

/// The words of a failure nobody has others for.
pub(super) fn went_wrong() -> HostError {
    HostError::new(
        Code::UpdateFailed,
        "The managed host operation failed. Inspect its update status and journal; its existing data and key are retained.",
    )
}

/// Runs one of a release's own commands, by its own Node: what it printed.
pub async fn run_release(folder: &Path, args: &[&str]) -> Hosted<String> {
    let node = folder.join("node").join("bin").join("node");
    let entry = folder.join(ENTRY);
    let (node, entry) = (node.to_string_lossy(), entry.to_string_lossy());
    execute(&node, &[&[&*entry], args].concat()).await
}

fn is_host_tag(tag: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let version = tag.strip_prefix("host-v");
    version.is_some_and(|version| version.split('.').count() == 3 && version.split('.').all(digits))
}

async fn find_manifest(feed: &Feed, fetches: &dyn Fetches) -> Hosted<Vec<u8>> {
    let most = MAX_MANIFEST_BYTES as u64;
    let repository = match feed {
        Feed::Manifest { url } => return update_bytes(url, most, fetches).await,
        Feed::GitHub { repository } => repository,
    };
    let named = format!("althar-host-linux-{}.json", Arch::here().name());
    for page in 1..=10 {
        let url =
            format!("https://api.github.com/repos/{repository}/releases?per_page=100&page={page}");
        let read = update_bytes(&url, MOST_PAGE, fetches).await?;
        let releases: Vec<Published> = serde_json::from_slice(&read).map_err(|_| went_wrong())?;
        let public = releases
            .iter()
            .filter(|one| !one.draft && !one.prerelease && is_host_tag(&one.tag_name));
        let mut assets = public.flat_map(|release| &release.assets);
        if let Some(asset) = assets.find(|asset| asset.name == named) {
            return update_bytes(&asset.browser_download_url, most, fetches).await;
        }
        if releases.len() < 100 {
            break;
        }
    }
    Err(unavailable())
}

/// That a release unpacked is whole, and says of itself what it is signed for, run as it will run.
pub async fn check_candidate(folder: &Path, expected: &ReleaseInfo) -> Hosted<()> {
    for name in [
        ENTRY,
        "node/bin/node",
        "node/LICENSE",
        "package.json",
        "LICENSE",
        "THIRD_PARTY_NOTICES.txt",
    ] {
        if !fs::symlink_metadata(folder.join(name))?.is_file() {
            return Err(unavailable());
        }
    }
    let said = run_release(folder, &["verify-release", "--json"]).await?;
    let actual: ReleaseInfo = serde_json::from_str(&said).map_err(|_| went_wrong())?;
    if actual != *expected {
        return Err(HostError::new(
            Code::ReleaseRejected,
            "The release executable does not match its signed API, data format, version or target metadata.",
        ));
    }
    Ok(())
}

/// A folder gone with whoever made it.
struct Scratch<'a>(&'a Path);

impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0);
    }
}

impl Installation {
    /// Every release its journal names.
    fn referenced(&self) -> HashSet<&str> {
        let state = &self.state;
        let named = [&state.staged, &state.seen].into_iter().flatten();
        let named = named.chain([&state.current, &state.active, &self.config.bootstrap]);
        let under_way = state.transaction.iter();
        let under_way = under_way.flat_map(|under_way| [&under_way.from, &under_way.to]);
        named.chain(under_way).map(String::as_str).collect()
    }
}

/// Looks for a release later than the one installed, and has it ready beside it: what it found, and its version.
pub async fn stage(root: &Path, fetches: &dyn Fetches) -> Hosted<(Outcome, String)> {
    let installation = load(root)?;
    let state = &installation.state;
    if state.transaction.is_some() && !state.needs_recovery() {
        return Err(HostError::new(
            Code::UpdateBusy,
            "An update or recovery transaction owns this installation. Downloading will resume after it is resolved.",
        ));
    }
    let current = installation.release(&state.current)?;
    let on = &current.info.version;
    let keys = &installation.config.keys;
    let envelope = find_manifest(&installation.config.feed, fetches).await?;
    let found = authenticate_release(&envelope, keys, current.info.arch)?.id;
    if found == state.current {
        return Ok((Outcome::Current, on.clone()));
    }
    let seen = match &state.seen {
        Some(seen) => installation.release(seen)?.info.version,
        None => on.clone(),
    };
    let repeated = state.seen.as_ref() == Some(&found);
    let later = compare_versions(&seen, on).is_gt() && !repeated;
    let policy = ReleasePolicy {
        keys,
        arch: current.info.arch,
        now: SystemClock.now_millis(),
        // The one seen last may be taken again.
        minimum_sequence: state.sequence.saturating_sub(u64::from(repeated)),
        installed_version: if later { &seen } else { on },
    };
    let release = verify_release(&envelope, &policy)?;
    let version = release.manifest.version.clone();
    if repeated && state.staged.as_ref() == Some(&release.id) {
        return Ok((Outcome::Staged, version));
    }
    let scratch = root.join(format!(".staging-{}", new_id()?));
    private_directory(&scratch)?;
    let _gone = Scratch(&scratch);
    let (packed, folder) = (scratch.join("release.tar.gz"), scratch.join("release"));
    download_release(&release.manifest.archive, &packed, fetches, &mut |_| {}).await?;
    let (from, to, holds) = (packed, folder.clone(), release.manifest.holds);
    on_disk(move || extract_release(&from, &to, holds)).await?;
    check_candidate(&folder, &release.manifest.info()).await?;
    // What a crash left of it may be replaced; never a release the journal names.
    let target = release_folder(root, &release.id)?;
    if fs::symlink_metadata(&target).is_ok() {
        if installation.referenced().contains(release.id.as_str()) {
            return Err(unavailable());
        }
        forget(root, &release.id)?;
    }
    fs::rename(&folder, &target)?;
    sync_folder(&root.join("releases"))?;
    store_signed(root, &release)?;
    let mut state = installation.state;
    state.staged = Some(release.id.clone());
    state.seen = Some(release.id);
    state.sequence = release.manifest.sequence;
    save_state(root, &state)?;
    Ok((Outcome::Staged, version))
}
