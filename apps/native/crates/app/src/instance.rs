//! One Althar for each profile, as Electron's `requestSingleInstanceLock` keeps it, keyed on the window's folder: the
//! first launch holds a lock there and listens; a second hands its arguments to the first, which brings its window
//! forward, and exits before it starts a runtime of its own. A lock is the system's: the first's ends with its process
//! however it ends, so one left by a crash never keeps the next out.
//!
//! The first says it heard only once its window's thread has: one that has hung says nothing, and is ended by the launch
//! that waited for it, which opens in its place, as Chromium does. Opening Althar again is then the way out of it.
//!
//! On Unix the first listens on a socket in the folder. Windows' std has no Unix socket, so there the first listens on
//! a loopback port it writes in the folder with a secret of its own, which a second launch must say first (held by this
//! file's test on CI's Windows): the folder is the person's own, so only they can read the secret.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, BufRead, BufReader, Read as _, Seek as _, Write};
#[cfg(windows)]
use std::net::{Ipv4Addr, TcpListener as Listener, TcpStream as Stream};
#[cfg(unix)]
use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
use std::path::Path;
#[cfg(any(unix, test))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long either waits for the other's words, and a second launch for a first that is only starting to listen.
const SAID_WITHIN: Duration = Duration::from_secs(5);
/// How long the first's window may take to answer before it is taken to have hung: longer than its runtime has to stop
/// as it quits.
const HUNG_AFTER: Duration = Duration::from_secs(25);
/// How long one that says it is quitting may take to: an update's administrator's password among it, which nothing may cut short.
const QUITS_WITHIN: Duration = Duration::from_secs(3 * 60);
/// Whether this Althar is quitting: no launch is heard any more, and each waits for it to go.
static QUITTING: AtomicBool = AtomicBool::new(false);

/// This Althar quits: each launch from now waits for it to go, and opens in its place.
pub fn quits() {
    QUITTING.store(true, Ordering::SeqCst);
}

/// Whether this launch waited for another to go.
static WAITED: AtomicBool = AtomicBool::new(false);

/// Whether this launch took the place of one that was quitting.
pub fn took_over() -> bool {
    WAITED.load(Ordering::SeqCst)
}

/// The longest path a Unix socket's address holds.
#[cfg(unix)]
const MOST_SOCKET_PATH: usize = 100;

/// A launch after the first.
pub struct Launched {
    pub arguments: Vec<String>,
    heard: async_channel::Sender<()>,
}

impl Launched {
    /// Says it was heard, from the window's thread: until then the launch waits.
    pub fn heard(self) -> Vec<String> {
        let _ = self.heard.try_send(());
        self.arguments
    }
}

/// Which launch this is.
pub enum Claimed {
    /// The first: each later launch comes on this, in turn.
    First(async_channel::Receiver<Launched>),
    /// Another holds the profile, and has its arguments.
    Second,
}

/// Claims the profile whose window keeps its things in `folder`, or hands `arguments` to the launch that holds it.
pub fn claim(folder: &Path, arguments: &[String]) -> io::Result<Claimed> {
    claim_within(folder, arguments, (HUNG_AFTER, QUITS_WITHIN), &end)
}

