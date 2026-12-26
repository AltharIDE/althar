//! Althar's own processes as main.log and the crash reports hear them end (Electron's `child-process-gone`, as
//! apps/desktop/src/main/diagnostics/logs.ts logs it and crashes.ts reports it): the runtime, speech, computer use and the
//! pages' helper, each by the name Electron gave it, why it ended in Electron's words, and its exit code. One that crashed,
//! failed or never started is reported too, unless Althar is quitting.

use std::process::ExitStatus;
use std::sync::OnceLock;

use super::crash_reports::{CrashReports, gone_badly};
use super::logs::MainLog;

/// The runtime's name, which a report knows it by.
pub const RUNTIME: &str = "Althar runtime";
pub const SPEECH: &str = "Althar speech";
pub const COMPUTER: &str = "Althar Computer Use";
/// CEF's process, which holds every page Althar shows: Electron's pages were its windows' own.
pub const PAGES: &str = "Althar pages";

/// Why a process ended, in Electron's words, and its exit code: the signal's number where one ended it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub reason: &'static str,
    pub code: i64,
}

impl Ended {
    pub fn of(code: Option<i32>, signal: Option<i32>) -> Ended {
        let reason = match (code, signal) {
            (_, Some(signal)) => match signal {
                // Asked to go: SIGHUP, SIGINT, SIGKILL and SIGTERM, Althar's own among them.
                1 | 2 | 9 | 15 => "killed",
                _ => "crashed",
            },
            (Some(0), None) => "clean-exit",
            // What Windows ends a process with where another asked it to, as Althar does its own.
            (Some(1), None) if cfg!(windows) => "killed",
            // An exception nothing handled, as Windows says it.
            (Some(code), None) if cfg!(windows) && code < 0 => "crashed",
            _ => "abnormal-exit",
        };
        Ended {
            reason,
            code: code.or(signal).map_or(0, i64::from),
        }
    }
}

impl From<ExitStatus> for Ended {
    fn from(status: ExitStatus) -> Ended {
        #[cfg(unix)]
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        #[cfg(not(unix))]
        let signal = None;
        Ended::of(status.code(), signal)
    }
}

/// Hears which ended, how, and what the system said of one that never started.
type Hears = Box<dyn Fn(&str, Ended, Option<&str>) + Send + Sync>;
static HEARS: OnceLock<Hears> = OnceLock::new();

/// Hears every process of Althar's end from here on; `quitting` says whether Althar is.
pub fn watch(
    log: MainLog,
    reports: CrashReports,
    quitting: impl Fn() -> bool + Send + Sync + 'static,
) {
    let _ = HEARS.set(Box::new(move |name, ended, why| {
        said(&log, name, ended, why);
        if gone_badly(ended.reason) && !quitting() {
            let process = if name == RUNTIME {
                "runtime"
            } else {
                "utility"
            };
            reports.gone(process, ended.reason, ended.code);
        }
    }));
}

fn said(log: &MainLog, name: &str, ended: Ended, why: Option<&str>) {
    let mut fields = vec![
        ("type", "Utility".into()),
        ("name", name.into()),
        ("reason", ended.reason.into()),
        ("exitCode", ended.code.into()),
    ];
    fields.extend(why.map(|why| ("why", why.into())));
    let message = "A process of Althar’s stopped";
    if ended.reason == "clean-exit" {
        log.info(message, &fields);
    } else {
        log.error(message, &fields);
    }
}

/// A process of Althar's ended, by its name.
pub fn stopped(name: &str, ended: impl Into<Ended>) {
    if let Some(hears) = HEARS.get() {
        hears(name, ended.into(), None);
    }
}

/// A process of Althar's couldn't start.
pub fn not_started(name: &str, error: &std::io::Error) {
    let code = error.raw_os_error().map_or(-1, i64::from);
    let ended = Ended {
        reason: "launch-failed",
        code,
    };
    if let Some(hears) = HEARS.get() {
        hears(name, ended, Some(&error.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn says_why_a_process_ended_in_electrons_words() {
        let of = |code, signal| {
            let ended = Ended::of(code, signal);
            (ended.reason, ended.code)
        };
        assert_eq!(of(Some(0), None), ("clean-exit", 0));
        assert_eq!(of(Some(7), None), ("abnormal-exit", 7));
        assert_eq!(of(None, Some(15)), ("killed", 15));
        assert_eq!(of(None, Some(9)), ("killed", 9));
        assert_eq!(of(None, Some(11)), ("crashed", 11));
        assert_eq!(of(None, Some(6)), ("crashed", 6));
    }

    #[test]
    fn logs_a_clean_end_as_it_is_and_any_other_as_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let log = MainLog::open(dir.path());
        said(&log, SPEECH, Ended::of(Some(0), None), None);
        said(&log, RUNTIME, Ended::of(Some(7), None), None);
        let missing = Ended {
            reason: "launch-failed",
            code: -1,
        };
        said(&log, PAGES, missing, Some("There is no helper"));
        log.file.flush(Duration::from_secs(5));
        let text = std::fs::read_to_string(dir.path().join("main.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(
            lines[0].ends_with(
                "level=INFO message=\"A process of Althar’s stopped\" type=Utility \
                 name=\"Althar speech\" reason=clean-exit exitCode=0"
            ),
            "{text}"
        );
        assert!(
            lines[1].contains("level=ERROR")
                && lines[1].ends_with("reason=abnormal-exit exitCode=7"),
            "{text}"
        );
        assert!(
            lines[2].ends_with("exitCode=-1 why=\"There is no helper\""),
            "{text}"
        );
    }
}
