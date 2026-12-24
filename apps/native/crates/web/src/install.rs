//! CEF, downloaded the first time a page opens (docs/plans/native.md, open question 3, answered 21 December): no
//! installer carries Chromium. The archive is CEF's own minimal build from its CDN, checked against a SHA-256 the app
//! pins for each platform, unpacked into the app's data folder and kept there; the archive itself goes once unpacked.
//!
//! A download cut short is resumed from where it stopped (an HTTP range), on the next page or the next launch; one that
//! fails its checksum is thrown away and fetched whole again. What the window shows meanwhile is [`State`]: how far the
//! download is, or why it failed in words the window can say.
//!
//! Blocking: it runs on a thread of the shell's own, never one that answers the person.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::blocks::Blocks;

/// CEF's version, as its CDN names it, and Chromium's under it.
pub const CEF_VERSION: &str = "158.0.7+g8900448+chromium-158.0.8127.108";

/// The archive for one platform, as the app pins it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// CEF's name for the platform (`linux64`, `macosarm64`, `windows64`, …).
    pub platform: &'static str,
    /// Its length in bytes.
    pub size: u64,
    /// Its SHA-256, in lowercase hex.
    pub sha256: &'static str,
}

/// Every platform's archive, each SHA-256 taken from the archive itself on 21 December 2026 (the CDN publishes only
/// SHA-1). A new CEF is a new version and six new pins.
pub const PINS: &[Pin] = &[
    Pin {
        platform: "linux64",
        size: 339_832_832,
        sha256: "c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085",
    },
    Pin {
        platform: "linuxarm64",
        size: 435_642_106,
        sha256: "db98ffce22dc76d5cadc4a5ca3df0b861a17515d597d05112c7966511352e405",
    },
    Pin {
        platform: "macosx64",
        size: 149_281_486,
        sha256: "6f1e4bd48023e639dbdca3fa16beaffcefe2903fdace7cb45a1e5a0a7295acd8",
    },
    Pin {
        platform: "macosarm64",
        size: 140_860_980,
        sha256: "45a375d112040bd5b1aa38df1dedb6152b5bc44fd5cf5ee5fca85a3050aa7647",
    },
    Pin {
        platform: "windows64",
        size: 181_219_954,
        sha256: "023833365c59078555fc083642083dfdd047213bc91f2fbf54074089bfc3e9af",
    },
    Pin {
        platform: "windowsarm64",
        size: 174_242_410,
        sha256: "ef8965a84d83c93cd8199dfab6e74f53e461695b4f5ec255dc02c99846988bbf",
    },
];

/// Where CEF's builds are fetched from.
pub const CDN: &str = "https://cef-builds.spotifycdn.com";

/// CEF's name for the platform this app was built for, if CEF builds for it.
pub fn this_platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux64"),
        ("linux", "aarch64") => Some("linuxarm64"),
        ("macos", "x86_64") => Some("macosx64"),
        ("macos", "aarch64") => Some("macosarm64"),
        ("windows", "x86_64") => Some("windows64"),
        ("windows", "aarch64") => Some("windowsarm64"),
        _ => None,
    }
}

/// The pin for the platform this app was built for.
pub fn this_pin() -> Option<&'static Pin> {
    let platform = this_platform()?;
    PINS.iter().find(|pin| pin.platform == platform)
}

/// The archive's address on the CDN.
pub fn url_of(cdn: &str, pin: &Pin) -> String {
    format!(
        "{cdn}/cef_binary_{}_{}_minimal.tar.bz2",
        CEF_VERSION.replace('+', "%2B"),
        pin.platform
    )
}

/// How the download stands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Not there, and not being fetched.
    Absent,
    /// Being fetched: `got` of `total` bytes (resumed downloads start past zero).
    Downloading { got: u64, total: u64 },
    /// Fetched, its checksum being taken.
    Checking,
    /// Checked, being unpacked: `done` of the archive's `total` bytes.
    Unpacking { done: u64, total: u64 },
    /// There, in `dir`.
    Ready { dir: PathBuf },
    /// Not there, and why.
    Failed(Why),
}