/// [`claim`], with how long the first has to answer and what ends it, by its process's number, where it doesn't.
fn claim_within(
    folder: &Path,
    arguments: &[String],
    (hung_after, quits_within): (Duration, Duration),
    end: &dyn Fn(u32) -> io::Result<()>,
) -> io::Result<Claimed> {
    althar_web::frames::private_folder(folder)?;
    let began = Instant::now();
    // Since when it has said nothing at all.
    let (mut since, mut ended) = (began, false);
    loop {
        let mut lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(folder.join("instance.lock"))?;
        match lock.try_lock() {
            Ok(()) => return first(folder, lock).map(Claimed::First),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        match hand_over(folder, arguments, hung_after) {
            Ok(Handed::Heard) => return Ok(Claimed::Second),
            // It is quitting, for as long as its runtime takes to stop or an update to go in: its lock is about to go.
            Ok(Handed::Went) if began.elapsed() < quits_within => {
                WAITED.store(true, Ordering::SeqCst);
                since = Instant::now();
                std::thread::sleep(Duration::from_millis(50));
            }
            // It took the arguments, and its window never said so. It holds the lock still, so the number is its own.
            Ok(Handed::Unheard | Handed::Went) if !ended => {
                let mut said = String::new();
                // Windows keeps what is locked from being read, so it is written beside it.
                let read = match cfg!(windows) {
                    true => std::fs::read_to_string(folder.join("instance.pid")),
                    false => lock.read_to_string(&mut said).map(|_| said),
                };
                let first: u32 = read?.trim().parse().map_err(io::Error::other)?;
                end(first)?;
                (ended, since) = (true, Instant::now());
            }
            Ok(Handed::Unheard | Handed::Went) => {
                return Err(io::Error::other("the Althar already open has hung"));
            }
            // It is starting this moment and doesn't listen yet, or is only just gone.
            Err(_) if since.elapsed() < SAID_WITHIN => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Ends a process that has hung.
pub(crate) fn end(process: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        let process = libc::pid_t::try_from(process).map_err(io::Error::other)?;
        // SAFETY: kill(2) on the process that holds this profile's lock.
        match process > 1 && unsafe { libc::kill(process, libc::SIGKILL) } == 0 {
            true => Ok(()),
            false => Err(io::Error::last_os_error()),
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const NO_WINDOW: u32 = 0x0800_0000;
        let done = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &process.to_string()])
            .creation_flags(NO_WINDOW)
            .status()?;
        match done.success() {
            true => Ok(()),
            false => Err(io::Error::other("the Althar already open can't be ended")),
        }
    }
}

/// Listens for later launches, for as long as this process runs.
fn first(folder: &Path, mut lock: File) -> io::Result<async_channel::Receiver<Launched>> {
    let process = std::process::id().to_string();
    if cfg!(windows) {
        std::fs::write(folder.join("instance.pid"), &process)?;
    } else {
        lock.set_len(0)?;
        lock.rewind()?;
        lock.write_all(process.as_bytes())?;
    }
    #[cfg(unix)]
    let (listener, secret) = {
        let address = socket_path(folder)?;
        // Held: what a launch before this one left is gone.
        let _ = std::fs::remove_file(&address);
        (Listener::bind(&address)?, String::new())
    };
    #[cfg(windows)]
    let (listener, secret) = {
        let listener = Listener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let secret = uuid_like();
        std::fs::write(
            folder.join("instance.port"),
            format!("{} {secret}\n", listener.local_addr()?.port()),
        )?;
        (listener, secret)
    };
    let (launched, launches) = async_channel::unbounded();
    std::thread::Builder::new()
        .name("althar-instance".into())
        .spawn(move || {
            // The lock is held for as long as the process runs.
            let _lock = lock;
            for stream in listener.incoming().flatten() {
                let (launched, secret) = (launched.clone(), secret.clone());
                // Each on a thread of its own: one waits for the window, and the next may be the one that ends it.
                let _ = std::thread::Builder::new()
                    .name("althar-launched".into())
                    .spawn(move || {
                        let Some(arguments) = read_arguments(&stream, &secret) else {
                            return;
                        };
                        let (heard, hears) = async_channel::bounded(1);
                        if launched
                            .send_blocking(Launched { arguments, heard })
                            .is_ok()
                            && hears_in(&hears, || {
                                QUITTING.load(Ordering::SeqCst) || launched.is_closed()
                            })
                        {
                            let _ = (&stream).write_all(b"heard\n");
                        }
                    });
            }
        })?;
    Ok(launches)
}

/// Waits for the window to say it heard: false where it never will, as `off` says or it was passed over.
fn hears_in(hears: &async_channel::Receiver<()>, off: impl Fn() -> bool) -> bool {
    loop {
        match hears.try_recv() {
            Ok(()) => return true,
            Err(async_channel::TryRecvError::Closed) => return false,
            Err(async_channel::TryRecvError::Empty) if off() => return false,
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

fn read_arguments(stream: &Stream, secret: &str) -> Option<Vec<String>> {
    stream.set_read_timeout(Some(SAID_WITHIN)).ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    if line.trim() != secret {
        return None;
    }
    line.clear();
    reader.read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// What came of giving the launch that holds the profile this one's arguments.
enum Handed {
    /// Its window said it heard them.
    Heard,
    /// It said nothing for as long as it may take.
    Unheard,
    /// It went before it answered, as one quitting does.
    Went,
}

/// Gives the launch that holds the profile this one's arguments.
fn hand_over(folder: &Path, arguments: &[String], within: Duration) -> io::Result<Handed> {
    #[cfg(unix)]
    let (mut stream, secret) = (Stream::connect(socket_path(folder)?)?, "");
    #[cfg(windows)]
    let said = std::fs::read_to_string(folder.join("instance.port"))?;
    #[cfg(windows)]
    let (mut stream, secret) = {
        let (port, secret) = (said.trim().split_once(' '))
            .ok_or_else(|| io::Error::other("the Althar already open left no address"))?;
        let port: u16 = port.parse().map_err(io::Error::other)?;
        (Stream::connect((Ipv4Addr::LOCALHOST, port))?, secret)
    };
    stream.set_read_timeout(Some(within))?;
    let line = format!("{secret}\n{}\n", serde_json::to_string(arguments)?);
    stream.write_all(line.as_bytes())?;
    let mut answer = String::new();
    match BufReader::new(&stream).read_line(&mut answer) {
        Ok(_) if answer.trim() == "heard" => Ok(Handed::Heard),
        Ok(_) => Ok(Handed::Went),
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(Handed::Went),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            Ok(Handed::Unheard)
        }
        Err(error) => Err(error),
    }
}

/// Where the first launch listens: in the window's folder, or, where that path is too long for a socket's address, in
/// the system's temporary folder, in a folder of the person's own named from it: everyone may write there, and whoever
/// listened first under that name would be told what each launch was asked to open.
#[cfg(unix)]
fn socket_path(folder: &Path) -> io::Result<PathBuf> {
    let path = folder.join("instance.sock");
    if path.as_os_str().len() <= MOST_SOCKET_PATH {
        return Ok(path);
    }
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    folder.hash(&mut hasher);
    let own = std::env::temp_dir().join(format!("althar-{:016x}", hasher.finish()));
    althar_web::frames::own_folder(&own)?;
    Ok(own.join("instance.sock"))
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
        let Claimed::First(launches) = claim(&folder, &[]).expect("claimed") else {
            panic!("the first launch holds it");
        };
        let window = std::thread::spawn(move || launches.recv_blocking().expect("told").heard());
        // A second launch in this process: flock(2), and Windows' LockFileEx, lock a file opened again apart, as
        // another process's would.
        let second = claim(&folder, &["althar://threads/thr_1".to_owned()]).expect("handed over");
        assert!(matches!(second, Claimed::Second));
        assert_eq!(window.join().unwrap(), ["althar://threads/thr_1"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn what_a_launch_keeps_is_the_persons_alone_to_look_in() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let near = folder("private");
        std::fs::create_dir_all(&near).unwrap();
        std::fs::set_permissions(&near, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A path too long for a socket's address has it in the temporary folder, which is everyone's.
        let far = near.join("a".repeat(MOST_SOCKET_PATH));
        for folder in [&near, &far] {
            let Claimed::First(_launches) = claim(folder, &[]).expect("claimed") else {
                panic!("the first launch holds it");
            };
            assert_eq!(mode(folder), 0o700);
            let socket = socket_path(folder).unwrap();
            assert!(socket.exists());
            assert_eq!(mode(socket.parent().unwrap()), 0o700);
        }
        let beside = socket_path(&far).unwrap();
        let _ = std::fs::remove_dir_all(beside.parent().unwrap());
        let _ = std::fs::remove_dir_all(&near);
    }

    #[test]
    fn one_whose_window_never_answers_is_ended_by_the_launch_that_waited() {
        let folder = folder("hung");
        let Claimed::First(launches) = claim(&folder, &[]).expect("claimed") else {
            panic!("the first launch holds it");
        };
        let ended = std::cell::Cell::new(None);
        let end = |process| {
            ended.set(Some(process));
            Err(io::Error::other("this test's own process"))
        };
        let within = Duration::from_millis(200);
        assert!(claim_within(&folder, &[], (within, within), &end).is_err());
        assert_eq!(ended.get(), Some(std::process::id()));
        drop(launches);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_launch_waits_for_a_first_that_holds_the_profile_and_doesnt_listen_yet() {
        let folder = folder("starting");
        std::fs::create_dir_all(&folder).unwrap();
        let lock = File::create(folder.join("instance.lock")).unwrap();
        lock.lock().unwrap();
        let there = folder.clone();
        let starting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            let launches = first(&there, lock).unwrap();
            launches.recv_blocking().unwrap().heard()
        });
        let second = claim(&folder, &["one".to_owned()]).expect("handed over");
        assert!(matches!(second, Claimed::Second));
        assert_eq!(starting.join().unwrap(), ["one"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_launch_one_quitting_passes_over_takes_its_place() {
        let folder = folder("passed-over");
        std::fs::create_dir_all(&folder).unwrap();
        let lock = File::create(folder.join("instance.lock")).unwrap();
        lock.lock().unwrap();
        // The lock goes with the process: here, another's thread lets it go a moment after it passed the launch over.
        let held = lock.try_clone().unwrap();
        let launches = first(&folder, lock).unwrap();
        let quitting = std::thread::spawn(move || {
            drop(launches.recv_blocking().unwrap());
            std::thread::sleep(Duration::from_millis(200));
            held.unlock().unwrap();
        });
        assert!(matches!(claim(&folder, &[]), Ok(Claimed::First(_))));
        quitting.join().unwrap();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_launch_that_waited_for_one_to_quit_takes_its_place() {
        let folder = folder("quitting");
        std::fs::create_dir_all(&folder).unwrap();
        let lock = File::create(folder.join("instance.lock")).unwrap();
        lock.lock().unwrap();
        // It hears nothing as it quits, for longer than a launch waits for one that says nothing at all, and goes, its lock a
        // moment after its last word.
        #[cfg(unix)]
        let listener = Listener::bind(socket_path(&folder).unwrap()).unwrap();
        #[cfg(windows)]
        let listener = {
            let listener = Listener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            std::fs::write(folder.join("instance.port"), format!("{port} secret\n")).unwrap();
            listener
        };
        let quitting = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            std::thread::sleep(SAID_WITHIN + Duration::from_millis(500));
            drop((stream, listener));
            std::thread::sleep(Duration::from_millis(200));
            drop(lock);
        });
        assert!(matches!(claim(&folder, &[]), Ok(Claimed::First(_))));
        quitting.join().unwrap();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_too_deep_for_a_socket_listens_in_the_temporary_folder() {
        let deep = PathBuf::from(format!("/tmp/{}", "deep/".repeat(40)));
        let path = socket_path(&deep).unwrap();
        assert!(path.starts_with(std::env::temp_dir()));
        assert_eq!(
            path,
            socket_path(&deep).unwrap(),
            "the same for each launch"
        );
        assert_eq!(
            socket_path(Path::new("/p/window")).unwrap(),
            PathBuf::from("/p/window/instance.sock")
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
