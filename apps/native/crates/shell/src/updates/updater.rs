//! The updater, as electron-updater does it on each system (ADR-024): it reads the feed on the repository's latest GitHub
//! Release ([`feed::channel_file`]), and where it names a newer version than this one, downloads its file into the
//! updater's cache (`althar-updater/pending`, where Electron's put it), checking its SHA-512 and size: only what of it isn't
//! here already, where that can be told ([`difference`]), else the whole of it. Then the update is
//! ready, and goes in as Althar quits, once its runtime has stopped: opened as the new version where the person asked to
//! restart into it. How each system's goes in is [`Installs`]'s (install.rs): Linux's AppImage in place of the one that
//! runs, a Mac's signed app in place of the bundle that runs, Windows' installer run silently.
//!
//! On Linux only an AppImage updates itself, as under Electron, where Althar starts updates only where `APPIMAGE` is
//! set: a deb or an rpm is the system's package manager's to update. `ALTHAR_UPDATE_FEED` points the updater at another
//! feed, an address on this computer alone, for testing an update against a local server.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use super::difference::{self, Wanted};
use super::feed::{self, FeedFile};
use super::install::{Installs, KEPT_MAP, KEPT_ZIP};
use super::{SETTLE, UpdaterPort, Updating};
use crate::net;

/// Where updates come from: the repository's GitHub Releases.
pub const OWNER: &str = "AltharIDE";
pub const REPO: &str = "althar";
/// The updater's cache folder, as electron-builder names it for the app (`althar-updater`).
pub const CACHE_NAME: &str = "althar-updater";
/// What an Althar holds in that folder while it writes there.
const LOCK: &str = "in-use";

/// Where the feed is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A repository's latest GitHub Release.
    GitHub { owner: String, repo: String },
    /// A feed's folder, for testing.
    Feed(String),
}

/// The updater's cache, as electron-updater finds it on each system: `$XDG_CACHE_HOME`, else `~/.cache`, on Linux; the
/// person's Library's on a Mac; `%LOCALAPPDATA%` on Windows.
pub fn cache_dir(platform: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let env = |name: &str| env(name).filter(|value| !value.is_empty());
    let base = match platform {
        "win32" => env("LOCALAPPDATA").map(PathBuf::from).or_else(|| {
            env("USERPROFILE").map(|home| Path::new(&home).join("AppData").join("Local"))
        }),
        "darwin" => env("HOME").map(|home| Path::new(&home).join("Library/Caches")),
        _ => env("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|home| Path::new(&home).join(".cache"))),
    }?;
    Some(base.join(CACHE_NAME))
}

/// Whether `version` is newer than `current`, as semver says; a version that isn't one is never newer.
pub fn newer(version: &str, current: &str) -> bool {
    match (
        semver::Version::parse(version.trim_start_matches('v')),
        semver::Version::parse(current),
    ) {
        (Ok(version), Ok(current)) => version > current,
        _ => false,
    }
}

/// SHA-512 of a file's bytes as the feed says it: base64.
fn sha512_of(
    reader: &mut impl Read,
    mut written: impl FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<(String, u64)> {
    let mut digest = ring::digest::Context::new(&ring::digest::SHA512);
    let mut buffer = vec![0; 256 * 1024];
    let mut size = 0;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        written(&buffer[..read])?;
        size += read as u64;
    }
    Ok((STANDARD.encode(digest.finish().as_ref()), size))
}

/// How an update came down, for main.log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Came {
    /// How many bytes were fetched.
    pub fetched: u64,
    /// Why it was fetched whole, where it was.
    pub whole: Option<String>,
}

/// The updater.
pub struct Updater {
    source: Source,
    version: String,
    channel: String,
    arch: String,
    cache: PathBuf,
    installs: Installs,
    /// The update downloaded and ready to go in, once it is.
    staged: Mutex<Option<PathBuf>>,
    installed: AtomicBool,
    /// The person asked to restart into it: the new version opens once it is in.
    opens_after: AtomicBool,
    came: Box<dyn Fn(&Came) + Send + Sync>,
}

