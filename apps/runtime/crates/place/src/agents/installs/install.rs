//! Downloading an agent, checking it and making it the copy in use. Whatever goes wrong is said in a sentence a person reads,
//! and leaves the copy before it as it was.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::Duration;

use althar_agents::processes::remove_fully;
use althar_agents::programs::installs::program_name;
use althar_agents::registry::{
    Agent, Download, GitHubDownload, NpmDownload, PinnedArchive, PinnedPackage,
};
use althar_kit::files::disk_of;
use serde_json::Value;

use super::downloads::{Answer, within};
use super::fetching::{
    DOWNLOAD_WITHIN, NotKept, RELEASE_WITHIN, Sum, download_within, to_disk, whole,
};
use super::keeping::{Hold, Kept, Scratch, clear_left, keep, lend_into, unique};
use super::unpacking::{find_in, is_own_file, make_runnable, run, untar, unzip_into};
use super::{Installs, Progress, asset_of, megabytes};
use crate::agents::off_thread;

/// Why an agent couldn't be downloaded.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{summary}")]
pub struct InstallFailed {
    /// Which agent.
    pub agent_id: String,
    /// Everything that went wrong, for the log.
    pub reason: String,
    /// What went wrong, in a sentence a person reads.
    pub summary: String,
}

/// A release's file for this computer: where it is, and the digest it is checked against.
struct Release {
    tag: String,
    url: String,
    digest: String,
}

/// A download checked and unpacked, ready to be kept.
struct Ready {
    tag: String,
    kept: Kept,
}

/// An install under way: the agent it is of, and what says its failures.
struct Under<'a> {
    installs: &'a Installs,
    agent: &'a Agent,
    hold: Hold,
    folder: PathBuf,
    progress: Option<Progress>,
}

/// A failure of this agent's.
fn failed(agent: &Agent, summary: String, reason: impl ToString) -> InstallFailed {
    InstallFailed {
        agent_id: agent.id.clone(),
        reason: reason.to_string(),
        summary,
    }
}

/// A failure the sentence says all of.
fn refused(agent: &Agent, summary: String) -> InstallFailed {
    failed(agent, summary.clone(), summary)
}

fn not_kept(agent: &Agent, reason: impl ToString) -> InstallFailed {
    let summary = format!("{} couldn't be kept on this computer.", agent.name);
    failed(agent, summary, reason)
}

fn none_here(agent: &Agent) -> InstallFailed {
    let summary = format!("There's no {} for this computer to download.", agent.name);
    refused(agent, summary)
}

/// Whether a release's tag may name a folder. Neither one that starts with a dot nor `current`, which the TypeScript would
/// take: `..` names the folder all agents are kept in, which is emptied before a version is put there.
fn names_a_folder(tag: &str) -> bool {
    let fits = tag.len() <= 40
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    fits && !tag.is_empty() && !tag.starts_with('.') && !tag.eq_ignore_ascii_case("current")
}

/// The digest GitHub gives a file, where it is a sha256.
fn sha256_of(digest: &Value) -> Option<String> {
    let digest = digest.as_str()?.strip_prefix("sha256:")?;
    let hex = digest
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (digest.len() == 64 && hex).then(|| digest.to_owned())
}

/// A path in a package, as its own system writes it: npm packs one with `/`.
fn within_package(whole: &Path, path: &str) -> PathBuf {
    path.split('/')
        .fold(whole.to_owned(), |at, part| at.join(part))
}

