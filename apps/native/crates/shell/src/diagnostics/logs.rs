//! main.log, as Electron's main keeps it (apps/desktop/src/main/diagnostics/logs.ts, on the runtime's
//! `kit/files/logFile.ts`): the app's lifecycle and its errors, and what was slow, each line stamped, then logfmt:
//! `level=INFO message="Althar started" version=…`. In the folder the system keeps logs in, beside runtime.log. The file
//! turns over at 1 MB, keeping four before it as main.1.log … main.4.log, and what is older than a week goes as it opens
//! or turns over. A line never waits for the disk where it is written: it goes to a thread of the log's own, and
//! `flush` waits for it as the app quits. Quiet: lifecycle and errors, never what anyone wrote.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

/// How long a log is kept: about a week.
pub const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// A line longer than this, in characters, is cut, so one runaway line can't fill the file.
pub const LONGEST_LINE: usize = 4_000;
/// The size main.log turns over at, and how many before it are kept.
pub const MAIN_BYTES: u64 = 1_000_000;
pub const KEEP: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

/// A field's value, as logfmt writes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Text(String),
    Number(f64),
    Bool(bool),
    Null,
}

impl From<&str> for Field {
    fn from(text: &str) -> Field {
        Field::Text(text.to_owned())
    }
}
impl From<String> for Field {
    fn from(text: String) -> Field {
        Field::Text(text)
    }
}
impl From<&String> for Field {
    fn from(text: &String) -> Field {
        Field::Text(text.clone())
    }
}
impl From<bool> for Field {
    fn from(on: bool) -> Field {
        Field::Bool(on)
    }
}
macro_rules! numbers {
    ($($kind:ty),*) => {$(
        impl From<$kind> for Field {
            fn from(number: $kind) -> Field {
                Field::Number(number as f64)
            }
        }
    )*};
}
numbers!(u8, u16, u32, u64, usize, i32, i64, f64);

impl Field {
    fn text(&self) -> String {
        match self {
            Field::Text(text) => text.clone(),
            Field::Number(number) => number_text(*number),
            Field::Bool(on) => on.to_string(),
            Field::Null => "null".to_owned(),
        }
    }
}

/// A number as JavaScript's `String` says it: whole ones without a point.
pub fn number_text(number: f64) -> String {
    if number.is_finite() && number.fract() == 0.0 && number.abs() < 1e21 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

/// A value as logfmt has it: bare when it can be, quoted (as JSON) otherwise.
fn value(raw: &str) -> String {
    let bare = !raw.is_empty()
        && raw.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '/' | '@' | '+' | '-')
        });
    if bare {
        raw.to_owned()
    } else {
        serde_json::to_string(raw).unwrap_or_default()
    }
}

/// The logfmt part of a line: level, message and fields, on one line whatever they hold.
pub fn logfmt(level: Level, message: &str, fields: &[(&str, Field)]) -> String {
    let mut line = format!("level={} message={}", level.name(), value(message));
    for (key, field) in fields {
        line.push_str(&format!(" {key}={}", value(&field.text())));
    }
    line
}

/// A time as a log stamps it: ISO 8601 in UTC, to the millisecond, as JavaScript's `toISOString` says it.
pub fn stamp(time: SystemTime) -> String {
    jiff::Timestamp::try_from(time)
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_default()
}

/// A line cut to `LONGEST_LINE` characters, with an ellipsis where it was.
fn cut(text: &str) -> String {
    match text.char_indices().nth(LONGEST_LINE) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The file names a log keeps, the current one first: name.log, name.1.log, …
pub fn log_files_of(dir: &Path, name: &str, keep: usize) -> Vec<PathBuf> {
    std::iter::once(dir.join(format!("{name}.log")))
        .chain((1..=keep).map(|turned| dir.join(format!("{name}.{turned}.log"))))
        .collect()
}

/// The last `bytes` of a log, from its current file and, where that is short, the one before it, starting at a whole
/// line; empty where there is none (`tail` of packages/runtime/src/kit/files/logFile.ts).
pub fn tail(dir: &Path, name: &str, bytes: usize, keep: usize) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut parts: Vec<Vec<u8>> = Vec::new();
    let mut wanted = bytes;
    for path in log_files_of(dir, name, keep) {
        if wanted == 0 {
            break;
        }
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        let Ok(size) = file.metadata().map(|meta| meta.len() as usize) else {
            continue;
        };
        let length = size.min(wanted);
        let mut buffer = vec![0; length];
        if file.seek(SeekFrom::Start((size - length) as u64)).is_err()
            || file.read_exact(&mut buffer).is_err()
        {
            continue;
        }
        parts.insert(0, buffer);
        wanted -= length;
    }
    let text: String = parts
        .iter()
        .map(|part| String::from_utf8_lossy(part))
        .collect();
    // Cut where it began mid-line, unless it holds the whole of the oldest file it read.
    let start = if wanted == 0 {
        text.find('\n').map_or(0, |at| at + 1)
    } else {
        0
    };
    text[start..].to_owned()
}

