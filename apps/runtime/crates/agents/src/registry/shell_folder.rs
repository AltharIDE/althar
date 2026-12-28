//! Where an agent's shell is now. Its shell keeps the folder a `cd` took it to from one command to the next, and a
//! permission request doesn't say where that is. Claude Code writes the folder on every entry of its session's transcript
//! (`cwd`), so the last entry says where its next command runs.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::json;

/// How much of a transcript's end is read: its last entries, each a line of JSON.
const TAIL: u64 = 256 * 1024;

/// Claude Code's name for a project's folder of transcripts: its path with every other character than a letter or digit
/// a dash, each of the two units of one beyond the first plane its own.
fn project_name(cwd: &str) -> String {
    cwd.encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_alphanumeric() => char::from(byte),
            _ => '-',
        })
        .collect()
}

/// The end of a file, as text: none where it can't be read.
fn tail_of(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL))).ok()?;
    let mut read = Vec::new();
    file.take(TAIL).read_to_end(&mut read).ok()?;
    Some(String::from_utf8_lossy(&read).into_owned())
}

/// The transcript of a Claude Code session in `home` started in `cwd`: in its project's folder, or, where Claude Code
/// shortened a long path's name, whichever project's folder holds it.
fn transcript_of(home: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    let file = format!("{session_id}.jsonl");
    let projects = home.join("projects");
    let named = projects.join(project_name(cwd)).join(&file);
    if named.exists() {
        return Some(named);
    }
    std::fs::read_dir(&projects)
        .ok()?
        .flatten()
        .map(|folder| folder.path().join(&file))
        .find(|path| path.exists())
}

/// The newest `cwd` among a transcript's lines, read from its end.
fn last_folder(text: &str) -> Option<String> {
    text.rsplit('\n')
        .filter(|line| line.contains("\"cwd\""))
        .find_map(|line| {
            // The tail's first line is cut short; any other that isn't JSON says nothing either.
            let entry = json::parse(line).ok()?;
            let cwd = entry.get("cwd")?.as_str()?;
            (!cwd.is_empty()).then(|| cwd.to_owned())
        })
}

/// Where a session's shell is, read again each time it is asked: its transcript is found once.
#[derive(Debug)]
pub struct ShellFolder {
    home: PathBuf,
    cwd: String,
    session_id: String,
    transcript: OnceLock<PathBuf>,
}

impl ShellFolder {
    /// Of a Claude Code session: `home`, the account's folder; `cwd`, where the session started.
    pub(super) fn of_claude(home: &str, cwd: &str, session_id: &str) -> Self {
        Self {
            home: PathBuf::from(home),
            cwd: cwd.to_owned(),
            session_id: session_id.to_owned(),
            transcript: OnceLock::new(),
        }
    }

    /// The folder: none where there is no transcript yet, or it names none.
    pub fn now(&self) -> Option<String> {
        let transcript = match self.transcript.get() {
            Some(found) => found,
            None => {
                let found = transcript_of(&self.home, &self.cwd, &self.session_id)?;
                self.transcript.get_or_init(|| found)
            }
        };
        last_folder(&tail_of(transcript)?)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    const WORKTREE: &str = "/Users/someone/Charrette/meridian/retry/app";

    fn entry(cwd: &str, said: &str) -> String {
        format!(
            "{}\n",
            json!({ "type": "assistant", "cwd": cwd, "said": said })
        )
    }

    /// A transcript in a home's folder of this name, not there yet, and the home.
    fn transcript(folder: &str, session: &str) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("a home");
        let folder = home.path().join("projects").join(folder);
        fs::create_dir_all(&folder).expect("a project's folder");
        (home, folder.join(format!("{session}.jsonl")))
    }

    fn of(home: &tempfile::TempDir, session: &str) -> ShellFolder {
        ShellFolder::of_claude(&home.path().to_string_lossy(), WORKTREE, session)
    }

    #[test]
    fn is_the_newest_entrys_folder_read_again_each_time() {
        let name = "-Users-someone-Charrette-meridian-retry-app";
        let (home, path) = transcript(name, "abc-123");
        let shell = of(&home, "abc-123");
        // No transcript yet: nothing to say.
        assert_eq!(shell.now(), None);
        let inner = format!("{WORKTREE}/packages/ui");
        let mut said = entry(WORKTREE, "") + &entry(&inner, "");
        fs::write(&path, &said).expect("written");
        assert_eq!(shell.now().as_deref(), Some(&*inner));
        // An entry without one, or a line cut short, says nothing; the newest that does is where it is.
        said += "{\"type\":\"summary\"}\n{\"cwd\": \"/cut";
        fs::write(&path, &said).expect("written");
        assert_eq!(shell.now().as_deref(), Some(&*inner));
        said += &format!("\n{}", entry(WORKTREE, ""));
        fs::write(&path, &said).expect("written");
        assert_eq!(shell.now().as_deref(), Some(WORKTREE));
    }

    #[test]
    fn is_found_where_claude_code_named_the_folder_otherwise() {
        let name = "-Users-someone-Charrette-meridian-retry-ap-1a2b3c";
        let (home, path) = transcript(name, "def-456");
        let last = format!("{WORKTREE}/src");
        // The first is longer than all that is read of the file.
        let said = entry(&format!("{WORKTREE}/docs"), &"x".repeat(300_000)) + &entry(&last, "");
        fs::write(path, said).expect("written");
        assert_eq!(of(&home, "def-456").now(), Some(last));
        assert_eq!(of(&home, "none-such").now(), None);
    }
}
