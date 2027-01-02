//! Agents Althar downloads for a person who doesn't have one (docs/architecture/03; packages/runtime/src/agents/installs/
//! installs.ts): only an agent whose license lets anyone fetch and run its releases, or whose maker publishes them for any
//! ACP client to run, and only when the person asks. Nothing in one runs before it is checked: against the sha256 GitHub
//! publishes for a release, or the one it was pinned by. It is unpacked into a folder of its own under the profile,
//! `<root>/<agent>/<version>`, with `current` pointing at the one in use, and the version before stays until the new one is
//! ready. Nothing is put on the person's PATH, and their own install, where they have one, is always the one that runs.

pub mod catalog;
pub mod downloads;
mod fetching;
pub mod install;
mod keeping;
mod outgrown;
pub mod start_cause;
mod unpacking;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::paths::join;
use althar_agents::programs::installs::{Copies, Located, Looking, Whose, locate, program_name};
use althar_agents::programs::version::version_said;
use althar_agents::registry::{Agent, Cli, Download, LaunchSpec, OutOnDevice, StartsIn};
use althar_agents::system::{Computer, Variables};
use althar_kit::background::KeyedLock;
use althar_kit::clock::SharedClock;
use althar_kit::machine::spawner::Spawner;

use downloads::Downloads;
pub use fetching::{DOWNLOAD_WITHIN, RELEASE_WITHIN};

/// Hears a download's bytes as they come, and its whole where known.
pub type Progress = Arc<dyn Fn(u64, Option<u64>) + Send + Sync>;

/// The agents an install of is under way.
type Set = HashSet<String>;

/// Where an agent stands on this device, for Settings: where its command is, and whether Althar can fetch it.
#[derive(Clone, Debug)]
pub struct InstallState {
    /// Where its command is, and whose; none where it is nowhere.
    pub located: Option<Located>,
    /// Althar can download it here: its entry says where, for this platform, and Althar keeps agents somewhere.
    pub downloadable: bool,
    /// About how big the download is.
    pub size: Option<String>,
    /// The one version it is pinned at, from its maker's address; none for a GitHub release's latest.
    pub pinned: Option<String>,
    /// A download of it is under way.
    pub installing: bool,
    /// Althar's download is the only way to have it, and its maker publishes none for this platform and processor.
    pub no_build: bool,
}

/// The device outside this process's sandbox: where the person's own commands are, and how one runs there. A Flatpak's app
/// fills it in, as the sandbox can't see the person's installs and `flatpak-spawn` reaches them; every other way of running
/// has none, so nothing changes.
pub trait OnDevice: Send + Sync {
    /// Whether the device can be reached at all; where it can't, a run still goes out there so the failure says what to put
    /// right.
    fn reachable(&self) -> bool;
    /// Where a command by this name is on the device: its full path, or none where it isn't there.
    fn place_of(&self, command: &str) -> Option<String>;
    /// How a launch that names one of the person's own commands runs on the device, from this folder and environment.
    fn run(&self, spec: &LaunchSpec, starts: &StartsIn) -> LaunchSpec;
}

/// What installs stand on.
pub struct InstallsOptions {
    /// Where downloaded agents are kept; without it, Althar downloads none.
    pub root: Option<String>,
    /// This computer.
    pub computer: Arc<Computer>,
    /// The usual places the person's own commands are looked for beside their PATH, where not this computer's own.
    pub dirs: Option<Vec<String>>,
    /// The device outside a sandbox that can't see it.
    pub on_device: Option<Arc<dyn OnDevice>>,
    /// The network.
    pub downloads: Arc<dyn Downloads>,
    /// Starts what unpacks a download, and what was in it.
    pub spawner: Arc<dyn Spawner>,
    /// The time.
    pub clock: SharedClock,
}

/// The agents' programs on this device. Cloning it shares it.
#[derive(Clone)]
pub struct Installs(Arc<Shared>);

struct Shared {
    options: InstallsOptions,
    /// This computer with nothing on it but what Althar has: no PATH and no usual places.
    bare: Computer,
    installing: Arc<Mutex<Set>>,
    versions: Mutex<HashMap<String, String>>,
    checks: KeyedLock,
}

/// The release's file for this computer: musl's build on a musl Linux where there is one.
fn asset_of<'a, A>(
    assets: &'a std::collections::BTreeMap<String, A>,
    computer: &Computer,
) -> Option<&'a A> {
    let target = format!("{}-{}", computer.system.name(), computer.arch);
    let musl = computer.musl.then(|| assets.get(&format!("{target}-musl")));
    musl.flatten().or_else(|| assets.get(&target))
}

