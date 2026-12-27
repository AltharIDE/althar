//! How an update goes in place on each system, as electron-updater puts it there: an AppImage in place of the one that
//! runs; on a Mac the app in the release's zip, once its signature is found to be the running app's own maker's, in
//! place of the bundle that runs (Squirrel.Mac's work); on Windows the installer, run silently, which waits for Althar to
//! go and opens it again itself.
//!
//! All of it happens as Althar quits. Where the new version opens after, it waits for this process to be gone: Althar is
//! one for each profile, and a launch that found this one still there would hand itself over to it and end.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::difference::Base;
use super::feed::FeedFile;

/// The map of the file an update was last told by, and the zip a Mac was, in the updater's cache.
pub const KEPT_MAP: &str = "current.blockmap";
pub const KEPT_ZIP: &str = "update.zip";

/// How this app takes an update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installs {
    /// The AppImage that runs (`APPIMAGE`).
    AppImage { running: PathBuf },
    /// A Mac's app bundle, `Althar.app`, that runs.
    App { running: PathBuf },
    /// Windows' installer.
    Setup,
}

impl Installs {
    /// How the app that runs updates itself; none where it doesn't: a build from source, a deb or an rpm.
    pub fn here(packaged: bool, appimage: Option<String>) -> Option<Installs> {
        if !packaged {
            return None;
        }
        if cfg!(windows) {
            Some(Installs::Setup)
        } else if cfg!(target_os = "macos") {
            bundle_of(&std::env::current_exe().ok()?).map(|running| Installs::App { running })
        } else {
            appimage
                .filter(|path| !path.is_empty())
                .map(|path| Installs::AppImage {
                    running: path.into(),
                })
        }
    }

