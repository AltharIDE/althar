//! Where Node finds a package from another, by the folders of `node_modules` on disk: the two adapters that ship with
//! Althar run on its Node, and what each brings (its SDK, and the agent's program for this computer) is found as the
//! adapter itself would find it. A package within an Electron archive (`app.asar`) is nothing here: only Node reads one.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::json;

/// A path without the `\\?\` Windows puts before a real one, which no program is started by.
fn plain(path: PathBuf) -> PathBuf {
    if cfg!(windows)
        && let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return PathBuf::from(rest);
    }
    path
}

/// `fs.realpathSync(path)`.
pub(crate) fn real_or(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(plain)
}

/// As `real_or`, none where there is none.
pub(crate) fn real(path: &Path) -> Option<PathBuf> {
    real_or(path).ok()
}

/// The folder of a package as the code in `from` finds it: in the nearest `node_modules` up from there, by its real path.
pub(crate) fn package_from(from: &Path, name: &str) -> Option<PathBuf> {
    from.ancestors()
        .filter(|folder| !folder.ends_with("node_modules"))
        .map(|folder| folder.join("node_modules").join(name))
        .find(|folder| folder.join("package.json").is_file())
        .and_then(|folder| real(&folder))
}

/// A package's own manifest, from its folder.
pub(crate) fn manifest(folder: &Path) -> Option<Value> {
    json::parse(&std::fs::read_to_string(folder.join("package.json")).ok()?).ok()
}

/// A text of a manifest's.
pub(crate) fn said<'a>(manifest: &'a Value, field: &str) -> Option<&'a str> {
    manifest.get(field)?.as_str()
}