/// About how big a download is, as the person reads it.
fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes + 500_000) / 1_000_000)
}

impl Installs {
    /// Those kept under the options' root.
    pub fn new(options: InstallsOptions) -> Self {
        let bare = Computer {
            env: Variables::none(),
            ..(*options.computer).clone()
        };
        Self(Arc::new(Shared {
            options,
            bare,
            installing: Arc::default(),
            versions: Mutex::default(),
            checks: KeyedLock::default(),
        }))
    }

    fn computer(&self) -> &Computer {
        &self.0.options.computer
    }

    /// Where Althar's downloaded copy of the agent's command is, whether or not it is there: in a package it keeps whole,
    /// where the package has it. One pinned at a version is found in that version's own folder only, never through
    /// `current`: once its pin moves, the copy before it is no copy of it, so nothing finds or drives it, and its first use
    /// brings the one pinned.
    fn kept(&self, agent: &Agent, cli: &Cli) -> Option<String> {
        let computer = self.computer();
        let system = computer.system;
        let root = self.0.options.root.as_deref()?;
        let program = program_name(&cli.name, system);
        Some(match &cli.download {
            Some(Download::Npm(package)) => {
                let asset = asset_of(&package.assets, computer)?;
                let mut parts = vec![root, &agent.id, &asset.version];
                parts.extend(asset.program.split('/'));
                join(system, &parts)
            }
            Some(Download::Pinned(pinned)) => {
                join(system, &[root, &agent.id, &pinned.version, &program])
            }
            _ => join(system, &[root, &agent.id, "current", &program]),
        })
    }

    /// The copy Althar has, asked of nothing of the person's.
    fn own_copy(&self, cli: &Cli, copies: Copies<'_>) -> Option<Located> {
        let looking = Looking {
            computer: &self.0.bare,
            dirs: Some(&[]),
            is_executable: &althar_agents::programs::installs::is_executable,
            fits: &|_| true,
            scripts: false,
        };
        locate(&cli.name, copies, &looking)
    }

    /// Where its command is, looked up now: the person's, or Althar's copy. It reads the disk.
    pub fn locate(&self, agent: &Agent) -> Option<Located> {
        let cli = agent.cli.as_ref()?;
        let bundled = || {
            agent
                .bundled()
                .map(|path| path.to_string_lossy().into_owned())
        };
        if cli.managed == Some(true) {
            let (bundled, kept) = (bundled(), self.kept(agent, cli));
            let copies = Copies {
                bundled: bundled.as_deref(),
                kept: kept.as_deref(),
            };
            return self.own_copy(cli, copies);
        }
        let options = &self.0.options;
        let on_device = options.on_device.as_ref();
        let kept = cli.download.as_ref().and_then(|_| self.kept(agent, cli));
        // In a sandbox that can't see the device, a copy downloaded at the person's asking keeps running in the sandbox,
        // where it was kept; the person's own on the device runs where they have none of Althar's.
        if let Some(device) = on_device.filter(|device| device.reachable()) {
            let copies = Copies {
                bundled: None,
                kept: kept.as_deref(),
            };
            let downloaded = kept.is_some().then(|| self.own_copy(cli, copies)).flatten();
            if downloaded.is_some() {
                return downloaded;
            }
            let there = device.place_of(&cli.name).filter(|there| agent.fits(there));
            if let Some(there) = there {
                return Some(out_there(device, there));
            }
        }
        let bundled = bundled();
        let copies = Copies {
            bundled: bundled.as_deref(),
            kept: kept.as_deref(),
        };
        let looking = Looking {
            computer: self.computer(),
            dirs: options.dirs.as_deref(),
            is_executable: &althar_agents::programs::installs::is_executable,
            fits: &|path| agent.fits(path),
            scripts: false,
        };
        let here = locate(&cli.name, copies, &looking);
        // The device can't be reached, and there is no copy here: the run goes out there anyway, so the person hears what
        // to put right, not "isn't installed".
        here.or_else(|| {
            let device = on_device.filter(|device| !device.reachable())?;
            Some(out_there(device, cli.name.clone()))
        })
    }

    /// Whether the agent can be started here: one with no command of its own always can, any other where its command is
    /// found. It reads the disk.
    pub fn is_installed(&self, agent: &Agent) -> bool {
        agent.cli.is_none() || self.locate(agent).is_some()
    }