impl Updater {
    pub fn new(
        source: Source,
        version: &str,
        arch: &str,
        cache: PathBuf,
        installs: Installs,
    ) -> Updater {
        Updater {
            source,
            version: version.to_owned(),
            channel: feed::channel_file(installs.platform(), arch),
            arch: arch.to_owned(),
            cache,
            installs,
            staged: Mutex::new(None),
            installed: AtomicBool::new(false),
            opens_after: AtomicBool::new(false),
            came: Box::new(|_| ()),
        }
    }

    /// Tells `came` how each update came down.
    pub fn telling(self, came: impl Fn(&Came) + Send + Sync + 'static) -> Updater {
        Updater {
            came: Box::new(came),
            ..self
        }
    }

    fn get(&self, url: &str, accept: &str) -> Result<String, String> {
        let mut response = net::agent_for(url, Some(net::QUICK))
            .get(url)
            .header("Accept", accept)
            .header("Cache-Control", "no-cache")
            .call()
            .map_err(|error| net::why(&error))?;
        response
            .body_mut()
            .read_to_string()
            .map_err(|error| net::why(&error))
    }

    /// The folder the feed and its files are in: the latest release's downloads, by its tag, as electron-updater's
    /// GitHub provider finds it without prereleases.
    fn folder(&self) -> Result<String, String> {
        match &self.source {
            Source::Feed(folder) => Ok(folder.clone()),
            Source::GitHub { owner, repo } => {
                let latest = self.get(
                    &format!("https://github.com/{owner}/{repo}/releases/latest"),
                    "application/json",
                )?;
                let tag = serde_json::from_str::<serde_json::Value>(&latest)
                    .ok()
                    .and_then(|said| {
                        said.get("tag_name")
                            .and_then(|tag| tag.as_str())
                            .map(str::to_owned)
                    })
                    .ok_or_else(|| "No published versions on GitHub".to_owned())?;
                Ok(format!(
                    "https://github.com/{owner}/{repo}/releases/download/{tag}/"
                ))
            }
        }
    }

    fn pending(&self) -> PathBuf {
        self.cache.join("pending")
    }

    /// The updater's folder for this Althar alone, until what it gives is dropped: every profile's is the same, so one's
    /// download would take away what another's was writing. It waits for the other, whose end, however it ends, lets go;
    /// `None` where the disk knows no locks, which goes on as if alone.
    fn alone(&self) -> Option<fs::File> {
        fs::create_dir_all(&self.cache).ok()?;
        let held = fs::File::create(self.cache.join(LOCK)).ok()?;
        held.lock().ok()?;
        Some(held)
    }

