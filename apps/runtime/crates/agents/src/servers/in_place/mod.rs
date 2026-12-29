//! Writing into an agent's file in place, for one with no command for it (OpenCode's), keeping its comments and the rest
//! as the person wrote it: what the TypeScript does with `jsonc-parser` 3.3.1's `modify`, byte for byte.
//!
//! The file is the person's, so a file that isn't what the agent writes is left as it is, and a write is whole or not at
//! all: beside the file under another name, then in its place, with its mode. A link is written through, to the file it
//! names.

mod format;
mod scanner;
mod tree;

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde_json::Value;

use self::tree::{Node, What};
use super::files::parse_jsonc;
use crate::json::stringify;

/// Why an agent's file wasn't written: it is as it was.
#[derive(Debug, thiserror::Error)]
pub enum NotWritten {
    /// The file isn't JSON, with comments or without.
    #[error("{} isn’t JSON Althar can read, so it was left as it is.", .0.display())]
    Unreadable(PathBuf),
    /// The file has something else where its servers go.
    #[error("Can not add index to parent of type {0}")]
    InTheWay(&'static str),
    /// There is nothing to take it out of.
    #[error("Can not delete in empty document")]
    Nothing,
    /// The agent, or the person, was writing it all the while.
    #[error("{} kept changing as Althar was writing in it, so it was left as it is.", .0.display())]
    Changing(PathBuf),
    /// The system refused.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Part of a text and what goes in its place.
struct Edit {
    from: usize,
    to: usize,
    content: String,
}

fn applied(text: &str, edit: &Edit) -> String {
    [
        text.get(..edit.from).unwrap_or_default(),
        &edit.content,
        text.get(edit.to..).unwrap_or_default(),
    ]
    .concat()
}

/// A text with an edit made in it, laid out where it was made as the rest of the file is.
fn laid_out(text: &str, edit: &Edit) -> String {
    let mut made = applied(text, edit);
    let mut part = (edit.from, edit.from + edit.content.len());
    if edit.from == edit.to || edit.content.is_empty() {
        part = format::line_around(&made, part.0, part.1);
    }
    for edit in format::format(&made, part.0, part.1).iter().rev() {
        made = applied(&made, edit);
    }
    made
}

/// The edit that takes a field out of an object: with the comma before it, or, for the first, the one after. The one after an
/// only field goes too, which left alone in the object would be a file its agent can't read any more.
fn taking_out(text: &str, parent: &Node, fields: &[tree::Field], at: usize) -> Option<Edit> {
    let field = fields.get(at)?;
    let before = at.checked_sub(1).and_then(|at| fields.get(at));
    let (from, to) = match before {
        Some(before) => (before.to, field.to),
        None => (
            parent.from + 1,
            fields.get(1).map_or_else(
                || tree::comma_after(text, field.to).unwrap_or(field.to),
                |next| next.from,
            ),
        ),
    };
    Some(Edit {
        from,
        to,
        content: String::new(),
    })
}

/// The edit that sets a field of an object, or takes it out: none where there is nothing to take out.
fn setting(
    text: &str,
    parent: &Node,
    name: &str,
    value: Option<&str>,
) -> Result<Option<Edit>, NotWritten> {
    let fields = match &parent.what {
        What::Object(fields) => fields,
        What::Other(what) => return Err(NotWritten::InTheWay(what)),
    };
    let there = fields.iter().position(|field| field.name == name);
    let Some(value) = value else {
        return Ok(there.and_then(|at| taking_out(text, parent, fields, at)));
    };
    if let Some(field) = there.and_then(|at| fields.get(at)) {
        return Ok(Some(Edit {
            from: field.value.from,
            to: field.value.to,
            content: value.to_owned(),
        }));
    }
    let new = format!("{}: {value}", stringify(&name.into()));
    let (at, content) = match fields.last() {
        Some(last) => (last.to, format!(",{new}")),
        None => (parent.from + 1, new),
    };
    Ok(Some(Edit {
        from: at,
        to: at,
        content,
    }))
}

/// A file's text with `name` under its key `under` set to a value, as written, or taken out: `None` where the text isn't JSON with
/// comments.
fn edited(
    text: &str,
    under: &str,
    name: &str,
    value: Option<&str>,
) -> Result<Option<String>, NotWritten> {
    let Some(root) = tree::read(text).filter(|_| parse_jsonc(text).is_some()) else {
        return Ok(None);
    };
    let edit = match (root.field(under), value) {
        (Some(parent), value) => setting(text, parent, name, value)?,
        (None, Some(value)) => {
            let whole = format!("{{{}:{value}}}", stringify(&name.into()));
            setting(text, &root, under, Some(&whole))?
        }
        (None, None) => return Err(NotWritten::Nothing),
    };
    Ok(Some(edit.map_or_else(
        || text.to_owned(),
        |edit| laid_out(text, &edit),
    )))
}

/// The file a path names once its links are followed, though it isn't there yet.
fn followed(path: &Path) -> io::Result<PathBuf> {
    /// As many links as Linux follows.
    const LINKS: usize = 40;
    let mut path = path.to_owned();
    for _ in 0..LINKS {
        match fs::read_link(&path) {
            Ok(to) => path = path.parent().unwrap_or(Path::new("")).join(to),
            Err(_) => return Ok(path),
        }
    }
    Err(io::Error::other("too many links"))
}

/// Puts a text in a file whole: beside it first, then in its place, with the mode the file had; a new one only the person
/// reads, as it may hold what they wrote out in another. Only where the file is still as it was read, `was`: whether it was.
fn put(path: &Path, was: Option<&str>, text: &str) -> io::Result<bool> {
    let path = followed(path)?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let there = match OpenOptions::new().write(true).open(&path) {
        // A file the person can't write is refused here, as it would be written in place.
        Ok(file) => Some(file.metadata()?.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut beside = tempfile::Builder::new()
        .prefix(".althar-")
        .tempfile_in(folder)?;
    beside.write_all(text.as_bytes())?;
    #[cfg(unix)]
    if let Some(mode) = there {
        beside.as_file().set_permissions(mode)?;
    }
    #[cfg(not(unix))]
    let _ = there;
    beside.as_file().sync_all()?;
    // Looked at once more just before, so what was written there meanwhile isn't lost.
    match was {
        Some(was) => {
            if !fs::read(&path).is_ok_and(|now| now == was.as_bytes()) {
                return Ok(false);
            }
            beside.persist(&path)?;
        }
        None => match beside.persist_noclobber(&path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(error) => return Err(error.error),
        },
    }
    // The folder's own record of it: where that fails the file is whole all the same.
    #[cfg(unix)]
    let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
    Ok(true)
}

/// Why what is in a file's place isn't written: a folder, or a device or a pipe that would hold the read up.
fn not_a_file(path: &Path) -> io::Error {
    io::Error::other(format!("{} isn’t a file.", path.display()))
}

/// Sets `name` under a key of an agent's file to a value, or takes it out where there is none, from `fresh` where there is
/// no file. A file that isn't what the agent writes is left as it is.
pub fn edit_in_place(
    path: &Path,
    under: &str,
    fresh: &str,
    name: &str,
    value: Option<&Value>,
) -> Result<(), NotWritten> {
    let value = value.map(stringify);
    edit(path, fresh, |text| {
        edited(text, under, name, value.as_deref())
    })
}

/// Puts an entry back as it was written in the file (`entry_in`), its comments with it, over the one in its place where
/// there is one.
pub fn put_back_in_place(
    path: &Path,
    under: &str,
    fresh: &str,
    name: &str,
    entry: &str,
) -> Result<(), NotWritten> {
    edit(path, fresh, |text| with_entry(text, under, name, entry))
}

fn with_entry(
    text: &str,
    under: &str,
    name: &str,
    entry: &str,
) -> Result<Option<String>, NotWritten> {
    let there = parse_jsonc(text).and_then(|_| place_of(text, under, name));
    // Where it isn't there, its place is made first, laid out as the rest is.
    let made = match there {
        Some(_) => Some(text.to_owned()),
        None => edited(text, under, name, Some("null"))?,
    };
    Ok(made.and_then(|made| {
        let (from, to) = place_of(&made, under, name)?;
        let content = entry.to_owned();
        Some(applied(&made, &Edit { from, to, content }))
    }))
}

/// Where `name`'s value is in a file's text.
fn place_of(text: &str, under: &str, name: &str) -> Option<(usize, usize)> {
    let root = tree::read(text)?;
    let entry = root.field(under)?.field(name)?;
    Some((entry.from, entry.to))
}

/// The text of `name`'s value under a key of a file's text, as it is written there.
pub fn entry_in<'a>(text: &'a str, under: &str, name: &str) -> Option<&'a str> {
    let (from, to) = place_of(text, under, name)?;
    text.get(from..to)
}

/// Makes a change in a file's text, on the file as it is: one that changes meanwhile is read, and changed, again.
fn edit(
    path: &Path,
    fresh: &str,
    change: impl Fn(&str) -> Result<Option<String>, NotWritten>,
) -> Result<(), NotWritten> {
    const TIMES: usize = 5;
    for _ in 0..TIMES {
        let was = match fs::metadata(path) {
            Ok(there) if !there.is_file() => return Err(not_a_file(path).into()),
            // What isn't text can't be written back as it was.
            Ok(_) => Some(
                String::from_utf8(fs::read(path)?)
                    .map_err(|_| NotWritten::Unreadable(path.to_owned()))?,
            ),
            Err(_) => None,
        };
        let now = change(was.as_deref().unwrap_or(fresh))?
            .ok_or_else(|| NotWritten::Unreadable(path.to_owned()))?;
        if was.as_ref() == Some(&now) {
            return Ok(());
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        if put(path, was.as_deref(), &now)? {
            return Ok(());
        }
    }
    Err(NotWritten::Changing(path.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::super::files::parse_jsonc;
    use super::{edit, edited};

    /// Left behind, it would be `{ , }`, which no agent reads.
    #[test]
    fn an_only_entry_goes_with_the_comma_after_it() -> Result<(), super::NotWritten> {
        for text in [
            "{ \"mcp\": { \"a\": 1, }, }",
            "{\n  // Kept.\n  \"mcp\": {\n    \"a\": { \"b\": [1,], }, // theirs\n  },\n}\n",
            "{\"mcp\":{\"a\":1 /* one */ ,\n// two\n}}",
        ] {
            let left = edited(text, "mcp", "a", None)?.unwrap_or_default();
            let read = parse_jsonc(&left);
            assert_eq!(read, Some(serde_json::json!({ "mcp": {} })), "{left}");
            assert_eq!(left.contains("// theirs"), text.contains("// theirs"));
        }
        Ok(())
    }

    #[test]
    fn what_is_written_there_meanwhile_is_kept() -> Result<(), Box<dyn std::error::Error>> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("opencode.json");
        std::fs::write(&path, "one")?;
        let meanwhile = std::cell::Cell::new(Some("two"));
        let changed = edit(&path, "", |text| {
            if let Some(text) = meanwhile.take() {
                std::fs::write(&path, text)?;
            }
            Ok(Some(format!("{text} and ours")))
        });
        changed?;
        assert_eq!(std::fs::read_to_string(&path)?, "two and ours");
        // One that never holds still is left.
        let times = std::cell::Cell::new(0);
        let changed = edit(&path, "", |text| {
            times.set(times.get() + 1);
            std::fs::write(&path, times.get().to_string())?;
            Ok(Some(format!("{text} and ours")))
        });
        let error = changed.expect_err("never still").to_string();
        assert!(error.contains("kept changing"), "{error}");
        assert_eq!(std::fs::read_to_string(&path)?, times.get().to_string());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_new_file_is_the_persons_alone_and_one_there_keeps_its_mode()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("opencode.json");
        let write = |text: &'static str| edit(&path, "", move |_| Ok(Some(text.to_owned())));
        let mode = || std::fs::metadata(&path).map(|at| at.permissions().mode() & 0o777);
        write("one")?;
        assert_eq!(mode()?, 0o600);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
        write("two")?;
        assert_eq!(mode()?, 0o644);
        Ok(())
    }
}