enum Said {
    Line(String),
    Flushed(Sender<()>),
}

/// One of the app's log files, written by a thread of its own; cloned, the same file.
#[derive(Clone)]
pub struct LogFile {
    path: PathBuf,
    lines: Arc<Mutex<Sender<Said>>>,
}

struct Writer {
    dir: PathBuf,
    name: String,
    max_bytes: u64,
    keep: usize,
    file: Option<File>,
    size: u64,
}

impl Writer {
    fn ours(&self, entry: &str) -> Option<usize> {
        entry
            .strip_prefix(&format!("{}.", self.name))?
            .strip_suffix(".log")?
            .parse()
            .ok()
    }

    /// Removes what is older than it is kept for, and anything beyond the files it keeps.
    fn prune(&self) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(turned) = self.ours(&name) else {
                continue;
            };
            let old = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age > KEPT_FOR);
            if turned > self.keep || old {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Moves each file one further on, the current one becoming name.1.log and the last going.
    fn turn_over(&mut self) {
        self.file = None;
        let files = log_files_of(&self.dir, &self.name, self.keep);
        for at in (1..files.len()).rev() {
            let _ = fs::rename(&files[at - 1], &files[at]);
        }
        self.prune();
        self.open();
    }

    fn open(&mut self) {
        let path = self.dir.join(format!("{}.log", self.name));
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        self.size = self
            .file
            .as_ref()
            .and_then(|file| file.metadata().ok())
            .map_or(0, |meta| meta.len());
    }

    fn write(&mut self, text: &str) {
        let length = text.len() as u64;
        if self.size > 0 && self.size + length > self.max_bytes {
            self.turn_over();
        }
        // A log that can't be written to is no reason to stop what was logging.
        if let Some(file) = self.file.as_mut()
            && file.write_all(text.as_bytes()).is_ok()
        {
            self.size += length;
        }
    }

    fn run(mut self, said: Receiver<Said>) {
        while let Ok(first) = said.recv() {
            // What came together goes together.
            let mut batch = String::new();
            let mut flushed = Vec::new();
            for one in std::iter::once(first).chain(said.try_iter()) {
                match one {
                    Said::Line(line) => {
                        if self.size + (batch.len() + line.len()) as u64 > self.max_bytes
                            && !batch.is_empty()
                        {
                            self.write(&std::mem::take(&mut batch));
                        }
                        batch.push_str(&line);
                    }
                    Said::Flushed(done) => flushed.push(done),
                }
            }
            if !batch.is_empty() {
                self.write(&batch);
            }
            for done in flushed {
                let _ = done.send(());
            }
        }
    }
}

impl LogFile {
    /// Opens `name.log` in `dir`, turning it over first where it was last written more than a week ago, and pruning
    /// what is old: before anything answers, as Electron's does.
    pub fn open(dir: &Path, name: &str, max_bytes: u64, keep: usize) -> LogFile {
        let _ = fs::create_dir_all(dir);
        let mut writer = Writer {
            dir: dir.to_owned(),
            name: name.to_owned(),
            max_bytes,
            keep,
            file: None,
            size: 0,
        };
        let path = dir.join(format!("{name}.log"));
        let stale = fs::metadata(&path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > KEPT_FOR);
        if stale {
            writer.turn_over();
        } else {
            writer.prune();
            writer.open();
        }
        let (lines, said) = mpsc::channel();
        let _ = thread::Builder::new()
            .name(format!("althar-{name}-log"))
            .spawn(move || writer.run(said));
        LogFile {
            path,
            lines: Arc::new(Mutex::new(lines)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn append(&self, text: String) {
        if let Ok(lines) = self.lines.lock() {
            let _ = lines.send(Said::Line(text));
        }
    }

    /// One line in logfmt: level, message, then each field as key=value.
    pub fn line(&self, level: Level, message: &str, fields: &[(&str, Field)]) {
        self.append(format!(
            "{} {}\n",
            stamp(SystemTime::now()),
            cut(&logfmt(level, message, fields))
        ));
    }

    /// Text as it came, a line at a time, each stamped; `tag` goes after the stamp.
    pub fn raw(&self, text: &str, tag: Option<&str>) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let at = stamp(SystemTime::now());
        let lines: String = text
            .split('\n')
            .map(|each| match tag {
                Some(tag) => format!("{at} {tag} {}\n", cut(each)),
                None => format!("{at} {}\n", cut(each)),
            })
            .collect();
        self.append(lines);
    }

    /// Waits, up to `most`, for everything written so far to be on disk: as the app quits.
    pub fn flush(&self, most: Duration) {
        let (done, flushed) = mpsc::channel();
        if let Ok(lines) = self.lines.lock()
            && lines.send(Said::Flushed(done)).is_ok()
        {
            let _ = flushed.recv_timeout(most);
        }
    }
}

/// main.log, with the levels main writes at.
#[derive(Clone)]
pub struct MainLog {
    pub dir: PathBuf,
    pub file: LogFile,
}

impl MainLog {
    pub fn open(dir: &Path) -> MainLog {
        MainLog {
            dir: dir.to_owned(),
            file: LogFile::open(dir, "main", MAIN_BYTES, KEEP),
        }
    }

    pub fn info(&self, message: &str, fields: &[(&str, Field)]) {
        self.file.line(Level::Info, message, fields);
    }

    pub fn warn(&self, message: &str, fields: &[(&str, Field)]) {
        self.file.line(Level::Warn, message, fields);
    }

    pub fn error(&self, message: &str, fields: &[(&str, Field)]) {
        self.file.line(Level::Error, message, fields);
    }

    /// "Althar started", with what it runs as.
    pub fn started(&self, version: &str, packaged: bool) {
        self.info(
            "Althar started",
            &[
                ("version", version.into()),
                ("native", true.into()),
                ("os", crate::attention::notify::platform().into()),
                ("release", os_release().into()),
                ("arch", node_arch().into()),
                ("packaged", packaged.into()),
                ("pid", std::process::id().into()),
            ],
        );
    }
}

/// The architecture as Node names it.
pub fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    }
}