    /// The platform, as the feed's file is named for it.
    pub fn platform(&self) -> &'static str {
        match self {
            Installs::AppImage { .. } => "linux",
            Installs::App { .. } => "darwin",
            Installs::Setup => "win32",
        }
    }

    /// The file here an update's difference is told from, in the updater's cache or the app itself, as electron-updater
    /// has it: the AppImage that runs, the installer Windows was last installed by, which it leaves there itself, and the
    /// zip a Mac was last updated from.
    pub fn base(&self, cache: &Path) -> Base {
        let kept = |name: &str| Base::Beside {
            file: cache.join(name),
            map: cache.join(KEPT_MAP),
        };
        match self {
            Installs::AppImage { running } => Base::Within(running.clone()),
            Installs::App { .. } => kept(KEPT_ZIP),
            Installs::Setup => kept("installer.exe"),
        }
    }

    /// The file of the release this takes, for the processor.
    pub fn file_of<'a>(&self, files: &'a [FeedFile], arch: &str) -> Result<&'a FeedFile, String> {
        let ending = |end: &'static str| files.iter().filter(move |file| file.url.ends_with(end));
        match self {
            Installs::AppImage { .. } => ending(".AppImage")
                .next()
                .ok_or_else(|| "The update has no AppImage".to_owned()),
            // Each Mac's own by the processor in its name; one with none is for both.
            Installs::App { .. } => {
                let arm = |file: &&FeedFile| file.url.contains("arm64");
                ending(".zip")
                    .find(|file| arm(file) == (arch == "arm64"))
                    .or_else(|| ending(".zip").find(|file| !arm(file)))
                    .ok_or_else(|| "The update has no zip for this Mac".to_owned())
            }
            Installs::Setup => ending(".exe")
                .next()
                .ok_or_else(|| "The update has no installer".to_owned()),
        }
    }

    /// Whether an update can go in where this app is; why not, where it can't: asked before one is fetched.
    pub fn can(&self) -> Result<(), String> {
        match self {
            // macOS runs an app opened where it was downloaded from a read-only copy of it, as it does one on a disk
            // image: nothing there can be replaced.
            Installs::App { running } => {
                let folder = running.parent().unwrap_or(Path::new("/"));
                let from_a_copy =
                    (running.components()).any(|part| part.as_os_str() == "AppTranslocation");
                // One in a folder that isn't this account's to change goes in by an administrator's password.
                match !from_a_copy && (takes_files(folder) || asks_a_password(folder)) {
                    true => Ok(()),
                    false => Err(format!(
                        "Althar can’t update itself in {}. Move it to Applications and open it from there.",
                        folder.display()
                    )),
                }
            }
            // Said before it comes down, rather than each time Althar quits.
            Installs::AppImage { running } => {
                let folder = running.parent().unwrap_or(Path::new("/"));
                match takes_files(folder) {
                    true => Ok(()),
                    false => Err(format!(
                        "Althar can’t update itself in {}. Move it to a folder of yours and open it from there.",
                        folder.display()
                    )),
                }
            }
            Installs::Setup => Ok(()),
        }
    }

    /// Whether an update goes in only by an administrator's password: on a Mac, where the app isn't this account's.
    pub fn asks(&self) -> bool {
        matches!(self, Installs::App { running } if !is_ours(running))
    }

    /// Makes what was downloaded ready to go in, and checks it: what goes in.
    pub fn ready(&self, downloaded: &Path, version: &str) -> Result<PathBuf, String> {
        match self {
            Installs::AppImage { .. } | Installs::Setup => Ok(downloaded.to_owned()),
            Installs::App { running } => unpack(downloaded, running, version),
        }
    }

    /// Puts what is ready in place; opened after, where `opens`: the version there was, where the new one couldn't go in, as
    /// who asked for a restart is left with Althar open either way.
    pub fn put_in_place(&self, ready: &Path, opens: bool) -> Result<(), String> {
        let put = self.put(ready, opens);
        match (put, opens) {
            (Err(why), true) => Err(match self.open_again() {
                Ok(()) => why,
                Err(unopened) => format!("{why}; and Althar couldn't be opened again: {unopened}"),
            }),
            (put, _) => put,
        }
    }

    /// Opens the Althar that is there once this one has gone.
    fn open_again(&self) -> Result<(), String> {
        match self {
            Installs::AppImage { running } => after_this(running, &[], &[]),
            Installs::App { running } => after_this(Path::new("/usr/bin/open"), &[running], &[]),
            // It waits for this one's lock itself.
            Installs::Setup => std::env::current_exe()
                .and_then(|program| Command::new(program).stdin(Stdio::null()).spawn())
                .map(drop)
                .map_err(said),
        }
    }

    fn put(&self, ready: &Path, opens: bool) -> Result<(), String> {
        match self {
            Installs::AppImage { running } => install_appimage(running, ready, opens).map(drop),
            Installs::App { running } => {
                // It was unpacked hours ago, maybe, where any program of the person's may write: what goes in is what was
                // checked, as Squirrel.Mac asks again as it installs.
                #[cfg(target_os = "macos")]
                signed_as(ready, running)?;
                if is_ours(running) {
                    replace(running, ready)?;
                } else if opens {
                    // The version there is comes back where the person thought better of the password.
                    replace_as_administrator(running, ready, None)?;
                } else {
                    // A password is asked for only where the person asked for the update, never of one who only quits.
                    return Ok(());
                }
                match opens {
                    true => self.open_again(),
                    false => Ok(()),
                }
            }
            Installs::Setup => {
                Command::new(ready)
                    .args(setup_arguments(opens))
                    .spawn()
                    .map_err(said)?;
                Ok(())
            }
        }
    }
}

/// Whether something can be put in a folder.
fn takes_files(folder: &Path) -> bool {
    let probe = folder.join(format!(".althar-{}", std::process::id()));
    fs::create_dir(&probe)
        .and_then(|()| fs::remove_dir(&probe))
        .is_ok()
}

/// Whether a folder this account can't change is one an administrator can: not one on a disk image, which nobody can.
fn asks_a_password(folder: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        let Ok(folder) = std::ffi::CString::new(folder.as_os_str().as_bytes()) else {
            return false;
        };
        let mut disk = std::mem::MaybeUninit::<libc::statfs>::zeroed();
        // SAFETY: a path ended by a nul, and room for what is said of its disk, which is read only where the call filled it.
        unsafe {
            libc::statfs(folder.as_ptr(), disk.as_mut_ptr()) == 0
                && disk.assume_init().f_flags & libc::MNT_RDONLY as u32 == 0
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = folder;
        false
    }
}