/// Why CEF isn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// No CEF for this platform.
    Unsupported,
    /// The network failed, or the CDN refused; what was fetched is kept, to resume from.
    Network(String),
    /// What came isn't what the app pinned; it was thrown away.
    Checksum,
    /// The disk refused (full, or not writable).
    Disk(String),
}

impl Why {
    /// Why, as the person reads it; what the system said of it goes to the log.
    pub fn words(&self) -> &'static str {
        let said = &althar_words::words().app.projects.page_view.engine;
        match self {
            Self::Unsupported => said.unsupported,
            Self::Network(why) => {
                eprintln!("althar-web: the engine didn't download: {why}");
                said.network
            }
            Self::Checksum => said.checksum,
            Self::Disk(why) => {
                eprintln!("althar-web: the engine couldn't be saved: {why}");
                said.disk
            }
        }
    }
}

impl State {
    /// How far along, from 0 to 1, for a progress bar, which starts again as it is unpacked: checking counts as done
    /// fetching.
    pub fn fraction(&self) -> Option<f32> {
        match self {
            Self::Downloading { got: done, total } | Self::Unpacking { done, total }
                if *total > 0 =>
            {
                Some((*done as f64 / *total as f64).min(1.0) as f32)
            }
            Self::Checking => Some(1.0),
            _ => None,
        }
    }
}

/// Where CEF goes and comes from.
pub struct Installer {
    /// The app's data folder; CEF goes under its `web` folder.
    pub data: PathBuf,
    pub pin: Pin,
    /// The CDN, or a test's server.
    pub cdn: String,
    pub agent: ureq::Agent,
}

/// How often one that waits for another Althar looks again.
const LOOKS: Duration = Duration::from_millis(250);

/// The installs under way in this process, by the folder each fills.
static FLIGHTS: Mutex<Vec<(PathBuf, Arc<Flight>)>> = Mutex::new(Vec::new());

/// An install under way, for whoever else asks for it meanwhile: how it stands, and how often that moved.
struct Flight {
    stands: Mutex<(u64, State)>,
    moved: Condvar,
}

enum Joined {
    Leads(Leads),
    Follows(Arc<Flight>),
}

/// Whoever does the install: as this goes it is over, and who still waits is told so even where it ended in a panic.
struct Leads {
    dir: PathBuf,
    flight: Arc<Flight>,
}

impl Flight {
    fn of(dir: &Path) -> Joined {
        let mut flights = held(&FLIGHTS);
        if let Some((_, flight)) = flights.iter().find(|(one, _)| one == dir) {
            return Joined::Follows(flight.clone());
        }
        let flight = Arc::new(Flight {
            stands: Mutex::new((0, State::Absent)),
            moved: Condvar::new(),
        });
        flights.push((dir.to_owned(), flight.clone()));
        Joined::Leads(Leads {
            dir: dir.to_owned(),
            flight,
        })
    }

    fn says(&self, state: State) {
        let mut stands = held(&self.stands);
        *stands = (stands.0 + 1, state);
        self.moved.notify_all();
    }

    /// Waits it out, telling `told` how it stands each time it moved, and gives what it gave.
    fn follow(&self, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        let mut heard = 0;
        loop {
            let state = {
                let stands = (self.moved)
                    .wait_while(held(&self.stands), |(moves, _)| *moves == heard)
                    .unwrap_or_else(PoisonError::into_inner);
                heard = stands.0;
                stands.1.clone()
            };
            told(state.clone());
            match state {
                State::Ready { dir } => return Ok(dir),
                State::Failed(why) => return Err(why),
                _ => {}
            }
        }
    }
}

impl Drop for Leads {
    fn drop(&mut self) {
        held(&FLIGHTS).retain(|(_, flight)| !Arc::ptr_eq(flight, &self.flight));
        let over = matches!(
            held(&self.flight.stands).1,
            State::Ready { .. } | State::Failed(_)
        );
        if !over {
            let why = format!("nothing came of it in {}", self.dir.display());
            self.flight.says(State::Failed(Why::Disk(why)));
        }
    }
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The file in an unpacked CEF that says it was unpacked whole, holding the archive's checksum.
const MARK: &str = ".althar-installed";

impl Installer {
    /// The folder CEF is unpacked to.
    pub fn dir(&self) -> PathBuf {
        self.data
            .join("web")
            .join(format!("cef-{}-{}", short_version(), self.pin.platform))
    }

