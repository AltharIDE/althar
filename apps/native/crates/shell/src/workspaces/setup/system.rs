//! What a setup needs of the computer, as `setup.ts`'s `SetupSystem` says it, and the computer as it is (`nativeSetupSystem`):
//! OpenSSH's programs beside the ssh the app reaches workspaces with, wsl.exe on Windows, the network, and the profile's
//! files. A setup is given a [`SetupSystem`] so a test fakes each of them; none of the setup's own logic touches the
//! system but through it.
//!
//! Every method blocks, and a setup calls them on a thread of its own, never the window's. Not as in the TS: a promise's
//! rejection is a `Result`, an `AbortSignal` is a [`Cancel`], and the scratch folder is made and taken away by two calls
//! rather than a closure that removes it. Not ported: `canSetUp` (the Flatpak check, which the shell's own caller makes
//! where it decides whether to offer setting up) and `runProgram`, which is [`run_program`] already.

use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use althar_contract::transport::ssh::SshTarget;
use althar_contract::transport::wsl::{wsl_environment, wsl_program};
use althar_words::words;
use ring::digest::{Context, SHA256};

use crate::net;
use crate::workspaces::release::{HostRelease, ReleaseProblem};
use crate::workspaces::run::{Cancel, Ran, RunOptions, run_program};
use crate::workspaces::wsl::keeper::WslKeepers;

/// One of OpenSSH's programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Ssh,
    SshKeyscan,
    SshAdd,
    Sftp,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::Ssh => "ssh",
            Program::SshKeyscan => "ssh-keyscan",
            Program::SshAdd => "ssh-add",
            Program::Sftp => "sftp",
        }
    }
}

/// What a setup asks of the computer.
pub trait SetupSystem: Send + Sync {
    /// Runs one of OpenSSH's programs.
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran;
    /// The release to install, found and authenticated, for this architecture.
    fn release(&self, arch: &str, cancel: &Cancel) -> Result<HostRelease, ReleaseProblem>;
    /// The release's archive, fetched here into `to` and checked against its digest; `progress` is told the bytes so far.
    fn fetch_archive(
        &self,
        release: &HostRelease,
        to: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &Cancel,
    ) -> Result<(), String>;
    fn read_file(&self, path: &Path) -> Option<String>;
    /// Writes a file, or takes it away where `text` is none.
    fn write_file(&self, path: &Path, text: Option<&str>) -> Result<(), String>;
    fn append_file(&self, path: &Path, text: &str) -> Result<(), String>;
    /// Waits `time`; false where it was called off meanwhile.
    fn wait(&self, time: Duration, cancel: &Cancel) -> bool;
    /// The profile's folder, where the setup keeps itself.
    fn home(&self) -> PathBuf;
    /// A new folder only this user can open, for one attempt's archive; [`SetupSystem::remove_scratch`] takes it and all
    /// in it away.
    fn scratch(&self) -> Result<PathBuf, String>;
    fn remove_scratch(&self, path: &Path);
    /// Whether wsl.exe is there: Windows only.
    fn has_wsl(&self) -> bool {
        false
    }
    /// wsl.exe, by its arguments, for a setup in a distro; only where [`SetupSystem::has_wsl`].
    fn wsl(&self, _args: &[String], _options: RunOptions<'_>) -> Ran {
        Ran {
            code: Some(255),
            ..Ran::default()
        }
    }
    /// Keeps a distro running while Althar is open, from the setup's start: WSL stops one as its last process ends.
    fn keep(&self, _distro: &str) {}
    /// Lets a distro go, its keeper stopped: before Althar stops the distro itself, so the next keep starts a new one.
    fn let_go(&self, _distro: &str) {}
    /// Makes the person's window the owner of the workspace set up over SSH, once it answers and before the window
    /// connects (`owner`): its service stops a moment for it. It never fails.
    fn claim(&self, _target: &SshTarget, _workspace_id: &str, _cancel: &Cancel) {}
}

/// Finds the release, as the shell's own caller does.
pub type FindRelease =
    Box<dyn Fn(&str, &Cancel) -> Result<HostRelease, ReleaseProblem> + Send + Sync>;
/// Makes the window the owner of a workspace.
pub type Claim = Box<dyn Fn(&SshTarget, &str, &Cancel) + Send + Sync>;