fn said(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// What the installer is run with, as electron-updater runs it: as an update, silently, opening Althar once it is in
/// where the person asked for that.
fn setup_arguments(opens: bool) -> Vec<&'static str> {
    let mut arguments = vec!["--updated", "/S"];
    if opens {
        arguments.push("--force-run");
    }
    arguments
}

/// Runs a program once this process has gone, on its own: the new version, which must not find this one still here.
fn after_this(program: &Path, arguments: &[&Path], env: &[(&str, &str)]) -> Result<(), String> {
    let mut waits = Command::new("/bin/sh");
    waits
        .arg("-c")
        .arg("while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; shift; exec \"$@\"")
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(program)
        .args(arguments)
        .envs(env.iter().copied())
        .stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group, so what ends this one's, a terminal's Ctrl+C among them, leaves it.
        waits.process_group(0);
    }
    waits.spawn().map(drop).map_err(said)
}

// ---- a Mac's app ---------------------------------------------------------------------------------------------------

/// The bundle a program is in: `Althar.app` of `Althar.app/Contents/MacOS/Althar`.
fn bundle_of(program: &Path) -> Option<PathBuf> {
    let contents = program.parent()?.parent()?;
    let bundle = contents.parent()?;
    (contents.file_name()? == "Contents" && bundle.extension()? == "app").then(|| bundle.to_owned())
}

/// What a command of the system's says, where it succeeds.
fn asked(program: &str, arguments: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(said)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

/// The requirement a signature names its app by, out of what `codesign -d -r-` says: `designated => …`, behind a `# `
/// where the signature leaves it to be worked out.
fn requirement_in(said: &str) -> Option<String> {
    said.lines().find_map(|line| {
        line.trim_start_matches("# ")
            .strip_prefix("designated => ")
            .map(str::to_owned)
    })
}

/// The app in a release's zip, unpacked beside it, once it is found to be what it says: the version the feed named, and
/// signed whole by whoever signed the app that runs, by that app's own requirement, as Squirrel.Mac asks.
fn unpack(zip: &Path, running: &Path, version: &str) -> Result<PathBuf, String> {
    let folder = zip.with_extension("");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).map_err(said)?;
    asked(
        "/usr/bin/ditto",
        &["-x".as_ref(), "-k".as_ref(), zip.as_ref(), folder.as_ref()],
    )?;
    let app = fs::read_dir(&folder)
        .map_err(said)?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|end| end == "app"))
        .ok_or_else(|| "The update holds no app".to_owned())?;
    let checked = signed_as(&app, running).and_then(|()| {
        let holds = asked(
            "/usr/bin/plutil",
            &[
                "-extract".as_ref(),
                "CFBundleShortVersionString".as_ref(),
                "raw".as_ref(),
                app.join("Contents/Info.plist").as_ref(),
            ],
        )?;
        if holds == version {
            Ok(())
        } else {
            Err(format!("The update is Althar {holds}, not {version}"))
        }
    });
    if let Err(why) = checked {
        let _ = fs::remove_dir_all(&folder);
        return Err(why);
    }
    Ok(app)
}

/// What an app must be signed by to be the running one's own maker's.
fn requirement_of(running: &Path) -> Result<String, String> {
    asked(
        "/usr/bin/codesign",
        &["-d".as_ref(), "-r-".as_ref(), running.as_ref()],
    )
    .ok()
    .and_then(|said| requirement_in(&said))
    .ok_or_else(|| "Could not get code signature for running application".to_owned())
}

fn signed_as(app: &Path, running: &Path) -> Result<(), String> {
    let requirement = requirement_of(running)?;
    asked(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            format!("-R={requirement}").as_ref(),
            app.as_ref(),
        ],
    )
    .map(drop)
    .map_err(|why| format!("Code signature did not pass validation: {why}"))
}

