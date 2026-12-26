//! The helper as a process: how it is started on each platform, its lines read on a thread of their own, and how it is
//! stopped. What decides when is [`crate::lifetime`].
//!
//! Each platform finds CEF where the download unpacked it ([`crate::install`]):
//! - Linux: `libcef.so` is linked by the helper and found through `LD_LIBRARY_PATH`, the unpacked folder first.
//! - Windows: `libcef.dll` the same way, through `PATH` (the loader searches it last, after the helper's own folder,
//!   which holds no CEF).
//! - macOS: the helper loads `Chromium Embedded Framework.framework` by path (`ALTHAR_CEF_DIR`), as CEF's library
//!   loader does. In Althar's bundle it is an app bundle of its own among the bundle's frameworks, with one beside it
//!   for each kind of subprocess (`crates/web-helper/macos/bundles.sh`), since a program in a bundle must start its
//!   subprocesses from bundles; as cargo builds it, it is a plain program that starts itself.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use crate::protocol::{self, FromHelper, MouseKind, PageId, ToHelper};

/// How the helper is started.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The helper's program (`althar-web-helper`, beside the app's own).
    pub program: PathBuf,
    /// Where CEF was unpacked.
    pub cef: PathBuf,
    /// The root of every page's profile and CEF's own cache.
    pub cache: PathBuf,
    /// On Linux, Chromium's headless platform rather than the session's own (whose clipboard is the system's): where
    /// the session's failed to start.
    pub headless: bool,
}

impl Launch {
    /// The helper beside the running program, as the app's bundle or folder lays them out.
    pub fn beside_this(cef: PathBuf, cache: PathBuf) -> Self {
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(program_beside))
            .unwrap_or_else(|| PathBuf::from(PROGRAM));
        Self {
            program,
            cef,
            cache,
            headless: false,
        }
    }

    /// The command that starts it, with what each platform needs to find CEF.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        // Chromium hands its sandboxed processes `Path` by that very name: a shell of Unix's kind started Althar with
        // `PATH`, which they wouldn't get, nor so CEF.
        #[cfg(windows)]
        command
            .env_clear()
            .envs(std::env::vars_os().filter(|(name, _)| !name.eq_ignore_ascii_case("path")));
        command
            .env("ALTHAR_CEF_DIR", &self.cef)
            .env("ALTHAR_WEB_CACHE", &self.cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if self.headless {
            command.env("ALTHAR_WEB_PLATFORM", "headless");
        }
        if cfg!(target_os = "linux") && !reads_names(|name| std::env::var(name).ok()) {
            command.env("LC_ALL", "C.UTF-8");
        }
        let search = if cfg!(target_os = "linux") {
            Some("LD_LIBRARY_PATH")
        } else if cfg!(windows) {
            Some("Path")
        } else {
            None
        };
        if let Some(search) = search {
            let mut paths = vec![self.cef.clone()];
            if let Some(found) = std::env::var_os(search) {
                paths.extend(std::env::split_paths(&found));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                command.env(search, joined);
            }
        }
        command
    }
}

/// Whether the session's locale has every file's name, by `variable`, which gives each of the environment's: without one,
/// Chromium ends where a page is given a file whose name isn't in ASCII.
fn reads_names(variable: impl Fn(&str) -> Option<String>) -> bool {
    let locale = (["LC_ALL", "LC_CTYPE", "LANG"].into_iter())
        .find_map(|name| variable(name).filter(|locale| !locale.is_empty()))
        .unwrap_or_default()
        .to_ascii_lowercase();
    locale.contains("utf-8") || locale.contains("utf8")
}

