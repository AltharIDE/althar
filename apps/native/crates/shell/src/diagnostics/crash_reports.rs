//! Crash reports (apps/desktop/src/main/diagnostics/crashReports.ts, ADR-046): what failed in Althar and where in its
//! code, sent to PostHog's error tracking from the app alone, as `$exception` events, while the person's own switch for
//! them is on. They come from the app's own panics, the runtime's (as its control channel says them), the runtime
//! stopping badly or too often to start again, and a native crash, said once on the launch after it: only that it
//! happened, when, and in which process, ever leaves. And, as handled, what the runtime kept to what it belonged to
//! and carried on past (ADR-047).
//!
//! Before anything goes, every word of it is masked as a problem report is (mask.rs). An event carries only the
//! exceptions, their frames' places, their level, which process and where in it, the app's version (as its release),
//! the system and the processor. At most twenty crashes and ten handled failures go a launch, and the same one in the
//! same place once. Anonymous, as usage data is; nothing is sent while the switch is off, with DO_NOT_TRACK set, or
//! from a build without PostHog's key, and a report that can't go is dropped.

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value, json};

use super::mask::{MaskOptions, Masker};
use super::posthog::{self, Done, PostHog, Target};
use super::usage::AppFacts;
use crate::preferences::{Preferences, file};

/// Which of Althar's processes failed, as a report names it.
pub const PROCESSES: [&str; 6] = ["main", "window", "runtime", "gpu", "utility", "unknown"];

/// How it came: thrown and not caught, a rejection nobody handled, a defect the runtime stopped on, a process gone, a
/// native crash; or handled, a failure the runtime kept and carried on past.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashHow {
    Uncaught,
    Rejection,
    Defect,
    Gone,
    Native,
    Handled,
}

impl CrashHow {
    pub fn name(self) -> &'static str {
        match self {
            CrashHow::Uncaught => "uncaught",
            CrashHow::Rejection => "rejection",
            CrashHow::Defect => "defect",
            CrashHow::Gone => "gone",
            CrashHow::Native => "native",
            CrashHow::Handled => "handled",
        }
    }

    fn fatal(self) -> bool {
        matches!(self, CrashHow::Defect | CrashHow::Gone | CrashHow::Native)
    }
}

/// The most reports a launch sends.
pub const MOST_A_LAUNCH: usize = 20;
/// The most handled failures a launch sends, counted apart, so they never crowd out a crash.
pub const MOST_HANDLED: usize = 10;
/// The most reports a launch even makes ready, duplicates included.
const MOST_ASKED: usize = MOST_A_LAUNCH * 5;
/// The longest a message goes, in characters.
pub const LONGEST_VALUE: usize = 1_000;
/// The longest a name goes: a type, a function, a file.
const LONGEST_NAME: usize = 300;
/// The most frames an exception keeps, nearest where it was thrown.
const MOST_FRAMES: usize = 50;
/// The most exceptions in one report: the error and its causes.
const MOST_CHAINED: usize = 5;

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

fn text_of(value: Option<&Value>, most: usize) -> String {
    value
        .and_then(Value::as_str)
        .map(|text| cut(text, most))
        .unwrap_or_default()
}

/// Something thrown, as one process tells another: its name, its message and its stack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thrown {
    pub name: String,
    pub message: String,
    pub stack: String,
}

/// Where in Althar a handled failure was, and whose: Althar's own names for them, kept only as such.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// A call from the window (`Status`), or a part of one (`Status.account`), or `agent`.
    pub where_: Option<String>,
    /// An agent's id: claude-code, codex.
    pub agent: Option<String>,
}

fn is_where(text: &str) -> bool {
    let word = |part: &str, most: usize| {
        let mut chars = part.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && part.len() <= most
            && part.chars().all(|c| c.is_ascii_alphanumeric())
    };
    match text.split_once('.') {
        Some((call, part)) => word(call, 64) && word(part, 32),
        None => word(text, 64),
    }
}

