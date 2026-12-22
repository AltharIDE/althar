//! Where the window's own state is kept natively: one JSON file in the window folder (the folder Electron's window kept
//! its profile in, `windowFolder.ts`), every key and value as the renderer kept them in `localStorage`. On the first
//! launch there is no file yet: what Electron's profile kept is read ([`super::electron`]) and written to it at once, so it
//! moves once, and every launch after reads the file alone.
//!
//! A change is written behind, on a thread of its own: the latest of the changes waiting is written, to a file beside it
//! and moved over it, so a crash mid-write never leaves half a file.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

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

/// The window's state from `window_folder`, moved from Electron's profile where this is the first launch, each change
/// written behind.
pub fn open(window_folder: &Path) -> Opened {
    let path = window_folder.join(FILE);
    let (values, moved) = load(window_folder);
    if moved {
        // Written now, so what was moved is never read from Electron's profile again.
        let _ = write(&path, &values);
    }
    let (writer, written) = writer(path);
    Opened {
        saved: Saved::with(values, Some(writer)),
        moved,
        written,
    }
}

/// What is kept, and whether it came from Electron's profile: the file where there is one, else Electron's
/// `localStorage`, else nothing.
pub fn load(window_folder: &Path) -> (BTreeMap<String, String>, bool) {
    let path = window_folder.join(FILE);
    if let Ok(text) = fs::read_to_string(&path) {
        // A file that doesn't read is left as nothing kept, never Electron's again: it moved once already.
        return (serde_json::from_str(&text).unwrap_or_default(), false);
    }
    match electron::local_storage(window_folder) {
        Some(values) => (values, true),
        None => (BTreeMap::new(), false),
    }
}

/// Writes each change behind, the latest of those waiting, on a thread of its own.
pub fn writer(path: PathBuf) -> (Writer, Written) {
    let (send, changes) = mpsc::channel::<Change>();
    let spawned = thread::Builder::new()
        .name("window-state".into())
        .spawn(move || {
            while let Ok(first) = changes.recv() {
                let (mut latest, mut waiting) = (None, Vec::new());
                for change in std::iter::once(first).chain(changes.try_iter()) {
                    match change {
                        Change::To(values) => latest = Some(values),
                        Change::Done(done) => waiting.push(done),
                    }
                }
                if let Some(latest) = latest {
                    let _ = write(&path, &latest);
                }
                for done in waiting {
                    let _ = done.send(());
                }
            }
        });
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

/// Writes `values` to `path` whole: to a file beside it, then moved over it.
pub fn write(path: &Path, values: &BTreeMap<String, String>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_string(values).map_err(io::Error::other)?;
    let beside = path.with_extension("json.writing");
    fs::write(&beside, text)?;
    fs::rename(&beside, path)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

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

        let first = open(&window);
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
        let second = open(&window);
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
        let opened = open(&window);
        for at in 0..200 {
            opened.saved.set("althar.drafts", format!("{at}"));
        }
        opened.written.wait();
        assert_eq!(
            load(&window).0.get("althar.drafts").map(String::as_str),
            Some("199")
        );
        let _ = fs::remove_dir_all(&window);
    }

    #[test]
    fn opens_with_nothing_kept_where_nothing_was() {
        let window = folder("empty");
        let opened = open(&window);
        assert!(!opened.moved);
        assert!(opened.saved.keys().is_empty());
        opened.saved.set("althar.lanes", "[]");
        let values = written(&window.join(FILE), |values| {
            values.contains_key("althar.lanes")
        });
        assert_eq!(values["althar.lanes"], "[]");
        fs::remove_dir_all(&window).unwrap();
    }
}
