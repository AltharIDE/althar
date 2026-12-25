//! Where the window's own state is kept natively: one JSON file in the window folder (the folder Electron's window kept
//! its profile in, `windowFolder.ts`), every key and value as the renderer kept them in `localStorage`. On the first
//! launch there is no file yet: what Electron's profile kept is read ([`super::electron`]) and written to it at once, so it
//! moves once, and every launch after reads the file alone.
//!
//! A change is written behind, on a thread of its own: the latest of the changes waiting is written, whole
//! ([`althar_client::kept`]), so a crash mid-write never leaves half a file.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use althar_client::kept;

use super::electron;
use super::saved::{Saved, Writer};

/// The file, in the window folder.
pub const FILE: &str = "window-state.json";

/// The window's state as it opened.
pub struct Opened {
    pub saved: Saved,
    /// Whether it was moved from Electron's profile this launch.
    pub moved: bool,
    /// Waits for the changes made to be written, as the app quits.
    pub written: Written,
}

/// How long quitting waits for the last change to be written.
const PATIENCE: Duration = Duration::from_secs(2);

/// Waits for what was changed to be on the disk ([`Written::wait`]).
#[derive(Clone)]
pub struct Written {
    changes: Option<mpsc::Sender<Change>>,
}

impl Written {
    /// Returns once every change made before is written, two seconds at most.
    pub fn wait(&self) {
        let Some(changes) = &self.changes else {
            return;
        };
        let (done, waited) = mpsc::channel();
        if changes.send(Change::Done(done)).is_ok() {
            let _ = waited.recv_timeout(PATIENCE);
        }
    }
}

/// What the writer's thread is told.
enum Change {
    To(BTreeMap<String, String>),
    /// Asks to hear once what came before it is written.
    Done(mpsc::Sender<()>),
}

/// Hears what couldn't be read or written, for the log.
pub type Says = Arc<dyn Fn(&str) + Send + Sync>;

/// Kept while Electron's profile is there and couldn't be read: the next launch tries it again.
const UNMOVED: &str = "althar.electron-unmoved";
/// The composers' drafts, one object by what each is for.
const DRAFTS: &str = "althar.drafts";

/// The window's state from `window_folder`, moved from Electron's profile where this is the first launch, each change
/// written behind; `says` hears what goes wrong.
pub fn open(window_folder: &Path, says: Says) -> Opened {
    let path = window_folder.join(FILE);
    let (values, moved) = load(window_folder, &says);
    if moved {
        // Written now, so what was moved is never read from Electron's profile again.
        if let Err(error) = write(&path, &values) {
            says(&format!("What Electron kept wasn't written: {error}"));
        }
    }
    let (writer, written) = writer(path, says);
    Opened {
        saved: Saved::with(values, Some(writer)),
        moved,
        written,
    }
}

/// What is kept, and whether it came from Electron's profile: the file where there is one, else Electron's
/// `localStorage`, else nothing. A file that doesn't read is put beside, never written over nor taken for a first launch:
/// Electron's is as old as the move.
pub fn load(window_folder: &Path, says: &Says) -> (BTreeMap<String, String>, bool) {
    let path = window_folder.join(FILE);
    let read = kept::read(&path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| {
            (bytes
                .map(|bytes| serde_json::from_slice(&bytes))
                .transpose())
            .map_err(|error| error.to_string())
        });
    let mut now: BTreeMap<String, String> = match read {
        Ok(Some(values)) => values,
        Ok(None) => BTreeMap::from([(UNMOVED.to_owned(), String::new())]),
        Err(why) => {
            let beside = match kept::put_aside(&path) {
                Ok(beside) => format!("put at {}", beside.display()),
                Err(error) => format!("left where it is: {error}"),
            };
            says(&format!(
                "The window's state doesn't read ({why}), {beside}"
            ));
            return (BTreeMap::new(), false);
        }
    };
    if now.remove(UNMOVED).is_none() {
        return (now, false);
    }
    match electron::local_storage(window_folder) {
        Ok(Some(was)) => (over(was, now), true),
        Ok(None) => (now, false),
        Err(why) => {
            says(&format!("What Electron kept can't be read: {why}"));
            now.insert(UNMOVED.to_owned(), why);
            (now, false)
        }
    }
}

/// What Electron kept, with what was kept here since over it; of the drafts, each its own.
fn over(
    mut was: BTreeMap<String, String>,
    now: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    type Drafts = serde_json::Map<String, serde_json::Value>;
    let drafts = |text: Option<&String>| serde_json::from_str::<Drafts>(text?).ok();
    let both = drafts(was.get(DRAFTS)).zip(drafts(now.get(DRAFTS)));
    was.extend(now);
    if let Some((mut drafts, since)) = both {
        drafts.extend(since);
        was.insert(
            DRAFTS.to_owned(),
            serde_json::Value::Object(drafts).to_string(),
        );
    }
    was
}