/// Lets Windows' app containers read and run the helper and CEF: Chromium's sandbox puts the process that does a page's
/// requests in one, which can open only what says so. `Program Files` says it for all in it; a person's own folders,
/// where Althar installs and CEF is unpacked, say it of nothing. Only the program's files are said to be read, never what
/// else is beside them. Where it can't be said (a folder of an administrator's), Windows' own rules stand.
#[cfg(windows)]
fn let_containers_read(launch: &Launch) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// All app containers, and those with less than most: by their identifiers, since their names are translated.
    const CONTAINERS: [&str; 2] = ["*S-1-15-2-1", "*S-1-15-2-2"];

    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let icacls = PathBuf::from(system).join("System32").join("icacls.exe");
    let grant = |path: &std::path::Path, access: &str| {
        // A path with forward slashes would be read as options.
        let path = path.to_string_lossy().replace('/', "\\");
        let mut command = Command::new(&icacls);
        command.arg(&path).arg("/grant");
        for who in CONTAINERS {
            command.arg(format!("{who}:{access}"));
        }
        let done = (command.args(["/C", "/Q"]))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .output();
        match done {
            Ok(done) if done.status.success() => {}
            Ok(done) => eprintln!(
                "althar-web: {path} isn't readable from a sandbox: {}",
                String::from_utf8_lossy(&done.stderr).trim()
            ),
            Err(why) => eprintln!("althar-web: {path} isn't readable from a sandbox: {why}"),
        }
    };
    let library = launch.program.with_extension("dll");
    let elf = launch.program.with_file_name("chrome_elf.dll");
    for file in [&launch.program, &library, &elf] {
        if file.exists() {
            grant(file, "(RX)");
        }
    }
    grant(&launch.cef, "(OI)(CI)(RX)");
}

/// The helper's program, as cargo builds it.
const PROGRAM: &str = if cfg!(windows) {
    "althar-web-helper.exe"
} else {
    "althar-web-helper"
};

/// The helper's app bundle in Althar's own on macOS, among the bundle's frameworks, and its program in it
/// (`crates/web-helper/macos/bundles.sh` lays it out, with the bundles of its subprocesses beside it).
#[cfg(target_os = "macos")]
const BUNDLED: &str = "Frameworks/Althar Web Helper.app/Contents/MacOS/Althar Web Helper";

/// The helper for an app whose own program is in `dir`: beside it, or on macOS in its app bundle where the app is a
/// bundle itself (`Althar.app/Contents/MacOS` beside `Contents/Frameworks`). A program in a bundle must start its
/// subprocesses from bundles of their own; one in a plain folder, as cargo builds it, starts itself.
fn program_beside(dir: &std::path::Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(bundled) = dir.parent().map(|contents| contents.join(BUNDLED))
        && bundled.exists()
    {
        return bundled;
    }
    dir.join(PROGRAM)
}

/// What the log says where the helper isn't there: an app built by itself has none beside it.
fn missing(launch: &Launch) -> String {
    format!(
        "There is no {}, which draws every page. Built from the repository, `bun run app` in apps/native builds it beside the \
         app, as `cargo build --release -p althar-web-helper` does",
        launch.program.display()
    )
}

/// How long a helper asked to end has: three seconds are its pages' cookies' to be written (its `pages::ENDS`), and one more.
pub const GRACE: Duration = Duration::from_secs(4);