/// The computer as it is.
pub struct NativeSetup {
    profile: PathBuf,
    tools: PathBuf,
    find: FindRelease,
    claim: Option<Claim>,
    keepers: Option<Arc<WslKeepers>>,
}

impl NativeSetup {
    /// `own` is the folder whose OpenSSH stands in for the system's, in a build from source.
    pub fn new(
        profile: PathBuf,
        find: FindRelease,
        own: Option<PathBuf>,
        claim: Option<Claim>,
        keepers: Option<Arc<WslKeepers>>,
    ) -> NativeSetup {
        let tools = own.unwrap_or_else(|| {
            if cfg!(windows) {
                let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
                PathBuf::from(root).join("System32").join("OpenSSH")
            } else {
                PathBuf::from("/usr/bin")
            }
        });
        NativeSetup {
            profile,
            tools,
            find,
            claim,
            keepers,
        }
    }

    fn executable(&self, name: &str) -> PathBuf {
        self.tools.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        })
    }
}

impl SetupSystem for NativeSetup {
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran {
        run_program(&self.executable(program.name()), args, options)
    }

    fn release(&self, arch: &str, cancel: &Cancel) -> Result<HostRelease, ReleaseProblem> {
        (self.find)(arch, cancel)
    }

    fn fetch_archive(
        &self,
        release: &HostRelease,
        to: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &Cancel,
    ) -> Result<(), String> {
        let said = &words().main.app.setup;
        let agent = net::agent_for(&release.url, None);
        // Read on a thread of its own: calling it off, or a server gone silent, ends the download here at once, whatever
        // the connection does.
        let (arrived, arriving) = sync_channel::<Result<Vec<u8>, ()>>(8);
        let url = release.url.clone();
        std::thread::spawn(move || {
            let Ok(mut response) = agent.get(&url).call() else {
                let _ = arrived.send(Err(()));
                return;
            };
            let mut reader = response.body_mut().as_reader();
            loop {
                let mut chunk = vec![0_u8; 64 * 1024];
                let read = reader.read(&mut chunk).map_err(|_| ());
                let over = !matches!(read, Ok(read) if read > 0);
                let sent = arrived.send(read.map(|read| {
                    chunk.truncate(read);
                    chunk
                }));
                if over || sent.is_err() {
                    return;
                }
            }
        });
        let mut heard = Instant::now();
        let mut file = open_new(to).map_err(|error| error.to_string())?;
        let mut hash = Context::new(&SHA256);
        let mut bytes = 0_u64;
        let result = loop {
            if cancel.is_cancelled() {
                break Err(cancel.reason().unwrap_or_default());
            }
            let chunk = match arriving.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(chunk)) if chunk.is_empty() => break Ok(()),
                Ok(Ok(chunk)) => chunk,
                Err(RecvTimeoutError::Timeout) if heard.elapsed() < SILENT => continue,
                _ => break Err(said.download_failed.to_owned()),
            };
            heard = Instant::now();
            bytes += chunk.len() as u64;
            if bytes > release.bytes {
                break Err(said.too_large.to_owned());
            }
            hash.update(&chunk);
            progress(bytes);
            if let Err(error) = file.write_all(&chunk) {
                break Err(error.to_string());
            }
        };
        drop(file);
        let result = result.and_then(|()| {
            let digest: String = hash
                .finish()
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            if bytes != release.bytes || digest != release.sha256 {
                Err(said.wrong_digest.to_owned())
            } else {
                Ok(())
            }
        });
        if result.is_err() {
            let _ = fs::remove_file(to);
        }
        result
    }

    fn read_file(&self, path: &Path) -> Option<String> {
        // A byte that isn't UTF-8 (an old known_hosts comment) loses that letter, never the file, as Node reads it.
        fs::read(path)
            .ok()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    }

    fn write_file(&self, path: &Path, text: Option<&str>) -> Result<(), String> {
        let Some(text) = text else {
            return match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(error.to_string())
                }
                _ => Ok(()),
            };
        };
        let mut temporary = path.as_os_str().to_owned();
        temporary.push(format!(".{}.tmp", std::process::id()));
        let temporary = PathBuf::from(temporary);
        let write = || -> std::io::Result<()> {
            let mut file = open_options(true).open(&temporary)?;
            file.write_all(text.as_bytes())?;
            drop(file);
            fs::rename(&temporary, path)
        };
        write().map_err(|error| {
            let _ = fs::remove_file(&temporary);
            error.to_string()
        })
    }

    fn append_file(&self, path: &Path, text: &str) -> Result<(), String> {
        let append = || -> std::io::Result<()> {
            if let Some(folder) = path.parent() {
                make_folder(folder)?;
            }
            let mut file = open_options(false).open(path)?;
            file.write_all(text.as_bytes())
        };
        append().map_err(|error| error.to_string())
    }

    fn wait(&self, time: Duration, cancel: &Cancel) -> bool {
        !cancel.wait(time)
    }

    fn home(&self) -> PathBuf {
        self.profile.clone()
    }

    fn scratch(&self) -> Result<PathBuf, String> {
        // Made new, and only this user's (0700): no file of another's is there to follow or truncate.
        let path =
            std::env::temp_dir().join(format!("althar-host-{}", uuid::Uuid::new_v4().simple()));
        make_private_folder(&path).map_err(|error| error.to_string())?;
        Ok(path)
    }

    fn remove_scratch(&self, path: &Path) {
        let _ = fs::remove_dir_all(path);
    }

    fn has_wsl(&self) -> bool {
        cfg!(windows)
    }

    fn wsl(&self, args: &[String], mut options: RunOptions<'_>) -> Ran {
        let environment = wsl_environment(&althar_contract::transport::ssh::process_environment());
        let program = wsl_program(None, &environment);
        options.environment = Some(environment);
        run_program(&program, args, options)
    }

    fn keep(&self, distro: &str) {
        if let Some(keepers) = &self.keepers {
            keepers.keep(distro);
        }
    }

    fn let_go(&self, distro: &str) {
        if let Some(keepers) = &self.keepers {
            keepers.release(distro);
        }
    }

    fn claim(&self, target: &SshTarget, workspace_id: &str, cancel: &Cancel) {
        if let Some(claim) = &self.claim {
            claim(target, workspace_id, cancel);
        }
    }
}

