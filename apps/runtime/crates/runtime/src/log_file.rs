//! One of Althar's log files (packages/runtime/src/kit/files/logFile.ts): the agents' (agents.log), or the command line's own
//! (cli.log), each written by one process alone. One that grows past its size starts afresh, the ones before it kept beside it
//! as name.1.log and on, up to a few; what is older than a week goes as the file is opened or turned over.

use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use althar_kit::clock::iso_of_millis;

/// How long a log is kept (`KEPT_FOR`).
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The size the file turns over at.
const MOST: u64 = 2_000_000;
/// How many earlier files are kept beside it.
const KEEP: usize = 4;
/// A line longer than this is cut, so one runaway line can't fill the file (`LONGEST_LINE`).
pub(crate) const LONGEST: usize = 4_000;
/// One of the app's log files, and those before it.
pub struct LogFile {
    folder: PathBuf,
    name: &'static str,
    file: Option<File>,
    size: u64,
}

impl LogFile {
    /// Opens it, its folder made where it isn't there.
    pub fn open(folder: &Path, name: &'static str, now: SystemTime) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let mut log = Self {
            folder: folder.to_owned(),
            name,
            file: None,
            size: 0,
        };
        // A file last written to more than a week ago starts afresh, so a quiet app's log doesn't hold old lines for ever.
        if log.is_old(&log.at(0), now) {
            log.move_on();
        }
        log.prune(now);
        log.reopen()?;
        Ok(log)
    }

    /// Its files, the current one first: name.log, name.1.log, …
    fn at(&self, back: usize) -> PathBuf {
        let name = self.name;
        self.folder.join(match back {
            0 => format!("{name}.log"),
            back => format!("{name}.{back}.log"),
        })
    }

    fn is_old(&self, path: &Path, now: SystemTime) -> bool {
        let modified = std::fs::metadata(path).and_then(|found| found.modified());
        modified.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT_FOR))
    }

    /// Each file takes the name of the one before it, the oldest going.
    fn move_on(&self) {
        for back in (0..KEEP).rev() {
            // Not there yet, for most.
            let _ = std::fs::rename(self.at(back), self.at(back + 1));
        }
    }

    /// Takes away what is older than it is kept for, and what is beyond the files it keeps.
    fn prune(&self, now: SystemTime) {
        let Ok(found) = std::fs::read_dir(&self.folder) else {
            return;
        };
        for one in found.filter_map(Result::ok) {
            let entry = one.file_name();
            let back = entry
                .to_str()
                .and_then(|entry| entry.strip_prefix(self.name)?.strip_prefix('.'))
                .and_then(|entry| entry.strip_suffix(".log")?.parse::<usize>().ok());
            if back.is_some_and(|back| back > KEEP || self.is_old(&one.path(), now)) {
                let _ = std::fs::remove_file(one.path());
            }
        }
    }

    fn reopen(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.at(0))?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }

    /// Text as it came, a line at a time, each with when it came and `tag`, where it has one. A log that can't be written is no reason to stop
    /// what was logging.
    pub fn raw(&mut self, text: &str, tag: Option<&str>, at: i64) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let stamp = iso_of_millis(at);
        let tag = tag.map(|tag| format!("{tag} ")).unwrap_or_default();
        for line in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
            let mut kept: String = line.chars().take(LONGEST).collect();
            if kept.len() < line.len() {
                kept.push('…');
            }
            self.write(&format!("{stamp} {tag}{kept}\n"));
        }
    }

    fn write(&mut self, line: &str) {
        let length = line.len() as u64;
        if self.size > 0 && self.size + length > MOST {
            self.file = None;
            self.move_on();
            self.prune(SystemTime::now());
            let _ = self.reopen();
        }
        if let Some(file) = &mut self.file
            && file.write_all(line.as_bytes()).is_ok()
        {
            self.size += length;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(folder: &Path, name: &str) -> String {
        std::fs::read_to_string(folder.join(name)).unwrap_or_default()
    }

    #[test]
    fn turns_over_and_keeps_a_few() {
        let folder = tempfile::tempdir().unwrap();
        for back in 0..=5 {
            let name = match back {
                0 => "cli.log".to_owned(),
                back => format!("cli.{back}.log"),
            };
            std::fs::write(folder.path().join(name), format!("{back}\n")).unwrap();
        }
        let mut log = LogFile::open(folder.path(), "cli", SystemTime::now()).unwrap();
        // What is beyond those it keeps goes as it opens.
        assert!(!folder.path().join("cli.5.log").exists());
        log.size = MOST;
        log.raw("fresh\n", None, 1_700_000_000_000);
        assert!(said(folder.path(), "cli.log").ends_with("Z fresh\n"));
        assert_eq!(said(folder.path(), "cli.1.log"), "0\n");
        assert_eq!(said(folder.path(), "cli.4.log"), "3\n");
    }

    #[test]
    fn starts_afresh_after_a_week() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("cli.log"), "old\n").unwrap();
        std::fs::write(folder.path().join("cli.1.log"), "older\n").unwrap();
        let later = SystemTime::now() + KEPT_FOR + Duration::from_secs(60);
        LogFile::open(folder.path(), "cli", later).unwrap();
        assert_eq!(said(folder.path(), "cli.log"), "");
        assert!(!folder.path().join("cli.1.log").exists());
        assert!(!folder.path().join("cli.2.log").exists());
    }
}
