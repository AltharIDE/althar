//! What the renderer kept in Chromium's `localStorage`, read from Electron's profile (docs/plans/native/renderer.md,
//! "Window state kept on disk by the renderer"). The renderer is loaded from a file (`windows.ts`, `loadFile`), so its
//! origin is `file://`, and Chromium keeps its storage in the window folder's `Local Storage/leveldb`, one LevelDB row a
//! key: `_file://\0` and the key, its value beside it, each led by a byte that says how it is written (`0` UTF-16, `1`
//! Latin-1).
//!
//! Read from a copy of the folder, so a running Electron's lock is never touched and its files never written. What
//! isn't moved: the picture crops of comments waiting in a draft (IndexedDB's `althar.draft-crops`, kept by V8's own
//! serialisation), whose comments are moved and show without their picture; and `sessionStorage`, which ends with the
//! app anyway.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rusty_leveldb::LdbIterator;

/// The renderer's origin, as Chromium names it in its storage.
pub const ORIGIN: &str = "file://";

/// Where Chromium keeps `localStorage` under the window folder.
pub fn local_storage_folder(window_folder: &Path) -> PathBuf {
    window_folder.join("Local Storage").join("leveldb")
}

/// Everything the renderer kept in `localStorage`, by its key; none where there is no Electron profile, and why where there is
/// one that can't be read.
pub fn local_storage(window_folder: &Path) -> Result<Option<BTreeMap<String, String>>, String> {
    let folder = local_storage_folder(window_folder);
    if !folder.join("CURRENT").is_file() {
        return Ok(None);
    }
    let copy = Copy::of(&folder).map_err(|error| error.to_string())?;
    let options = rusty_leveldb::Options {
        create_if_missing: false,
        ..rusty_leveldb::Options::default()
    };
    let mut db =
        rusty_leveldb::DB::open(copy.path(), options).map_err(|error| error.to_string())?;
    let mut rows = db.new_iter().map_err(|error| error.to_string())?;
    let mut kept = BTreeMap::new();
    while let Some((key, value)) = rows.next() {
        if let Some((key, value)) = entry(&key, &value) {
            kept.insert(key, value);
        }
    }
    drop(rows);
    drop(db);
    Ok(Some(kept))
}

/// How far the person had zoomed the Electron app's text, 1 being 100%; none where they never did. Chromium keeps it in
/// the window folder's `Preferences`, by the page it is of, as a level: each a fifth bigger than the one before.
pub fn zoom(window_folder: &Path) -> Option<f64> {
    let kept = fs::read(window_folder.join("Preferences")).ok()?;
    let kept: serde_json::Value = serde_json::from_slice(&kept).ok()?;
    let levels = kept["partition"]["per_host_zoom_levels"].as_object()?;
    (levels.values().filter_map(serde_json::Value::as_object))
        .flatten()
        .find(|(page, _)| page.starts_with(ORIGIN) && page.ends_with("/renderer/index.html"))
        // Kept with when it was set in some versions, else alone.
        .and_then(|(_, level)| level.as_f64().or_else(|| level["zoom_level"].as_f64()))
        .map(|level| 1.2_f64.powf(level))
}

/// The renderer's key and value from one of Chromium's rows; none for a row of another origin, or its metadata.
pub fn entry(key: &[u8], value: &[u8]) -> Option<(String, String)> {
    let prefix = format!("_{ORIGIN}\0");
    let key = key.strip_prefix(prefix.as_bytes())?;
    Some((text(key)?, text(value)?))
}

/// Text as Chromium writes it in its storage: a byte that says how, then the text.
pub fn text(bytes: &[u8]) -> Option<String> {
    let (how, rest) = bytes.split_first()?;
    match how {
        0 => {
            if rest.len() % 2 != 0 {
                return None;
            }
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16(&units).ok()
        }
        1 => Some(rest.iter().map(|&byte| char::from(byte)).collect()),
        _ => None,
    }
}

/// A copy of the LevelDB folder in the system's temporary folder, gone as it is dropped.
struct Copy(PathBuf);

