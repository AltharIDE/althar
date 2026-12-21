//! One Althar for each profile, as Electron's `requestSingleInstanceLock` keeps it, keyed on the window's folder: the
//! first launch holds a lock there and listens; a second hands its arguments to the first, which brings its window
//! forward, and exits before it starts a runtime of its own. A lock is the system's: the first's ends with its process
//! however it ends, so one left by a crash never keeps the next out.
//!
//! On Unix the first listens on a socket in the folder. Windows' std has no Unix socket, so there the first listens on
//! a loopback port it writes in the folder with a secret of its own, which a second launch must say first (held by this
//! file's test on CI's Windows): the folder is the person's own, so only they can read the secret.

use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::fd::AsRawFd;
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::time::Duration;

/// How long a second launch waits for the first to hear it.
const HEARD_WITHIN: Duration = Duration::from_secs(5);
/// The longest path a Unix socket's address holds.
#[cfg(unix)]
const MOST_SOCKET_PATH: usize = 100;

/// Which launch this is.
pub enum Claimed {
    /// The first: each later launch's arguments come on this, in turn.
    First(async_channel::Receiver<Vec<String>>),
    /// Another holds the profile, and has its arguments.
    Second,
}

/// Claims the profile whose window keeps its things in `folder`, or hands `arguments` to the launch that holds it.
#[cfg(unix)]
pub fn claim(folder: &Path, arguments: &[String]) -> io::Result<Claimed> {
    std::fs::create_dir_all(folder)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("instance.lock"))?;
    // SAFETY: flock(2) on a descriptor this function owns.
    let locked = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    let address = socket_path(folder);
    if !locked {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EWOULDBLOCK) {
            return Err(error);
        }
        hand_over(&address, arguments)?;
        return Ok(Claimed::Second);
    }
    // Held: what a launch before this one left is gone.
    let _ = std::fs::remove_file(&address);
    let listener = UnixListener::bind(&address)?;
    let (heard, arguments) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("althar-instance".into())
        .spawn(move || {
            // The lock is held for as long as the process runs.
            let _lock = lock;
            for stream in listener.incoming().flatten() {
                if let Some(said) = read_arguments(&stream) {
                    let _ = (&stream).write_all(b"heard\n");
                    if heard.send_blocking(said).is_err() {
                        break;
                    }
                }
            }
        })?;
    Ok(Claimed::First(arguments))
}

/// Gives the launch that holds the profile this one's arguments, and waits for it to say it heard them.
#[cfg(unix)]
fn hand_over(address: &Path, arguments: &[String]) -> io::Result<()> {
    let mut stream = UnixStream::connect(address)?;
    stream.set_read_timeout(Some(HEARD_WITHIN))?;
    let mut line = serde_json::to_string(arguments)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer)?;
    if answer.trim() == "heard" {
        Ok(())
    } else {
        Err(io::Error::other(
            "the Althar already open didn't hear this launch",
        ))
    }
}

#[cfg(unix)]
fn read_arguments(stream: &UnixStream) -> Option<Vec<String>> {
    stream.set_read_timeout(Some(HEARD_WITHIN)).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Where the first launch listens: in the window's folder, or, where that path is too long for a socket's address, in
/// the system's temporary folder under a name made from it.
#[cfg(unix)]
fn socket_path(folder: &Path) -> PathBuf {
    let path = folder.join("instance.sock");
    if path.as_os_str().len() <= MOST_SOCKET_PATH {
        return path;
    }
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    folder.hash(&mut hasher);
    std::env::temp_dir().join(format!("althar-{:016x}.sock", hasher.finish()))
}

/// Windows: the lock is std's (`LockFileEx`), and the first listens on a loopback port, written with its secret in
/// `instance.port` as `port secret`.
#[cfg(windows)]
pub fn claim(folder: &Path, arguments: &[String]) -> io::Result<Claimed> {
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    std::fs::create_dir_all(folder)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("instance.lock"))?;
    let address = folder.join("instance.port");
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            let said = std::fs::read_to_string(&address)?;
            let (port, secret) = said
                .trim()
                .split_once(' ')
                .ok_or_else(|| io::Error::other("the Althar already open left no address"))?;
            let port: u16 = port.parse().map_err(io::Error::other)?;
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
            stream.set_read_timeout(Some(HEARD_WITHIN))?;
            let mut line = format!("{secret}\n{}", serde_json::to_string(arguments)?);
            line.push('\n');
            stream.write_all(line.as_bytes())?;
            let mut answer = String::new();
            BufReader::new(&stream).read_line(&mut answer)?;
            return if answer.trim() == "heard" {
                Ok(Claimed::Second)
            } else {
                Err(io::Error::other(
                    "the Althar already open didn't hear this launch",
                ))
            };
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let secret = uuid_like();
    std::fs::write(
        &address,
        format!("{} {secret}\n", listener.local_addr()?.port()),
    )?;
    let (heard, arguments) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("althar-instance".into())
        .spawn(move || {
            let _lock = lock;
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(HEARD_WITHIN));
                let mut reader = BufReader::new(&stream);
                let mut said = String::new();
                if reader.read_line(&mut said).is_err() || said.trim() != secret {
                    continue;
                }
                let mut line = String::new();
                let Some(said) = reader
                    .read_line(&mut line)
                    .ok()
                    .and_then(|_| serde_json::from_str::<Vec<String>>(&line).ok())
                else {
                    continue;
                };
                let _ = (&stream).write_all(b"heard\n");
                if heard.send_blocking(said).is_err() {
                    break;
                }
            }
        })?;
    Ok(Claimed::First(arguments))
}

/// A secret no other launch can guess: what the system's hasher is seeded with, twice, and the time.
#[cfg(windows)]
fn uuid_like() -> String {
    use std::hash::{BuildHasher, RandomState};
    let a = RandomState::new().hash_one(std::time::SystemTime::now());
    let b = RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use std::path::PathBuf;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("althar-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_second_launch_hands_its_arguments_to_the_first() {
        let folder = folder("second");
        let Claimed::First(heard) = claim(&folder, &[]).expect("claimed") else {
            panic!("the first launch holds it");
        };
        // A second launch in this process: flock(2), and Windows' LockFileEx, lock a file opened again apart, as
        // another process's would.
        let second = claim(&folder, &["althar://threads/thr_1".to_owned()]).expect("handed over");
        assert!(matches!(second, Claimed::Second));
        assert_eq!(
            heard.recv_blocking().expect("heard"),
            ["althar://threads/thr_1"]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_too_deep_for_a_socket_listens_in_the_temporary_folder() {
        let deep = PathBuf::from(format!("/tmp/{}", "deep/".repeat(40)));
        let path = socket_path(&deep);
        assert!(path.starts_with(std::env::temp_dir()));
        assert_eq!(path, socket_path(&deep), "the same for each launch");
        assert_eq!(
            socket_path(Path::new("/p/window")),
            PathBuf::from("/p/window/instance.sock")
        );
    }
}
