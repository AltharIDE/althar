//! A report, put together (apps/desktop/src/main/report/bundle.ts): what the person wrote and chose, the facts the app
//! attaches without asking, and, when they keep it on, the last errors and the tail of each log, every bit of it masked.
//! It makes the report the Worker takes (version 1 of its contract, apps/report), the logs file beside it, and the
//! preview the window lists under "See what's sent". Nothing here reads a file or the network.

use serde::Serialize;
use serde_json::{Value, json};

use super::facts::{AgentFacts, RuntimeFacts, TurnFacts, reported_agents};
use althar_words::words;

/// Where in the window it was asked from, as the window says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportContext {
    pub screen: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub thread_id: Option<String>,
    /// What it is about, in a few words, when asked from something that went wrong.
    pub about: Option<String>,
}

fn id_or_none(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|id| {
            (1..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
        .map(str::to_owned)
}

/// The context as the window sent it, each part checked.
pub fn context_in(value: &Value) -> ReportContext {
    let screen = value
        .get("screen")
        .and_then(Value::as_str)
        .filter(|screen| {
            (1..=32).contains(&screen.len())
                && screen.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
        });
    ReportContext {
        screen: screen.unwrap_or("unknown").to_owned(),
        project_id: id_or_none(value.get("projectId")),
        task_id: id_or_none(value.get("taskId")),
        thread_id: id_or_none(value.get("threadId")),
        about: value
            .get("about")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|about| !about.is_empty())
            .map(|about| about.chars().take(480).collect()),
    }
}

/// What the person wrote and chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportChoices {
    pub text: String,
    pub email: Option<String>,
    pub screenshot: bool,
    pub logs: bool,
}

fn is_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let plain = |part: &str| !part.chars().any(|c| c.is_whitespace() || c == '@');
    let Some((name, top)) = domain.rsplit_once('.') else {
        return false;
    };
    (1..=64).contains(&local.chars().count())
        && plain(local)
        && plain(domain)
        && !name.is_empty()
        && top.chars().count() >= 2
}

/// The person's choices, or what the window says is wrong with them.
pub fn choices_in(value: &Value) -> Result<ReportChoices, String> {
    let said = &words().main.processes.report;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if text.is_empty() {
        return Err(said.say_first.to_owned());
    }
    if text.chars().count() > 20_000 {
        return Err(said.too_long.to_owned());
    }
    let email = value
        .get("email")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if !email.is_empty() && (email.len() > 254 || !is_email(email)) {
        return Err(said.bad_email.to_owned());
    }
    Ok(ReportChoices {
        text: text.to_owned(),
        email: (!email.is_empty()).then(|| email.to_owned()),
        screenshot: value.get("screenshot") == Some(&Value::Bool(true)),
        logs: value.get("logs") == Some(&Value::Bool(true)),
    })
}

/// The app, as a report says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReportApp {
    pub version: String,
    /// What the Worker's contract names the shell: Electron's version under Electron; `native` here.
    pub electron: String,
    /// The system and its version, as people name it: Linux 6.8.0.
    pub os: String,
    pub arch: String,
}

/// The tail of one log, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogTail {
    pub name: String,
    pub text: String,
}

/// A picture of the window, as it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// image/png, or image/jpeg where a PNG would be more than the Worker takes.
    pub kind: &'static str,
}

/// Everything gathered for a report, before the person sends it.
pub struct Gathered {
    pub install_id: String,
    pub app: ReportApp,
    pub context: ReportContext,
    /// What the runtime said; none where it didn't answer.
    pub runtime: Option<RuntimeFacts>,
    pub logs: Vec<LogTail>,
    pub screenshot: Option<Picture>,
    pub mask: Box<dyn Fn(&str) -> String + Send + Sync>,
}

/// At most this many of the last errors go, each at most this long, as the Worker takes them.
pub const ERRORS_COUNT: usize = 40;
pub const ERRORS_LENGTH: usize = 500;
const ABOUT: usize = 200;

