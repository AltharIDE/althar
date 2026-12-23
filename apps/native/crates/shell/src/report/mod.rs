//! Report a problem, as the app holds it (apps/desktop/src/main/report/reports.ts). The window opens one before it
//! draws the dialog, with a picture of itself as the person saw it; gathering the rest (the runtime's facts, each log's
//! tail, this install's id) starts at once on a thread of its own and goes on while they write. "See what's sent"
//! waits for it. Sending puts the report together as they chose, masked, and posts it to the Worker, or, with no Worker
//! in the app's config, saves it in Downloads and opens a mail to send it with. The email they give is kept for next
//! time, as `reportEmail` in the profile's desktop.json.
//!
//! [`Reports::preview`] and [`Reports::send`] wait (for the gathering, the Worker): the window calls them off the
//! thread that answers the person.

pub mod bundle;
pub mod deliver;
pub mod facts;
pub mod store;
pub mod zip;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use althar_words::words;
use bundle::{Gathered, LogTail, Picture, ReportApp, assemble, choices_in, context_in, preview};
use facts::facts_in;

use crate::diagnostics::logs::{KEEP, tail};
use crate::diagnostics::mask::{MaskOptions, Masker};
use crate::preferences::Preferences;
use crate::preferences::file;
use crate::system::open;

/// How much of each log goes: its last 96 KB.
pub const TAIL: usize = 96_000;

/// The logs a report takes the tail of, as the processes write them.
pub const LOGS: [&str; 3] = ["main", "runtime", "agents"];

/// The largest PNG of the window that goes; a larger one goes as a JPEG. The Worker takes 4 MB.
pub const LARGEST_PNG: usize = 3_500_000;

/// The widest the screenshot goes, and its preview, in pixels.
pub const WIDEST_SENT: u32 = 1_600;
pub const WIDEST_PREVIEW: u32 = 720;

/// How long the runtime has to say its facts; it answers at once when it can't.
pub const WAIT_RUNTIME: Duration = Duration::from_secs(8);

/// Where the mail goes when no Worker is in the app's config.
pub const EMAIL: &str = "reports@althar.ai";

pub struct ReportsOptions {
    pub preferences: Arc<Preferences>,
    /// This install's id, usage data's own (usage.rs's `install_of`), so there is one id per install.
    pub install_id: Arc<dyn Fn() -> String + Send + Sync>,
    /// The folder the logs are in.
    pub logs: PathBuf,
    /// Asks the runtime for its facts about the thread, if any, waiting at most [`WAIT_RUNTIME`]; what it answers,
    /// unchecked, or none where it isn't there or didn't answer.
    pub ask_runtime: Arc<dyn Fn(Option<String>) -> Option<Value> + Send + Sync>,
    /// The program that prints the agents where no runtime says them (store.rs); none, and a report names none then.
    pub agents: Option<PathBuf>,
    /// The Worker's address, as the app's config gives it (`ALTHAR_REPORT_URL` at build time); none for the mail.
    pub address: Option<String>,
    /// Where the mail goes.
    pub email: String,
    /// The app, as a report says it.
    pub app: ReportApp,
    /// What the masker hides besides the store's names: the home folder, the person's name, this computer's.
    pub mask: MaskOptions,
    /// Where a report saved for mail goes.
    pub downloads: Arc<dyn Fn() -> PathBuf + Send + Sync>,
    /// Counts successful deliveries without any part of the report.
    pub sent: Arc<dyn Fn() + Send + Sync>,
}

impl ReportsOptions {
    /// The address and mail as this build has them: `ALTHAR_REPORT_URL` and `ALTHAR_REPORT_EMAIL` when it was built.
    pub fn built_address() -> (Option<String>, String) {
        (
            option_env!("ALTHAR_REPORT_URL")
                .filter(|url| !url.is_empty())
                .map(str::to_owned),
            option_env!("ALTHAR_REPORT_EMAIL")
                .filter(|email| !email.is_empty())
                .unwrap_or(EMAIL)
                .to_owned(),
        )
    }
}

/// A report opened, as the window draws its dialog from it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub report_id: String,
    /// The email given last time, to start from.
    pub email: Option<String>,
    /// Whether it is posted, or saved and sent by mail.
    pub via: Via,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    Send,
    Mail,
}