/// How a helper whose output ended exited: asked a few times, as it closes its output a little before it goes.
fn exited(child: &Mutex<Child>) -> Option<ExitStatus> {
    let deadline = Instant::now() + GRACE;
    loop {
        let asked = (child.lock().unwrap_or_else(|poison| poison.into_inner())).try_wait();
        match asked {
            Ok(Some(status)) => return Some(status),
            Err(_) => return None,
            Ok(None) if Instant::now() >= deadline => return None,
            Ok(None) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// A running helper.
pub struct Process {
    child: Arc<Mutex<Child>>,
    lines: Arc<Lines>,
}

/// What the helper is to be told, written on a thread of its own: one that reads nothing for a while, as while it waits for
/// the one before it to go, never holds who says it, the window's thread among them.
#[derive(Default)]
struct Lines {
    waiting: Mutex<Waiting>,
    more: Condvar,
}

#[derive(Default)]
struct Waiting {
    /// Each line, and the page whose pointer it moves, where it does no more.
    lines: VecDeque<(Option<PageId>, String)>,
    /// Nothing more is said: its input closes after what waits.
    over: bool,
}

impl Lines {
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        (self.waiting.lock()).unwrap_or_else(|poison| poison.into_inner())
    }

    /// Says a line; false where nothing more is said. A move of the pointer takes the place of the one just before it.
    fn say(&self, message: &ToHelper) -> bool {
        let moves = match message {
            ToHelper::Mouse {
                page,
                kind: MouseKind::Move,
                ..
            } => Some(*page),
            _ => None,
        };
        let line = protocol::line(message);
        let mut waiting = self.waiting();
        if waiting.over {
            return false;
        }
        match waiting.lines.back_mut() {
            Some(last) if moves.is_some() && last.0 == moves => last.1 = line,
            _ => waiting.lines.push_back((moves, line)),
        }
        self.more.notify_one();
        true
    }

    fn end(&self) {
        self.waiting().over = true;
        self.more.notify_one();
    }

    /// Writes each line in turn until nothing more is said, or the helper is gone.
    fn write(&self, mut pipe: impl Write) {
        loop {
            let line = {
                let mut waiting = self.waiting();
                loop {
                    if let Some((_, line)) = waiting.lines.pop_front() {
                        break line;
                    }
                    if waiting.over {
                        return;
                    }
                    waiting =
                        (self.more.wait(waiting)).unwrap_or_else(|poison| poison.into_inner());
                }
            };
            let written = (pipe.write_all(line.as_bytes())).and_then(|()| pipe.flush());
            if written.is_err() {
                let mut waiting = self.waiting();
                waiting.over = true;
                waiting.lines.clear();
                return;
            }
        }
    }
}

impl Process {
    /// Starts the helper; `heard` gets each of its lines as it comes, and `ended` once, when its output ends (it
    /// stopped, or crashed), with how it exited, where the system says so within a moment.
    pub fn start(
        launch: &Launch,
        heard: impl Fn(FromHelper) + Send + 'static,
        ended: impl FnOnce(Option<ExitStatus>) + Send + 'static,
    ) -> io::Result<Self> {
        if !launch.program.exists() {
            return Err(io::Error::new(io::ErrorKind::NotFound, missing(launch)));
        }
        #[cfg(windows)]
        let_containers_read(launch);
        let mut child = launch.command().spawn()?;
        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("the helper has no output"))?;
        let child = Arc::new(Mutex::new(child));
        let ending = child.clone();
        thread::Builder::new()
            .name("web-helper-lines".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    match protocol::read::<FromHelper>(&line) {
                        Ok(message) => heard(message),
                        // CEF's own logging can land on stdout; it isn't ours to read.
                        Err(_) => continue,
                    }
                }
                ended(exited(&ending));
            })?;
        let lines = Arc::<Lines>::default();
        if let Some(stdin) = stdin {
            let says = lines.clone();
            thread::Builder::new()
                .name("web-helper-says".into())
                .spawn(move || says.write(stdin))?;
        }
        Ok(Self { child, lines })
    }

    /// Sends a line, behind; false where the helper is gone.
    pub fn send(&self, message: &ToHelper) -> bool {
        self.lines.say(message)
    }

    /// Asks it to close its pages and end, and ends it if it hasn't within `grace`.
    pub fn stop(&self, grace: Duration) {
        self.send(&ToHelper::Quit);
        // Its input closed after says the same to a helper that missed the line.
        self.lines.end();
        let deadline = Instant::now() + grace;
        let mut child = self
            .child
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    /// The helper's process id, for the memory budget.
    pub fn id(&self) -> u32 {
        self.child
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .id()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop(GRACE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moves(page: PageId, x: f32) -> ToHelper {
        ToHelper::Mouse {
            page,
            kind: MouseKind::Move,
            x,
            y: 0.0,
            button: None,
            clicks: 0,
            modifiers: 0,
        }
    }

    #[test]
    fn a_pointer_s_moves_wait_as_one_and_nothing_else_is_passed_over() {
        let lines = Lines::default();
        for at in 0..1000 {
            assert!(lines.say(&moves(1, at as f32)));
        }
        lines.say(&moves(2, 1.0));
        lines.say(&ToHelper::Close { page: 1 });
        lines.say(&moves(2, 2.0));
        lines.end();
        assert!(!lines.say(&ToHelper::Quit), "nothing after its end");
        let mut written = Vec::new();
        lines.write(&mut written);
        let said: Vec<ToHelper> = (String::from_utf8(written).unwrap().lines())
            .map(|line| protocol::read(line).unwrap())
            .collect();
        assert_eq!(said.len(), 4);
        assert!(matches!(said[0], ToHelper::Mouse { page: 1, x, .. } if x == 999.0));
        assert!(matches!(said[2], ToHelper::Close { page: 1 }));
    }

    #[test]
    fn a_helper_that_is_not_there_is_named_with_what_to_build() {
        let launch = Launch {
            program: PathBuf::from("/nowhere/althar-web-helper"),
            cef: PathBuf::new(),
            cache: PathBuf::new(),
            headless: false,
        };
        let Err(said) = Process::start(&launch, |_| {}, |_| {}) else {
            panic!("nothing starts from nowhere");
        };
        assert_eq!(said.kind(), io::ErrorKind::NotFound);
        let said = said.to_string();
        assert!(said.contains("/nowhere/althar-web-helper"), "{said}");
        assert!(said.contains("bun run app"), "{said}");
    }

    #[cfg(unix)]
    #[test]
    fn a_helper_that_reads_nothing_holds_nobody_and_is_ended_all_the_same() {
        let mut child = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, lines) = (child.stdin.take().unwrap(), Arc::<Lines>::default());
        let says = lines.clone();
        thread::spawn(move || says.write(stdin));
        let process = Process {
            child: Arc::new(Mutex::new(child)),
            lines,
        };
        let (tell, told) = std::sync::mpsc::channel();
        thread::spawn(move || {
            // Far more than its pipe holds.
            for page in 0..20_000 {
                process.send(&moves(page, 1.0));
            }
            process.stop(Duration::from_millis(100));
            let ended = matches!(process.child.lock().unwrap().try_wait(), Ok(Some(_)));
            tell.send(ended).unwrap();
        });
        assert_eq!(told.recv_timeout(Duration::from_secs(20)), Ok(true));
    }

    #[test]
    fn a_locale_with_every_name_is_known_by_the_first_that_says_one() {
        let of = |set: &[(&str, &str)]| {
            reads_names(|name| {
                (set.iter().find(|(one, _)| *one == name)).map(|(_, value)| (*value).to_owned())
            })
        };
        assert!(of(&[("LANG", "hu_HU.UTF-8")]));
        assert!(of(&[("LC_ALL", ""), ("LC_CTYPE", "C.utf8"), ("LANG", "C")]));
        assert!(!of(&[("LC_ALL", "C"), ("LANG", "hu_HU.UTF-8")]));
        assert!(!of(&[]));
    }

    #[test]
    fn the_helper_finds_cef_where_it_was_unpacked() {
        let launch = Launch {
            program: "helper".into(),
            cef: "/data/web/cef".into(),
            cache: "/cache".into(),
            headless: false,
        };
        let command = launch.command();
        let env: Vec<(String, String)> = command
            .get_envs()
            .filter_map(|(key, value)| {
                Some((
                    key.to_string_lossy().into_owned(),
                    value?.to_string_lossy().into_owned(),
                ))
            })
            .collect();
        let get = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(get("ALTHAR_CEF_DIR").as_deref(), Some("/data/web/cef"));
        assert_eq!(get("ALTHAR_WEB_CACHE").as_deref(), Some("/cache"));
        #[cfg(target_os = "linux")]
        assert!(get("LD_LIBRARY_PATH").unwrap().starts_with("/data/web/cef"));
    }

    #[test]
    fn the_helper_is_beside_the_app_or_in_its_bundle_on_macos() {
        let dir = tempfile::tempdir().unwrap();
        let macos = dir.path().join("Althar.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        assert_eq!(program_beside(&macos), macos.join(PROGRAM), "development");
        #[cfg(target_os = "macos")]
        {
            let bundled = dir.path().join("Althar.app/Contents").join(BUNDLED);
            std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
            std::fs::write(&bundled, "").unwrap();
            assert_eq!(program_beside(&macos), bundled, "a package");
        }
    }

    #[cfg(unix)]
    #[test]
    fn its_lines_are_heard_and_its_end_is_said() {
        // A stand-in that says it is ready and echoes nothing: `sh` printing one line of the protocol.
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("helper");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'not ours'\necho '{\"is\":\"ready\",\"version\":\"x\"}'\nread line\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launch = Launch {
            program: script,
            cef: dir.path().into(),
            cache: dir.path().into(),
            headless: false,
        };
        let (tell, heard) = std::sync::mpsc::channel();
        let (told_end, ended) = std::sync::mpsc::channel();
        let process = Process::start(
            &launch,
            move |line| tell.send(line).unwrap(),
            move |status| told_end.send(status).unwrap(),
        )
        .unwrap();
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)).unwrap(),
            FromHelper::Ready {
                version: "x".into()
            }
        );
        process.stop(Duration::from_secs(5));
        let status = ended.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(status.is_some(), "how it exited is said");
        assert!(!process.send(&ToHelper::Quit), "gone");
    }
}