impl Under<'_> {
    fn fail(&self, summary: String, reason: impl ToString) -> InstallFailed {
        failed(self.agent, summary, reason)
    }

    fn refuse(&self, summary: String) -> InstallFailed {
        refused(self.agent, summary)
    }

    fn not_kept(&self, reason: impl ToString) -> InstallFailed {
        not_kept(self.agent, reason)
    }

    fn name(&self) -> &str {
        &self.agent.name
    }

    fn couldnt_unpack(&self, reason: impl ToString) -> InstallFailed {
        self.fail(
            format!("{}'s download couldn't be unpacked.", self.name()),
            reason,
        )
    }

    /// Work on the disk, off the thread that answers. It holds the scratch folder until it is done.
    async fn on_disk<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
    ) -> Result<T, InstallFailed> {
        let held = self.hold.again();
        let done = off_thread(move || {
            let done = work();
            drop(held);
            done
        });
        done.await.map_err(|error| self.not_kept(error))
    }

    /// Makes the folder it works in, with what an install cut short, as by a crash, left beside it gone: no other install of
    /// the agent is under way, so that is nobody's.
    async fn made(&self) -> Result<(), InstallFailed> {
        let folder = self.folder.clone();
        let what = format!("what an earlier download of {} left", self.name());
        self.on_disk(move || {
            if let Some(home) = folder.parent() {
                clear_left(home, &what);
            }
            std::fs::create_dir_all(folder)
        })
        .await
    }

    /// The agent's latest release, or the newest on its line, and its file for this computer with the digest GitHub gives it.
    async fn latest(&self, install: &GitHubDownload) -> Result<Release, InstallFailed> {
        let (options, name) = (&self.installs.0.options, self.name());
        let asset =
            asset_of(&install.assets, &options.computer).ok_or_else(|| none_here(self.agent))?;
        let which = match install.line {
            None => "/latest",
            Some(_) => "?per_page=30",
        };
        let url = format!(
            "https://api.github.com/repos/{}/releases{which}",
            install.repository
        );
        let asking = async {
            let headers = [
                ("accept", "application/vnd.github+json"),
                ("user-agent", "Althar"),
            ];
            let answer = options.downloads.get(&url, &headers).await;
            let answer = answer.map_err(|error| {
                self.fail(format!("GitHub couldn't be reached to find {name}."), error)
            })?;
            if !answer.is_ok() {
                let summary = format!("GitHub didn't say where {name}'s latest release is.");
                return Err(self.fail(summary, answer.status));
            }
            let unread = |error: String| {
                self.fail(
                    format!("GitHub's answer about {name} couldn't be read."),
                    error,
                )
            };
            let body = whole(answer.body).await.map_err(unread)?;
            serde_json::from_slice::<Value>(&body).map_err(|error| unread(error.to_string()))
        };
        let answer = within(&options.clock, RELEASE_WITHIN, asking).await;
        let answer = answer.ok_or_else(|| {
            self.refuse(format!("GitHub took too long to find {name}. Try again."))
        })??;
        // Newest first, as GitHub lists them: the first published release on the line.
        let release = match &install.line {
            None => Some(&answer),
            Some(line) => answer.as_array().into_iter().flatten().find(|each| {
                let on_line = |tag: &str| tag.starts_with(line);
                each["draft"] != true
                    && each["prerelease"] != true
                    && each["tag_name"].as_str().is_some_and(on_line)
            }),
        };
        let release = release.unwrap_or(&Value::Null);
        let files = release["assets"].as_array().into_iter().flatten();
        let mut files = files.filter(|each| each["name"] == asset.as_str());
        let tag = release["tag_name"].as_str();
        let (Some(tag), Some(file)) = (tag.filter(|tag| names_a_folder(tag)), files.next()) else {
            return Err(self.refuse(format!(
                "{name}'s latest release has no download for this computer."
            )));
        };
        let url = file["browser_download_url"].as_str();
        let (Some(digest), Some(url)) = (sha256_of(&file["digest"]), url) else {
            return Err(self.refuse(format!(
                "{name}'s download can't be checked, so Althar won't run it."
            )));
        };
        Ok(Release {
            tag: tag.to_owned(),
            url: url.to_owned(),
            digest,
        })
    }

    /// Fetches a file to `path` and gives its sum, `bytes` long where its pin says so, else as long as its server says.
    async fn fetch(
        &self,
        url: &str,
        path: PathBuf,
        sum: Sum,
        bytes: Option<u64>,
        bound: Duration,
    ) -> Result<String, InstallFailed> {
        let (options, name) = (&self.installs.0.options, self.name());
        let couldnt = |reason: String| self.fail(format!("{name} couldn't be downloaded."), reason);
        let fetching = async {
            let headers = [("user-agent", "Althar")];
            let answer = options.downloads.get(url, &headers).await;
            let answer: Answer = answer.map_err(couldnt)?;
            if !answer.is_ok() {
                return Err(couldnt(answer.status.to_string()));
            }
            let total = bytes.or(answer.length.filter(|length| *length > 0));
            let kept = to_disk(answer.body, path, sum, total, self.progress.as_ref());
            kept.await.map_err(|failed| match failed {
                NotKept::Disk(error) => self.not_kept(error),
                NotKept::PartWay(error) => {
                    self.fail(format!("{name}'s download stopped part-way."), error)
                }
            })
        };
        let done = within(&options.clock, bound, fetching).await;
        done.ok_or_else(|| self.refuse(format!("Downloading {name} took too long. Try again.")))?
    }

    /// Whether a program downloaded runs here: it is asked its version.
    async fn runs(&self, command: &Path, bound: Duration) -> Result<(), InstallFailed> {
        let options = &self.installs.0.options;
        let (env, spawner) = (&options.computer.env, options.spawner.as_ref());
        let args = vec!["--version".into()];
        let ran = run(command.into(), args, env, bound, spawner).await;
        ran.map_err(|error| {
            let summary = format!(
                "The downloaded {} wouldn't run on this computer.",
                self.name()
            );
            self.fail(summary, error)
        })
    }

    /// Unpacks an archive tar takes into a new folder.
    async fn untarred(
        &self,
        archive: &Path,
        flags: &str,
        bound: Duration,
    ) -> Result<PathBuf, InstallFailed> {
        let unpacked = self.folder.join("unpacked");
        let made = unpacked.clone();
        self.on_disk(move || std::fs::create_dir(made)).await?;
        let options = &self.installs.0.options;
        let (env, spawner) = (&options.computer.env, options.spawner.as_ref());
        let done = untar(archive, &unpacked, flags, bound, env, spawner).await;
        done.map_err(|error| self.couldnt_unpack(error))?;
        Ok(unpacked)
    }

    /// The package the lockfile pins for this platform, kept only where its sha512 is the integrity pinned; unpacked whole,
    /// what never runs removed, and its program asked its version, so one that doesn't run here is never kept.
    async fn package(&self, install: &NpmDownload) -> Result<Ready, InstallFailed> {
        let (options, name) = (&self.installs.0.options, self.name());
        let asset =
            asset_of(&install.assets, &options.computer).ok_or_else(|| none_here(self.agent))?;
        // Room for the package and what it unpacks to, at once, before any of it comes: else it would fail part-way.
        if let Some(bytes) = asset.bytes {
            let needed = bytes.saturating_mul(4);
            let folder = self.folder.clone();
            let disk = self.on_disk(move || Ok(disk_of(&folder))).await?;
            if disk.is_some_and(|disk| disk.free < needed) {
                return Err(self.refuse(format!(
                    "{name} needs {} free on this computer to download.",
                    megabytes(needed)
                )));
            }
        }
        let archive = self.folder.join("package.tgz");
        let bound = download_within(asset.bytes);
        let fetched = self.fetch(
            &asset.tarball,
            archive.clone(),
            Sum::Sha512,
            asset.bytes,
            bound,
        );
        // Nothing in it runs unless it is exactly the package the adapter's lockfile pins.
        if fetched.await? != asset.integrity {
            return Err(self.refuse(format!(
                "{name}'s download didn't match the one Althar pins, so Althar didn't keep it."
            )));
        }
        let unpacked = self
            .untarred(&archive, "-xzf", Duration::from_secs(300))
            .await?;
        // npm packs a package under `package/`.
        let whole = unpacked.join("package");
        let command = self.pruned(asset, &whole).await?.ok_or_else(|| {
            self.refuse(format!("{name}'s download has no {} in it.", asset.program))
        })?;
        self.runs(&command, Duration::from_secs(60)).await?;
        Ok(Ready {
            tag: asset.version.clone(),
            kept: Kept::Whole(whole),
        })
    }

    /// Removes what never runs from a package, and gives its program, made one that can be run; none where it has none.
    async fn pruned(
        &self,
        asset: &PinnedPackage,
        whole: &Path,
    ) -> Result<Option<PathBuf>, InstallFailed> {
        let prune: Vec<PathBuf> = asset
            .prune
            .iter()
            .map(|part| within_package(whole, part))
            .collect();
        let command = within_package(whole, &asset.program);
        self.on_disk(move || {
            for part in prune {
                remove_fully(&part).map_err(|failed| std::io::Error::other(failed.reason))?;
            }
            if !is_own_file(&command) {
                return Ok(None);
            }
            make_runnable(&command)?;
            Ok(Some(command))
        })
        .await
    }

    /// The one version pinned, from its maker's address: a zip of exactly the files it was pinned with, each checked, all kept
    /// together, as what it holds runs together.
    async fn pinned(
        &self,
        version: &str,
        asset: &PinnedArchive,
        program: String,
    ) -> Result<Ready, InstallFailed> {
        let name = self.name();
        let release = Release {
            tag: version.to_owned(),
            url: asset.url.clone(),
            digest: asset.sha256.clone(),
        };
        let archive = self.archive(&release, "download").await?;
        let unpacked = self.folder.join("unpacked");
        let (into, files) = (unpacked.clone(), asset.files.clone());
        let held = self.on_disk(move || {
            std::fs::create_dir(&into)?;
            Ok(unzip_into(&archive, &into, &files))
        });
        let held = held.await?.map_err(|error| self.couldnt_unpack(error))?;
        if held != asset.files {
            return Err(self.refuse(format!(
                "{name}'s download didn't hold what it was pinned with, so Althar didn't keep it."
            )));
        }
        let each: Vec<PathBuf> = held.keys().map(|file| unpacked.join(file)).collect();
        self.on_disk(move || each.iter().try_for_each(|file| make_runnable(file)))
            .await?;
        if !held.contains_key(&program) {
            return Err(self.refuse(format!("{name}'s download has no {program} in it.")));
        }
        Ok(Ready {
            tag: release.tag,
            kept: Kept::Whole(unpacked),
        })
    }

    /// A release's file, fetched and checked. Nothing in it runs unless it is exactly the file GitHub says the release has, or
    /// the one it was pinned by.
    async fn archive(&self, release: &Release, file: &str) -> Result<PathBuf, InstallFailed> {
        let archive = self.folder.join(file);
        let fetched = self.fetch(
            &release.url,
            archive.clone(),
            Sum::Sha256,
            None,
            DOWNLOAD_WITHIN,
        );
        if fetched.await? != release.digest {
            return Err(self.refuse(format!(
                "{}'s download didn't match its release, so Althar didn't keep it.",
                self.name()
            )));
        }
        Ok(archive)
    }

    /// A GitHub release's command, unpacked and asked its version.
    async fn released(
        &self,
        install: &GitHubDownload,
        program: String,
    ) -> Result<Ready, InstallFailed> {
        let release = self.latest(install).await?;
        let archive = self.archive(&release, "download").await?;
        // bsdtar, as macOS and Windows have, unpacks a zip as well as a gzipped tar.
        let unpacked = self
            .untarred(&archive, "-xf", Duration::from_secs(60))
            .await?;
        let looked = program.clone();
        let found = self.on_disk(move || {
            let found = find_in(&unpacked, &looked, 3)?;
            if let Some(command) = &found {
                make_runnable(command)?;
            }
            Ok(found)
        });
        let command = found.await?.ok_or_else(|| {
            self.refuse(format!(
                "{}'s download has no {program} in it.",
                self.name()
            ))
        })?;
        self.runs(&command, Duration::from_secs(30)).await?;
        Ok(Ready {
            tag: release.tag,
            kept: Kept::Alone(command, program),
        })
    }

    async fn ready(&self, download: &Download, program: String) -> Result<Ready, InstallFailed> {
        match download {
            Download::Npm(install) => self.package(install).await,
            Download::GitHub(install) => self.released(install, program).await,
            Download::Pinned(install) => {
                let asset = asset_of(&install.assets, &self.installs.0.options.computer);
                let asset = asset.ok_or_else(|| none_here(self.agent))?;
                self.pinned(&install.version, asset, program).await
            }
        }
    }

    /// Makes what was unpacked the copy in use.
    async fn keep(&self, home: PathBuf, ready: Ready) -> Result<(), InstallFailed> {
        let system = self.installs.0.options.computer.system;
        let name = self.agent.name.clone();
        self.on_disk(move || keep(system, &home, &ready.tag, &ready.kept, &name))
            .await
    }
}