fn is_agent(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text.len() <= 40
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// The place a report names, keeping only words shaped as Althar's own names: never a path, a title or anything
/// written.
pub fn place_of(report: &Value) -> Place {
    let said = |key: &str| report.get(key).and_then(Value::as_str);
    Place {
        where_: said("where")
            .filter(|text| is_where(text))
            .map(str::to_owned),
        agent: said("agent")
            .filter(|text| is_agent(text))
            .map(str::to_owned),
    }
}

/// What the runtime said it couldn't handle, or kept and carried on past, as something thrown; none for anything
/// else.
pub fn runtime_thrown(report: &Value) -> Option<(CrashHow, Thrown, Place)> {
    report.get("message")?.as_str()?;
    let how = match report.get("how").and_then(Value::as_str) {
        Some("rejection") => CrashHow::Rejection,
        Some("defect") => CrashHow::Defect,
        Some("handled") => CrashHow::Handled,
        _ => CrashHow::Uncaught,
    };
    let name = text_of(report.get("name"), LONGEST_NAME);
    let thrown = Thrown {
        name: if name.is_empty() {
            "Error".to_owned()
        } else {
            name
        },
        message: text_of(report.get("message"), 4_000),
        stack: text_of(report.get("stack"), 16_000),
    };
    Some((how, thrown, place_of(report)))
}

/// Whether a process stopped in a way worth a report: it crashed, ran out of memory, exited with an error, or couldn't
/// start. Not a clean exit, nor one killed, as Althar kills its own.
pub fn gone_badly(reason: &str) -> bool {
    [
        "crashed",
        "oom",
        "abnormal-exit",
        "launch-failed",
        "integrity-failure",
    ]
    .contains(&reason)
}

/// A frame of a V8 stack, as posthog-node's parser reads one: `at fn (file:line:col)` or `at file:line:col`.
fn frame_of_line(line: &str) -> Option<Value> {
    let line = line.trim();
    let rest = line.strip_prefix("at ")?;
    let rest = rest.strip_prefix("async ").unwrap_or(rest);
    let (function, place) = match rest
        .strip_suffix(')')
        .and_then(|inner| inner.rsplit_once(" ("))
    {
        Some((function, place)) => (Some(function.trim()), place),
        None => (None, rest),
    };
    let place = place.strip_prefix("file://").unwrap_or(place);
    // file:line:col, where the file itself may hold colons (a Windows drive).
    let mut parts = place.rsplitn(3, ':');
    let (col, line_no, file) = (parts.next()?, parts.next(), parts.next());
    let (file, lineno, colno) = match (line_no, file) {
        (Some(line_no), Some(file))
            if line_no.parse::<u64>().is_ok() && col.parse::<u64>().is_ok() =>
        {
            (
                file.to_owned(),
                line_no.parse::<u64>().ok(),
                col.parse::<u64>().ok(),
            )
        }
        _ => (place.to_owned(), None, None),
    };
    let native = file == "native";
    let internal =
        native || (!file.starts_with('/') && !file.starts_with('.') && !file.contains(":\\"));
    let mut frame = Map::new();
    frame.insert("platform".into(), "node:javascript".into());
    frame.insert("filename".into(), file.clone().into());
    frame.insert(
        "function".into(),
        function.filter(|f| !f.is_empty()).unwrap_or("?").into(),
    );
    if let Some(lineno) = lineno {
        frame.insert("lineno".into(), lineno.into());
    }
    if let Some(colno) = colno {
        frame.insert("colno".into(), colno.into());
    }
    frame.insert(
        "in_app".into(),
        (!internal && !file.contains("node_modules/")).into(),
    );
    Some(Value::Object(frame))
}

/// The exception list posthog-node makes of something thrown: its type, message and frames, oldest first.
pub fn exception_list_of(thrown: &Thrown, synthetic: bool) -> Value {
    let mut frames: Vec<Value> = thrown.stack.lines().filter_map(frame_of_line).collect();
    frames.reverse();
    json!([{
        "type": thrown.name,
        "value": thrown.message,
        "mechanism": { "type": "generic", "handled": true, "synthetic": synthetic },
        "stacktrace": { "type": "raw", "frames": frames },
    }])
}

/// A file as it was, absolute, where it was made relative to where the process started.
pub fn whole_path(file: &str, cwd: &str) -> String {
    let scheme = file.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    let absolute = file.starts_with('/') || file.starts_with('\\') || file.get(1..3) == Some(":\\");
    if scheme || file.starts_with('<') || absolute || !file.contains(['/', '\\']) {
        return file.to_owned();
    }
    let separator = if cwd.starts_with('/') { '/' } else { '\\' };
    let mut parts: Vec<&str> = cwd
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .collect();
    for part in file.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join(&separator.to_string());
    if separator == '/' {
        format!("/{joined}")
    } else {
        joined
    }
}

/// A frame's place, masked, and nothing else: no lines of source, no variables, no module path.
fn frame_kept(frame: &Value, mask: &dyn Fn(&str) -> String, cwd: &str) -> Option<Value> {
    let frame = frame.as_object()?;
    let mut kept = Map::new();
    for key in ["platform", "filename", "abs_path", "function"] {
        if let Some(value) = frame.get(key).and_then(Value::as_str) {
            let value = if key == "filename" || key == "abs_path" {
                whole_path(value, cwd)
            } else {
                value.to_owned()
            };
            kept.insert(key.into(), cut(&mask(&value), LONGEST_NAME).into());
        }
    }
    for key in ["lineno", "colno"] {
        if let Some(number) = frame
            .get(key)
            .filter(|value| value.as_f64().is_some_and(f64::is_finite))
        {
            kept.insert(key.into(), number.clone());
        }
    }
    if let Some(in_app) = frame.get("in_app").and_then(Value::as_bool) {
        kept.insert("in_app".into(), in_app.into());
    }
    if let Some(chunk) = frame.get("chunk_id").and_then(Value::as_str)
        && !chunk.is_empty()
        && chunk.len() <= 64
        && chunk
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        kept.insert("chunk_id".into(), chunk.into());
    }
    Some(Value::Object(kept))
}