    /// The update already downloaded, where it is the one the feed names: electron-updater keeps one between launches.
    fn kept(&self, name: &str, file: &FeedFile) -> Option<PathBuf> {
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(self.pending().join("update-info.json")).ok()?)
                .ok()?;
        let path = self.pending().join(name);
        if info.get("fileName")?.as_str()? != name || info.get("sha512")?.as_str()? != file.sha512 {
            return None;
        }
        // Read again, as electron-updater does: one damaged since would go in, and the app wouldn't open.
        let (sha512, _) = sha512_of(&mut fs::File::open(&path).ok()?, |_| Ok(())).ok()?;
        (sha512 == file.sha512).then_some(path)
    }

    /// Brings the update into the cache: the parts of it that aren't here, where that can be done (difference.rs), else
    /// the whole of it.
    fn download(&self, url: &str, file: &FeedFile, version: &str) -> Result<PathBuf, String> {
        let name = url.rsplit('/').next().unwrap_or("update").to_owned();
        if let Some(kept) = self.kept(&name, file) {
            return Ok(kept);
        }
        let pending = self.pending();
        // What was there is of an older update.
        let _ = fs::remove_dir_all(&pending);
        fs::create_dir_all(&pending).map_err(|error| error.to_string())?;
        let temp = pending.join(format!("temp-{name}"));
        let wanted = Wanted {
            url,
            file,
            from: &self.version,
            to: version,
        };
        let base = self.installs.base(&self.cache);
        let (map, came) = match difference::download(&wanted, &base, &temp) {
            Ok(came) => (
                came.map,
                Came {
                    fetched: came.fetched,
                    whole: None,
                },
            ),
            Err(why) => {
                let fetched = self.whole(url, file, &temp).inspect_err(|_| {
                    // Its half would only fill a disk that is full.
                    let _ = fs::remove_file(&temp);
                })?;
                let whole = Some(why);
                (None, Came { fetched, whole })
            }
        };
        let path = pending.join(&name);
        fs::rename(&temp, &path).map_err(|error| error.to_string())?;
        // Runnable, as it is run to install.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                .map_err(|error| error.to_string())?;
        }
        let info =
            json!({ "fileName": name, "sha512": file.sha512, "isAdminRightsRequired": false });
        fs::write(pending.join("update-info.json"), info.to_string())
            .map_err(|error| error.to_string())?;
        self.keep(&path, map);
        (self.came)(&came);
        Ok(path)
    }

    /// Downloads the whole of the update, checking it as it comes: its SHA-512 and its size, which it gives.
    fn whole(&self, url: &str, file: &FeedFile, temp: &Path) -> Result<u64, String> {
        let mut out = fs::File::create(temp).map_err(|error| error.to_string())?;
        let response = net::agent_for(url, None)
            .get(url)
            .call()
            .map_err(|error| net::why(&error))?;
        let (sha512, size) = sha512_of(&mut response.into_body().into_reader(), |bytes| {
            out.write_all(bytes)
        })
        .map_err(|error| error.to_string())?;
        out.sync_all().map_err(|error| error.to_string())?;
        drop(out);
        if sha512 != file.sha512 || file.size.is_some_and(|expected| expected != size) {
            let _ = fs::remove_file(temp);
            return Err(format!(
                "sha512 checksum mismatch, expected {}, got {sha512}",
                file.sha512
            ));
        }
        Ok(size)
    }

    /// Keeps what the next update's difference is told from: a Mac's zip, which the bundle can't be told from, and the
    /// file's map. Neither kept, the next comes whole, or its map from its own release.
    fn keep(&self, path: &Path, map: Option<Vec<u8>>) {
        if matches!(self.installs, Installs::AppImage { .. }) {
            return;
        }
        if matches!(self.installs, Installs::App { .. }) {
            let zip = self.cache.join(KEPT_ZIP);
            let _ = fs::remove_file(&zip);
            // The same bytes on the disk under both names, where the disk can.
            if fs::hard_link(path, &zip).is_err() {
                let _ = fs::copy(path, &zip);
            }
        }
        let kept = self.cache.join(KEPT_MAP);
        // One of another file would tell the next update wrong.
        let _ = fs::remove_file(&kept);
        if let Some(map) = map {
            let _ = fs::write(&kept, map);
        }
    }

    /// Whether the update goes in only by an administrator's password.
    pub fn asks(&self) -> bool {
        self.installs.asks()
    }

    /// Puts the update downloaded in place, as Althar quits, and opens it where the person asked to restart into it;
    /// why not, where it couldn't.
    pub fn install_on_quit(&self) -> Result<(), String> {
        if self.installed.load(Ordering::SeqCst) {
            return Ok(());
        }
        let staged = self
            .staged
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone();
        let Some(staged) = staged else { return Ok(()) };
        self.installed.store(true, Ordering::SeqCst);
        self.installs
            .put_in_place(&staged, self.opens_after.load(Ordering::SeqCst))
    }
}