/// How long after one write the next waits, for what is typed meanwhile to go with it: the most a crash loses.
const REST: Duration = Duration::from_millis(500);
/// How long after a write that failed it is tried again.
const AGAIN: Duration = Duration::from_secs(5);

/// Writes each change behind, the latest of those waiting, on a thread of its own. One that can't be written, the disk full
/// or the file held by another program, is kept and tried again.
pub fn writer(path: PathBuf, says: Says) -> (Writer, Written) {
    let (send, changes) = mpsc::channel::<Change>();
    let spawned = thread::Builder::new()
        .name("window-state".into())
        .spawn(move || write_behind(&path, &changes, &says));
    match spawned {
        Ok(_) => {
            let written = Written {
                changes: Some(send.clone()),
            };
            let writer = Rc::new(move |values: &BTreeMap<String, String>| {
                let _ = send.send(Change::To(values.clone()));
            });
            (writer, written)
        }
        // No thread to write on: the state is kept for this launch only.
        Err(_) => (
            Rc::new(|_: &BTreeMap<String, String>| {}),
            Written { changes: None },
        ),
    }
}

fn write_behind(path: &Path, changes: &mpsc::Receiver<Change>, says: &Says) {
    let mut unwritten: Option<BTreeMap<String, String>> = None;
    // Before when the next write waits, unless the app quits.
    let mut next = Instant::now();
    let mut failing = false;
    loop {
        let mut waiting = Vec::new();
        let mut gone = false;
        // Until there is something to write and it is time to, or someone waits for it.
        while waiting.is_empty() && !gone {
            let change = if unwritten.is_none() {
                changes.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                changes.recv_timeout(next.saturating_duration_since(Instant::now()))
            };
            match change {
                Ok(Change::To(values)) => unwritten = Some(values),
                Ok(Change::Done(done)) => waiting.push(done),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => gone = true,
            }
        }
        if let Some(values) = &unwritten {
            match write(path, values) {
                Ok(()) => {
                    (unwritten, failing) = (None, false);
                    next = Instant::now() + REST;
                }
                Err(error) => {
                    if !failing {
                        says(&format!("The window's state isn't written: {error}"));
                    }
                    failing = true;
                    next = Instant::now() + AGAIN;
                }
            }
        }
        for done in waiting {
            let _ = done.send(());
        }
        if gone {
            return;
        }
    }
}