/// The exceptions as they may leave, masked: each one's type and message, how it came (the first's), and its frames'
/// places, unless its stack was made up where it was caught.
pub fn exceptions_of(
    list: &Value,
    mask: &dyn Fn(&str) -> String,
    how: Option<CrashHow>,
    cwd: &str,
) -> Vec<Value> {
    let Some(list) = list.as_array() else {
        return Vec::new();
    };
    list.iter()
        .take(MOST_CHAINED)
        .enumerate()
        .filter_map(|(at, exception)| {
            let exception = exception.as_object()?;
            let given = exception
                .get("mechanism")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let synthetic = given.get("synthetic").and_then(Value::as_bool) == Some(true);
            let first = at == 0 && how.is_some();
            let mut mechanism = Map::new();
            let kind = text_of(given.get("type"), 40);
            mechanism.insert(
                "type".into(),
                match (first, how) {
                    (true, Some(how)) => how.name().into(),
                    _ if kind.is_empty() => "generic".into(),
                    _ => kind.into(),
                },
            );
            mechanism.insert(
                "handled".into(),
                match (first, how) {
                    (true, Some(how)) => (how == CrashHow::Handled).into(),
                    _ => (given.get("handled").and_then(Value::as_bool) != Some(false)).into(),
                },
            );
            mechanism.insert("synthetic".into(), synthetic.into());
            for key in ["exception_id", "parent_id"] {
                if let Some(id) = given.get(key).filter(|id| id.is_number()) {
                    mechanism.insert(key.into(), id.clone());
                }
            }
            if let Some(source) = given.get("source").and_then(Value::as_str) {
                mechanism.insert("source".into(), cut(source, 40).into());
            }
            let kind = mask(&text_of(exception.get("type"), LONGEST_NAME));
            let mut kept = Map::new();
            kept.insert(
                "type".into(),
                if kind.is_empty() {
                    "Error".into()
                } else {
                    kind.into()
                },
            );
            kept.insert(
                "value".into(),
                cut(
                    &mask(&text_of(exception.get("value"), LONGEST_VALUE * 2)),
                    LONGEST_VALUE,
                )
                .into(),
            );
            kept.insert("mechanism".into(), Value::Object(mechanism));
            let frames = exception
                .get("stacktrace")
                .and_then(|trace| trace.get("frames"))
                .and_then(Value::as_array);
            if let Some(frames) = frames.filter(|frames| !synthetic && !frames.is_empty()) {
                let from = frames.len().saturating_sub(MOST_FRAMES);
                let frames: Vec<Value> = frames[from..]
                    .iter()
                    .filter_map(|frame| frame_kept(frame, mask, cwd))
                    .collect();
                kept.insert(
                    "stacktrace".into(),
                    json!({ "type": "raw", "frames": frames }),
                );
            }
            Some(Value::Object(kept))
        })
        .collect()
}

/// What makes two reports the same one: the first exception's type, and where in Althar it was thrown, or what it
/// says where it has no frames. A panic says its own place, which its frames don't: they begin in what every panic goes
/// through, and a packaged app's have no lines.
pub fn fingerprint_of(exceptions: &[Value]) -> String {
    let Some(first) = exceptions.first() else {
        return String::new();
    };
    let said = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) => other.to_string(),
        None => "undefined".to_owned(),
    };
    if first.get("type").and_then(Value::as_str) == Some("panic")
        && let Some(value) = first.get("value").and_then(Value::as_str)
        && let Some((_, place)) = value.rsplit_once(" (at ")
    {
        return format!("panic|{place}");
    }
    let frames = first
        .get("stacktrace")
        .and_then(|trace| trace.get("frames"))
        .and_then(Value::as_array);
    let own = frames.and_then(|frames| {
        frames
            .iter()
            .rev()
            .find(|frame| frame.get("in_app") == Some(&Value::Bool(true)))
            .or(frames.last())
    });
    match own {
        None => format!("{}|{}", said(first.get("type")), said(first.get("value"))),
        Some(frame) => format!(
            "{}|{}:{}:{}",
            said(first.get("type")),
            said(frame.get("filename")),
            said(frame.get("function")),
            said(frame.get("lineno"))
        ),
    }
}

/// The projects' and repositories' names a report hides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HiddenNames {
    pub projects: Vec<String>,
    pub repositories: Vec<String>,
}