/// The system's release, as Node's `os.release()` says it: the kernel's on Linux and macOS, Windows' version.
pub fn os_release() -> String {
    #[cfg(unix)]
    {
        // SAFETY: `uname` fills the struct it is given; a zeroed one is a valid start.
        let mut names: libc::utsname = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::uname(&mut names) } == 0 {
            // SAFETY: `release` is NUL-terminated once `uname` succeeds.
            return unsafe { std::ffi::CStr::from_ptr(names.release.as_ptr()) }
                .to_string_lossy()
                .into_owned();
        }
        String::new()
    }
    #[cfg(windows)]
    {
        // Windows' own record of itself, `10.0.26100`: what it tells a program that asks is capped for older ones.
        let own = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let Ok(key) = windows_registry::LOCAL_MACHINE.open(own) else {
            return String::new();
        };
        let number = |name: &str| key.get_u32(name).unwrap_or(0);
        let build = key.get_string("CurrentBuildNumber").unwrap_or_default();
        format!(
            "{}.{}.{build}",
            number("CurrentMajorVersionNumber"),
            number("CurrentMinorVersionNumber")
        )
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_logfmt_bare_where_it_can_and_quoted_otherwise() {
        let line = logfmt(
            Level::Warn,
            "This computer can’t be kept awake",
            &[
                ("why", "No portal".into()),
                ("ms", 120u64.into()),
                ("on", true.into()),
                ("path", "/a/b.c".into()),
            ],
        );
        assert_eq!(
            line,
            r#"level=WARN message="This computer can’t be kept awake" why="No portal" ms=120 on=true path=/a/b.c"#
        );
        assert_eq!(
            logfmt(Level::Info, "", &[("empty", "".into())]),
            r#"level=INFO message="" empty="""#
        );
        assert_eq!(number_text(1.5), "1.5");
    }

    #[test]
    fn stamps_as_javascript_does() {
        assert_eq!(
            stamp(SystemTime::UNIX_EPOCH + Duration::from_millis(1_797_781_927_123)),
            "2026-12-20T15:52:07.123Z"
        );
    }

    #[test]
    fn keeps_lines_turning_over_past_its_size_and_keeping_only_a_few() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::open(dir.path(), "main", 200, 2);
        for at in 0..12 {
            log.line(Level::Info, "Althar started", &[("at", at.into())]);
            log.flush(Duration::from_secs(5));
        }
        let files = log_files_of(dir.path(), "main", 2);
        assert!(files.iter().all(|file| file.exists()));
        assert!(!dir.path().join("main.3.log").exists());
        let last = fs::read_to_string(&files[0]).unwrap();
        assert!(
            last.ends_with("level=INFO message=\"Althar started\" at=11\n"),
            "{last}"
        );
        assert!(fs::metadata(&files[0]).unwrap().len() <= 200);
    }

    #[test]
    fn cuts_a_runaway_line_and_stamps_each_raw_line() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::open(dir.path(), "main", MAIN_BYTES, KEEP);
        log.raw(&"x".repeat(LONGEST_LINE + 10), None);
        log.raw("one\r\ntwo\n", Some("stderr"));
        log.flush(Duration::from_secs(5));
        let text = fs::read_to_string(log.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].ends_with(&format!("{}…", "x".repeat(10))));
        assert_eq!(lines[0].chars().count(), 25 + LONGEST_LINE + 1);
        assert!(lines[1].ends_with(" stderr one") && lines[2].ends_with(" stderr two"));
    }

    #[test]
    fn tails_a_log_across_its_files_from_a_whole_line() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("main.1.log"), "old one\nold two\n").unwrap();
        fs::write(dir.path().join("main.log"), "new one\n").unwrap();
        assert_eq!(
            tail(dir.path(), "main", 1_000, KEEP),
            "old one\nold two\nnew one\n"
        );
        assert_eq!(tail(dir.path(), "main", 12, KEEP), "new one\n");
        assert_eq!(tail(dir.path(), "agents", 1_000, KEEP), "");
    }
}