    fn part(&self) -> PathBuf {
        self.data.join("web").join(format!(
            "cef-{}-{}.tar.bz2.part",
            short_version(),
            self.pin.platform
        ))
    }

    /// Whether CEF is there already, unpacked whole from the archive pinned.
    pub fn installed(&self) -> Option<PathBuf> {
        let dir = self.dir();
        let mark = fs::read_to_string(dir.join(MARK)).ok()?;
        (mark.trim() == self.pin.sha256).then_some(dir)
    }

    /// Fetches, checks and unpacks CEF where it isn't there yet, telling `told` how it stands as it goes. However many ask
    /// for it at once, here or in another Althar on the same folder, it is fetched once: the others wait for that one,
    /// told as it is told, and have what it has.
    pub fn install(&self, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        if let Some(dir) = self.installed() {
            told(State::Ready { dir: dir.clone() });
            return Ok(dir);
        }
        match Flight::of(&self.dir()) {
            Joined::Follows(flight) => flight.follow(told),
            Joined::Leads(leads) => {
                let done = self.alone(&mut |state| {
                    leads.flight.says(state.clone());
                    told(state);
                });
                let last = match &done {
                    Ok(dir) => State::Ready { dir: dir.clone() },
                    Err(why) => State::Failed(why.clone()),
                };
                leads.flight.says(last.clone());
                told(last);
                done
            }
        }
    }

    /// The install itself, one at a time on the folder, whichever process asks.
    fn alone(&self, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        let _held = self.hold(told)?;
        // Who waited for another Althar finds it there.
        if let Some(dir) = self.installed() {
            return Ok(dir);
        }
        match self.once(told) {
            // Thrown away, as one spoiled on its way or by a quit is: fetched again, whole, once.
            Err(Why::Checksum) => self.once(told),
            done => done,
        }
    }

    fn once(&self, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        let archive = self.fetch(told)?;
        let unpacked = self.unpack(&archive, told);
        if unpacked.is_err() {
            // Half of it is of no use, and may be what fills the disk.
            let _ = fs::remove_dir_all(self.unpacking());
        }
        unpacked
    }

    /// Removes what earlier versions of Althar unpacked, hundreds of megabytes each, once this one's is there.
    pub fn sweep(&self) {
        let Some(own) = self.installed() else { return };
        let own = own
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for one in fs::read_dir(self.data.join("web"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = one.file_name().to_string_lossy().into_owned();
            if name.starts_with("cef-") && !name.starts_with(&own) {
                let _ = match one.file_type().is_ok_and(|kind| kind.is_dir()) {
                    true => fs::remove_dir_all(one.path()),
                    false => fs::remove_file(one.path()),
                };
            }
        }
    }

    fn unpacking(&self) -> PathBuf {
        self.dir().with_file_name(format!(
            "cef-{}-{}.unpacking",
            short_version(),
            self.pin.platform
        ))
    }

    /// Holds the folder against another Althar until what it gives is dropped, or this process ends. While another has
    /// it, `told` hears how far its download has come.
    fn hold(&self, told: &mut dyn FnMut(State)) -> Result<File, Why> {
        let part = self.part();
        let lock = part.with_extension("lock");
        if let Some(parent) = lock.parent() {
            fs::create_dir_all(parent).map_err(disk)?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock)
            .map_err(disk)?;
        let mut heard = None;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(TryLockError::WouldBlock) => {}
                // A disk that keeps no locks, as some shared over a network: there is only this process to hold against.
                Err(TryLockError::Error(error)) if error.kind() == io::ErrorKind::Unsupported => {
                    return Ok(lock);
                }
                Err(TryLockError::Error(error)) => return Err(disk(error)),
            }
            let total = self.pin.size;
            let got = fs::metadata(&part).map_or(0, |meta| meta.len().min(total));
            if heard.replace(got) != Some(got) {
                told(State::Downloading { got, total });
            }
            std::thread::sleep(LOOKS);
        }
    }