/// The names a launch hides, once more are read: every name it has learned, and the new ones after them.
pub fn names_learned(known: &HiddenNames, read: Option<HiddenNames>) -> HiddenNames {
    let Some(read) = read else {
        return known.clone();
    };
    let join = |known: &[String], read: Vec<String>| {
        let mut all = known.to_vec();
        for name in read {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        all
    };
    HiddenNames {
        projects: join(&known.projects, read.projects),
        repositories: join(&known.repositories, read.repositories),
    }
}

/// What a crash report is sent with: the install, the app, and what hides the person.
pub struct CrashOptions {
    pub target: Target,
    pub install_id: String,
    pub app: AppFacts,
    pub preferences: Arc<Preferences>,
    /// The projects' and repositories' names the runtime knows now, asked with a short wait; none where it can't say.
    pub names: Arc<dyn Fn() -> Option<HiddenNames> + Send + Sync>,
    /// Who the person is on this computer, and the computer: what every report hides besides the names.
    pub mask: MaskOptions,
    /// Where the process started, which frames' files are made whole against.
    pub cwd: String,
}

struct Job {
    exceptions: Value,
    process: String,
    how: CrashHow,
    at: Option<SystemTime>,
    place: Place,
    generation: u64,
    /// Done once it went, or never will.
    done: Option<Done>,
}

#[derive(Default)]
struct Counts {
    asked: usize,
    sent: usize,
    sent_handled: usize,
    seen: HashSet<String>,
}

impl Counts {
    fn room(&self, how: CrashHow) -> bool {
        if how == CrashHow::Handled {
            self.sent_handled < MOST_HANDLED
        } else {
            self.sent < MOST_A_LAUNCH
        }
    }
}

/// The sender; cloned, the same. Nothing here ever fails into what failed.
#[derive(Clone)]
pub struct CrashReports {
    jobs: Option<Arc<Mutex<Sender<Job>>>>,
    posthog: Option<PostHog>,
    counts: Arc<Mutex<Counts>>,
    preferences: Arc<Preferences>,
}

impl CrashReports {
    pub fn start(options: CrashOptions) -> CrashReports {
        let counts: Arc<Mutex<Counts>> = Arc::default();
        let preferences = options.preferences.clone();
        if !options.target.sends() {
            return CrashReports {
                jobs: None,
                posthog: None,
                counts,
                preferences,
            };
        }
        let posthog = PostHog::start(options.target.clone(), "crash-reports");
        let (jobs, taken) = mpsc::channel::<Job>();
        let (sending, counting) = (posthog.clone(), counts.clone());
        let _ = thread::Builder::new()
            .name("althar-crashes".into())
            .spawn(move || {
                let mut known = HiddenNames::default();
                while let Ok(mut job) = taken.recv() {
                    let done = job.done.take();
                    let allowed = |generation| {
                        options.preferences.crashes_allowed()
                            && options.preferences.crashes_generation() == generation
                    };
                    if !allowed(job.generation) {
                        done.into_iter().for_each(|done| done());
                        continue;
                    }
                    // The names as they stand: every one learned this launch, so a project renamed is hidden still.
                    known = names_learned(&known, (options.names)());
                    let mut mask = options.mask.clone();
                    mask.names = vec![
                        ("project".into(), known.projects.clone()),
                        ("repository".into(), known.repositories.clone()),
                    ];
                    let masker = Masker::new(&mask);
                    let event = {
                        let mut counts = counting.lock().unwrap_or_else(|held| held.into_inner());
                        scrub(&mut counts, &job, &|text: &str| masker.mask(text), &options)
                    };
                    if let Some(event) = event {
                        let preferences = options.preferences.clone();
                        let generation = job.generation;
                        sending.send_and(
                            event,
                            Arc::new(move || {
                                preferences.crashes_allowed()
                                    && preferences.crashes_generation() == generation
                            }),
                            done,
                        );
                    } else {
                        done.into_iter().for_each(|done| done());
                    }
                }
            });
        CrashReports {
            jobs: Some(Arc::new(Mutex::new(jobs))),
            posthog: Some(posthog),
            counts,
            preferences,
        }
    }

    fn send(
        &self,
        exceptions: Value,
        process: &str,
        how: CrashHow,
        at: Option<SystemTime>,
        place: Place,
    ) {
        self.send_and(exceptions, process, how, at, place, None);
    }

    fn send_and(
        &self,
        exceptions: Value,
        process: &str,
        how: CrashHow,
        at: Option<SystemTime>,
        place: Place,
        done: Option<Done>,
    ) {
        let Some(jobs) = self.jobs.as_ref().filter(|_| self.allowed()) else {
            done.into_iter().for_each(|done| done());
            return;
        };
        {
            let mut counts = self.counts.lock().unwrap_or_else(|held| held.into_inner());
            if !counts.room(how) || counts.asked >= MOST_ASKED {
                drop(counts);
                done.into_iter().for_each(|done| done());
                return;
            }
            counts.asked += 1;
        }
        let process = if PROCESSES.contains(&process) {
            process
        } else {
            "unknown"
        };
        let job = Job {
            exceptions,
            process: process.to_owned(),
            how,
            at,
            place,
            generation: self.preferences.crashes_generation(),
            done,
        };
        if let Ok(jobs) = jobs.lock() {
            let _ = jobs.send(job);
        }
    }

    /// Whether the person has their switch on.
    pub fn allowed(&self) -> bool {
        self.preferences.crashes_allowed()
    }

    /// The app's own panic, now or `at` an earlier launch's; `done` once it went or never will, so one that couldn't go stays
    /// to be said again.
    pub fn panicked(&self, thrown: &Thrown, at: Option<SystemTime>, done: Done) {
        let exceptions = exception_list_of(thrown, false);
        let place = Place::default();
        self.send_and(
            exceptions,
            "main",
            CrashHow::Uncaught,
            at,
            place,
            Some(done),
        );
    }

    /// Something a process threw and nobody caught: the app's own panic, by its message and where it was.
    pub fn thrown(&self, thrown: &Thrown, process: &str, how: CrashHow) {
        self.send(
            exception_list_of(thrown, false),
            process,
            how,
            None,
            Place::default(),
        );
    }

    /// What the runtime said it couldn't handle, or kept and carried on past (a `crash` message on its channel).
    pub fn from_runtime(&self, report: &Value) {
        if let Some((how, thrown, place)) = runtime_thrown(report) {
            self.send(
                exception_list_of(&thrown, false),
                "runtime",
                how,
                None,
                place,
            );
        }
    }

    /// A process of Althar's that stopped other than cleanly: why, as Electron says it, and its exit code.
    pub fn gone(&self, process: &str, reason: &str, exit_code: i64) {
        let message = format!(
            "The {process} process stopped: {}, exit code {exit_code}.",
            cut(reason, 40)
        );
        self.send(
            exception_list_of(&said("Process gone", &message), false),
            process,
            CrashHow::Gone,
            None,
            Place::default(),
        );
    }

    /// The runtime stopped too often to start again, and Althar quit.
    pub fn keeps_stopping(&self, restarts: usize, exit_code: Option<i32>) {
        let code = exit_code.map_or("null".to_owned(), |code| code.to_string());
        let message = format!(
            "The runtime stopped {restarts} times in a minute, the last with exit code {code}; Althar quit."
        );
        self.send(
            exception_list_of(&said("Runtime keeps stopping", &message), false),
            "runtime",
            CrashHow::Gone,
            None,
            Place::default(),
        );
    }

    /// A native crash that happened, in a process, at a time.
    pub fn native(&self, process: &str, at: SystemTime) {
        let message =
            format!("The {process} process crashed; its minidump stays on this computer.");
        self.send(
            exception_list_of(&said("Native crash", &message), false),
            process,
            CrashHow::Native,
            Some(at),
            Place::default(),
        );
    }

    /// Lets what is on its way finish, briefly, as Althar quits.
    pub fn stop(&self) {
        if let Some(posthog) = &self.posthog {
            // What is still being made ready gets a moment first.
            thread::sleep(Duration::from_millis(50));
            posthog.stop(Duration::from_secs(2));
        }
    }
}

/// Something that happened, as a report's own error: a name of Althar's, what it says, and no stack.
fn said(name: &str, message: &str) -> Thrown {
    Thrown {
        name: name.to_owned(),
        message: message.to_owned(),
        stack: String::new(),
    }
}

/// Everything leaves through here: masked, cut down to what may go, once each, and twenty at most.
fn scrub(
    counts: &mut Counts,
    job: &Job,
    mask: &dyn Fn(&str) -> String,
    options: &CrashOptions,
) -> Option<Value> {
    if !counts.room(job.how) {
        return None;
    }
    let exceptions = exceptions_of(&job.exceptions, mask, Some(job.how), &options.cwd);
    let fingerprint = format!(
        "{}|{}",
        job.place.where_.as_deref().unwrap_or_default(),
        fingerprint_of(&exceptions)
    );
    if exceptions.is_empty() || !counts.seen.insert(fingerprint) {
        return None;
    }
    if job.how == CrashHow::Handled {
        counts.sent_handled += 1;
    } else {
        counts.sent += 1;
    }
    let mut properties = Map::new();
    properties.insert("$exception_list".into(), Value::Array(exceptions));
    properties.insert(
        "$exception_level".into(),
        if job.how.fatal() { "fatal" } else { "error" }.into(),
    );
    properties.insert("process".into(), job.process.clone().into());
    if let Some(where_) = &job.place.where_ {
        properties.insert("where".into(), where_.clone().into());
    }
    if let Some(agent) = &job.place.agent {
        properties.insert("agent".into(), agent.clone().into());
    }
    properties.insert("$app_version".into(), options.app.version.clone().into());
    properties.insert("release".into(), options.app.version.clone().into());
    properties.insert(
        "$os".into(),
        posthog::system_name(&options.app.platform).into(),
    );
    properties.insert("arch".into(), options.app.arch.clone().into());
    properties.insert("$process_person_profile".into(), false.into());
    Some(posthog::event(
        &options.install_id,
        "$exception",
        properties,
        job.at.unwrap_or_else(SystemTime::now),
    ))
}

// ---- native crashes ------------------------------------------------------------------------------------------------

/// Where Crashpad keeps its minidumps, under the folder Electron names (`crashDumps`): as they are written, and once
/// written. The native app's own crashes are said by a file of their own (crashes.rs), in `native`.
const DUMP_FOLDERS: [&str; 4] = ["", "pending", "completed", "reports"];
/// The folder the native app's crash markers go in, beside Crashpad's.
pub const NATIVE_FOLDER: &str = "native";
/// The largest minidump read for its process.
const LARGEST_READ: u64 = 32_000_000;
/// How many crashes' ids are remembered as said.
const MOST_REMEMBERED: usize = 200;

/// The process a minidump came from, by Crashpad's `ptype` annotation: a length-prefixed `ptype`, then, aligned to
/// four bytes, the length-prefixed kind. Anything else, or none, is unknown.
pub fn dump_kind(bytes: &[u8]) -> &'static str {
    let key = [5u8, 0, 0, 0, b'p', b't', b'y', b'p', b'e', 0];
    let mut from = 0;
    while let Some(found) = bytes[from..]
        .windows(key.len())
        .position(|window| window == key)
    {
        let at = from + found;
        let start = at + key.len();
        for value in start..=start + 8 {
            if value + 4 > bytes.len() {
                break;
            }
            let length = u32::from_le_bytes([
                bytes[value],
                bytes[value + 1],
                bytes[value + 2],
                bytes[value + 3],
            ]) as usize;
            if !(1..=32).contains(&length) || value + 4 + length > bytes.len() {
                continue;
            }
            let kind = match &bytes[value + 4..value + 4 + length] {
                b"browser" => "main",
                b"renderer" => "window",
                b"gpu-process" => "gpu",
                b"utility" => "utility",
                _ => continue,
            };
            return kind;
        }
        from = at + 1;
    }
    "unknown"
}