/// Writes `values` to `path` whole.
pub fn write(path: &Path, values: &BTreeMap<String, String>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_string(values).map_err(io::Error::other)?;
    kept::write(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// What is said, kept for the test.
    fn hears() -> (Says, Arc<Mutex<Vec<String>>>) {
        let heard: Arc<Mutex<Vec<String>>> = Arc::default();
        let says = heard.clone();
        (
            Arc::new(move |said: &str| says.lock().unwrap().push(said.to_owned())),
            heard,
        )
    }

    fn quiet() -> Says {
        Arc::new(|said| panic!("{said}"))
    }

    fn folder(name: &str) -> PathBuf {
        let made = std::env::temp_dir().join(format!("althar-disk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&made);
        fs::create_dir_all(&made).unwrap();
        made
    }

    fn electron_kept(window: &Path, key: &str, value: &str) {
        let leveldb = electron::local_storage_folder(window);
        fs::create_dir_all(&leveldb).unwrap();
        let mut db = rusty_leveldb::DB::open(&leveldb, rusty_leveldb::Options::default()).unwrap();
        let mut row = b"_file://\0\x01".to_vec();
        row.extend(key.bytes());
        let mut text = vec![1];
        text.extend(value.bytes());
        db.put(&row, &text).unwrap();
        db.flush().unwrap();
    }

    fn written(
        path: &Path,
        until: impl Fn(&BTreeMap<String, String>) -> bool,
    ) -> BTreeMap<String, String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(text) = fs::read_to_string(path)
                && let Ok(values) = serde_json::from_str::<BTreeMap<String, String>>(&text)
                && until(&values)
            {
                return values;
            }
            assert!(Instant::now() < deadline, "never written");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn moves_what_electron_kept_on_the_first_launch_only() {
        let window = folder("move");
        electron_kept(&window, "althar.drafts", r#"{"t1":"half"}"#);

        let first = open(&window, quiet());
        assert!(first.moved);
        assert_eq!(
            first.saved.get("althar.drafts").as_deref(),
            Some(r#"{"t1":"half"}"#)
        );
        assert!(window.join(FILE).is_file());
        first
            .saved
            .set("althar.drafts", r#"{"t1":"half a thought"}"#);
        written(&window.join(FILE), |values| {
            values.get("althar.drafts").map(String::as_str) == Some(r#"{"t1":"half a thought"}"#)
        });

        // Electron's profile still holds the old draft; the native file is what is read from now on.
        let second = open(&window, quiet());
        assert!(!second.moved);
        assert_eq!(
            second.saved.get("althar.drafts").as_deref(),
            Some(r#"{"t1":"half a thought"}"#)
        );
        fs::remove_dir_all(&window).unwrap();
    }

    #[test]
    fn has_the_last_change_on_the_disk_once_quitting_waited_for_it() {
        let window = folder("waits");
        let opened = open(&window, quiet());
        for at in 0..200 {
            opened.saved.set("althar.drafts", format!("{at}"));
        }
        opened.written.wait();
        assert_eq!(
            load(&window, &quiet())
                .0
                .get("althar.drafts")
                .map(String::as_str),
            Some("199")
        );
        let _ = fs::remove_dir_all(&window);
    }

    #[test]
    fn opens_with_nothing_kept_where_nothing_was() {
        let window = folder("empty");
        let opened = open(&window, quiet());
        assert!(!opened.moved);
        assert!(opened.saved.keys().is_empty());
        opened.saved.set("althar.lanes", "[]");
        let values = written(&window.join(FILE), |values| {
            values.contains_key("althar.lanes")
        });
        assert_eq!(values["althar.lanes"], "[]");
        fs::remove_dir_all(&window).unwrap();
    }

    #[test]
    fn never_takes_a_file_it_cant_read_for_a_first_launch() {
        for damage in ["not utf8", "half"] {
            let window = folder(&format!("damaged-{}", damage.len()));
            electron_kept(&window, "althar.drafts", r#"{"t1":"months ago"}"#);
            let bytes: &[u8] = match damage {
                "half" => br#"{"althar.drafts":"{"#,
                _ => b"{\"althar.drafts\":\"\xff\"}",
            };
            fs::write(window.join(FILE), bytes).unwrap();
            let (says, heard) = hears();
            let opened = open(&window, says);
            assert!(!opened.moved);
            assert_eq!(opened.saved.get("althar.drafts"), None);
            opened.saved.set("althar.lanes", "[]");
            opened.written.wait();
            // What was there is beside, whole, for whoever looks into it.
            let beside = (fs::read_dir(&window).unwrap().flatten())
                .find(|entry| entry.file_name().to_string_lossy().contains("damaged"))
                .expect("put beside");
            assert_eq!(fs::read(beside.path()).unwrap(), bytes);
            assert_eq!(heard.lock().unwrap().len(), 1);
            let _ = fs::remove_dir_all(&window);
        }
    }

    #[test]
    fn moves_what_electron_kept_at_a_later_launch_where_the_first_couldnt_read_it() {
        let window = folder("unmoved");
        let leveldb = electron::local_storage_folder(&window);
        fs::create_dir_all(&leveldb).unwrap();
        fs::write(leveldb.join("CURRENT"), "MANIFEST-000009\n").unwrap();
        let (says, heard) = hears();
        let first = open(&window, says);
        assert!(!first.moved);
        assert_eq!(heard.lock().unwrap().len(), 1);
        first.saved.set("althar.drafts", r#"{"t2":"new"}"#);
        first.written.wait();

        fs::remove_dir_all(&leveldb).unwrap();
        electron_kept(&window, "althar.drafts", r#"{"t1":"old","t2":"older"}"#);
        let second = open(&window, quiet());
        assert!(second.moved);
        assert_eq!(
            second.saved.get("althar.drafts").as_deref(),
            Some(r#"{"t1":"old","t2":"new"}"#)
        );
        assert!(!open(&window, quiet()).moved);
        let _ = fs::remove_dir_all(&window);
    }

    #[test]
    fn writes_again_what_the_disk_refused_and_says_so_once() {
        let window = folder("refused");
        let (says, heard) = hears();
        let opened = open(&window, says);
        // A folder in its place refuses the file, as one another program holds does.
        let path = window.join(FILE);
        fs::create_dir_all(path.join("held")).unwrap();
        opened.saved.set("althar.drafts", "typed");
        opened.written.wait();
        opened.written.wait();
        assert_eq!(heard.lock().unwrap().len(), 1);
        fs::remove_dir_all(&path).unwrap();
        // Nothing changed since: what was refused is still to be written.
        opened.written.wait();
        assert_eq!(
            load(&window, &quiet())
                .0
                .get("althar.drafts")
                .map(String::as_str),
            Some("typed")
        );
        let _ = fs::remove_dir_all(&window);
    }
}
