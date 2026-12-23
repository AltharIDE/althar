//! runtime.log, as Electron's main keeps it (apps/desktop/src/main/diagnostics/logs.ts, on the same `LogFile` main.log is
//! kept in): what the runtime's process writes to stdout and stderr, a line at a time, each stamped as it arrives,
//! stderr's tagged, so a crash's last words are kept. The file turns over at 2 MB, keeping the four before it, and nothing
//! older than a week. The shell's own lines about the runtime go there too, tagged `shell`. In development what the runtime
//! writes is passed on to the terminal too.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::Duration;

use crate::diagnostics::logs::{KEEP, LogFile};

/// The size the file turns over at.
const MAX_BYTES: u64 = 2_000_000;
/// The most of a line that is read, in bytes: more than the 4,000 characters the file keeps of one, whatever they are.
const LONGEST_LINE: usize = 16 * 1024 + 1;

/// runtime.log, shared by the threads that write to it.
#[derive(Clone)]
pub struct RuntimeLog {
    file: LogFile,
    pass_on: bool,
}

impl RuntimeLog {
    /// Opens it in `dir`; `pass_on` has what the runtime writes go to the terminal too, as in development.
    pub fn open(dir: &Path, pass_on: bool) -> io::Result<RuntimeLog> {
        std::fs::create_dir_all(dir)?;
        Ok(RuntimeLog {
            file: LogFile::open(dir, "runtime", MAX_BYTES, KEEP),
            pass_on,
        })
    }

    /// Writes one line, stamped, after `tag` where there is one.
    pub fn line(&self, tag: Option<&str>, text: &str) {
        self.file.raw(text, tag);
    }

    /// Waits, up to `most`, for everything written so far to be on disk.
    pub fn flush(&self, most: Duration) {
        self.file.flush(most);
    }

    /// Copies a stream into the log a line at a time until it ends, as the runtime's stdout or stderr: on a thread of
    /// its own, since it waits on the process.
    pub fn keep(
        &self,
        stream: impl Read + Send + 'static,
        tag: Option<&'static str>,
        name: &str,
    ) -> io::Result<std::thread::JoinHandle<()>> {
        let log = self.clone();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match read_line(&mut reader, &mut line, LONGEST_LINE) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if log.pass_on {
                                pass_on(&line);
                            }
                            log.line(tag, &String::from_utf8_lossy(&line));
                        }
                    }
                }
            })
    }
}

/// To the terminal, all of it by stderr: stdout is the app's own, which a test's driver may speak on. A terminal that is
/// gone is no reason to stop.
fn pass_on(line: &[u8]) {
    let _ = io::stderr().write_all(line);
}

/// Reads a line into `line`, keeping at most `most` bytes of it and passing over the rest, so a process that writes
/// without end and never a newline is held to that, not to all it wrote: how many bytes it read, none at the end.
fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>, most: usize) -> io::Result<usize> {
    let mut read = 0;
    loop {
        let (ended, used) = {
            let available = match reader.fill_buf() {
                Ok(available) => available,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if available.is_empty() {
                return Ok(read);
            }
            let (ended, used) = match available.iter().position(|byte| *byte == b'\n') {
                Some(at) => (true, at + 1),
                None => (false, available.len()),
            };
            let room = most.saturating_sub(line.len());
            line.extend_from_slice(&available[..used.min(room)]);
            (ended, used)
        };
        reader.consume(used);
        read += used;
        if ended {
            return Ok(read);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_line_no_longer_than_it_keeps_however_long_it_runs() {
        let mut written = vec![b'x'; 1_000_000];
        written.extend_from_slice(b"\nnext\nlast");
        let mut reader = BufReader::with_capacity(4096, &written[..]);
        let mut line = Vec::new();
        assert_eq!(read_line(&mut reader, &mut line, 100).unwrap(), 1_000_001);
        assert_eq!(line, vec![b'x'; 100]);
        line.clear();
        assert_eq!(read_line(&mut reader, &mut line, 100).unwrap(), 5);
        assert_eq!(line, b"next\n");
        line.clear();
        assert_eq!(read_line(&mut reader, &mut line, 100).unwrap(), 4);
        assert_eq!(line, b"last");
        line.clear();
        assert_eq!(read_line(&mut reader, &mut line, 100).unwrap(), 0);
    }

    #[test]
    fn writes_each_line_stamped_and_tagged_and_turns_over_keeping_four() {
        let dir = tempfile::tempdir().unwrap();
        let log = RuntimeLog::open(dir.path(), false).unwrap();
        log.line(None, "level=INFO message=Startup\n");
        log.line(Some("stderr"), "warning");
        log.flush(Duration::from_secs(5));
        let written = std::fs::read_to_string(dir.path().join("runtime.log")).unwrap();
        let lines: Vec<_> = written.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].ends_with("Z level=INFO message=Startup"),
            "{}",
            lines[0]
        );
        assert!(lines[1].ends_with("Z stderr warning"), "{}", lines[1]);

        // A line is cut at 4,000 characters, as main.log's are.
        let long = "x".repeat(10_000);
        for _ in 0..3_000 {
            log.line(None, &long);
        }
        log.flush(Duration::from_secs(20));
        for at in 1..=KEEP {
            assert!(
                dir.path().join(format!("runtime.{at}.log")).exists(),
                "runtime.{at}.log"
            );
        }
        assert!(
            !dir.path()
                .join(format!("runtime.{}.log", KEEP + 1))
                .exists()
        );
        let current = std::fs::read_to_string(dir.path().join("runtime.log")).unwrap();
        assert!(current.len() as u64 <= MAX_BYTES);
        let last = current.lines().last().unwrap();
        assert!(last.ends_with('…') && last.chars().count() < 4_100);
    }

    #[test]
    fn turns_over_a_file_last_written_more_than_a_week_ago() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runtime.log");
        std::fs::write(&path, "old\n").unwrap();
        let week = std::time::SystemTime::now() - Duration::from_secs(8 * 24 * 60 * 60);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(week).unwrap();
        let log = RuntimeLog::open(dir.path(), false).unwrap();
        log.line(None, "new");
        log.flush(Duration::from_secs(5));
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.ends_with(" new\n") && !written.contains("old"),
            "{written}"
        );
    }
}