/// Puts `new` where `running` is: brought beside it first, so the two only change names, and the old one put back where
/// the new one can't take its name.
fn replace(running: &Path, new: &Path) -> Result<(), String> {
    let name = running
        .file_name()
        .ok_or_else(|| "Althar's bundle has no name".to_owned())?
        .to_string_lossy()
        .into_owned();
    let (coming, going) = (
        running.with_file_name(format!(".{name}.new")),
        running.with_file_name(format!(".{name}.old")),
    );
    for left in [&coming, &going] {
        let _ = fs::remove_dir_all(left);
    }
    // Moved where it is on the same disk, else copied, links and all.
    if fs::rename(new, &coming).is_err() {
        asked("/usr/bin/ditto", &[new.as_ref(), coming.as_ref()])?;
    }
    // The two change places at once, where the disk can: there is an Althar here whenever the power goes.
    if swapped(&coming, running) {
        let _ = fs::remove_dir_all(&coming);
        return Ok(());
    }
    fs::rename(running, &going).map_err(said)?;
    if let Err(error) = fs::rename(&coming, running) {
        let _ = fs::rename(&going, running);
        return Err(said(error));
    }
    let _ = fs::remove_dir_all(&going);
    Ok(())
}

/// Whether the bundle is this account's to replace: its folder, and what is in it, which another's would leave behind.
fn is_ours(running: &Path) -> bool {
    takes_files(running.parent().unwrap_or(Path::new("/")))
        && takes_files(&running.join("Contents"))
}

/// What root does to put the new bundle (`$2`) where the one that runs (`$1`) is, once it is signed by its requirement (`$3`):
/// checked again as a copy nobody else can reach, since what was unpacked is where any program of the person's may write. It
/// is given to whoever the old one is, and the old one goes back where the new can't take its place.
const AS_ROOT: &str = r#"set -e
room=$(/usr/bin/mktemp -d "$(/usr/bin/dirname "$1")/.althar.XXXXXX")
trap '/bin/rm -rf "$room"' EXIT
/usr/bin/ditto "$2" "$room/new.app"
/usr/bin/codesign --verify --deep --strict "-R=$3" "$room/new.app"
/usr/sbin/chown -R "$(/usr/bin/stat -f %u:%g "$1")" "$room/new.app"
/bin/mv "$1" "$room/old.app"
/bin/mv "$room/new.app" "$1" || { /bin/mv "$room/old.app" "$1"; exit 1; }"#;

/// AppleScript that runs `/bin/sh -c` with its arguments as root, the system asking an administrator's name and password with
/// the first of them; or, where the last two are given, with those.
const ASKS: &str = r#"on run argv
  set toRun to "/bin/sh -c"
  repeat with one in items 4 thru -1 of argv
    set toRun to toRun & " " & quoted form of one
  end repeat
  if item 2 of argv is "" then
    do shell script toRun with prompt (item 1 of argv) with administrator privileges
  else
    do shell script toRun user name (item 2 of argv) password (item 3 of argv) with administrator privileges
  end if
end run"#;

/// Puts `new` where `running` is, in a folder that isn't this account's to change, as Squirrel.Mac did by a helper of
/// root's: the system asks an administrator's password, or takes `as_who`'s, name and password, in a test.
fn replace_as_administrator(
    running: &Path,
    new: &Path,
    as_who: Option<(&str, &str)>,
) -> Result<(), String> {
    let requirement = requirement_of(running)?;
    let (name, password) = as_who.unwrap_or_default();
    asked(
        "/usr/bin/osascript",
        &[
            "-e".as_ref(),
            ASKS.as_ref(),
            (althar_words::words().main.app.updates.password).as_ref(),
            name.as_ref(),
            password.as_ref(),
            AS_ROOT.as_ref(),
            "sh".as_ref(),
            running.as_ref(),
            new.as_ref(),
            requirement.as_ref(),
        ],
    )
    .map(drop)
}

/// Has two on one disk change names in one step (`renamex_np`); false where nothing changed.
#[cfg(target_os = "macos")]
fn swapped(one: &Path, other: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt as _;
    let named = |path: &Path| std::ffi::CString::new(path.as_os_str().as_bytes());
    let (Ok(one), Ok(other)) = (named(one), named(other)) else {
        return false;
    };
    // SAFETY: two paths ended by a nul, which outlive the call.
    unsafe { libc::renamex_np(one.as_ptr(), other.as_ptr(), libc::RENAME_SWAP) == 0 }
}