impl UpdaterPort for Updater {
    fn check(&self, updates: &Updating) -> Result<(), String> {
        updates.checking();
        let folder = self.folder()?;
        let said = self.get(
            &feed::resolve(&folder, &self.channel),
            "application/x-yaml, text/yaml, */*",
        )?;
        let found = feed::parse(&said)?;
        if !newer(&found.version, &self.version) || !feed::runs_here(&found, &feed::Has::here()) {
            updates.none();
            return Ok(());
        }
        self.installs.can()?;
        let file = self.installs.file_of(&found.files, &self.arch)?;
        updates.available(&found.version);
        let url = feed::resolve(&folder, &file.url);
        let alone = self.alone();
        let downloaded = self.download(&url, file, &found.version)?;
        let staged = self.installs.ready(&downloaded, &found.version)?;
        drop(alone);
        *self.staged.lock().unwrap_or_else(|held| held.into_inner()) = Some(staged);
        updates.staged();
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        if self
            .staged
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .is_none()
        {
            return Err("No update available, can’t quit and install".to_owned());
        }
        self.installs.can()?;
        self.opens_after.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn stays(&self) {
        self.opens_after.store(false, Ordering::SeqCst);
    }

    fn settle(&self) {
        std::thread::sleep(SETTLE);
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufRead;
    use std::net::TcpListener;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use super::*;

    #[test]
    fn compares_versions_as_semver_does() {
        assert!(newer("0.4.0", "0.3.9"));
        assert!(newer("v1.0.0", "0.9.0"));
        assert!(!newer("0.3.9", "0.3.9"));
        assert!(!newer("0.4.0-beta.1", "0.4.0"));
        assert!(!newer("latest", "0.1.0"));
    }

    #[test]
    fn keeps_downloads_where_electron_s_updater_kept_them() {
        let env = |name: &str| match name {
            "HOME" => Some("/home/sam".to_owned()),
            "LOCALAPPDATA" => Some("/local".to_owned()),
            _ => None,
        };
        for (platform, cache) in [
            ("linux", "/home/sam/.cache/althar-updater"),
            ("darwin", "/home/sam/Library/Caches/althar-updater"),
            ("win32", "/local/althar-updater"),
        ] {
            assert_eq!(cache_dir(platform, &env), Some(PathBuf::from(cache)));
        }
    }

    /// A feed on this computer, as `ALTHAR_UPDATE_FEED` points at one: each path answered with what the test says.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                let mut stream = stream;
                match files.iter().find(|(name, _)| path.ends_with(name)) {
                    Some((_, body)) => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(body);
                    }
                    None => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}/feed/")
    }