/// A native crash since the last launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeCrash {
    pub id: String,
    pub process: String,
    pub at: SystemTime,
}

/// The native crashes since the last launch: each minidump in Electron's crash dumps folder, and each of the native
/// app's own markers, not seen before, with its process and when it was written. Each one there is remembered as seen
/// in desktop.json (`crashDumps.seen`), whether or not crash reports are on, so turning them on never reports a crash
/// from while they were off; the files stay where they are. Nothing here fails: what can't be read is passed over.
pub fn new_crashes(folder: &Path, profile: &Path) -> Vec<NativeCrash> {
    let kept = file::read(profile).value("crashDumps");
    let before: Vec<String> = kept
        .get("seen")
        .and_then(Value::as_array)
        .map(|seen| {
            seen.iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mut found: Vec<(String, std::path::PathBuf, bool)> = Vec::new();
    for under in DUMP_FOLDERS
        .iter()
        .map(|under| (under, ".dmp", false))
        .chain(std::iter::once((&NATIVE_FOLDER, ".crash", true)))
    {
        let (under, ending, native) = under;
        let Ok(entries) = std::fs::read_dir(folder.join(under)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(ending)
                && !found.iter().any(|(known, ..)| known == id)
            {
                found.push((id.to_owned(), entry.path(), native));
            }
        }
    }
    let mut fresh = Vec::new();
    let mut seen = Vec::new();
    for (id, path, native) in found {
        let Ok(facts) = std::fs::metadata(&path) else {
            continue;
        };
        seen.push(id.clone());
        if before.contains(&id) {
            continue;
        }
        let process = if native {
            std::fs::read_to_string(&path)
                .ok()
                .map(|said| said.trim().to_owned())
                .filter(|said| PROCESSES.contains(&said.as_str()))
                .unwrap_or_else(|| "main".to_owned())
        } else if facts.len() <= LARGEST_READ {
            std::fs::read(&path)
                .map(|bytes| dump_kind(&bytes).to_owned())
                .unwrap_or_else(|_| "unknown".to_owned())
        } else {
            "unknown".to_owned()
        };
        fresh.push(NativeCrash {
            id,
            process,
            at: facts.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    fresh.sort_by_key(|crash| crash.at);
    let from = seen.len().saturating_sub(MOST_REMEMBERED);
    let seen = seen[from..].to_vec();
    if !fresh.is_empty() || seen.len() != before.len() {
        let _ = file::write_value(profile, "crashDumps", &json!({ "seen": seen }));
    }
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        text.to_owned()
    }

    const STACK: &str = "TypeError: Cannot read properties of undefined\n    at readSettings (/Users/ana/Projects/kestrel/settings.js:12:7)\n    at open (/Applications/Althar.app/Contents/Resources/app/dist/main/main.js:40:3)\n    at process.processTicksAndRejections (node:internal/process/task_queues:95:5)";

    #[test]
    fn reads_a_v8_stack_as_posthog_s_client_does_oldest_first() {
        let thrown = Thrown {
            name: "TypeError".into(),
            message: "Cannot read".into(),
            stack: STACK.into(),
        };
        let list = exception_list_of(&thrown, false);
        let frames = list[0]["stacktrace"]["frames"].as_array().unwrap();
        let functions: Vec<&str> = frames
            .iter()
            .map(|frame| frame["function"].as_str().unwrap())
            .collect();
        assert_eq!(
            functions,
            vec!["process.processTicksAndRejections", "open", "readSettings"]
        );
        assert_eq!(frames[2]["lineno"], 12);
        assert_eq!(frames[2]["in_app"], true);
        assert_eq!(frames[0]["in_app"], false);
    }

    #[test]
    fn masks_every_word_and_keeps_only_a_frame_s_place() {
        let masker = Masker::new(&MaskOptions {
            home: "/Users/ana".into(),
            names: vec![("repository".into(), vec!["kestrel".into()])],
            ..MaskOptions::default()
        });
        let mask = |text: &str| masker.mask(text);
        let thrown = Thrown {
            name: "TypeError".into(),
            message: "Couldn’t read /Users/ana/kestrel/.env".into(),
            stack: STACK.into(),
        };
        let mut list = exception_list_of(&thrown, false);
        list[0]["stacktrace"]["frames"][2]["context_line"] = "const token = read()".into();
        let kept = exceptions_of(&list, &mask, Some(CrashHow::Uncaught), "/");
        assert_eq!(kept[0]["value"], "Couldn’t read ~/…/.env");
        assert_eq!(
            kept[0]["mechanism"],
            json!({ "type": "uncaught", "handled": false, "synthetic": false })
        );
        let frames = kept[0]["stacktrace"]["frames"].as_array().unwrap();
        assert_eq!(frames[2]["filename"], "~/…/settings.js");
        assert!(frames[2].get("context_line").is_none());
        assert!(!serde_json::to_string(&kept).unwrap().contains("kestrel"));
    }

    #[test]
    fn two_panics_are_the_same_one_only_where_they_are_in_one_place() {
        let panicked = |said: &str| {
            let thrown = Thrown {
                name: "panic".into(),
                message: said.into(),
                // As every panic's begins, by the lines Rust's own library carries.
                stack: "    at core::panicking::panic_fmt (/rustc/0ef1/library/core/src/panicking.rs:80:14)\n    at althar-native+0x10".into(),
            };
            let list = exception_list_of(&thrown, false);
            fingerprint_of(list.as_array().unwrap())
        };
        let first = panicked("no row 3 (at crates/window/src/a.rs:4:2)");
        assert_eq!(first, panicked("no row 9 (at crates/window/src/a.rs:4:2)"));
        assert_ne!(first, panicked("no row 3 (at crates/window/src/a.rs:40:2)"));
    }

    #[test]
    fn sends_a_packaged_panic_s_stack_by_how_far_into_the_program_each_place_is() {
        let masker = Masker::new(&MaskOptions::default());
        let mask = |text: &str| masker.mask(text);
        // As `crashes::stack_here` writes a place in a program that carries no symbols.
        let thrown = Thrown {
            name: "panic".into(),
            message: "called `Option::unwrap()` on a `None` value".into(),
            stack: "    at althar-native+0x1a2b3c\n    at libc.so.6+0x2a1ca".into(),
        };
        let kept = exceptions_of(&exception_list_of(&thrown, false), &mask, None, "/");
        let places: Vec<&str> = (kept[0]["stacktrace"]["frames"].as_array().unwrap().iter())
            .map(|frame| frame["filename"].as_str().unwrap())
            .collect();
        assert_eq!(places, ["libc.so.6+0x2a1ca", "althar-native+0x1a2b3c"]);
    }

    #[test]
    fn makes_a_frame_s_file_whole_again_before_masking_it() {
        assert_eq!(
            whole_path("Users/ana/Projects/kestrel/a.js", "/"),
            "/Users/ana/Projects/kestrel/a.js"
        );
        assert_eq!(
            whole_path("../../Users/ana/a.js", "/Applications/Althar.app"),
            "/Users/ana/a.js"
        );
        for kept in [
            "node:internal/x",
            "<anonymous>",
            "file:///a.js",
            "/abs.js",
            "plain.js",
        ] {
            assert_eq!(whole_path(kept, "/"), kept);
        }
    }

    #[test]
    fn tells_two_apart_by_type_and_where_they_were_thrown_or_by_what_they_say_where_they_have_no_frames()
     {
        let one = exceptions_of(
            &exception_list_of(
                &Thrown {
                    name: "E".into(),
                    message: "a".into(),
                    stack: STACK.into(),
                },
                false,
            ),
            &plain,
            None,
            "/",
        );
        let other = exceptions_of(
            &exception_list_of(
                &Thrown {
                    name: "E".into(),
                    message: "b".into(),
                    stack: STACK.into(),
                },
                false,
            ),
            &plain,
            None,
            "/",
        );
        assert_eq!(fingerprint_of(&one), fingerprint_of(&other));
        assert_eq!(
            fingerprint_of(&exceptions_of(
                &json!([{ "type": "E", "value": "v" }]),
                &plain,
                None,
                "/"
            )),
            "E|v"
        );
        assert_eq!(fingerprint_of(&[]), "");
        let long = exceptions_of(
            &json!([{ "type": "Error", "value": "x".repeat(5_000) }]),
            &plain,
            None,
            "/",
        );
        assert_eq!(
            long[0]["value"].as_str().unwrap().chars().count(),
            LONGEST_VALUE
        );
        assert_eq!(
            exceptions_of(&json!("not a list"), &plain, None, "/"),
            Vec::<Value>::new()
        );
    }

    #[test]
    fn reads_the_runtime_s_reports_and_only_althar_s_own_names_for_where() {
        let (how, thrown, place) =
            runtime_thrown(&json!({ "how": "handled", "name": "SessionFailed", "message": "m", "where": "Status.account", "agent": "claude-code" })).unwrap();
        assert_eq!(how, CrashHow::Handled);
        assert_eq!(thrown.name, "SessionFailed");
        assert_eq!(
            place,
            Place {
                where_: Some("Status.account".into()),
                agent: Some("claude-code".into())
            }
        );
        assert_eq!(
            place_of(&json!({ "where": "/Users/ana", "agent": "Claude Code" })),
            Place::default()
        );
        assert!(runtime_thrown(&Value::Null).is_none());
        assert!(gone_badly("crashed") && !gone_badly("clean-exit") && !gone_badly("killed"));
    }

    fn dump(kind: Option<&str>) -> Vec<u8> {
        let string = |words: &str| {
            let mut bytes = (words.len() as u32).to_le_bytes().to_vec();
            bytes.extend(words.as_bytes());
            bytes.push(0);
            while !bytes.len().is_multiple_of(4) {
                bytes.push(0);
            }
            bytes
        };
        let mut bytes = b"MDMP".to_vec();
        bytes.extend([7; 64]);
        if let Some(kind) = kind {
            bytes.extend(string("ptype"));
            bytes.extend(string(kind));
        }
        bytes.extend(string("platform"));
        bytes.extend(string("linux"));
        bytes
    }

    #[test]
    fn reads_which_process_a_minidump_is_from() {
        assert_eq!(dump_kind(&dump(Some("renderer"))), "window");
        assert_eq!(dump_kind(&dump(Some("browser"))), "main");
        assert_eq!(dump_kind(&dump(Some("gpu-process"))), "gpu");
        assert_eq!(dump_kind(&dump(Some("utility"))), "utility");
        assert_eq!(dump_kind(&dump(Some("zygote"))), "unknown");
        assert_eq!(dump_kind(&dump(None)), "unknown");
    }

    #[test]
    fn says_each_new_crash_once_and_leaves_the_files_where_they_are() {
        let folder = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(folder.path().join("completed")).unwrap();
        std::fs::create_dir_all(folder.path().join(NATIVE_FOLDER)).unwrap();
        std::fs::write(
            folder.path().join("completed/aaa.dmp"),
            dump(Some("renderer")),
        )
        .unwrap();
        std::fs::write(
            folder.path().join(NATIVE_FOLDER).join("bbb.crash"),
            "main\n",
        )
        .unwrap();
        let mut fresh = new_crashes(folder.path(), profile.path());
        fresh.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(
            fresh
                .iter()
                .map(|crash| (crash.id.as_str(), crash.process.as_str()))
                .collect::<Vec<_>>(),
            vec![("aaa", "window"), ("bbb", "main")]
        );
        assert!(new_crashes(folder.path(), profile.path()).is_empty());
        assert!(folder.path().join("completed/aaa.dmp").exists());
        let seen = file::read(profile.path()).value("crashDumps");
        assert_eq!(seen["seen"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn sends_a_crash_masked_from_the_install_anonymous_with_its_version_as_its_release_and_the_same_one_once()
     {
        let (host, heard) = posthog::fake::serve();
        let profile = tempfile::tempdir().unwrap();
        let folder = profile.path().to_owned();
        let preferences = Preferences::read(move || folder.clone());
        let reports = CrashReports::start(CrashOptions {
            target: Target {
                key: "phc_fake".into(),
                host,
            },
            install_id: "install-1".into(),
            app: AppFacts {
                version: "0.3.0".into(),
                platform: "linux".into(),
                arch: "x64".into(),
            },
            preferences: preferences.clone(),
            names: Arc::new(|| {
                Some(HiddenNames {
                    projects: vec![],
                    repositories: vec!["kestrel".into()],
                })
            }),
            mask: MaskOptions {
                home: "/home/ana".into(),
                user: Some("ana".into()),
                ..MaskOptions::default()
            },
            cwd: "/".into(),
        });
        let thrown = Thrown {
            name: "panic".into(),
            message: "called unwrap on /home/ana/kestrel/x".into(),
            stack: String::new(),
        };
        reports.thrown(&thrown, "main", CrashHow::Uncaught);
        reports.thrown(&thrown, "main", CrashHow::Uncaught);
        reports.from_runtime(&json!({ "how": "defect", "name": "Error", "message": "SessionFailed in kestrel", "stack": STACK }));
        thread::sleep(Duration::from_millis(300));
        reports.stop();
        let heard = heard.lock().unwrap().clone();
        if !preferences.crashes_allowed() {
            // DO_NOT_TRACK is set where this runs: nothing goes.
            assert!(heard.is_empty());
            return;
        }
        assert_eq!(heard.len(), 2);
        let main = &heard[0]["properties"];
        let mut keys: Vec<&str> = main
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec![
                "$app_version",
                "$exception_level",
                "$exception_list",
                "$geoip_disable",
                "$is_server",
                "$lib",
                "$lib_version",
                "$os",
                "$process_person_profile",
                "arch",
                "process",
                "release",
            ]
        );
        assert_eq!(
            main["$exception_list"][0]["value"],
            "called unwrap on ~/…/x"
        );
        assert_eq!(heard[1]["properties"]["$exception_level"], "fatal");
        assert!(!serde_json::to_string(&heard).unwrap().contains("kestrel"));
    }
}