/// What sending came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Sent {
    Sent,
    Saved { file: String },
    Failed { reason: String },
}

/// The gathering of one report: none until it is done, then what it came to; none inside where it failed.
#[derive(Default)]
struct Gathering {
    done: Mutex<Option<Option<Arc<Gathered>>>>,
    ready: Condvar,
}

impl Gathering {
    fn finish(&self, gathered: Option<Gathered>) {
        *self.done.lock().unwrap_or_else(|held| held.into_inner()) = Some(gathered.map(Arc::new));
        self.ready.notify_all();
    }

    fn wait(&self) -> Option<Arc<Gathered>> {
        let mut done = self.done.lock().unwrap_or_else(|held| held.into_inner());
        loop {
            if let Some(gathered) = done.as_ref() {
                return gathered.clone();
            }
            done = self
                .ready
                .wait(done)
                .unwrap_or_else(|held| held.into_inner());
        }
    }
}

struct Open {
    gathering: Arc<Gathering>,
    /// The window it is for.
    from: u64,
}

pub struct Reports {
    options: Arc<ReportsOptions>,
    address: Option<String>,
    /// Reports open, by id, with the window each is for. One a window at most: a window whose dialog never closed opens
    /// its next one in its place, and a window that goes takes its own with it.
    open: Mutex<HashMap<String, Open>>,
}

fn gather(
    options: &ReportsOptions,
    context: bundle::ReportContext,
    screenshot: Option<Picture>,
) -> Gathered {
    let thread_id = context.thread_id.clone();
    let asking = {
        let ask = options.ask_runtime.clone();
        std::thread::Builder::new()
            .name("althar-report-facts".into())
            .spawn(move || ask(thread_id))
    };
    let install_id = (options.install_id)();
    // With no runtime to say, as before it is up or where it can't open the store, the store itself is read: its names
    // are hidden all the same.
    let runtime = asking
        .ok()
        .and_then(|asking| asking.join().ok())
        .flatten()
        .and_then(|said| facts_in(&said))
        .or_else(|| {
            store::facts_without(&options.preferences.profile(), options.agents.as_deref())
        });
    let mut mask = options.mask.clone();
    if let Some(runtime) = &runtime {
        mask.names = vec![
            ("project".into(), runtime.projects.clone()),
            ("repository".into(), runtime.repositories.clone()),
        ];
    }
    let masker = Masker::new(&mask);
    Gathered {
        install_id,
        app: options.app.clone(),
        context,
        runtime,
        logs: LOGS
            .iter()
            .map(|name| LogTail {
                name: (*name).to_owned(),
                text: tail(&options.logs, name, TAIL, KEEP),
            })
            .filter(|log| !log.text.is_empty())
            .collect(),
        screenshot,
        mask: Box::new(move |text| masker.mask(text)),
    }
}

impl Reports {
    pub fn start(options: ReportsOptions) -> Reports {
        let address = deliver::report_address(options.address.as_deref());
        Reports {
            options: Arc::new(options),
            address,
            open: Mutex::new(HashMap::new()),
        }
    }

