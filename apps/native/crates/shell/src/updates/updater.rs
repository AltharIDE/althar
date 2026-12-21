//! The updater, as electron-updater does it for an AppImage (ADR-024): it reads the feed on the repository's latest
//! GitHub Release (`latest-linux.yml`), and where it names a newer version than this one, downloads its AppImage into
//! the updater's cache (`~/.cache/althar-updater/pending`, where Electron's put it), checking its SHA-512 and size. Then
//! the update is ready: a restart the person asks for puts it in place of the AppImage that runs and opens it, and
//! quitting puts it in place and lets it integrate itself, as electron-updater's `autoInstallOnAppQuit` does.
//!
//! Only an AppImage updates itself, as under Electron, where Althar starts updates only where `APPIMAGE` is set: a deb
//! or an rpm is the system's package manager's to update. `ALTHAR_UPDATE_FEED` points the updater at another feed, an
//! address on this computer alone, for testing an update against a local server.
//!
//! macOS (Squirrel.Mac's signed zip) and Windows (the NSIS installer, run silently as Althar quits) aren't here yet:
//! on those, no update is looked for.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use super::feed::{self, FeedFile};
use super::{SETTLE, UpdaterPort, Updating};
use crate::net;

/// Where updates come from: the repository's GitHub Releases.
pub const OWNER: &str = "AltharIDE";
pub const REPO: &str = "althar";
/// The updater's cache folder, as electron-builder names it for the app (`althar-updater`).
pub const CACHE_NAME: &str = "althar-updater";

/// Where the feed is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A repository's latest GitHub Release.
    GitHub { owner: String, repo: String },
    /// A feed's folder, for testing.
    Feed(String),
}

/// The updater's cache, as electron-updater finds it on Linux: `$XDG_CACHE_HOME`, else `~/.cache`.
pub fn cache_dir(env: &dyn Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let base = env("XDG_CACHE_HOME")
        .filter(|cache| !cache.is_empty())
        .map(PathBuf::from)
        .or_else(|| env("HOME").map(|home| Path::new(&home).join(".cache")))?;
    Some(base.join(CACHE_NAME))
}

/// The AppImage the feed names for this computer.
pub fn appimage_of(files: &[FeedFile]) -> Option<&FeedFile> {
    files.iter().find(|file| file.url.ends_with(".AppImage"))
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

/// The updater for an AppImage.
pub struct AppImageUpdater {
    source: Source,
    version: String,
    channel: String,
    cache: PathBuf,
    /// The AppImage that runs (`APPIMAGE`).
    running: PathBuf,
    /// The update downloaded, once it is.
    staged: Mutex<Option<PathBuf>>,
    installed: AtomicBool,
}

impl AppImageUpdater {
    pub fn new(
        source: Source,
        version: &str,
        arch: &str,
        cache: PathBuf,
        running: PathBuf,
    ) -> AppImageUpdater {
        AppImageUpdater {
            source,
            version: version.to_owned(),
            channel: feed::channel_file(arch),
            cache,
            running,
            staged: Mutex::new(None),
            installed: AtomicBool::new(false),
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

    /// The update already downloaded, where it is the one the feed names: electron-updater keeps one between launches.
    fn kept(&self, name: &str, file: &FeedFile) -> Option<PathBuf> {
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(self.pending().join("update-info.json")).ok()?)
                .ok()?;
        let path = self.pending().join(name);
        (info.get("fileName")?.as_str()? == name
            && info.get("sha512")?.as_str()? == file.sha512
            && path.is_file())
        .then_some(path)
    }

    /// Downloads the update into the cache, checking it as it comes: its SHA-512 and its size.
    fn download(&self, url: &str, file: &FeedFile) -> Result<PathBuf, String> {
        let name = url
            .rsplit('/')
            .next()
            .unwrap_or("update.AppImage")
            .to_owned();
        if let Some(kept) = self.kept(&name, file) {
            return Ok(kept);
        }
        let pending = self.pending();
        // What was there is of an older update.
        let _ = fs::remove_dir_all(&pending);
        fs::create_dir_all(&pending).map_err(|error| error.to_string())?;
        let temp = pending.join(format!("temp-{name}"));
        let mut out = fs::File::create(&temp).map_err(|error| error.to_string())?;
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
            let _ = fs::remove_file(&temp);
            return Err(format!(
                "sha512 checksum mismatch, expected {}, got {sha512}",
                file.sha512
            ));
        }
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
        Ok(path)
    }

    /// Puts the update downloaded in place, as Althar quits: it integrates itself, and exits.
    pub fn install_on_quit(&self) {
        if self.installed.load(Ordering::SeqCst) {
            return;
        }
        let staged = self
            .staged
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone();
        if let Some(staged) = staged {
            self.installed.store(true, Ordering::SeqCst);
            let _ = install_appimage(&self.running, &staged, false);
        }
    }
}

impl UpdaterPort for AppImageUpdater {
    fn check(&self, updates: &Updating) -> Result<(), String> {
        updates.checking();
        let folder = self.folder()?;
        let said = self.get(
            &feed::resolve(&folder, &self.channel),
            "application/x-yaml, text/yaml, */*",
        )?;
        let found = feed::parse(&said)?;
        if !newer(&found.version, &self.version) {
            updates.none();
            return Ok(());
        }
        let file =
            appimage_of(&found.files).ok_or_else(|| "The update has no AppImage".to_owned())?;
        updates.available(&found.version);
        let staged = self.download(&feed::resolve(&folder, &file.url), file)?;
        *self.staged.lock().unwrap_or_else(|held| held.into_inner()) = Some(staged);
        updates.staged();
        Ok(())
    }

    fn install(&self) -> Result<(), String> {
        let staged = self
            .staged
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone();
        let staged =
            staged.ok_or_else(|| "No update available, can’t quit and install".to_owned())?;
        self.installed.store(true, Ordering::SeqCst);
        install_appimage(&self.running, &staged, true).map(drop)
    }

    fn settle(&self) {
        std::thread::sleep(SETTLE);
    }
}

/// Where the update goes: in place of the AppImage that runs, unless its name has a version, where it keeps its own.
pub fn destination_of(running: &Path, downloaded: &Path) -> PathBuf {
    let existing = running
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let new = downloaded
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let versioned = has_version(&existing);
    if new == existing || !versioned {
        running.to_owned()
    } else {
        running.with_file_name(new)
    }
}

/// Whether a file's name has a version in it, as electron-updater's `/\d+\.\d+\.\d+/` finds one.
fn has_version(name: &str) -> bool {
    let bytes = name.as_bytes();
    (0..bytes.len()).any(|start| {
        let mut at = start;
        for part in 0..3 {
            let from = at;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                at += 1;
            }
            if at == from {
                return false;
            }
            if part < 2 {
                if bytes.get(at) != Some(&b'.') {
                    return false;
                }
                at += 1;
            }
        }
        true
    })
}