fn one_line(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > most {
        format!("{}…", line.chars().take(most - 1).collect::<String>())
    } else {
        line
    }
}

fn has_word(line: &str, word: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.match_indices(word).any(|(at, _)| {
        let before = lower[..at].chars().next_back();
        let after = lower[at + word.len()..].chars().next();
        let edge = |c: Option<char>| !c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        edge(before) && edge(after)
    })
}

/// A log line that says something went wrong.
fn is_error(log: &str, line: &str) -> bool {
    ["level=ERROR", "level=WARN", "level=FATAL"]
        .iter()
        .any(|level| {
            line.match_indices(level).any(|(at, _)| {
                !line[at + level.len()..]
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            })
        })
        || (log == "runtime" && line.contains(" stderr "))
        || (log == "agents" && has_word(line, "error"))
}

fn cut_chars(text: &str, from: usize, to: Option<usize>) -> String {
    let chars = text.chars().skip(from);
    match to {
        Some(to) => chars.take(to.saturating_sub(from)).collect(),
        None => chars.collect(),
    }
}

/// The latest lines that say something went wrong across the logs, oldest first.
pub fn last_errors(logs: &[LogTail], turns: &[TurnFacts]) -> Vec<String> {
    let mut lines: Vec<String> = logs
        .iter()
        .flat_map(|log| {
            log.text
                .split('\n')
                .filter(|line| !line.is_empty() && is_error(&log.name, line))
                .map(|line| {
                    format!(
                        "{} {}: {}",
                        cut_chars(line, 0, Some(24)),
                        log.name,
                        cut_chars(line, 25, None)
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect();
    lines.extend(
        turns
            .iter()
            .filter(|turn| turn.error_class.is_some() || turn.state == "failed")
            .map(|turn| {
                format!(
                    "{} turn: {} on {}{} {} {}{}",
                    turn.ended_at.as_deref().unwrap_or_default(),
                    turn.id,
                    turn.thread_id,
                    turn.task_id
                        .as_ref()
                        .map(|task| format!(" ({task})"))
                        .unwrap_or_default(),
                    turn.agent,
                    turn.state,
                    turn.error_class
                        .as_ref()
                        .map(|class| format!(" {class}"))
                        .unwrap_or_default()
                )
            }),
    );
    lines.sort();
    let from = lines.len().saturating_sub(ERRORS_COUNT);
    lines[from..]
        .iter()
        .map(|line| {
            if line.chars().count() > ERRORS_LENGTH {
                format!(
                    "{}…",
                    line.chars().take(ERRORS_LENGTH - 1).collect::<String>()
                )
            } else {
                line.clone()
            }
        })
        .collect()
}

/// The context, with the task and project the runtime found for its thread where the window didn't say them, and what
/// it is about masked.
pub fn context_of(gathered: &Gathered) -> ReportContext {
    let thread = gathered
        .runtime
        .as_ref()
        .and_then(|runtime| runtime.thread.as_ref());
    ReportContext {
        task_id: gathered
            .context
            .task_id
            .clone()
            .or_else(|| thread.and_then(|thread| thread.task_id.clone())),
        project_id: gathered
            .context
            .project_id
            .clone()
            .or_else(|| thread.map(|thread| thread.project_id.clone())),
        about: gathered
            .context
            .about
            .as_ref()
            .map(|about| one_line(&(gathered.mask)(about), ABOUT)),
        ..gathered.context.clone()
    }
}

fn masked(gathered: &Gathered) -> Vec<LogTail> {
    gathered
        .logs
        .iter()
        .map(|log| LogTail {
            name: log.name.clone(),
            text: (gathered.mask)(&log.text),
        })
        .collect()
}

/// The logs as one file: each log's tail under its name.
pub fn logs_file(logs: &[LogTail]) -> String {
    logs.iter()
        .map(|log| {
            let end = if log.text.ends_with('\n') { "" } else { "\n" };
            format!(
                "===== {}.log, the last {} characters =====\n{}{end}",
                log.name,
                log.text.encode_utf16().count(),
                log.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn migrations_of(runtime: Option<&RuntimeFacts>) -> Option<Value> {
    let runtime = runtime?;
    let last = runtime
        .migrations
        .last()
        .map(|migration| format!("{:04}_{}", migration.id, migration.name));
    Some(json!({ "count": runtime.migrations.len(), "last": last }))
}

/// What "See what's sent" lists: the facts, and what goes with each switch.
pub fn preview(gathered: &Gathered) -> Value {
    let logs = masked(gathered);
    let turns = gathered
        .runtime
        .as_ref()
        .map(|runtime| runtime.turns.clone())
        .unwrap_or_default();
    json!({
        "app": gathered.app,
        "installId": gathered.install_id,
        "context": context_of(gathered),
        "agents": gathered.runtime.as_ref().map(|runtime| runtime.agents.clone()),
        "migrations": migrations_of(gathered.runtime.as_ref()),
        "screenshot": gathered.screenshot.is_some(),
        "errors": last_errors(&logs, &turns).len(),
        "logs": logs.iter().map(|log| json!({ "name": log.name, "bytes": log.text.len() })).collect::<Vec<_>>(),
    })
}

/// The report as it goes: the Worker's JSON, the logs file, and the screenshot, each only as the person chose.
pub struct Assembled {
    pub json: Value,
    pub logs: Option<String>,
    pub screenshot: Option<Picture>,
}

fn reported(agent: &AgentFacts) -> Value {
    json!({ "id": agent.id, "name": agent.name, "version": agent.version, "adapter": agent.adapter, "signIn": agent.sign_in })
}

pub fn assemble(gathered: &Gathered, choices: &ReportChoices) -> Assembled {
    let logs = masked(gathered);
    let turns = gathered
        .runtime
        .as_ref()
        .map(|runtime| runtime.turns.clone())
        .unwrap_or_default();
    let agents = gathered
        .runtime
        .as_ref()
        .map(|runtime| reported_agents(&runtime.agents))
        .unwrap_or_default();
    let json = json!({
        "version": 1,
        "installId": gathered.install_id,
        "text": choices.text,
        "email": choices.email,
        "app": gathered.app,
        "context": context_of(gathered),
        "agents": agents.iter().map(reported).collect::<Vec<_>>(),
        "migrations": migrations_of(gathered.runtime.as_ref()).unwrap_or_else(|| json!({ "count": 0, "last": null })),
        "errors": if choices.logs { last_errors(&logs, &turns) } else { Vec::new() },
    });
    Assembled {
        json,
        logs: (choices.logs && !logs.is_empty()).then(|| logs_file(&logs)),
        screenshot: if choices.screenshot {
            gathered.screenshot.clone()
        } else {
            None
        },
    }
}

/// The report as a person reads it, for the file saved to send by mail.
pub fn readable(report: &Assembled) -> String {
    let said = &words().main.processes.report;
    let json = &report.json;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mut lines = vec![
        said.what_happened.to_owned(),
        String::new(),
        text(&json["text"]),
        String::new(),
    ];
    if let Some(email) = json["email"].as_str() {
        lines.push(said.reply_to(email));
        lines.push(String::new());
    }
    let app = &json["app"];
    lines.push(format!(
        "Althar {}, Electron {}, {} ({})",
        text(&app["version"]),
        text(&app["electron"]),
        text(&app["os"]),
        text(&app["arch"])
    ));
    let context = &json["context"];
    let parts: Vec<String> = ["screen", "about", "projectId", "taskId", "threadId"]
        .iter()
        .filter_map(|key| context[*key].as_str().map(str::to_owned))
        .collect();
    lines.push(said.screen(&parts.iter().map(String::as_str).collect::<Vec<_>>()));
    lines.push(said.install(&text(&json["installId"])));
    for agent in json["agents"].as_array().cloned().unwrap_or_default() {
        let named = althar_words::args::MainProcessesReportAgentAgent {
            name: agent["name"].as_str().unwrap_or_default(),
            version: agent["version"].as_str(),
            adapter: agent["adapter"].as_str(),
        };
        lines.push(said.agent(&named, agent["signIn"].as_str().unwrap_or_default()));
    }
    lines.push(said.migrations(
        json["migrations"]["count"].as_f64().unwrap_or(0.0),
        json["migrations"]["last"].as_str(),
    ));
    let errors = json["errors"].as_array().cloned().unwrap_or_default();
    if !errors.is_empty() {
        lines.extend([String::new(), said.last_errors.to_owned(), String::new()]);
        lines.extend(errors.iter().map(text));
    }
    format!("{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gathered(runtime: Option<RuntimeFacts>) -> Gathered {
        Gathered {
            install_id: "install-1".into(),
            app: ReportApp { version: "0.3.0".into(), electron: "native".into(), os: "Linux 6.8.0".into(), arch: "x64".into() },
            context: context_in(&json!({ "screen": "thread", "threadId": "thr_1", "about": "Stuck:  /home/ana/x" })),
            runtime,
            logs: vec![LogTail {
                name: "main".into(),
                text: "2026-01-01T00:00:00.000Z level=INFO message=ok\n2026-01-01T00:00:01.000Z level=ERROR message=\"bad /home/ana/x\"\n".into(),
            }],
            screenshot: None,
            mask: Box::new(|text: &str| text.replace("/home/ana", "~")),
        }
    }

    #[test]
    fn checks_what_the_window_sends() {
        let context =
            context_in(&json!({ "screen": "Bad Screen", "projectId": "prj_1", "taskId": "../x" }));
        assert_eq!(
            context,
            ReportContext {
                screen: "unknown".into(),
                project_id: Some("prj_1".into()),
                ..ReportContext::default()
            }
        );
        assert!(choices_in(&json!({ "text": "  " })).is_err());
        assert!(choices_in(&json!({ "text": "x", "email": "not an email" })).is_err());
        assert_eq!(
            choices_in(&json!({ "text": " it broke ", "email": "ana@example.com", "logs": true }))
                .unwrap(),
            ReportChoices {
                text: "it broke".into(),
                email: Some("ana@example.com".into()),
                screenshot: false,
                logs: true
            }
        );
    }

    #[test]
    fn assembles_the_worker_s_report_masked_with_the_last_errors_only_where_the_logs_go() {
        let gathered = gathered(None);
        let choices = ReportChoices {
            text: "it broke".into(),
            email: None,
            screenshot: true,
            logs: true,
        };
        let report = assemble(&gathered, &choices);
        assert_eq!(report.json["version"], 1);
        assert_eq!(report.json["context"]["about"], "Stuck: ~/x");
        assert_eq!(
            report.json["errors"],
            json!(["2026-01-01T00:00:01.000Z main: level=ERROR message=\"bad ~/x\""])
        );
        assert_eq!(
            report.json["migrations"],
            json!({ "count": 0, "last": null })
        );
        assert!(
            report
                .logs
                .as_deref()
                .unwrap()
                .starts_with("===== main.log, the last ")
        );
        assert!(!report.logs.unwrap().contains("/home/ana"));
        let quiet = assemble(
            &gathered,
            &ReportChoices {
                logs: false,
                ..choices
            },
        );
        assert_eq!(quiet.json["errors"], json!([]));
        assert!(quiet.logs.is_none());
        assert!(readable(&quiet).contains("Althar 0.3.0, Electron native, Linux 6.8.0 (x64)"));
        assert_eq!(preview(&gathered)["errors"], 1);
    }
}
