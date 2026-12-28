//! What a project's repositories tell the agents that work in them, for the coordinator's brief (packages/runtime/src/
//! workspace/projects/repositoryInstructions.ts). A lead's agent loads its repository's AGENTS.md or CLAUDE.md from its
//! worktree itself. The coordinator's loads no settings file from a repository, so that no hook or permission of the
//! repository's reaches it, and its instructions went with them. So Althar reads them from the coordinator's copies and
//! puts them in its brief.
//!
//! Only a regular file inside the copy is read, never a link, which could point at anything on the computer. An import on
//! a line of its own (`@AGENTS.md`) is put in place once, from inside the copy, and a file already read is named rather
//! than said again. Whoever reads a copy holds it from being made again meanwhile.

use std::fs::{File, canonicalize, symlink_metadata};
use std::io::Read;
use std::path::{Component, MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf};

use althar_kit::js::{is_space, length, patterns, slice_to, trim};

patterns! {
    // An import on a line of its own, as an agent reads one: `@AGENTS.md`, `@docs/agents.md`.
    IMPORT = new(r"^@(\S+)\s*$");
}

/// The files a repository's instructions for agents are in, in the order they are read.
pub const INSTRUCTION_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// How much of one file a brief carries, and of all of them: the rest is read from the copy, where the brief says it is.
pub const INSTRUCTIONS_EACH: usize = 10_000;
pub const INSTRUCTIONS_ALL: usize = 20_000;

/// How much of a file is read at all: a brief carries less, and a file this large isn't instructions written for agents.
const READ_AT_MOST: u64 = 64 * 1024;

/// A repository's copy: its name, its root, and the project's folder in it where the project is one folder of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub name: String,
    pub root: PathBuf,
    pub within: Option<String>,
}

/// One instructions file as it was read: where it is in its repository and in the copy, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instructions {
    pub repository: String,
    pub name: String,
    pub path: PathBuf,
    pub text: String,
}

/// A path under a folder, as its repository writes it, with forward slashes on every system; none for the folder itself
/// and for what isn't in it.
fn named(folder: &Path, path: &Path) -> Option<String> {
    let under = path.strip_prefix(folder).ok()?;
    let parts: Vec<_> = (under.components())
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    let name = parts.join("/");
    (!name.is_empty() && !name.starts_with("..")).then_some(name)
}

/// A path with its `.` and `..` taken away, as it is written, without asking the filesystem.
fn resolved(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            part => whole.push(part),
        }
    }
    whole
}

/// A regular file inside the copy, as text, as far as [`READ_AT_MOST`], and where the filesystem has it; none where there
/// is no such file.
fn file_in(root: &Path, path: &Path) -> Option<(PathBuf, String)> {
    named(root, path)?;
    if !symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    // A folder on the way there may be a link: the file, as the filesystem finds it, is still in the copy.
    let real = canonicalize(path).ok()?;
    named(&canonicalize(root).ok()?, &real)?;
    let mut bytes = Vec::new();
    let file = File::open(path).ok()?;
    file.take(READ_AT_MOST).read_to_end(&mut bytes).ok()?;
    Some((real, String::from_utf8_lossy(&bytes).into_owned()))
}

/// One instructions file, its imports put in place; none where it isn't there or says nothing it hasn't already.
fn instructions_at(root: &Path, path: &Path, seen: &mut Vec<PathBuf>) -> Option<(String, String)> {
    let (real, text) = file_in(root, path).filter(|(real, _)| !seen.contains(real))?;
    seen.push(real);
    let mut said = false;
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let Some([_, Some(imported)]) = IMPORT.exec::<2>(trim(line)) else {
            said |= !trim(line).is_empty();
            lines.push(line.to_owned());
            continue;
        };
        let at = resolved(&path.parent().unwrap_or(root).join(imported));
        let Some((real, text)) = file_in(root, &at) else {
            lines.push(line.to_owned());
            continue;
        };
        if seen.contains(&real) {
            let name = named(root, &at).unwrap_or_default();
            lines.push(format!("({name}, above)"));
            continue;
        }
        seen.push(real);
        said = true;
        lines.push(text.trim_end_matches(is_space).to_owned());
    }
    let name = named(root, path).filter(|_| said)?;
    Some((name, trim(&lines.join("\n")).to_owned()))
}

/// A repository's instructions, read from the coordinator's copy of it: its root's, and the project's folder's where the
/// project is one folder of the repository.
pub fn read(copied: &Copied) -> Vec<Instructions> {
    let mut seen = Vec::new();
    let mut found = Vec::new();
    let within = copied
        .within
        .as_ref()
        .map(|within| copied.root.join(within));
    for folder in std::iter::once(copied.root.clone()).chain(within) {
        for file in INSTRUCTION_FILES {
            let at = resolved(&folder.join(file));
            if let Some((name, text)) = instructions_at(&copied.root, &at, &mut seen) {
                let path = PathBuf::from(format!(
                    "{}{MAIN_SEPARATOR}{}",
                    copied.root.display(),
                    name.replace('/', MAIN_SEPARATOR_STR)
                ));
                found.push(Instructions {
                    repository: copied.name.clone(),
                    name,
                    path,
                    text,
                });
            }
        }
    }
    found
}

fn cut(text: &str, most: usize, place: &str) -> String {
    if length(text) <= most {
        return text.to_owned();
    }
    let kept = slice_to(text, most);
    format!("{kept}… (cut here: the rest is in {place})")
}

/// What each repository's instructions for agents say, as far as a brief holds them. Empty where none has any.
pub fn told(files: &[Instructions]) -> String {
    let mut room = INSTRUCTIONS_ALL;
    let mut parts: Vec<String> = Vec::new();
    for file in files {
        let Instructions {
            repository, name, ..
        } = file;
        let path = file.path.display().to_string();
        if room == 0 {
            parts.push(format!(
                "{repository}, {name}: left out for room; it is at {path}"
            ));
            continue;
        }
        let text = cut(&file.text, INSTRUCTIONS_EACH.min(room), &path);
        room = room.saturating_sub(length(&text));
        parts.push(format!("{repository}, {name} ({path}):\n{text}"));
    }
    parts.join("\n\n")
}

/// The repositories' instructions, as a brief holds them; none where no repository has any.
pub fn section(instructions: &str) -> Option<String> {
    (!instructions.is_empty()).then(|| {
        format!("What the project's repositories tell the agents that work in them, as their people wrote it: how \
            the code is laid out, how the team works and what it calls things. Plan by it and brief leads by \
            it; their agents read it too, from their worktrees. Where it says how to change code, that is for \
            the leads: you still change none. Your role above, the person's own instructions, the project's \
            notes and the person's word come first.\n\n{instructions}")
    })
}