    // An AppImage is Linux's: its permissions are Unix's.
    #[cfg(unix)]
    #[test]
    fn finds_downloads_checks_and_installs_a_newer_appimage_from_a_test_feed() {
        let home = tempfile::tempdir().unwrap();
        // An "AppImage" that, run to install, leaves word that it ran.
        let script = format!(
            "#!/bin/sh\necho \"$APPIMAGE_SILENT_INSTALL $APPIMAGE_EXIT_AFTER_INSTALL\" > {}/ran\n",
            home.path().display()
        );
        let (sha512, _) = sha512_of(&mut script.as_bytes(), |_| Ok(())).unwrap();
        let feed = format!(
            "version: 0.4.0\nfiles:\n  - url: Althar-0.4.0-x86_64.AppImage\n    sha512: {sha512}\n    size: {}\npath: Althar-0.4.0-x86_64.AppImage\n",
            script.len()
        );
        let folder = serve(vec![
            ("althar-linux.yml", feed.into_bytes()),
            ("Althar-0.4.0-x86_64.AppImage", script.clone().into_bytes()),
        ]);
        let running = home.path().join("Althar.AppImage");
        fs::write(&running, "old").unwrap();
        let updater = Arc::new(Updater::new(
            Source::Feed(folder),
            "0.3.0",
            "x64",
            home.path().join("cache"),
            Installs::AppImage {
                running: running.clone(),
            },
        ));
        let updates = Updating::new(updater.clone(), |_| {});
        assert_eq!(
            updates.check(),
            super::super::Update::Ready {
                version: "0.4.0".into()
            }
        );
        let staged = home
            .path()
            .join("cache/pending/Althar-0.4.0-x86_64.AppImage");
        assert_eq!(fs::read_to_string(&staged).unwrap(), script);
        let info = fs::read_to_string(home.path().join("cache/pending/update-info.json")).unwrap();
        assert!(
            info.contains("\"fileName\":\"Althar-0.4.0-x86_64.AppImage\""),
            "{info}"
        );
        assert_eq!(
            fs::metadata(&staged).unwrap().permissions().mode() & 0o777,
            0o755
        );
        updater.install_on_quit().unwrap();
        assert_eq!(fs::read_to_string(&running).unwrap(), script);
        assert_eq!(
            fs::read_to_string(home.path().join("ran")).unwrap().trim(),
            "true true"
        );
        // Once installed, quitting again installs nothing more.
        updater.install_on_quit().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn waits_for_another_profile_s_download_and_takes_what_it_brought() {
        let home = tempfile::tempdir().unwrap();
        let cache = home.path().join("cache");
        let name = "Althar-0.4.0-x86_64.AppImage";
        let (sha512, _) = sha512_of(&mut "new".as_bytes(), |_| Ok(())).unwrap();
        let feed =
            format!("version: 0.4.0\nfiles:\n  - url: {name}\n    sha512: {sha512}\n    size: 3\n");
        // The feed alone: a download of its own would fail.
        let folder = serve(vec![("althar-linux.yml", feed.into_bytes())]);
        let updater = |running: &str| {
            Arc::new(Updater::new(
                Source::Feed(folder.clone()),
                "0.3.0",
                "x64",
                cache.clone(),
                Installs::AppImage {
                    running: home.path().join(running),
                },
            ))
        };
        // The other profile's, halfway through its download.
        let other = updater("other.AppImage");
        let held = other.alone().unwrap();
        let pending = cache.join("pending");
        fs::create_dir_all(&pending).unwrap();
        let coming = pending.join(format!("temp-{name}"));
        fs::write(&coming, "ne").unwrap();

        let ours = updater("Althar.AppImage");
        let (said, hears) = std::sync::mpsc::channel();
        std::thread::spawn(move || said.send(Updating::new(ours, |_| {}).check()));
        assert!(
            hears
                .recv_timeout(std::time::Duration::from_millis(500))
                .is_err(),
            "it waits"
        );
        assert_eq!(fs::read_to_string(&coming).unwrap(), "ne");

        fs::write(&coming, "new").unwrap();
        fs::rename(&coming, pending.join(name)).unwrap();
        let info = json!({ "fileName": name, "sha512": sha512 });
        fs::write(pending.join("update-info.json"), info.to_string()).unwrap();
        drop(held);
        assert_eq!(
            hears
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap(),
            super::super::Update::Ready {
                version: "0.4.0".into()
            }
        );
    }

    #[test]
    fn says_there_is_nothing_newer_and_refuses_a_download_that_isn_t_what_the_feed_says() {
        let home = tempfile::tempdir().unwrap();
        let same = serve(vec![(
            "althar-linux.yml",
            b"version: 0.3.0\nfiles: []\n".to_vec(),
        )]);
        let updater = Arc::new(Updater::new(
            Source::Feed(same),
            "0.3.0",
            "x64",
            home.path().join("c"),
            Installs::AppImage {
                running: home.path().join("A.AppImage"),
            },
        ));
        assert_eq!(
            Updating::new(updater, |_| {}).check(),
            super::super::Update::None
        );
        let feed = "version: 0.4.0\nfiles:\n  - url: A-0.4.0.AppImage\n    sha512: bm90IGl0\n    size: 4\n";
        let wrong = serve(vec![
            ("althar-linux.yml", feed.as_bytes().to_vec()),
            ("A-0.4.0.AppImage", b"evil".to_vec()),
        ]);
        let updater = Arc::new(Updater::new(
            Source::Feed(wrong),
            "0.3.0",
            "x64",
            home.path().join("c"),
            Installs::AppImage {
                running: home.path().join("A.AppImage"),
            },
        ));
        let found = Updating::new(updater, |_| {}).check();
        assert!(
            matches!(&found, super::super::Update::Failed { why } if why.contains("sha512")),
            "{found:?}"
        );
        assert!(!home.path().join("c/pending/A-0.4.0.AppImage").exists());
    }
}