/// Puts the AppImage downloaded in place of the one that runs, as electron-updater's AppImageUpdater does: the old one
/// removed, the new one moved where it goes, then run to integrate itself, `APPIMAGE_SILENT_INSTALL` set; opened as
/// the new version where `run_after`, else run to install alone and waited for. Where it went.
pub fn install_appimage(
    running: &Path,
    downloaded: &Path,
    run_after: bool,
) -> Result<PathBuf, String> {
    if !running.is_absolute() {
        return Err(format!(
            "APPIMAGE env is not a valid absolute path: \"{}\"",
            running.display()
        ));
    }
    fs::remove_file(running).map_err(|error| error.to_string())?;
    let destination = destination_of(running, downloaded);
    let moved = Command::new("mv")
        .arg("-f")
        .arg(downloaded)
        .arg(&destination)
        .status()
        .map_err(|error| error.to_string())?;
    if !moved.success() {
        return Err(format!("Could not move the update into place ({moved})"));
    }
    let mut run = Command::new(&destination);
    run.env("APPIMAGE_SILENT_INSTALL", "true");
    if run_after {
        run.spawn().map_err(|error| error.to_string())?;
    } else {
        run.env("APPIMAGE_EXIT_AFTER_INSTALL", "true")
            .status()
            .map_err(|error| error.to_string())?;
    }
    Ok(destination)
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
    fn keeps_the_appimage_s_name_unless_it_has_a_version() {
        let running = Path::new("/home/sam/Apps/Althar.AppImage");
        assert_eq!(
            destination_of(running, Path::new("/c/Althar-0.4.0-x86_64.AppImage")),
            running
        );
        let versioned = Path::new("/home/sam/Apps/Althar-0.3.0-x86_64.AppImage");
        assert_eq!(
            destination_of(versioned, Path::new("/c/Althar-0.4.0-x86_64.AppImage")),
            Path::new("/home/sam/Apps/Althar-0.4.0-x86_64.AppImage")
        );
        assert!(
            has_version("Althar-0.3.0-x86_64.AppImage")
                && !has_version("Althar-0.3-x86_64.AppImage")
        );
        assert_eq!(
            cache_dir(&|name| (name == "HOME").then(|| "/home/sam".into())),
            Some(PathBuf::from("/home/sam/.cache/althar-updater"))
        );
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
            ("latest-linux.yml", feed.into_bytes()),
            ("Althar-0.4.0-x86_64.AppImage", script.clone().into_bytes()),
        ]);
        let running = home.path().join("Althar.AppImage");
        fs::write(&running, "old").unwrap();
        let updater = Arc::new(AppImageUpdater::new(
            Source::Feed(folder),
            "0.3.0",
            "x64",
            home.path().join("cache"),
            running.clone(),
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
        updater.install_on_quit();
        assert_eq!(fs::read_to_string(&running).unwrap(), script);
        assert_eq!(
            fs::read_to_string(home.path().join("ran")).unwrap().trim(),
            "true true"
        );
        // Once installed, quitting again installs nothing more.
        updater.install_on_quit();
    }

    #[test]
    fn says_there_is_nothing_newer_and_refuses_a_download_that_isn_t_what_the_feed_says() {
        let home = tempfile::tempdir().unwrap();
        let same = serve(vec![(
            "latest-linux.yml",
            b"version: 0.3.0\nfiles: []\n".to_vec(),
        )]);
        let updater = Arc::new(AppImageUpdater::new(
            Source::Feed(same),
            "0.3.0",
            "x64",
            home.path().join("c"),
            home.path().join("A.AppImage"),
        ));
        assert_eq!(
            Updating::new(updater, |_| {}).check(),
            super::super::Update::None
        );
        let feed = "version: 0.4.0\nfiles:\n  - url: A-0.4.0.AppImage\n    sha512: bm90IGl0\n    size: 4\n";
        let wrong = serve(vec![
            ("latest-linux.yml", feed.as_bytes().to_vec()),
            ("A-0.4.0.AppImage", b"evil".to_vec()),
        ]);
        let updater = Arc::new(AppImageUpdater::new(
            Source::Feed(wrong),
            "0.3.0",
            "x64",
            home.path().join("c"),
            home.path().join("A.AppImage"),
        ));
        let found = Updating::new(updater, |_| {}).check();
        assert!(
            matches!(&found, super::super::Update::Failed { why } if why.contains("sha512")),
            "{found:?}"
        );
        assert!(!home.path().join("c/pending/A-0.4.0.AppImage").exists());
    }
}
