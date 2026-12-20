//! runtime.log, as Electron's main keeps it (apps/desktop/src/main/diagnostics/logs.ts, and the runtime's
//! `kit/files/logFile.ts`, whose file it is): what the runtime's process writes to stdout and stderr, a line at a time,
//! each stamped as it arrives, stderr's tagged, so a crash's last words are kept. The file turns over at 2 MB, keeping the
//! four before it. The shell's own lines about the runtime go there too, tagged `shell`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// The size the file turns over at, and how many before it are kept.
const MAX_BYTES: u64 = 2_000_000;
const KEEP: usize = 4;
/// A line longer than this is cut, as the runtime's own log cuts one.
const LONGEST_LINE: usize = 16 * 1024;

/// runtime.log, shared by the threads that write to it.
#[derive(Clone)]
pub struct RuntimeLog {
    file: Arc<Mutex<Turning>>,
}

struct Turning {
    path: PathBuf,
    file: Option<File>,
    size: u64,
}

impl RuntimeLog {
    pub fn open(dir: &Path) -> io::Result<RuntimeLog> {
        fs::create_dir_all(dir)?;
        let path = dir.join("runtime.log");
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(RuntimeLog {
            file: Arc::new(Mutex::new(Turning {
                path,
                file: Some(file),
                size,
            })),
        })
    }

    /// Writes one line, stamped, after `tag` where there is one.
    pub fn line(&self, tag: Option<&str>, text: &str) {
        let text = text.trim_end_matches(['\r', '\n']);
        let cut = if text.len() > LONGEST_LINE {
            &text[..floor_char(text, LONGEST_LINE)]
        } else {
            text
        };
        let ellipsis = if cut.len() < text.len() { "…" } else { "" };
        let line = match tag {
            Some(tag) => format!("{} {tag} {cut}{ellipsis}\n", stamp(SystemTime::now())),
            None => format!("{} {cut}{ellipsis}\n", stamp(SystemTime::now())),
        };
        let Ok(mut turning) = self.file.lock() else {
            return;
        };
        turning.write(line.as_bytes());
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
                    // A byte more than a line keeps, so one cut says so (`…`).
                    match read_line(&mut reader, &mut line, LONGEST_LINE + 1) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => log.line(tag, &String::from_utf8_lossy(&line)),
                    }
                }
            })
    }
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

impl Turning {
    fn write(&mut self, bytes: &[u8]) {
        if self.size > 0 && self.size + bytes.len() as u64 > MAX_BYTES {
            self.turn_over();
        }
        let Some(file) = self.file.as_mut() else {
            return;
        };
        // A log that can't be written to is no reason to stop what was logging.
        if file.write_all(bytes).is_ok() {
            self.size += bytes.len() as u64;
        }
    }

    /// Each file moves one further on, the oldest kept going, and a fresh one opens.
    fn turn_over(&mut self) {
        self.file = None;
        let numbered = |at: usize| self.path.with_file_name(format!("runtime.{at}.log"));
        let _ = fs::remove_file(numbered(KEEP));
        for at in (1..KEEP).rev() {
            let _ = fs::rename(numbered(at), numbered(at + 1));
        }
        let _ = fs::rename(&self.path, numbered(1));
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = 0;
    }
}

/// The last char boundary at or before `at`.
fn floor_char(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// A time as the log stamps it: ISO 8601, in UTC, to the millisecond, as JavaScript's `toISOString` says it.
pub fn stamp(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (days, of_day) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Days to a civil date (Howard Hinnant's `civil_from_days`).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month_shifted + 2) / 5 + 1;
    let month = if month_shifted < 10 {
        month_shifted + 3
    } else {
        month_shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600,
        of_day / 60 % 60,
        of_day % 60,
        since.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stamps_as_javascript_says_a_time() {
        assert_eq!(stamp(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // 2026-12-20T15:52:07.123Z and a leap day.
        assert_eq!(
            stamp(UNIX_EPOCH + Duration::from_millis(1_797_781_927_123)),
            "2026-12-20T15:52:07.123Z"
        );
        assert_eq!(
            stamp(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00.000Z"
        );
    }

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
        let dir = std::env::temp_dir().join(format!("althar-shell-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log = RuntimeLog::open(&dir).unwrap();
        log.line(None, "level=INFO message=Startup\n");
        log.line(Some("stderr"), "warning");
        let written = fs::read_to_string(dir.join("runtime.log")).unwrap();
        let lines: Vec<_> = written.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].ends_with("Z level=INFO message=Startup"),
            "{}",
            lines[0]
        );
        assert!(lines[1].ends_with("Z stderr warning"), "{}", lines[1]);

        let long = "x".repeat(10_000);
        for _ in 0..1_200 {
            log.line(None, &long);
        }
        for at in 1..=KEEP {
            assert!(
                dir.join(format!("runtime.{at}.log")).exists(),
                "runtime.{at}.log"
            );
        }
        assert!(!dir.join(format!("runtime.{}.log", KEEP + 1)).exists());
        assert!(fs::metadata(dir.join("runtime.log")).unwrap().len() <= MAX_BYTES);
        let _ = fs::remove_dir_all(&dir);
    }
}