#[cfg(not(target_os = "macos"))]
fn swapped(_: &Path, _: &Path) -> bool {
    false
}

// ---- an AppImage ---------------------------------------------------------------------------------------------------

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

/// Gives a file another's place in one step, so that one of the two is there however it ends: a full disk, a folder that takes
/// nothing, the power gone. From another disk it is brought beside it first, whole. (electron-updater removes the old one
/// before it moves the new.)
fn take_place(new: &Path, place: &Path) -> io::Result<()> {
    if fs::rename(new, place).is_ok() {
        return Ok(());
    }
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    let coming = place.with_file_name(format!(".{name}.new"));
    let brought = fs::copy(new, &coming)
        // On the disk before it has the name: else, the power gone, the name could be of an empty file.
        .and_then(|_| fs::File::open(&coming)?.sync_all())
        .and_then(|()| fs::rename(&coming, place));
    if brought.is_err() {
        let _ = fs::remove_file(&coming);
        return brought;
    }
    let _ = fs::remove_file(new);
    Ok(())
}

/// Puts the AppImage downloaded in place of the one that runs, as electron-updater's AppImageUpdater does: the new one put
/// where it goes, then run to integrate itself, `APPIMAGE_SILENT_INSTALL` set; opened as
/// the new version where `run_after`, else run to install alone and waited for, as long as `INTEGRATES`. Where it went.
pub fn install_appimage(
    running: &Path,
    downloaded: &Path,
    run_after: bool,
) -> Result<PathBuf, String> {
    install_appimage_within(INTEGRATES, running, downloaded, run_after)
}

/// How long Althar, quitting, waits for the new AppImage to have integrated itself: it is in place by then, so one that
/// never ends only kept Althar from ending.
const INTEGRATES: Duration = Duration::from_secs(30);

