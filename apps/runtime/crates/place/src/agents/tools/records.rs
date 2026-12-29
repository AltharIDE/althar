//! What Althar keeps of its own beside the person's agents (its folder's `mcp-sync.json`, `skill-sync.json`,
//! `mcp-health.json`, `setup-health.json`): each a file of JSON, written whole or not at all, that only the person reads.

use std::io::{self, Write as _};
use std::ops::{Index, IndexMut};
use std::path::{Path, PathBuf};

use althar_agents::json::{parse, stringify_spaced};
use althar_agents::servers::SyncedAgent;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One of something for each of the person's agents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Each<T: Default> {
    pub claude: T,
    pub codex: T,
    pub opencode: T,
}

impl<T: Default> Each<T> {
    /// What `make` gives of each.
    pub fn of(mut make: impl FnMut(SyncedAgent) -> T) -> Self {
        Self {
            claude: make(SyncedAgent::Claude),
            codex: make(SyncedAgent::Codex),
            opencode: make(SyncedAgent::OpenCode),
        }
    }
}

impl<T: Default> Index<SyncedAgent> for Each<T> {
    type Output = T;

    fn index(&self, agent: SyncedAgent) -> &T {
        match agent {
            SyncedAgent::Claude => &self.claude,
            SyncedAgent::Codex => &self.codex,
            SyncedAgent::OpenCode => &self.opencode,
        }
    }
}

impl<T: Default> IndexMut<SyncedAgent> for Each<T> {
    fn index_mut(&mut self, agent: SyncedAgent) -> &mut T {
        match agent {
            SyncedAgent::Claude => &mut self.claude,
            SyncedAgent::Codex => &mut self.codex,
            SyncedAgent::OpenCode => &mut self.opencode,
        }
    }
}

/// Puts a name in a list where it isn't there yet.
pub(super) fn with(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|there| there == name) {
        list.push(name.to_owned());
    }
}

/// One of its files as JSON; none where there is none, or where it is damaged.
pub(super) fn json_in(folder: &Path, name: &str) -> Option<Value> {
    let text = std::fs::read(folder.join(name)).ok()?;
    parse(&String::from_utf8_lossy(&text)).ok()
}

/// Why one of its files isn't read, in words, as an `InvalidData` error: what it keeps there is known only from there, so
/// it is never taken for an empty one, which would be written over it.
fn unread(path: &Path) -> io::Error {
    let path = path.display();
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "Althar can’t read what it keeps in {path}, so it changes nothing in your agents until it can."
        ),
    )
}

/// One of its files as it is read; what it is without one, only where there is none. One there that isn't JSON, or can't be
/// opened, is an error that says so. A part that can't be read is left out alone, never the rest with it.
pub(super) fn read<T: DeserializeOwned + Default>(folder: &Path, name: &str) -> io::Result<T> {
    let path = folder.join(name);
    let text = match std::fs::read(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        read => read.map_err(|_| unread(&path))?,
    };
    let kept = parse(&String::from_utf8_lossy(&text)).map_err(|_| unread(&path))?;
    if !kept.is_object() {
        return Err(unread(&path));
    }
    if let Ok(read) = T::deserialize(&kept) {
        return Ok(read);
    }
    let Value::Object(fields) = kept else {
        return Ok(T::default());
    };
    let fields = fields.into_iter().filter_map(|(name, value)| {
        let reads = |value: Value| {
            let field = serde_json::Map::from_iter([(name.clone(), value)]);
            T::deserialize(Value::Object(field)).is_ok()
        };
        let value = match value {
            value if reads(value.clone()) => value,
            Value::Array(all) => {
                let alone = |one: &Value| reads(Value::Array(vec![one.clone()]));
                Value::Array(all.into_iter().filter(alone).collect())
            }
            Value::Object(all) => {
                let alone = |(name, one): &(String, Value)| {
                    let one = serde_json::Map::from_iter([(name.clone(), one.clone())]);
                    reads(Value::Object(one))
                };
                Value::Object(all.into_iter().filter(alone).collect())
            }
            _ => return None,
        };
        Some((name, value))
    });
    Ok(T::deserialize(Value::Object(fields.collect())).unwrap_or_default())
}

/// A value without its fields that are null: a field that isn't there is left out, as the TypeScript's records have it.
fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let there = fields.into_iter().filter(|(_, value)| !value.is_null());
            Value::Object(
                there
                    .map(|(name, value)| (name, without_nulls(value)))
                    .collect(),
            )
        }
        Value::Array(all) => all.into_iter().map(without_nulls).collect(),
        other => other,
    }
}

/// Writes one of its files, what it has none of left out.
pub(super) fn write<T: Serialize>(folder: &Path, name: &str, kept: &T) -> io::Result<()> {
    write_value(folder, name, &without_nulls(serde_json::to_value(kept)?))
}

/// Writes one of its files whole or not at all. Only the person reads it, as what it keeps of a server may hold what they
/// wrote out there.
pub(super) fn write_value(folder: &Path, name: &str, kept: &Value) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let text = stringify_spaced(kept) + "\n";
    put(&folder.join(name), text.as_bytes())
}

/// Puts a file whole or not at all: beside it first, then moved over it. Only the person reads it.
pub(super) fn put(path: &Path, holds: &[u8]) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut beside = tempfile::Builder::new()
        .prefix(&format!("{name}."))
        .suffix(".tmp")
        .tempfile_in(path.parent().unwrap_or(Path::new("")))?;
    beside.write_all(holds)?;
    beside.as_file().sync_all()?;
    beside.persist(path)?;
    Ok(())
}

/// Leaves a file for the person alone to read, however it was made.
pub(super) fn private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let mode = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600);
        std::fs::set_permissions(path, mode)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Where the copies of the agents' files are kept, in its folder.
pub(super) fn backups(folder: &Path) -> PathBuf {
    folder.join("backups")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(default)]
    struct Kept {
        on: bool,
        added: Vec<SyncedAgent>,
        seen: Each<Vec<String>>,
        errors: Vec<String>,
    }

    #[test]
    fn a_part_that_cant_be_read_is_left_out_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        let kept = r#"{"on":true,"added":["claude","another"],"seen":{"claude":3,"codex":["a"]},"errors":7}"#;
        std::fs::write(folder.path().join("kept.json"), kept).expect("written");
        let read: Kept = read(folder.path(), "kept.json").expect("read");
        let mut seen: Each<Vec<String>> = Each::default();
        seen.codex.push("a".to_owned());
        let errors = Vec::new();
        assert_eq!(
            read,
            Kept {
                on: true,
                added: vec![SyncedAgent::Claude],
                seen,
                errors
            }
        );
    }

    #[test]
    fn one_that_cant_be_read_is_never_an_empty_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let read = || read::<Kept>(folder.path(), "kept.json");
        assert_eq!(read().expect("none yet"), Kept::default());
        for kept in ["", "{\"on\": tr", "[]"] {
            std::fs::write(folder.path().join("kept.json"), kept).expect("written");
            let error = read().expect_err(kept);
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        std::fs::remove_file(folder.path().join("kept.json")).expect("gone");
        std::fs::create_dir(folder.path().join("kept.json")).expect("a folder in its place");
        read().expect_err("a folder");
    }
}
