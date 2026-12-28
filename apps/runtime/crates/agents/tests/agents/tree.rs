//! A folder as data, laid out for the TypeScript and for the Rust from the same words
//! (`packages/provider-adapters/tests/vectors/stagedTree.ts`), and read back, modes and links included.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Map, Value, json};

const ROOT: &str = "<root>";

/// Lays a tree out in a folder.
pub fn laid_out(root: &Path, tree: &Value) {
    let here = root.to_string_lossy();
    for (path, entry) in tree.as_object().expect("a tree") {
        let at = root.join(path);
        fs::create_dir_all(at.parent().expect("a folder")).expect("its folder");
        let said = |name: &str| entry.get(name).and_then(Value::as_str);
        if let Some(link) = said("link") {
            symlink(link.replace(ROOT, &here), &at).expect("a link");
            continue;
        }
        let folder = entry.get("folder").is_some();
        if folder {
            fs::create_dir_all(&at).expect("a folder");
        } else if let Some(bytes) = said("bytes") {
            fs::write(&at, BASE64_STANDARD.decode(bytes).expect("base64")).expect("a file");
        } else {
            let text = entry.as_str().or_else(|| said("text")).expect("a text");
            fs::write(&at, text).expect("a file");
        }
        let mode = said("mode").unwrap_or(if folder { "755" } else { "644" });
        let mode = u32::from_str_radix(mode, 8).expect("a mode");
        fs::set_permissions(&at, fs::Permissions::from_mode(mode)).expect("its mode");
    }
}

/// What a folder holds now, every file with its mode.
pub fn tree_of(root: &Path) -> Value {
    fn walk(root: &str, folder: &Path, under: &str, found: &mut Map<String, Value>) {
        let mut names: Vec<_> = fs::read_dir(folder)
            .expect("a folder")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        names.sort();
        for name in names {
            let at = folder.join(&name);
            let path = format!("{under}{}", name.to_string_lossy());
            let stat = fs::symlink_metadata(&at).expect("what it is");
            let mode = format!("{:o}", stat.permissions().mode() & 0o7777);
            if stat.is_symlink() {
                let to = fs::read_link(&at).expect("a link");
                let to = to.to_string_lossy().replace(root, ROOT);
                found.insert(path, json!({ "link": to }));
            } else if stat.is_dir() {
                found.insert(path.clone(), json!({ "folder": true, "mode": mode }));
                walk(root, &at, &format!("{path}/"), found);
            } else {
                let made = match String::from_utf8(fs::read(&at).expect("a file")) {
                    Ok(text) => json!({ "text": text, "mode": mode }),
                    Err(bytes) => {
                        json!({ "bytes": BASE64_STANDARD.encode(bytes.as_bytes()), "mode": mode })
                    }
                };
                found.insert(path, made);
            }
        }
    }
    let mut found = Map::new();
    walk(&root.to_string_lossy(), root, "", &mut found);
    Value::Object(found)
}

/// A folder of a test's own with a tree in it, by its real path.
pub fn staged(tree: &Value) -> (tempfile::TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().expect("a folder");
    let root = fs::canonicalize(folder.path()).expect("a real path");
    laid_out(&root, tree);
    (folder, root)
}

/// What is answered of a staged folder, where it is laid out said as `<root>`.
pub fn unplaced(answer: &Value, root: &Path) -> Value {
    let said = althar_agents::json::stringify(answer).replace(&*root.to_string_lossy(), ROOT);
    althar_agents::json::parse(&said).expect("JSON")
}

/// A text of a case's with `<root>` where the folder is laid out.
pub fn placed(text: &str, root: &Path) -> String {
    text.replace(ROOT, &root.to_string_lossy())
}