    /// Fetches the archive into its part file, resuming one cut short, and checks it.
    fn fetch(&self, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        let part = self.part();
        if let Some(parent) = part.parent() {
            fs::create_dir_all(parent).map_err(disk)?;
        }
        let total = self.pin.size;
        let mut have = fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
        if have > total {
            fs::remove_file(&part).map_err(disk)?;
            have = 0;
        }
        if have < total {
            let url = url_of(&self.cdn, &self.pin);
            let mut request = self.agent.get(&url);
            if have > 0 {
                request = request.header("Range", &format!("bytes={have}-"));
            }
            let mut response = match request.call() {
                Ok(response) => response,
                // The range starts at the end: it is all there.
                Err(ureq::Error::StatusCode(416)) => return self.check(&part, told),
                Err(error) => return Err(Why::Network(error.to_string())),
            };
            let resumed = response.status().as_u16() == 206;
            let mut file = OpenOptions::new()
                .create(true)
                .append(resumed)
                .write(true)
                .truncate(!resumed)
                .open(&part)
                .map_err(disk)?;
            if !resumed {
                have = 0;
            } else {
                file.seek(SeekFrom::End(0)).map_err(disk)?;
            }
            told(State::Downloading { got: have, total });
            let mut body = response.body_mut().with_config().limit(total).reader();
            let mut buffer = vec![0u8; 256 * 1024];
            let mut last_told = have;
            loop {
                let read = match body.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(Why::Network(error.to_string())),
                };
                file.write_all(&buffer[..read]).map_err(disk)?;
                have += read as u64;
                // About a hundred steps, so the window isn't told for every buffer.
                if have - last_told >= total / 100 || have == total {
                    told(State::Downloading { got: have, total });
                    last_told = have;
                }
            }
            file.flush().map_err(disk)?;
            if have < total {
                return Err(Why::Network(format!(
                    "the download stopped at {have} of {total} bytes"
                )));
            }
        }
        self.check(&part, told)
    }

    fn check(&self, part: &Path, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        told(State::Checking);
        let mut file = File::open(part).map_err(disk)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        let mut length = 0u64;
        loop {
            let read = file.read(&mut buffer).map_err(disk)?;
            if read == 0 {
                break;
            }
            length += read as u64;
            hash.update(&buffer[..read]);
        }
        let found = hex(&hash.finalize());
        if length != self.pin.size || found != self.pin.sha256 {
            let _ = fs::remove_file(part);
            return Err(Why::Checksum);
        }
        Ok(part.to_owned())
    }

    /// Unpacks what CEF needs at run time, its `Release` and `Resources` folders, into one folder (where CEF looks for
    /// its resources beside its library), then throws the archive away.
    fn unpack(&self, archive: &Path, told: &mut dyn FnMut(State)) -> Result<PathBuf, Why> {
        let total = self.pin.size;
        told(State::Unpacking { done: 0, total });
        let dir = self.dir();
        let unpacking = self.unpacking();
        let _ = fs::remove_dir_all(&unpacking);
        fs::create_dir_all(&unpacking).map_err(disk)?;
        let file = File::open(archive).map_err(disk)?;
        let mut last_told = 0;
        let mut came = |done| {
            if done - last_told >= total / 100 {
                told(State::Unpacking { done, total });
                last_told = done;
            }
        };
        let mut tar = tar::Archive::new(Blocks::of(file, &mut came));
        tar.set_preserve_permissions(true);
        for entry in tar.entries().map_err(disk)? {
            let mut entry = entry.map_err(disk)?;
            let path = entry.path().map_err(disk)?.into_owned();
            let Some(inside) = runtime_path(&path) else {
                continue;
            };
            let to = unpacking.join(inside);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(disk)?;
            }
            if to.file_name().is_some_and(|name| name == "libcef.so") {
                crate::lean::unpack(&mut entry, &to).map_err(disk)?;
            } else {
                entry.unpack(&to).map_err(disk)?;
            }
        }
        // It holds the archive open, which is thrown away below.
        drop(tar);
        // On the disk before it is marked whole: else, the power gone, the mark could be of files that aren't, for good.
        settle(&unpacking);
        fs::write(unpacking.join(MARK), self.pin.sha256).map_err(disk)?;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&unpacking, &dir).map_err(disk)?;
        let _ = fs::remove_file(archive);
        Ok(dir)
    }
}