    /// Whether the person has it here, but at a version its pin has left behind: an earlier copy Althar downloaded, or one of
    /// their own too old for its adapter. Nothing finds either, so until the one pinned is brought no picker offers its
    /// models. It reads the disk.
    pub fn outgrown(&self, agent: &Agent) -> bool {
        let options = &self.0.options;
        let Some(cli) = &agent.cli else { return false };
        let built = match &cli.download {
            Some(Download::Npm(package)) => asset_of(&package.assets, self.computer()).is_some(),
            Some(Download::Pinned(release)) => asset_of(&release.assets, self.computer()).is_some(),
            _ => false,
        };
        let Some(root) = options.root.as_deref().filter(|_| built) else {
            return false;
        };
        if self.locate(agent).is_some() {
            return false;
        }
        let kept = std::fs::read_dir(std::path::Path::new(root).join(&agent.id));
        let mut kept = kept.into_iter().flatten().flatten();
        if kept.any(|entry| !entry.file_name().to_string_lossy().starts_with('.')) {
            return true;
        }
        if cli.managed == Some(true) || !agent.is_particular() {
            return false;
        }
        let on_device = options.on_device.as_ref();
        let on_device = on_device.filter(|device| device.reachable());
        if on_device.is_some_and(|device| device.place_of(&cli.name).is_some()) {
            return true;
        }
        let looking = Looking {
            computer: self.computer(),
            dirs: options.dirs.as_deref(),
            is_executable: &althar_agents::programs::installs::is_executable,
            fits: &|_| true,
            scripts: false,
        };
        let none = Copies {
            bundled: None,
            kept: None,
        };
        locate(&cli.name, none, &looking).is_some()
    }

    /// Where Althar's own copy of its command is kept, whether or not it is there yet; none where Althar keeps none.
    pub fn kept_at(&self, agent: &Agent) -> Option<String> {
        let cli = agent.cli.as_ref().filter(|cli| cli.download.is_some())?;
        self.kept(agent, cli)
    }

    /// The agent's CLI version, shared by every client of this runtime.
    pub async fn version(&self, agent: &Agent) -> Option<String> {
        let versions = || {
            self.0
                .versions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        let ask = async {
            if let Some(known) = versions().get(&agent.id).cloned() {
                return Some(known);
            }
            let asked = agent.clone();
            let spec = super::off_thread(move || asked.version().ok().flatten()).await?;
            let own = &agent.computer().env;
            let found = version_said(&spec, own, self.0.options.spawner.as_ref()).await?;
            versions().insert(agent.id.clone(), found.clone());
            Some(found)
        };
        self.0.checks.with_lock(&agent.id, ask).await
    }

    /// Where the agent stands on this device. It reads the disk.
    pub fn state(&self, agent: &Agent) -> InstallState {
        let computer = self.computer();
        let cli = agent.cli.as_ref();
        let download = cli.and_then(|cli| cli.download.as_ref());
        // Whether there is one for this computer, how big it is, and its version where it has one alone.
        let (built, size, pinned) = match download {
            None => (false, None, None),
            Some(Download::Npm(package)) => {
                let asset = asset_of(&package.assets, computer);
                let size = asset.and_then(|asset| asset.bytes).map(megabytes);
                (asset.is_some(), size, Some(package.version.clone()))
            }
            Some(Download::GitHub(release)) => {
                let built = asset_of(&release.assets, computer).is_some();
                (built, Some(release.size.clone()), None)
            }
            Some(Download::Pinned(release)) => {
                let built = asset_of(&release.assets, computer).is_some();
                (
                    built,
                    Some(release.size.clone()),
                    Some(release.version.clone()),
                )
            }
        };
        let installing = self
            .0
            .installing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let installing = installing.contains(&agent.id);
        InstallState {
            located: self.locate(agent),
            downloadable: built && self.0.options.root.is_some(),
            size,
            pinned,
            installing,
            no_build: download.is_some() && !built && cli.is_some_and(|cli| cli.guide.is_none()),
        }
    }
}

/// The person's own command out on the device, and how it is run there.
fn out_there(device: &Arc<dyn OnDevice>, command: String) -> Located {
    let device = device.clone();
    Located {
        command,
        whose: Whose::Theirs,
        out: Some(Arc::new(move |spec: &LaunchSpec| {
            let (device, spec) = (device.clone(), spec.clone());
            OutOnDevice::new(move |starts| device.run(&spec, starts))
        })),
    }
}
