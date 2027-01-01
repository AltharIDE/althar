//! A worker's own update (apps/host/src/setup/workerSetup.ts): to the release its workspace named (`update-to`, which the worker
//! keeps as its workspace asks; apps/worker's update.rs), that version exactly, a worker release signed by the key the worker
//! was installed with, into a folder of its own (`bundle-<sha256>`, which nothing changes once it is there), and the worker
//! started again on it. Nothing runs it otherwise: no timer, no feed of newer releases. While a task runs here it says so and
//! waits, its workspace asking again once it's free, unless the person said to update anyway.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use althar_kit::clock::{Clock as _, SystemClock};
use serde_json::Value;

use super::units::SERVICE;
use super::{Failed, Line, Worker};
use crate::config::private::on_disk;
use crate::updates::archive::extract_release;
use crate::updates::fetch::{download_release, update_bytes};
use crate::updates::release::{Product, Release, authenticate_release};

/// Beside `signed-in`: the release its workspace last named, and whether to move whatever runs.
const ASKED: &str = "update-to";
/// The release it last moved to that couldn't start here, or didn't stay up: not tried again.
const DID_NOT_START: &str = "update-did-not-start";
const RELEASES: &str = "https://github.com/AltharIDE/althar/releases/download";
/// A run's own unit: its folder, held by its guardian (apps/worker's agent_reservation.rs).
const RUN_UNIT: &str = "althar-agent-";
/// The units a task's work runs in: its runs', what runs beside them, and its project's commands.
const WORK_UNITS: [&str; 3] = ["althar-agent-*", "althar-managed-*", "althar-wpr_*"];
/// How long the worker's service is watched once started again on a new release, and how often.
const WATCHED: (u32, Duration) = (10, Duration::from_secs(3));
/// How long a release has to ready the programs of the agents signed in here.
const READIES_WITHIN: Duration = Duration::from_secs(60 * 60);

struct Asked {
    release: String,
    anyway: bool,
}

fn is_version(text: &str) -> bool {
    let part =
        |part: &str| (1..=9).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    text.split('.').count() == 3 && text.split('.').all(part)
}

/// The agents a release's `prepare` said it couldn't bring, by its lines.
fn missing_of(said: &str) -> Vec<String> {
    let lines = said.split('\n');
    let lines = lines.filter_map(|line| serde_json::from_str::<Value>(line).ok());
    let failed = lines.filter(|line| line["step"] == "prepare" && line["state"] == "failed");
    let agents = failed.filter_map(|line| line["agent"].as_str().map(str::to_owned));
    agents.collect()
}

impl Worker {
    fn asked(&self) -> Option<Asked> {
        let kept = self.kept(ASKED, 128).ok()??;
        let mut lines = kept.split('\n').map(str::trim);
        let release = lines.next().filter(|release| is_version(release))?;
        Some(Asked {
            release: release.to_owned(),
            anyway: lines.next() == Some("anyway"),
        })
    }

    /// Where a release's worker manifest is: beside the workspace's on Althar's releases page, under its own tag, or under the
    /// address `release-base` names, for a lab's releases of its own.
    fn manifest_address(&self, release: &str) -> String {
        let base = self.kept("release-base", 2048).ok().flatten();
        let base = base.unwrap_or_default();
        let base = match base.trim().trim_end_matches('/') {
            "" => RELEASES,
            base => base,
        };
        let arch = &self.computer.arch;
        format!("{base}/host-v{release}/althar-worker-linux-{arch}.json")
    }