/// Has each file of a folder on the disk, as far as the system does it.
fn settle(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => settle(&entry.path()),
            Ok(kind) if kind.is_file() => {
                // Windows takes only one open to write; Unix, either, and what is only to be read is.
                let file = fs::OpenOptions::new().write(true).open(entry.path());
                if let Ok(file) = file.or_else(|_| fs::File::open(entry.path())) {
                    let _ = file.sync_all();
                }
            }
            _ => {}
        }
    }
}

/// The version without its build and Chromium's, for folder names.
fn short_version() -> &'static str {
    CEF_VERSION.split('+').next().unwrap_or(CEF_VERSION)
}

/// Where an entry of the archive goes in the unpacked folder: what is under `Release/` or `Resources/` (one folder
/// below the archive's own), flattened into one, with its licence and its credits; none for anything else, or a path that would leave the folder.
pub fn runtime_path(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let _top = parts.next()?;
    // Its licence, and the credits of all that Chromium is made with, which are to go with it.
    if let [Component::Normal(name)] = parts.clone().collect::<Vec<_>>()[..]
        && (name == "LICENSE.txt" || name == "CREDITS.html")
    {
        return Some(PathBuf::from(name));
    }
    let Some(Component::Normal(kind)) = parts.next() else {
        return None;
    };
    if kind != "Release" && kind != "Resources" {
        return None;
    }
    let rest: PathBuf = parts.clone().collect();
    if rest.as_os_str().is_empty() || !parts.all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    Some(rest)
}

fn disk(error: io::Error) -> Why {
    Why::Disk(error.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_runtime_s_files_are_unpacked_and_none_leaves_the_folder() {
        let top = "cef_binary_x_linux64_minimal";
        assert_eq!(
            runtime_path(Path::new(&format!("{top}/Release/libcef.so"))),
            Some(PathBuf::from("libcef.so"))
        );
        assert_eq!(
            runtime_path(Path::new(&format!("{top}/Resources/locales/en-US.pak"))),
            Some(PathBuf::from("locales/en-US.pak"))
        );
        assert_eq!(
            runtime_path(Path::new(&format!("{top}/include/cef_app.h"))),
            None
        );
        assert_eq!(runtime_path(Path::new(&format!("{top}/Release/"))), None);
        for kept in ["LICENSE.txt", "CREDITS.html"] {
            assert_eq!(
                runtime_path(Path::new(&format!("{top}/{kept}"))),
                Some(PathBuf::from(kept))
            );
        }
        assert_eq!(runtime_path(Path::new(&format!("{top}/README.txt"))), None);
        assert_eq!(
            runtime_path(Path::new(&format!("{top}/Release/../../etc/passwd"))),
            None
        );
    }

    #[test]
    fn every_platform_cef_builds_for_has_a_pin_and_an_address() {
        for platform in [
            "linux64",
            "linuxarm64",
            "macosx64",
            "macosarm64",
            "windows64",
            "windowsarm64",
        ] {
            let pin = PINS.iter().find(|pin| pin.platform == platform).unwrap();
            assert_eq!(pin.sha256.len(), 64);
            assert!(url_of(CDN, pin).ends_with(&format!("_{platform}_minimal.tar.bz2")));
            assert!(url_of(CDN, pin).contains("158.0.7%2Bg8900448%2Bchromium"));
        }
        assert!(this_pin().is_some(), "this platform is one CEF builds for");
    }

    #[test]
    fn a_progress_bar_reads_how_far_along() {
        assert_eq!(
            State::Downloading {
                got: 25,
                total: 100
            }
            .fraction(),
            Some(0.25)
        );
        assert_eq!(State::Checking.fraction(), Some(1.0));
        assert_eq!(
            State::Unpacking { done: 1, total: 4 }.fraction(),
            Some(0.25)
        );
        assert_eq!(State::Absent.fraction(), None);
    }
}
