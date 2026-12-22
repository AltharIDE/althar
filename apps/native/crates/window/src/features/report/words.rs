//! Report a problem's words, and how what the person is reporting reads (`reportWords.ts`): where in the window it was
//! asked from (from what it is about and the place the window is at), and every item that goes with it, as See what's
//! sent lists them.

use althar_words::words;
use serde::{Deserialize, Serialize};

use crate::navigation::{At, Place};
use crate::shared::words::device;

/// What a report is about, as what asked for it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// Asked for from the menu or Althar's settings: about nothing in particular.
    Asked,
    /// A step that went wrong, in a few words: the stuck Implement step.
    Failed {
        what: String,
        project_id: Option<String>,
        task_id: Option<String>,
        thread_id: Option<String>,
    },
    /// An update that couldn't move the person's data, and why.
    Update { reason: String },
}

/// Where in the window it was asked from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportContext {
    pub screen: String,
    pub project_id: Option<String>,
    pub task_id: Option<String>,
    pub thread_id: Option<String>,
    pub about: Option<String>,
}

/// Where the window is: the screen and the ids it names.
pub fn place_of(place: &Place) -> ReportContext {
    let on = |screen: &str| ReportContext {
        screen: screen.to_owned(),
        ..ReportContext::default()
    };
    match &place.at {
        At::Thread { thread_id } => ReportContext {
            thread_id: Some(thread_id.clone()),
            ..on("task")
        },
        At::Project { project_id, .. } => ReportContext {
            project_id: Some(project_id.clone()),
            ..on("project")
        },
        At::Settings { .. } => on("settings"),
        _ => on("home"),
    }
}

/// What the report says about where it was asked from.
pub fn context_of(about: &About, place: &Place) -> ReportContext {
    match about {
        About::Update { reason } => ReportContext {
            screen: "update".into(),
            about: Some(words().app.projects.report.about_update(reason)),
            ..ReportContext::default()
        },
        About::Failed {
            what,
            project_id,
            task_id,
            thread_id,
        } => ReportContext {
            screen: "task".into(),
            project_id: project_id.clone(),
            task_id: task_id.clone(),
            thread_id: thread_id.clone(),
            about: Some(what.clone()),
        },
        // The menu and the settings float over any screen, so it is where the window is.
        About::Asked => place_of(place),
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFacts {
    pub version: String,
    pub electron: String,
    pub os: String,
    pub arch: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentFacts {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub adapter: Option<String>,
    /// signed_in, signed_out, unknown, not_installed.
    pub sign_in: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Migrations {
    pub count: f64,
    pub last: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LogFacts {
    pub name: String,
    pub bytes: f64,
}

/// What goes with a report, as the app gathered it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportPreview {
    pub app: AppFacts,
    pub install_id: String,
    pub context: ReportContext,
    /// None where no runtime answered.
    pub agents: Option<Vec<AgentFacts>>,
    pub migrations: Option<Migrations>,
    pub screenshot: bool,
    pub errors: f64,
    pub logs: Vec<LogFacts>,
}

/// The switch an item goes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Screenshot,
    Logs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub value: String,
    pub with: Option<With>,
}

/// The screen and its ids, as a line.
fn screen_line(context: &ReportContext) -> String {
    let screens = &words().app.projects.report.screens;
    let screen = screens
        .get(&context.screen)
        .map_or_else(|| context.screen.clone(), |said| (*said).to_string());
    [
        Some(screen),
        context.task_id.clone(),
        context.thread_id.clone(),
        context.project_id.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn agent_line(agent: &AgentFacts) -> String {
    let value = &words().app.projects.report.value;
    if agent.sign_in == "not_installed" {
        return value.not_here(device().this);
    }
    let mut parts = vec![value.version(agent.version.as_deref())];
    parts.extend(
        agent
            .adapter
            .as_deref()
            .map(|adapter| value.adapter(adapter)),
    );
    parts.push(
        match agent.sign_in.as_str() {
            "signed_in" => value.sign_in.signed_in,
            "signed_out" => value.sign_in.signed_out,
            _ => value.sign_in.unknown,
        }
        .to_owned(),
    );
    value.agent(&parts.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Althar's version, and the Electron it runs on: this app runs on none, and says no engine's name for one.
fn build_of(app: &AppFacts) -> String {
    match app.electron.as_str() {
        "native" => app.version.clone(),
        electron => words()
            .app
            .projects
            .report
            .value
            .app(&app.version, electron),
    }
}

/// Every item that goes, as See what's sent lists them; the switches decide which of the last ones go.
pub fn items_of(preview: &ReportPreview) -> Vec<Item> {
    let t = &words().app.projects.report;
    let item = |id: &str, label: &str, value: String| Item {
        id: id.to_owned(),
        label: label.to_owned(),
        value,
        with: None,
    };
    let with = |with: With, item: Item| Item {
        with: Some(with),
        ..item
    };
    let app = &preview.app;
    let mut items = vec![
        item("app", t.item.app, build_of(app)),
        item("system", t.item.system, t.value.system(&app.os, &app.arch)),
    ];
    match &preview.agents {
        None => items.push(item("agents", t.item.agents, t.value.no_runtime.to_owned())),
        Some(agents) => items.extend(agents.iter().map(|agent| {
            item(
                &format!("agent-{}", agent.id),
                &agent.name,
                agent_line(agent),
            )
        })),
    }
    items.push(item("screen", t.item.screen, screen_line(&preview.context)));
    if let Some(migrations) = &preview.migrations {
        items.push(item(
            "profile",
            t.item.profile,
            t.value
                .migrations(migrations.count, migrations.last.as_deref()),
        ));
    }
    items.push(item("install", t.item.install, preview.install_id.clone()));
    if preview.screenshot {
        items.push(with(
            With::Screenshot,
            item(
                "screenshot",
                t.item.screenshot,
                t.value.screenshot.to_owned(),
            ),
        ));
    }
    items.push(with(
        With::Logs,
        item("errors", t.item.errors, t.value.errors(preview.errors)),
    ));
    items.extend(preview.logs.iter().map(|log| {
        with(
            With::Logs,
            item(
                &format!("log-{}", log.name),
                &format!("{}.log", log.name),
                t.value.log(log.bytes),
            ),
        )
    }));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_no_electron_where_there_is_none() {
        let app = |electron: &str| AppFacts {
            version: "0.13.0".into(),
            electron: electron.into(),
            os: "Linux 6.8.0".into(),
            arch: "x64".into(),
        };
        assert_eq!(build_of(&app("native")), "0.13.0");
        assert_eq!(build_of(&app("44.10.0")), "0.13.0, Electron 44.10.0");
    }
}