    /// Whether more than its guardian runs in a run's unit: its folder's setup, or the tools it installs, under it in its
    /// control group. A unit gone meanwhile runs nothing.
    async fn runs_beyond_guardian(&self, unit: &str) -> Result<bool, Failed> {
        let group = self
            .systemctl(&["show", unit, "--property=ControlGroup", "--value"])
            .await?;
        let group = group.trim().trim_start_matches('/');
        if group.is_empty() {
            return Ok(false);
        }
        let processes = Path::new("/sys/fs/cgroup").join(group).join("cgroup.procs");
        match fs::read_to_string(processes) {
            Ok(said) => Ok(said.lines().filter(|line| !line.trim().is_empty()).count() > 1),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn works(&self) -> Result<bool, Failed> {
        let list = ["list-units", "--state=active", "--plain", "--no-legend"];
        let active = self.systemctl(&[&list[..], &WORK_UNITS].concat()).await?;
        for unit in (active.lines()).filter_map(|line| line.split_whitespace().next()) {
            if !unit.starts_with(RUN_UNIT) || self.runs_beyond_guardian(unit).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether the worker runs a task now, or can't say: an agent, command or terminal beside a run, a project's command, or a
    /// run's own unit still setting its folder up. One that only holds its folder, its agents gone, runs nothing.
    async fn is_busy(&self) -> bool {
        self.works().await.unwrap_or(true)
    }

    /// Stops what runs here, the person having said to update anyway: whether systemd said so, and none of it runs now.
    async fn stop_runs(&self) -> bool {
        let stopped = self.systemctl(&["stop", "althar-agent-*", "althar-wpr_*"]);
        stopped.await.is_ok() && !self.is_busy().await
    }

    /// No release to move to: said, with the one it holds back where it does; and its check again.
    async fn no_update(&self, held: Option<&str>) {
        let line = Line::state("update", "current").with("version", &self.version);
        let line = line.maybe("held", held);
        self.out
            .line(line.maybe("why", held.map(|_| "did-not-start")));
        // Not while it works: its check again, for what changed on it.
        if !self.is_busy().await {
            let _ = self.check(&[]).await;
        }
    }

    /// Readies a release just unpacked by its own commands, with its own Node, before the worker moves to it: the agents it
    /// couldn't bring, which don't keep it from moving; none where its commands couldn't run.
    async fn readied(&self, release: &Path) -> Option<Vec<String>> {
        let own = release.join("dist").join("althar-worker.js");
        if !own.exists() {
            return Some(Vec::new());
        }
        let node = release.join("node").join("bin").join("node");
        let (node, own) = (node.to_string_lossy(), own.to_string_lossy());
        let ran = self
            .ran(&node, &[&own, "prepare"], None, READIES_WITHIN)
            .await;
        let missing = missing_of(&ran.stdout);
        // One that fails for the agents it couldn't bring, as releases before did, readied the rest.
        (ran.ok || !missing.is_empty()).then_some(missing)
    }

    /// Whether the worker's service stays up once started again: still active a while after, systemd having started it again on
    /// no exit of its own meanwhile. A worker that can't reach its workspace stays up, trying.
    async fn stays_up(&self) -> Result<bool, Failed> {
        let shown = async || -> Result<(String, u64), Failed> {
            let said = self
                .systemctl(&["show", SERVICE, "--property=ActiveState,NRestarts"])
                .await?;
            let field = |name: &str| {
                let line = said.lines().find_map(|line| line.strip_prefix(name));
                line.unwrap_or_default().trim().to_owned()
            };
            let restarts = field("NRestarts=").parse().unwrap_or(0);
            Ok((field("ActiveState="), restarts))
        };
        let (_, first) = shown().await?;
        for _ in 0..WATCHED.0 {
            tokio::time::sleep(WATCHED.1).await;
            let (active, restarts) = shown().await?;
            if active == "failed" || restarts > first {
                return Ok(false);
            }
        }
        Ok(shown().await?.0 == "active")
    }

    /// `current` pointed at a release, and the worker started again on it, its launches, links and units its.
    async fn move_to(&self, release: &Path, version: &str) -> Result<(), Failed> {
        self.point_at(release)?;
        self.keep("release", version)?;
        self.write_agents()?;
        self.link_shipped()?;
        // Its update runs from the release it's on: a worker's own runs its own entry.
        self.write_units()?;
        self.systemctl(&["daemon-reload"]).await?;
        self.systemctl(&["restart", SERVICE]).await.map(drop)
    }

    fn update_failed(&self, code: &str, release: &str, words: &str) {
        let line = Line::state("update", "failed").with("code", code);
        self.out
            .line(line.with("version", release).with("message", words));
    }

    /// Gets a release, readies it, and puts it in its folder whole: the agents it couldn't bring. None where it isn't moved to,
    /// which was said.
    async fn staged(
        &self,
        release: &Release,
        target: &Path,
        key: &str,
    ) -> Result<Option<Vec<String>>, Failed> {
        let not_ready = || {
            let words = "The agents signed in here couldn’t be readied for the new release. The worker runs on as it was.";
            self.update_failed("NotReady", &release.manifest.version, words);
        };
        // Got and unpacked before, by an update a task kept from moving to it, or the release before it: it's there whole, as a
        // release only comes to its folder once it is, and is readied again, for an agent signed in since.
        if target.is_dir() {
            let missing = self.readied(target).await;
            if missing.is_none() {
                not_ready();
            }
            return Ok(missing);
        }
        let scratch = Scratch(self.program.join(format!(".update-{}", std::process::id())));
        let _ = fs::remove_dir_all(&scratch.0);
        self.private(&scratch.0)?;
        let (archive, holds) = release.manifest.first();
        let (packed, unpacked) = (scratch.0.join("release.tar.gz"), scratch.0.join("release"));
        download_release(&archive, &packed, &self.web, &mut |_| {}).await?;
        let (from, to) = (packed.clone(), unpacked.clone());
        on_disk(move || extract_release(&from, &to, holds)).await?;
        fs::remove_file(packed)?;
        write_plain(&unpacked.join(".manifest"), &release.envelope)?;
        write_plain(
            &unpacked.join(".release-key"),
            format!("{key}\n").as_bytes(),
        )?;
        let Some(missing) = self.readied(&unpacked).await else {
            not_ready();
            return Ok(None);
        };
        let _ = fs::remove_dir_all(target);
        fs::rename(unpacked, target)?;
        Ok(Some(missing))
    }

    pub(super) async fn update(&self) -> Result<(), Failed> {
        // None named, as by an older workspace: nothing to move to.
        let Some(asked) = self.asked() else {
            self.no_update(None).await;
            return Ok(());
        };
        let current = fs::canonicalize(self.current())?;
        let key = fs::read_to_string(current.join(".release-key"))?;
        let keys = [key.trim().to_owned()];
        let arch = crate::updates::release::Arch::here();
        let installed = fs::read(current.join(".manifest"))?;
        let installed = authenticate_release(&installed, &keys, arch)?.manifest;
        // The one installed: nothing to move to. A worker installed from a workspace’s release, before workers had their own,
        // moves to the worker’s own of the same release.
        let (wanted, on) = (&asked.release, &installed.version);
        if wanted == on && installed.product() == Product::Worker {
            let _ = fs::remove_file(self.folder.join(ASKED));
            self.no_update(None).await;
            return Ok(());
        }
        // Said once: a later run takes the same release, and waits for its tasks again.
        if asked.anyway {
            self.keep(ASKED, &format!("{wanted}\n"))?;
        }
        let failure = |code, words: String| {
            self.update_failed(code, wanted, &words);
            Ok(())
        };
        let envelope = update_bytes(&self.manifest_address(wanted), 262_144, &self.web).await;
        let Ok(envelope) = envelope else {
            let words =
                format!("Release {wanted} isn’t published for this worker, so it runs on {on}.");
            return failure("NoRelease", words);
        };
        let now = SystemClock.now_millis();
        let release = authenticate_release(&envelope, &keys, installed.arch);
        let release = release.ok().filter(|release| {
            let is = &release.manifest;
            is.version == *wanted
                && is.product() == Product::Worker
                && is.published_at <= now + 300_000
                && is.expires_at > now
        });
        let Some(release) = release else {
            let words =
                format!("Release {wanted} failed its check here, so the worker runs on {on}.");
            return failure("ReleaseRejected", words);
        };
        // One that couldn't start here, or didn't stay up, isn't tried again: its workspace names another once it updates.
        let held = self.kept(DID_NOT_START, 64).ok().flatten();
        if held.is_some_and(|held| held.trim() == wanted) {
            self.no_update(Some(wanted)).await;
            return Ok(());
        }
        let waiting = || {
            let line = Line::state("update", "waiting").with("version", wanted);
            self.out.line(line);
            Ok(())
        };
        if !asked.anyway && self.is_busy().await {
            return waiting();
        }
        let (first, _) = release.manifest.first();
        let target = self.program.join(format!("bundle-{}", first.sha256));
        let Some(missing) = self.staged(&release, &target, &keys[0]).await? else {
            return Ok(());
        };
        // One whose worker can't start here at all (its processor, a library it needs) isn't moved to, nor tried again.
        let worker = target.join("althar-worker");
        let within = Duration::from_secs(15);
        let worker = worker.to_string_lossy();
        let starts = self.ran(&worker, &["--help"], None, within);
        if !starts.await.ok {
            self.keep(DID_NOT_START, &format!("{wanted}\n"))?;
            let _ = fs::remove_dir_all(&target);
            let words = format!(
                "Release {wanted} couldn’t start on this worker. The worker runs on as it was."
            );
            return failure("DidNotStart", words);
        }
        // Getting it took a while, and its workspace may have started a task here meanwhile: the worker isn't started again
        // under one, unless the person said to update anyway. Anyway, what runs here stops first, and is seen stopped: else it
        // runs on, on the release it has, and the worker with it.
        if asked.anyway {
            if !self.stop_runs().await {
                let words = format!(
                    "The work running there couldn’t be stopped, so the worker runs on {on}."
                );
                return failure("NotStopped", words);
            }
        } else if self.is_busy().await {
            return waiting();
        }
        let was = self.kept("release", 64)?;
        let was = was.unwrap_or_else(|| format!("{}\n", self.version));
        // One that doesn't stay up, or that couldn't be started on at all, goes back to the release before, at once, rather
        // than starting again and again, and isn't tried again.
        let moved = self.move_to(&target, &format!("{wanted}\n")).await;
        if moved.is_err() || !self.stays_up().await.unwrap_or(false) {
            let back = self.move_to(&current, &was).await.is_ok();
            self.keep(DID_NOT_START, &format!("{wanted}\n"))?;
            // Its folder goes only where `current` no longer points at it.
            if self.current_release().is_some_and(|now| now != target) {
                let _ = fs::remove_dir_all(&target);
            }
            let was = was.trim();
            let words = match back {
                true => format!(
                    "Release {wanted} didn’t stay up on this worker, so it went back to {was}."
                ),
                false => format!(
                    "Release {wanted} didn’t stay up on this worker, and going back to {was} failed: run its update there."
                ),
            };
            return failure("DidNotStart", words);
        }
        let _ = fs::remove_file(self.folder.join(ASKED));
        // The release before it stays, for a step back; older ones go. By name: `current` is a real path, which a folder reached
        // through a link doesn't spell the same.
        for entry in fs::read_dir(&self.program)?.flatten() {
            let name = entry.file_name();
            let kept = [target.file_name(), current.file_name()].contains(&Some(&name));
            if name.to_string_lossy().starts_with("bundle-") && !kept {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let line = Line::state("update", "done").with("version", wanted);
        // An agent signed in here that couldn't be brought for it: the worker moved all the same, and its check brings it later.
        let missing = (!missing.is_empty()).then_some(missing);
        self.out.line(line.maybe("missing", missing));
        Ok(())
    }
}

/// Written where nobody else reads it, beside what a release holds.
fn write_plain(path: &Path, holds: &[u8]) -> Result<(), Failed> {
    Ok(althar_kit::files::write_private(path, holds)?)
}

/// A folder gone with whoever made it.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
