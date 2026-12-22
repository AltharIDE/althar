//! Report a problem's words, and how what the person is reporting reads (`features/report/reportWords.ts`): where in the
//! window it was asked from, and every item that goes with it, as See what's sent lists them.

use althar_words::words;
use serde_json::{Value, json};

use crate::navigation::At;
use crate::shared::words::device;

/// What the person reports, and where they were (`ProblemAbout`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProblemAbout {
    /// Asked for: from the app's menu, or the quick settings' foot.
    Asked { from_settings: bool },
    /// An update that couldn't move the store, and why.
    Update { reason: String },
    /// A step of a task that failed, in words.
    Failed {
        project_id: String,
        task_id: String,
        thread_id: String,
        what: String,
    },
}

/// Where the window is, as a report says it: the screen, and the ids it names.
pub fn place_of(at: &At) -> (&'static str, Option<&str>, Option<&str>) {
    match at {
        At::Thread { thread_id } => ("task", None, Some(thread_id)),
        At::Project { project_id, .. } => ("project", Some(project_id), None),
        At::Settings { .. } => ("settings", None, None),
        _ => ("home", None, None),
    }
}

/// What the report says about where it was asked from.
pub fn context_of(about: &ProblemAbout, at: &At) -> Value {
    let context = |screen: &str,
                   project: Option<&str>,
                   task: Option<&str>,
                   thread: Option<&str>,
                   about: Option<String>| {
        json!({ "screen": screen, "projectId": project, "taskId": task, "threadId": thread, "about": about })
    };
    match about {
        ProblemAbout::Update { reason } => {
            let why = words().app.projects.report.about_update(reason);
            context("update", None, None, None, Some(why))
        }
        ProblemAbout::Failed {
            project_id,
            task_id,
            thread_id,
            what,
        } => context(
            "task",
            Some(project_id),
            Some(task_id),
            Some(thread_id),
            Some(what.clone()),
        ),
        // The menu and the quick settings float over any screen, so it is where the window is.
        ProblemAbout::Asked { .. } => {
            let (screen, project, thread) = place_of(at);
            context(screen, project, None, thread, None)
        }
    }
}

/// Which switch an item goes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Screenshot,
    Logs,
}

/// An item that goes with a report.
// kit: chrome/ReportItem once the kit is a dependency without GPUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub value: String,
    pub with: Option<With>,
}

/// The screen and its ids, as a line.
fn screen_line(context: &Value) -> String {
    let screen = context["screen"].as_str().unwrap_or_default();
    let named = words().app.projects.report.screens.get(screen);
    [
        Some(named.unwrap_or(screen)),
        context["taskId"].as_str(),
        context["threadId"].as_str(),
        context["projectId"].as_str(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn agent_line(agent: &Value) -> String {
    let said = &words().app.projects.report.value;
    let here = device().this;
    let sign_in = match agent["signIn"].as_str().unwrap_or_default() {
        "not_installed" => return said.not_here(here),
        "signed_in" => said.sign_in.signed_in,
        "signed_out" => said.sign_in.signed_out,
        _ => said.sign_in.unknown,
    };
    let version = said.version(agent["version"].as_str());
    let adapter = agent["adapter"].as_str().map(|one| said.adapter(one));
    let mut facts = vec![version.as_str()];
    facts.extend(adapter.as_deref());
    facts.push(sign_in);
    said.agent(&facts)
}

/// Every item that goes, as See what's sent lists them; the switches decide which of the last ones go. From the
/// report's preview, as the shell gathered it.
pub fn items_of(preview: &Value) -> Vec<Item> {
    let report = &words().app.projects.report;
    let (label, said) = (&report.item, &report.value);
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let item = |id: &str, label: &str, value: String, with: Option<With>| Item {
        id: id.to_owned(),
        label: label.to_owned(),
        value,
        with,
    };
    let app = &preview["app"];
    let (version, engine) = (text(&app["version"]), text(&app["electron"]));
    let (os, arch) = (text(&app["os"]), text(&app["arch"]));
    let mut items = vec![
        item("app", label.app, said.app(&version, &engine), None),
        item("system", label.system, said.system(&os, &arch), None),
    ];
    match preview["agents"].as_array() {
        None => items.push(item(
            "agents",
            label.agents,
            said.no_runtime.to_owned(),
            None,
        )),
        Some(agents) => items.extend(agents.iter().map(|agent| {
            let id = format!("agent-{}", text(&agent["id"]));
            item(&id, &text(&agent["name"]), agent_line(agent), None)
        })),
    }
    let screen = screen_line(&preview["context"]);
    items.push(item("screen", label.screen, screen, None));
    let migrations = &preview["migrations"];
    if let Some(count) = migrations["count"].as_f64() {
        let value = said.migrations(count, migrations["last"].as_str());
        items.push(item("profile", label.profile, value, None));
    }
    let install = text(&preview["installId"]);
    items.push(item("install", label.install, install, None));
    if preview["screenshot"].as_bool() == Some(true) {
        let shot = said.screenshot.to_owned();
        items.push(item(
            "screenshot",
            label.screenshot,
            shot,
            Some(With::Screenshot),
        ));
    }
    let errors = said.errors(preview["errors"].as_f64().unwrap_or_default());
    items.push(item("errors", label.errors, errors, Some(With::Logs)));
    items.extend(preview["logs"].as_array().into_iter().flatten().map(|log| {
        let name = text(&log["name"]);
        let bytes = said.log(log["bytes"].as_f64().unwrap_or_default());
        item(
            &format!("log-{name}"),
            &format!("{name}.log"),
            bytes,
            Some(With::Logs),
        )
    }));
    items
}