/// How long a download may say nothing before it's given up, as Node's `fetch` gives a body.
const SILENT: Duration = Duration::from_secs(300);

fn open_options(truncate: bool) -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    if truncate {
        options.write(true).create(true).truncate(true);
    } else {
        options.append(true).create(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
}

/// A file made new, 0600: `wx`.
fn open_new(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

fn make_folder(path: &Path) -> std::io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        folder.mode(0o700);
    }
    folder.create(path)
}

fn make_private_folder(path: &Path) -> std::io::Result<()> {
    let folder = fs::DirBuilder::new();
    #[cfg(unix)]
    let folder = {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut folder = folder;
        folder.mode(0o700);
        folder
    };
    folder.create(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn setup(profile: &Path) -> NativeSetup {
        NativeSetup::new(
            profile.to_owned(),
            Box::new(|_, _| Err(ReleaseProblem::NoRelease)),
            None,
            None,
            None,
        )
    }

    #[test]
    fn a_file_with_a_byte_that_is_not_utf_8_is_read_all_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("known_hosts");
        fs::write(&path, b"box ssh-ed25519 AAAA caf\xe9\nother ssh-rsa BBBB\n").unwrap();
        assert_eq!(
            setup(folder.path()).read_file(&path).as_deref(),
            Some("box ssh-ed25519 AAAA caf\u{fffd}\nother ssh-rsa BBBB\n")
        );
    }

    #[test]
    fn a_download_called_off_ends_though_its_server_says_nothing_and_leaves_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/host.tar.gz", server.local_addr().unwrap());
        let held = std::thread::spawn(move || {
            let (mut end, _) = server.accept().unwrap();
            let _ = end.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nsome");
            end
        });
        let cancel = Cancel::new();
        let later = cancel.clone();
        let mut progress = move |_| later.cancel("stopped");
        let to = folder.path().join("host.tar.gz");
        let release = HostRelease {
            envelope: Vec::new(),
            key: String::new(),
            version: "0.3.0".into(),
            api_version: 1,
            storage: String::new(),
            url,
            sha256: String::new(),
            bytes: 100,
            unpacked_bytes: 100,
            base: None,
        };
        let began = Instant::now();
        let ended = setup(folder.path()).fetch_archive(&release, &to, &mut progress, &cancel);
        assert_eq!(ended, Err("stopped".to_owned()));
        assert!(began.elapsed() < Duration::from_secs(10));
        assert!(!to.exists());
        drop(held);
    }
}