impl Installs {
    /// Starts an install of the agent's, its only one under way, in a folder of its own that is clean however it ends.
    async fn begun<'a>(
        &'a self,
        agent: &'a Agent,
        home: &Path,
        named: &str,
        progress: Option<Progress>,
    ) -> Result<Under<'a>, InstallFailed> {
        let unique = unique().map_err(|error| not_kept(agent, error))?;
        let folder = home.join(format!("{named}-{unique}"));
        let what = format!("where {} was downloaded", agent.name);
        let scratch = Scratch::claim(&self.0.installing, &agent.id, folder.clone(), what);
        let scratch = scratch
            .ok_or_else(|| refused(agent, format!("{} is already downloading.", agent.name)))?;
        Ok(Under {
            installs: self,
            agent,
            hold: Hold::new(scratch),
            folder,
            progress,
        })
    }

    /// Downloads the agent's latest release, checks it and makes it the copy in use; `progress` hears the bytes as they come.
    /// Let go of before it ends, it leaves nothing.
    pub async fn install(
        &self,
        agent: &Agent,
        progress: Option<Progress>,
    ) -> Result<(), InstallFailed> {
        let options = &self.0.options;
        let cli = agent.cli.as_ref();
        let download = cli.and_then(|cli| Some((&cli.name, cli.download.as_ref()?)));
        let (Some((command, download)), Some(root)) = (download, &options.root) else {
            let summary = format!("Althar can't download {}.", agent.name);
            return Err(refused(agent, summary));
        };
        let home = Path::new(root).join(&agent.id);
        let program = program_name(command, options.computer.system);
        let under = self.begun(agent, &home, ".download", progress).await?;
        let work = async {
            under.made().await?;
            let ready = under.ready(download, program).await?;
            under.keep(home, ready).await
        };
        let done = work.await;
        under.hold.done().await;
        done?;
        // It may be another version now.
        let forget = async {
            let mut versions = self
                .0
                .versions
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            versions.remove(&agent.id);
        };
        self.0.checks.with_lock(&agent.id, forget).await;
        Ok(())
    }

    /// Keeps the package the lockfile pins from a folder already on this computer (a worker's release from before programs
    /// came on first use carries it), without downloading it: only where it is that package at that version with its program,
    /// linked rather than copied where the disk allows. False where it isn't, or Althar keeps none.
    pub async fn adopt(&self, agent: &Agent, from: &Path) -> Result<bool, InstallFailed> {
        let options = &self.0.options;
        let download = agent.cli.as_ref().and_then(|cli| cli.download.as_ref());
        let (Some(Download::Npm(package)), Some(root)) = (download, &options.root) else {
            return Ok(false);
        };
        let Some(asset) = asset_of(&package.assets, &options.computer) else {
            return Ok(false);
        };
        let (looked, folder) = (asset.clone(), from.to_owned());
        if !off_thread(move || is_the_package(&looked, &folder)).await {
            return Ok(false);
        }
        let home = Path::new(root).join(&agent.id);
        let under = self.begun(agent, &home, ".adopt", None).await?;
        let work = async {
            under.made().await?;
            let staged = under.folder.join("package");
            let (from, to) = (from.to_owned(), staged.clone());
            under.on_disk(move || lend_into(&from, &to)).await?;
            under.pruned(asset, &staged).await?;
            let ready = Ready {
                tag: asset.version.clone(),
                kept: Kept::Whole(staged),
            };
            under.keep(home, ready).await
        };
        let done = work.await;
        under.hold.done().await;
        done.map(|()| true)
    }
}

/// Whether a folder is the package pinned: its own manifest names it as the lockfile does (Codex's platform packages are
/// `@openai/codex` too), and it has its program.
fn is_the_package(asset: &PinnedPackage, from: &Path) -> bool {
    let manifest = std::fs::read(from.join("package.json")).ok();
    let manifest = manifest.and_then(|read| serde_json::from_slice::<Value>(&read).ok());
    let named = manifest.is_some_and(|manifest| {
        manifest["name"] == asset.name.as_str() && manifest["version"] == asset.version.as_str()
    });
    named && is_own_file(&within_package(from, &asset.program))
}