    fn reports(&self) -> std::sync::MutexGuard<'_, HashMap<String, Open>> {
        self.open.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Opens a report for window `from`, with where in it the person asked (the window's context, checked here) and
    /// the picture of it that goes: a PNG at most [`WIDEST_SENT`] wide, or a JPEG where the PNG is over
    /// [`LARGEST_PNG`]. Its preview is the window's own. Gathering starts at once.
    pub fn open(&self, from: u64, context: &Value, screenshot: Option<Picture>) -> Opened {
        let report_id = uuid::Uuid::new_v4().to_string();
        let gathering = Arc::new(Gathering::default());
        let context = context_in(context);
        {
            let gathering = gathering.clone();
            let options = self.options.clone();
            let spawned = std::thread::Builder::new()
                .name("althar-report".into())
                .spawn({
                    let gathering = gathering.clone();
                    move || {
                        let gathered =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                gather(&options, context, screenshot)
                            }));
                        gathering.finish(gathered.ok());
                    }
                });
            if spawned.is_err() {
                gathering.finish(None);
            }
        }
        let mut open = self.reports();
        open.retain(|_, report| report.from != from);
        open.insert(report_id.clone(), Open { gathering, from });
        drop(open);
        let kept = file::read(&self.options.preferences.profile()).value("reportEmail");
        Opened {
            report_id,
            email: kept
                .as_str()
                .filter(|email| !email.is_empty())
                .map(str::to_owned),
            via: if self.address.is_some() {
                Via::Send
            } else {
                Via::Mail
            },
        }
    }

    fn gathering(&self, report_id: &str) -> Option<Arc<Gathering>> {
        self.reports()
            .get(report_id)
            .map(|report| report.gathering.clone())
    }

    /// What "See what's sent" lists, once gathered; why not, in words, where the report isn't open.
    pub fn preview(&self, report_id: &str) -> Result<Value, String> {
        let said = &words().main.processes.report;
        let gathering = self
            .gathering(report_id)
            .ok_or_else(|| said.not_open.to_owned())?;
        let gathered = gathering
            .wait()
            .ok_or_else(|| said.not_assembled.to_owned())?;
        Ok(preview(&gathered))
    }

    /// Sends the report as the person chose (`text`, `email`, `screenshot`, `logs`, as the window gives them).
    pub fn send(&self, report_id: &str, given: &Value) -> Sent {
        let said = &words().main.processes.report;
        let failed = |reason: &str| Sent::Failed {
            reason: reason.to_owned(),
        };
        let Some(gathering) = self.gathering(report_id) else {
            return failed(said.not_open_any_more);
        };
        let choices = match choices_in(given) {
            Ok(choices) => choices,
            Err(reason) => return failed(&reason),
        };
        let Some(gathered) = gathering.wait() else {
            return failed(said.not_assembled);
        };
        let report = assemble(&gathered, &choices);
        // Kept as given, cleared as cleared: the next report starts from it.
        let email = Value::String(choices.email.clone().unwrap_or_default());
        if file::write_value(&self.options.preferences.profile(), "reportEmail", &email).is_err() {
            return failed(said.not_assembled);
        }
        if let Some(address) = &self.address {
            return match deliver::post(address, &report) {
                Ok(()) => {
                    (self.options.sent)();
                    Sent::Sent
                }
                Err(reason) => failed(&reason),
            };
        }
        let downloads = (self.options.downloads)();
        let at = jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now());
        match std::fs::create_dir_all(&downloads)
            .and_then(|()| deliver::save(&downloads, &report, &at))
        {
            Ok(file) => {
                open::show_in_folder(&downloads.join(&file));
                // Without a mail app the zip is still there, shown, to send some other way.
                let _ = open::open_external(&deliver::mailto(&self.options.email, &report, &file));
                Sent::Saved { file }
            }
            Err(_) => failed(said.not_assembled),
        }
    }

    /// The person closed the dialog.
    pub fn close(&self, report_id: &str) {
        self.reports().remove(report_id);
    }

    /// Window `from` went: its report goes with it.
    pub fn window_gone(&self, from: u64) {
        self.reports().retain(|_, report| report.from != from);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn reports(dir: &std::path::Path, address: Option<String>, facts: Option<Value>) -> Reports {
        let profile = dir.join("profile");
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("main.log"),
            "2026-12-20T10:00:00.000Z ERROR Broke at /home/someone/acme/main.rs\n",
        )
        .unwrap();
        let downloads = dir.join("Downloads");
        Reports::start(ReportsOptions {
            preferences: Preferences::read(move || profile.clone()),
            install_id: Arc::new(|| "0b6d2c64-1a3e-4f0e-9a4c-2e9c6d1f7a10".into()),
            logs,
            ask_runtime: Arc::new(move |_| facts.clone()),
            agents: None,
            address,
            email: EMAIL.into(),
            app: ReportApp {
                version: "1.2.3".into(),
                electron: "native".into(),
                os: "Linux 6.8.0".into(),
                arch: "x64".into(),
            },
            mask: MaskOptions {
                home: "/home/someone".into(),
                user: Some("someone".into()),
                device: None,
                names: Vec::new(),
            },
            downloads: Arc::new(move || downloads.clone()),
            sent: Arc::new(|| {}),
        })
    }

    #[test]
    fn hides_the_stores_names_where_no_runtime_says_them() {
        let dir = tempfile::tempdir().unwrap();
        let reports = reports(dir.path(), None, None);
        std::fs::create_dir_all(reports.options.preferences.profile()).unwrap();
        let made = std::process::Command::new(crate::runtime::find_node(None).unwrap())
            .args(["--no-warnings", "-e"])
            .arg(
                "const db = new (require('node:sqlite').DatabaseSync)(process.argv[1])
                 db.exec(`CREATE TABLE projects (name TEXT, slug TEXT); INSERT INTO projects VALUES ('Acme', 'acme')`)",
            )
            .arg("--")
            .arg(reports.options.preferences.profile().join("althar.sqlite"))
            .status()
            .unwrap();
        assert!(made.success());
        let opened = reports.open(1, &json!({}), None);
        let gathering = reports.gathering(&opened.report_id).unwrap();
        let gathered = gathering.wait().unwrap();
        let log = (gathered.mask)(&gathered.logs[0].text);
        assert!(log.contains("Broke at"), "{log}");
        assert!(!log.contains("acme"), "{log}");
    }

    #[test]
    fn previews_what_it_gathered_and_refuses_one_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let reports = reports(dir.path(), None, None);
        let opened = reports.open(1, &json!({ "screen": "board", "threadId": "t-1" }), None);
        assert_eq!(opened.via, Via::Mail);
        assert_eq!(opened.email, None);
        let preview = reports.preview(&opened.report_id).unwrap();
        assert_eq!(preview["installId"], "0b6d2c64-1a3e-4f0e-9a4c-2e9c6d1f7a10");
        assert_eq!(preview["logs"][0]["name"], "main");
        // A second report from the same window takes the first one's place.
        let second = reports.open(1, &json!({}), None);
        assert_eq!(
            reports.preview(&opened.report_id),
            Err(words().main.processes.report.not_open.to_owned())
        );
        reports.window_gone(1);
        assert_eq!(
            reports.send(&second.report_id, &json!({ "text": "x" })),
            Sent::Failed {
                reason: words().main.processes.report.not_open_any_more.to_owned()
            }
        );
    }

    #[test]
    fn saves_for_mail_where_there_is_no_worker_and_keeps_the_email() {
        let dir = tempfile::tempdir().unwrap();
        let reports = reports(dir.path(), None, None);
        let opened = reports.open(2, &json!({ "screen": "board" }), None);
        assert_eq!(
            reports.send(&opened.report_id, &json!({ "text": "" })),
            Sent::Failed {
                reason: words().main.processes.report.say_first.to_owned()
            }
        );
        let Sent::Saved { file } = reports.send(
            &opened.report_id,
            &json!({ "text": "It broke", "email": "a@b.dev", "logs": true }),
        ) else {
            panic!("not saved")
        };
        assert!(dir.path().join("Downloads").join(&file).is_file());
        assert_eq!(
            reports.open(2, &json!({}), None).email.as_deref(),
            Some("a@b.dev")
        );
    }

    #[test]
    fn posts_to_the_worker_masked_as_the_contract_has_it() {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let (heard, posted) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut line, mut length, mut path) = (String::new(), 0, String::new());
            reader.read_line(&mut path).unwrap();
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            heard
                .send((path, String::from_utf8_lossy(&body).into_owned()))
                .unwrap();
            let mut stream = stream;
            stream
                .write_all(b"HTTP/1.1 202 Accepted\r\ncontent-length: 2\r\n\r\n{}")
                .unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let facts = json!({ "agents": [], "migrations": [], "projects": ["acme"], "repositories": [], "thread": null, "turns": [] });
        let reports = reports(dir.path(), Some(address), Some(facts));
        let opened = reports.open(3, &json!({ "screen": "board" }), None);
        assert_eq!(opened.via, Via::Send);
        assert_eq!(
            reports.send(
                &opened.report_id,
                &json!({ "text": "It broke", "logs": true })
            ),
            Sent::Sent
        );
        let (path, body) = posted.recv().unwrap();
        assert!(path.starts_with("POST /reports "));
        assert!(body.contains("\"text\":\"It broke\"") && body.contains("\"electron\":\"native\""));
        assert!(
            body.contains("filename=\"logs.txt\"")
                && !body.contains("/home/someone")
                && !body.contains("acme")
        );
    }
}