impl Copy {
    fn of(folder: &Path) -> io::Result<Copy> {
        let made = std::env::temp_dir().join(format!(
            "althar-window-move-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&made)?;
        let copy = Copy(made);
        for file in fs::read_dir(folder)? {
            let file = file?;
            let name = file.file_name();
            // Chromium's lock is its own; the copy takes one of its own as it opens.
            if name == "LOCK" || !file.file_type()?.is_file() {
                continue;
            }
            fs::copy(file.path(), copy.0.join(name))?;
        }
        Ok(copy)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latin(text: &str) -> Vec<u8> {
        let mut bytes = vec![1];
        bytes.extend(text.bytes());
        bytes
    }

    fn wide(text: &str) -> Vec<u8> {
        let mut bytes = vec![0];
        for unit in text.encode_utf16() {
            bytes.extend(unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn reads_text_written_either_way() {
        assert_eq!(text(&latin("althar.tabs")).as_deref(), Some("althar.tabs"));
        assert_eq!(text(&wide("a draft — ✓")).as_deref(), Some("a draft — ✓"));
        assert_eq!(text(&[2, 65]), None);
        assert_eq!(text(&[0, 65]), None);
        assert_eq!(text(&[]), None);
    }

    #[test]
    fn reads_how_far_the_text_was_zoomed() {
        let folder = std::env::temp_dir().join(format!("althar-zoom-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let zoomed = |kept: &str| {
            fs::write(folder.join("Preferences"), kept).unwrap();
            zoom(&folder)
        };
        let page =
            "file:///Applications/Althar.app/Contents/Resources/app.asar/dist/renderer/index.html";
        let kept = |level: &str| {
            format!(
                r#"{{"partition":{{"per_host_zoom_levels":{{"59":{{"file:///other.html":3,"{page}":{level}}}}}}}}}"#
            )
        };
        assert_eq!(zoomed(&kept("1.0")), Some(1.2));
        assert_eq!(
            zoomed(&kept(r#"{"last_modified":"1","zoom_level":-1.0}"#)),
            Some(1.0 / 1.2)
        );
        assert_eq!(zoomed(r#"{"partition":{}}"#), None);
        assert_eq!(zoomed("{"), None);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(zoom(&folder), None);
    }

    #[test]
    fn takes_only_the_renderers_rows() {
        let mut key = b"_file://\0".to_vec();
        key.extend(latin("althar.lanes"));
        assert_eq!(
            entry(&key, &latin("[]")),
            Some(("althar.lanes".to_owned(), "[]".to_owned()))
        );
        let mut other = b"_https://example.com\0".to_vec();
        other.extend(latin("althar.lanes"));
        assert_eq!(entry(&other, &latin("[]")), None);
        assert_eq!(entry(b"META:file://", b"\x08\x01"), None);
        assert_eq!(entry(b"VERSION", b"1"), None);
    }

    #[test]
    fn reads_what_electrons_profile_kept() {
        let window =
            std::env::temp_dir().join(format!("althar-electron-test-{}", std::process::id()));
        let folder = local_storage_folder(&window);
        fs::create_dir_all(&folder).unwrap();
        {
            let mut db =
                rusty_leveldb::DB::open(&folder, rusty_leveldb::Options::default()).unwrap();
            db.put(b"VERSION", b"1").unwrap();
            db.put(b"META:file://", b"\x08\x01").unwrap();
            let row = |key: &str| {
                let mut bytes = b"_file://\0".to_vec();
                bytes.extend(latin(key));
                bytes
            };
            db.put(
                &row("althar.tabs"),
                &latin(r#"[{"workspace":"local","projectId":"p1"}]"#),
            )
            .unwrap();
            db.put(
                &row("althar.drafts"),
                &wide(r#"{"t1":"half a thought — ✓"}"#),
            )
            .unwrap();
            db.flush().unwrap();
        }
        let kept = local_storage(&window).unwrap().unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept["althar.drafts"], r#"{"t1":"half a thought — ✓"}"#);
        assert_eq!(
            kept["althar.tabs"],
            r#"[{"workspace":"local","projectId":"p1"}]"#
        );
        // Electron's own files are as they were: nothing was written beside them.
        assert!(!folder.join("althar-window-moved").exists());
        fs::remove_dir_all(&window).unwrap();
        assert_eq!(local_storage(&window), Ok(None));
    }
}