fn install_appimage_within(
    limit: Duration,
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
    let destination = destination_of(running, downloaded);
    take_place(downloaded, &destination).map_err(said)?;
    if destination != running {
        // The one before, under its own version's name.
        let _ = fs::remove_file(running);
    }
    if run_after {
        after_this(&destination, &[], &[("APPIMAGE_SILENT_INSTALL", "true")])?;
    } else {
        let mut integrates = Command::new(&destination)
            .env("APPIMAGE_SILENT_INSTALL", "true")
            .env("APPIMAGE_EXIT_AFTER_INSTALL", "true")
            .spawn()
            .map_err(said)?;
        let by = Instant::now() + limit;
        while integrates.try_wait().map_err(said)?.is_none() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<FeedFile> {
        names
            .iter()
            .map(|name| FeedFile {
                url: (*name).to_owned(),
                ..FeedFile::default()
            })
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_stays_whole_where_the_new_one_cant_take_its_place() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let apps = home.path().join("Apps");
        fs::create_dir(&apps).unwrap();
        let running = apps.join("Althar.AppImage");
        fs::write(&running, "old").unwrap();
        // Gone from the cache, as one a full disk never let down.
        let gone = home.path().join("Althar-0.4.0.AppImage");
        assert!(install_appimage(&running, &gone, false).is_err());
        assert_eq!(fs::read_to_string(&running).unwrap(), "old");
        assert_eq!(fs::read_dir(&apps).unwrap().count(), 1, "nothing left over");
        // A name with a version gives way to the new one's.
        let versioned = apps.join("Althar-0.3.0.AppImage");
        fs::rename(&running, &versioned).unwrap();
        fs::write(&gone, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&gone, fs::Permissions::from_mode(0o755)).unwrap();
        let now = install_appimage(&versioned, &gone, false).unwrap();
        assert_eq!(now, apps.join("Althar-0.4.0.AppImage"));
        assert!(!versioned.exists() && now.exists());
    }

    #[cfg(unix)]
    #[test]
    fn an_appimage_that_never_ends_doesnt_keep_althar_from_quitting() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = tempfile::tempdir().unwrap();
        let running = home.path().join("Althar.AppImage");
        fs::write(&running, "old").unwrap();
        let new = home.path().join("Althar-0.4.0.AppImage");
        fs::write(&new, "#!/bin/sh\nexec sleep 20\n").unwrap();
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).unwrap();
        let from = Instant::now();
        let limit = Duration::from_millis(200);
        install_appimage_within(limit, &running, &new, false).unwrap();
        assert!(from.elapsed() < Duration::from_secs(10));
        assert!(fs::read_to_string(&running).unwrap().contains("sleep"));
    }

    #[cfg(unix)]
    #[test]
    fn a_restart_into_an_update_that_cant_go_in_opens_the_version_there_is() {
        let home = tempfile::tempdir().unwrap();
        let running = home.path().join("Althar.AppImage");
        fs::write(&running, "#!/bin/sh\n").unwrap();
        let installs = Installs::AppImage {
            running: running.clone(),
        };
        // What waits for this process to go before it opens the app there.
        let waits = || {
            let found = Command::new("pgrep").arg("-f").arg(&running).output();
            String::from_utf8(found.unwrap().stdout).unwrap()
        };
        let gone = home.path().join("gone/Althar-0.4.0.AppImage");
        assert!(installs.put_in_place(&gone, false).is_err());
        assert_eq!(waits(), "", "one who quits stays quit");
        assert!(installs.put_in_place(&gone, true).is_err());
        let waiting = waits();
        for one in waiting.split_whitespace() {
            let _ = Command::new("kill").arg(one).status();
        }
        assert!(!waiting.is_empty());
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
    }

    #[test]
    fn takes_each_system_s_file_and_a_mac_its_own_processor_s() {
        let app = Installs::App {
            running: "/Applications/Althar.app".into(),
        };
        let mac = files(&[
            "Althar-1.0.0-arm64.dmg",
            "Althar-1.0.0-arm64-mac.zip",
            "Althar-1.0.0-x64-mac.zip",
        ]);
        assert_eq!(app.file_of(&mac, "arm64").unwrap().url, mac[1].url);
        assert_eq!(app.file_of(&mac, "x64").unwrap().url, mac[2].url);
        // An arm64 app doesn't run on Intel; one with no processor in its name is for both.
        assert!(app.file_of(&mac[..2], "x64").is_err());
        let both = files(&["Althar-1.0.0-mac.zip"]);
        assert_eq!(app.file_of(&both, "arm64").unwrap().url, both[0].url);
        let windows = files(&["Althar-1.0.0-x64-setup.exe"]);
        assert_eq!(
            Installs::Setup.file_of(&windows, "x64").unwrap().url,
            windows[0].url
        );
        assert!(Installs::Setup.file_of(&mac, "x64").is_err());
    }

    #[test]
    fn runs_windows_installer_as_an_update_and_opens_althar_only_as_asked() {
        assert_eq!(setup_arguments(false), ["--updated", "/S"]);
        assert_eq!(setup_arguments(true), ["--updated", "/S", "--force-run"]);
    }

    #[test]
    fn finds_the_bundle_a_program_is_in_and_the_requirement_it_is_signed_by() {
        assert_eq!(
            bundle_of(Path::new("/Applications/Althar.app/Contents/MacOS/Althar")),
            Some("/Applications/Althar.app".into())
        );
        assert_eq!(bundle_of(Path::new("/opt/Althar/althar")), None);
        let given = "designated => anchor apple generic and identifier \"dev.althar.app\"";
        let wanted = Some("anchor apple generic and identifier \"dev.althar.app\"".to_owned());
        assert_eq!(requirement_in(given), wanted);
        assert_eq!(requirement_in(&format!("# {given}\n")), wanted);
        assert_eq!(requirement_in("Executable=/a"), None);
    }

    #[cfg(unix)]
    #[test]
    fn puts_the_new_bundle_in_the_old_one_s_place_leaving_nothing_beside_it() {
        let home = tempfile::tempdir().unwrap();
        let running = home.path().join("apps/Althar.app");
        let new = home.path().join("cache/Althar.app");
        for (app, version) in [(&running, "old"), (&new, "new")] {
            fs::create_dir_all(app.join("Contents")).unwrap();
            fs::write(app.join("Contents/version"), version).unwrap();
        }
        let installs = Installs::App {
            running: running.clone(),
        };
        installs.can().unwrap();
        // One nobody signed goes no further on a Mac.
        if cfg!(target_os = "macos") {
            assert!(installs.put_in_place(&new, false).is_err());
        }
        replace(&running, &new).unwrap();
        assert_eq!(
            fs::read_to_string(running.join("Contents/version")).unwrap(),
            "new"
        );
        let beside: Vec<_> = fs::read_dir(home.path().join("apps")).unwrap().collect();
        assert_eq!(beside.len(), 1);
        // A copy macOS runs from elsewhere can't be replaced.
        let translocated = Installs::App {
            running: "/private/var/folders/x/AppTranslocation/y/d/Althar.app".into(),
        };
        assert!(translocated.can().is_err());
    }

    /// On a Mac whose account may use sudo, which makes an administrator of the test's own and takes it away again.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "makes an administrator's account on this Mac"]
    fn an_app_in_a_folder_that_isnt_ours_goes_in_by_an_administrators_password() {
        let sudo = |words: &[&str]| {
            let done = Command::new("/usr/bin/sudo").arg("-n").args(words).output();
            let done = done.unwrap();
            assert!(done.status.success(), "{words:?}: {done:?}");
        };
        let home = tempfile::tempdir().unwrap();
        // A space and a quote, as a person may name a folder.
        let apps = home.path().join("Everyone's Apps");
        let running = apps.join("Althar.app");
        let new = home.path().join("cache/Althar.app");
        let make = |app: &Path, version: &str, identifier: &str| {
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            fs::copy("/usr/bin/true", app.join("Contents/MacOS/Althar")).unwrap();
            let plist = format!(
                "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Althar</string><key>CFBundleIdentifier</key><string>{identifier}</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
            );
            fs::write(app.join("Contents/Info.plist"), plist).unwrap();
            let requirement = format!("-r=designated => identifier \"{identifier}\"");
            let signs = ["--force", "--sign", "-", requirement.as_str()].map(std::ffi::OsStr::new);
            asked("/usr/bin/codesign", &[&signs[..], &[app.as_ref()]].concat()).unwrap();
        };
        let version = || fs::read_to_string(running.join("Contents/Info.plist")).unwrap();
        make(&running, "1.0.0", "dev.althar.tried");
        make(&new, "2.0.0", "dev.althar.tried");
        sudo(&["chown", "-R", "root:wheel", apps.to_str().unwrap()]);
        let installs = Installs::App {
            running: running.clone(),
        };
        // It may be updated, and nothing is asked of one who only quits.
        installs.can().unwrap();
        assert!(!is_ours(&running));
        installs.put_in_place(&new, false).unwrap();
        assert!(version().contains("1.0.0"));

        let (who, word) = ("altharadmin", "tried-by-althar-1");
        sudo(&["sysadminctl", "-addUser", who, "-password", word, "-admin"]);
        let wrong = replace_as_administrator(&running, &new, Some((who, "not-it")));
        let as_who = Some((who, word));
        // One that isn't its maker's goes no further, though root is asked.
        let others = home.path().join("other/Althar.app");
        make(&others, "3.0.0", "com.example.other");
        let foreign = replace_as_administrator(&running, &others, as_who);
        let before = version();
        let put = replace_as_administrator(&running, &new, as_who);
        sudo(&["sysadminctl", "-deleteUser", who]);
        assert!(wrong.is_err() && foreign.is_err(), "{wrong:?} {foreign:?}");
        assert!(before.contains("1.0.0"));
        put.unwrap();
        assert!(version().contains("2.0.0"));
        signed_as(&running, &new).unwrap();
        let owner = std::os::unix::fs::MetadataExt::uid(&fs::metadata(&running).unwrap());
        assert_eq!(owner, 0, "it is whose the old one was");
        assert_eq!(fs::read_dir(&apps).unwrap().count(), 1, "nothing left over");
        sudo(&["rm", "-rf", apps.to_str().unwrap()]);
    }

    #[cfg(unix)]
    #[test]
    fn opens_the_new_version_only_once_this_one_has_gone() {
        let home = tempfile::tempdir().unwrap();
        let opened = home.path().join("opened");
        after_this(Path::new("/usr/bin/touch"), &[&opened], &[]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(!opened.exists(), "opened while this process is here");
    }
}
