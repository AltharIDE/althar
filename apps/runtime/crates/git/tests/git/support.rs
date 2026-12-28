//! Folders, repositories and gits of their own for each test, none of which reads the config of whoever runs it.

use std::fs;
use std::io::Write as _;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use althar_git::environment::{Environment, Variables};
use althar_git::{Git, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::{SharedClock, SystemClock};
use althar_kit::machine::spawner::{self, Lanes, Spawner};
use tempfile::TempDir;

/// A folder that goes with it, by its real path: the temporary folder can be a link (macOS), which git reads through.
pub struct Folder {
    _held: TempDir,
    path: PathBuf,
}

impl Deref for Folder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

/// A new folder.
pub fn folder() -> Folder {
    folder_in(&std::env::temp_dir())
}

/// A new folder in this one.
pub fn folder_in(place: &Path) -> Folder {
    let held = tempfile::Builder::new()
        .prefix("althar-git-")
        .tempdir_in(place)
        .expect("a folder");
    let path = fs::canonicalize(held.path()).expect("its real path");
    // Windows' own form of a path, which git doesn't read, without its mark.
    let path = match path.to_str().and_then(|path| path.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    };
    Folder { _held: held, path }
}

/// This process's environment with nothing of git's in it, and no config read but a repository's own.
pub fn environment() -> Environment {
    let quiet = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    let own = std::env::vars().filter(|(name, _)| {
        let name = name.to_uppercase();
        !name.starts_with("GIT_") && !name.starts_with("SSH_") && name != "FLATPAK_ID"
    });
    Environment::of(own.chain(quiet.map(|(name, value)| (name.to_owned(), value.to_owned()))))
}

/// The environment of the tests with these over it.
pub fn environment_with<S: Into<String>>(
    over: impl IntoIterator<Item = (&'static str, S)>,
) -> Environment {
    let mut variables: Variables = environment().variables().clone();
    for (name, value) in over {
        let kept = |key: &String| cfg!(windows) && key.eq_ignore_ascii_case(name);
        variables.retain(|key, _| !kept(key));
        variables.insert(name.to_owned(), value.into());
    }
    Environment::of(variables)
}

/// What a git of a test's is made of.
pub fn parts() -> Parts {
    let clock: SharedClock = Arc::new(SystemClock);
    Parts {
        spawner: Arc::new(Lanes::new()),
        clock,
        opened: AfterOpen::immediate(),
        environment: environment(),
    }
}

/// Althar's git, as a runtime of its own has it.
pub fn althar() -> Git {
    Git::new(parts())
}

/// Althar's git in this environment.
#[cfg(unix)]
pub fn althar_in(environment: Environment) -> Git {
    Git::new(Parts {
        environment,
        ..parts()
    })
}

/// How a git the test runs itself ended.
pub fn attempt(cwd: &Path, env: &Environment, input: &[u8], args: &[&str]) -> (bool, String) {
    let mut child = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@althar.test"])
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env.variables())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git starts");
    let mut stdin = child.stdin.take().expect("its input");
    // One that reads nothing may have gone already.
    let _ = stdin.write_all(input);
    drop(stdin);
    let ended = child.wait_with_output().expect("git ends");
    let said = [ended.stdout, ended.stderr].concat();
    (
        ended.status.success(),
        String::from_utf8_lossy(&said).trim().to_owned(),
    )
}

/// Runs git in a folder as the test, with an author: its output.
pub fn git(cwd: &Path, args: &[&str]) -> String {
    git_reading(cwd, b"", args)
}

/// Runs git as the test with something to read.
pub fn git_reading(cwd: &Path, input: &[u8], args: &[&str]) -> String {
    let (worked, said) = attempt(cwd, &environment(), input, args);
    assert!(worked, "git {args:?} failed: {said}");
    said
}

/// A new repository in a folder of its own, on `main`, with one commit.
pub fn repository() -> Folder {
    repository_of("sha1")
}

/// A repository in the object format given.
pub fn repository_of(format: &str) -> Folder {
    let path = folder();
    git(
        &path,
        &[
            "init",
            "-q",
            &format!("--object-format={format}"),
            "-b",
            "main",
        ],
    );
    // A commit may start upkeep that outlives it, and holds the folder as it goes.
    git(&path, &["config", "maintenance.auto", "false"]);
    write(&path.join("README.md"), "# Meridian\n");
    git(&path, &["add", "."]);
    git(&path, &["commit", "-q", "-m", "Start"]);
    path
}

/// Writes a file, its folders with it.
pub fn write(file: &Path, text: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().expect("a folder")).expect("its folders");
    fs::write(file, text).expect("written");
}

/// The commit HEAD is on.
pub fn head(cwd: &Path) -> String {
    git(cwd, &["rev-parse", "HEAD"])
}

/// Commits a file's whole text on what is checked out: its id.
pub fn commit_text(cwd: &Path, file: &str, text: &str, message: &str) -> String {
    write(&cwd.join(file), text);
    git(cwd, &["add", file]);
    git(cwd, &["commit", "-q", "-m", message]);
    head(cwd)
}

/// Commits a file of its own name.
pub fn commit(cwd: &Path, file: &str) -> String {
    commit_text(cwd, file, &format!("{file}\n"), &format!("Write {file}"))
}

/// A path as text.
pub fn text(path: &Path) -> &str {
    path.to_str().expect("a path in UTF-8")
}

/// Writes a program anyone may run.
#[cfg(unix)]
pub fn executable(path: &Path, script: &str) -> String {
    use std::os::unix::fs::PermissionsExt as _;
    write(path, script);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("may be run");
    text(path).to_owned()
}

/// A runner that keeps each command it is given, and runs it all the same.
#[derive(Default)]
pub struct Recording {
    lanes: Lanes,
    asked: std::sync::Mutex<Vec<spawner::Command>>,
}

impl Spawner for Recording {
    fn start(&self, command: spawner::Command) -> spawner::Started {
        self.asked.lock().expect("asked").push(command.clone());
        self.lanes.start(command)
    }
}

impl Recording {
    /// The commands asked for since this was last asked.
    pub fn taken(&self) -> Vec<spawner::Command> {
        std::mem::take(&mut *self.asked.lock().expect("asked"))
    }
}

/// Althar's git in this environment, and what it runs.
pub fn recorded_in(environment: Environment) -> (Git, Arc<Recording>) {
    let recording = Arc::new(Recording::default());
    let althar = Git::new(Parts {
        spawner: recording.clone(),
        environment,
        ..parts()
    });
    (althar, recording)
}

/// A variable of a command's, as text.
pub fn variable<'a>(command: &'a spawner::Command, name: &str) -> Option<&'a str> {
    let found = command.env.iter().find(|(key, _)| key == name);
    found.and_then(|(_, value)| value.to_str())
}
