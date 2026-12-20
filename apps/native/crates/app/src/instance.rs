//! One Althar for each profile, as Electron's `requestSingleInstanceLock` keeps it, keyed on the window's folder: the
//! first launch holds a lock there and listens; a second hands its arguments to the first, which brings its window
//! forward, and exits before it starts a runtime of its own. A lock is the system's: the first's ends with its process
//! however it ends, so one left by a crash never keeps the next out.

use std::io::{self, BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a second launch waits for the first to hear it.
const HEARD_WITHIN: Duration = Duration::from_secs(5);
/// The longest path a Unix socket's address holds.
const MOST_SOCKET_PATH: usize = 100;

/// Which launch this is.
pub enum Claimed {
    /// The first: each later launch's arguments come on this, in turn.
    First(async_channel::Receiver<Vec<String>>),
    /// Another holds the profile, and has its arguments.
    Second,
}

/// Claims the profile whose window keeps its things in `folder`, or hands `arguments` to the launch that holds it.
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

fn read_arguments(stream: &UnixStream) -> Option<Vec<String>> {
    stream.set_read_timeout(Some(HEARD_WITHIN)).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Where the first launch listens: in the window's folder, or, where that path is too long for a socket's address, in
/// the system's temporary folder under a name made from it.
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

#[cfg(test)]
mod tests {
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
        // A second launch in this process: flock(2) locks a file opened again apart, as another process's would.
        let second = claim(&folder, &["althar://threads/thr_1".to_owned()]).expect("handed over");
        assert!(matches!(second, Claimed::Second));
        assert_eq!(
            heard.recv_blocking().expect("heard"),
            ["althar://threads/thr_1"]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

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
