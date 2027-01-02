//! Anonymous usage data (apps/desktop/src/main/diagnostics/usageData.ts and usage.ts, ADR-036): where people get to in
//! setup and while doing work, where work gets stuck, and whether they come back. Only the events named here leave,
//! each with only the properties named for it, and each property only as a count, a word from a fixed list or an
//! agent's or model family's id: never a path, a name, a prompt, a message, a file or an account. Anything else is
//! dropped here, wherever it came from.
//!
//! They go to PostHog from the app alone, each with the app's version, the system and the processor, and a random id
//! made for this install; person profiles stay off and GeoIP is never looked up. Nothing is sent while the person's
//! switch is off, with DO_NOT_TRACK set, or from a build made without PostHog's key, as every build but a release is.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::posthog::{self, PostHog, Target};
use crate::preferences::{Preferences, file};

/// A property's check: whether a value is one it may carry.
#[derive(Clone, Copy, Debug)]
pub enum Holds {
    /// How many of something: whole, 0 to 10,000.
    Count,
    /// One of a few words.
    OneOf(&'static [&'static str]),
    /// A version of Althar: 0.1.0, 0.2.0-beta.1.
    Version,
}

const AGENTS: &[&str] = &[
    "claude-code",
    "codex",
    "opencode",
    "copilot",
    "copilot-direct",
    "junie",
    "grok",
    "kimi",
    "mistral-vibe",
    "qwen-code",
    "antigravity",
    "other",
];
const FAMILIES: &[&str] = &[
    "opus", "sonnet", "haiku", "fable", "gpt", "codex", "o3", "o4", "glm", "kimi", "qwen",
    "deepseek", "gemini", "grok", "llama", "mistral", "minimax", "default", "other",
];
const ASK: &[&str] = &["permission", "question", "stuck"];
/// The welcome's own steps.
pub const WELCOME_STEPS: &[&str] = &[
    "projects",
    "coordinator",
    "makers",
    "review",
    "agents",
    "project",
    "bring",
    "code",
    "issues",
];
/// How long a task took, as a bucket: never its own times.
const TOOK: &[&str] = &["under_10m", "10m_to_1h", "1h_to_1d", "over_1d"];
const SETTLED: &[&str] = &[
    "merged_here",
    "pull_request",
    "abandoned",
    "reviewed",
    "seen",
    "marked",
];
const PRODUCTS: &[&str] = &[
    "github",
    "gitlab",
    "bitbucket_cloud",
    "bitbucket_dc",
    "linear",
    "jira_cloud",
    "jira_dc",
    "trello",
    "clickup",
];
const OUTCOME: &[&str] = &["verified", "failed", "cancelled"];

use Holds::{Count, OneOf, Version};

/// What may be sent: each event Althar names, and the properties each may carry.
pub const USAGE_EVENTS: &[(&str, &[(&str, Holds)])] = &[
    (
        "app_opened",
        &[
            ("launch", OneOf(&["foreground", "login"])),
            ("install", OneOf(&["new", "returning"])),
        ],
    ),
    ("app_window_opened", &[]),
    ("onboarding_step_seen", &[("step", OneOf(WELCOME_STEPS))]),
    (
        "onboarding_project_attempt",
        &[
            ("source", OneOf(&["folder", "clone", "new"])),
            ("outcome", OneOf(&["created", "not_created"])),
        ],
    ),
    ("onboarding_completed", &[]),
    ("first_screen_done", &[("repositories", Count)]),
    (
        "agent_signed_in",
        &[
            ("agent", OneOf(AGENTS)),
            ("how", OneOf(&["found", "signed_in"])),
        ],
    ),
    ("project_made", &[("repositories", Count)]),
    (
        "task_created",
        &[("as", OneOf(&["task", "review", "import"]))],
    ),
    (
        "task_started",
        &[
            ("as", OneOf(&["planned", "mini", "direct", "review"])),
            ("agent", OneOf(AGENTS)),
            ("family", OneOf(FAMILIES)),
        ],
    ),
    (
        "task_settled",
        &[
            ("as", OneOf(SETTLED)),
            ("took", OneOf(TOOK)),
            ("steps", Count),
        ],
    ),
    (
        "task_merged",
        &[("where", OneOf(&["here", "host"])), ("took", OneOf(TOOK))],
    ),
    ("task_reopened", &[]),
    ("plan_proposed", &[]),
    (
        "plan_decided",
        &[
            ("outcome", OneOf(&["accepted", "declined"])),
            ("by", OneOf(&["person", "coordinator", "system"])),
        ],
    ),
    (
        "task_first_turn_finished",
        &[
            ("outcome", OneOf(&["completed", "failed", "interrupted"])),
            ("agent", OneOf(AGENTS)),
            ("family", OneOf(FAMILIES)),
            (
                "took",
                OneOf(&["under_10s", "10s_to_1m", "1m_to_5m", "over_5m"]),
            ),
            (
                "failure",
                OneOf(&[
                    "usage_limit",
                    "context_full",
                    "session_lost",
                    "auth_required",
                    "invalid_request",
                    "transient",
                    "agent_exited",
                    "turn_in_progress",
                    "unknown",
                ]),
            ),
        ],
    ),
    ("ask_opened", &[("ask", OneOf(ASK))]),
    (
        "ask_answered",
        &[
            ("ask", OneOf(ASK)),
            ("by", OneOf(&["person", "coordinator", "rules"])),
            ("took", OneOf(TOOK)),
        ],
    ),
    ("usage_limit_hit", &[("agent", OneOf(AGENTS))]),
    ("integration_connected", &[("product", OneOf(PRODUCTS))]),
    (
        "home_pairing",
        &[("outcome", OneOf(&["paired", "failed", "cancelled"]))],
    ),
    ("home_ssh_check", &[("outcome", OneOf(OUTCOME))]),
    ("home_wsl_check", &[("outcome", OneOf(OUTCOME))]),
    (
        "home_connection",
        &[
            ("transport", OneOf(&["ssh", "https", "wsl"])),
            ("outcome", OneOf(&["connected", "failed", "disconnected"])),
        ],
    ),
    (
        "worker_connection",
        &[("outcome", OneOf(&["connected", "disconnected"]))],
    ),
    ("automation_created", &[]),
    (
        "automation_run_finished",
        &[
            ("trigger", OneOf(&["schedule", "now"])),
            (
                "outcome",
                OneOf(&["made", "nothing", "failed", "skipped", "missed"]),
            ),
        ],
    ),
    ("automation_paused_after_failures", &[]),
    ("work_imported", &[]),
    ("problem_reported", &[]),
    ("update_installed", &[("from", Version)]),
];

/// Whether `value` is one `holds` lets through.
fn holds(holds: Holds, value: &Value) -> bool {
    match holds {
        Count => value
            .as_f64()
            .is_some_and(|n| n.fract() == 0.0 && (0.0..=10_000.0).contains(&n)),
        OneOf(words) => value.as_str().is_some_and(|word| words.contains(&word)),
        Version => value.as_str().is_some_and(is_version),
    }
}

/// `\d{1,4}\.\d{1,4}\.\d{1,4}(-[0-9A-Za-z.]{1,20})?`
fn is_version(text: &str) -> bool {
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            (1..=20).contains(&pre.len())
                && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
        })
}

/// An event as it may be sent, from what was said: one Althar names, keeping each property it may carry where the
/// value is one it can hold, and nothing else; none for an event it doesn't send.
pub fn usage_event_of(said: &Value) -> Option<(&'static str, Map<String, Value>)> {
    let name = said.get("name")?.as_str()?;
    let (name, allowed) = USAGE_EVENTS.iter().find(|(known, _)| *known == name)?;
    let given = said.get("properties").and_then(Value::as_object);
    let mut kept = Map::new();
    for (key, check) in *allowed {
        let Some(value) = given.and_then(|given| given.get(*key)) else {
            continue;
        };
        if holds(*check, value) {
            kept.insert((*key).to_owned(), value.clone());
        } else if *key == "agent" && value.as_str().is_some_and(|agent| !agent.is_empty()) {
            // A custom ACP connection counts as an agent without naming the connection.
            kept.insert((*key).to_owned(), "other".into());
        }
    }
    Some((name, kept))
}

/// Whether a value is an install id: a random UUID v4, lowercase, as `randomUUID` makes and the reports Worker takes.
pub fn is_install_id(value: &str) -> bool {
    uuid::Uuid::parse_str(value)
        .is_ok_and(|id| id.get_version_num() == 4 && id.hyphenated().to_string() == value)
        && matches!(value.as_bytes().get(19), Some(b'8' | b'9' | b'a' | b'b'))
}

/// This install, as desktop.json keeps it (`usage: { id, version }`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    /// Its one id: usage data's, and what ties a problem report to the install it came from.
    pub id: String,
    /// Made just now.
    pub first: bool,
    /// The version Althar last opened on, where it differs from this one: an update was installed.
    pub updated_from: Option<String>,
}

/// This install: its random id, made the first time, and the version Althar last opened on, kept whether or not
/// anything is sent, so turning the switch on later never reports an update from long ago.
pub fn install_of(profile: &Path, version: &str) -> Install {
    let kept = file::read(profile).value("usage");
    let previous = kept
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_install_id(id))
        .map(str::to_owned);
    let id = previous
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let last = kept
        .get("version")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if previous.as_deref() != Some(id.as_str()) || last.as_deref() != Some(version) {
        // One that can't be kept is made again next time: usage data is never worth a failure.
        let _ = file::write_value(profile, "usage", &json!({ "id": id, "version": version }));
    }
    let updated_from = last.filter(|last| last != version);
    Install {
        id,
        first: previous.is_none(),
        updated_from,
    }
}

/// The app, as each event says it.
#[derive(Clone, Debug)]
pub struct AppFacts {
    pub version: String,
    pub platform: String,
    pub arch: String,
}

/// Usage data from this launch, as the app records it.
#[derive(Clone)]
pub struct Usage {
    preferences: Arc<Preferences>,
    posthog: Option<PostHog>,
    install: Install,
    base: Map<String, Value>,
    /// The day of the last window recorded opened, and the welcome's steps seen.
    seen: Arc<Mutex<(Option<u64>, Vec<String>)>>,
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

impl Usage {
    /// Starts it, once the preferences are read: Althar opened (at login or in front), and an update installed where
    /// it opens on another version than last time.
    pub fn start(target: Target, preferences: Arc<Preferences>, app: &AppFacts) -> Usage {
        let install = install_of(&preferences.profile(), &app.version);
        let mut base = Map::new();
        base.insert("$app_version".into(), app.version.clone().into());
        base.insert("$os".into(), posthog::system_name(&app.platform).into());
        base.insert("arch".into(), app.arch.clone().into());
        // Anonymous: no person profile is made or updated.
        base.insert("$process_person_profile".into(), false.into());
        let posthog = target.sends().then(|| PostHog::start(target, "usage"));
        Usage {
            preferences,
            posthog,
            install,
            base,
            seen: Arc::default(),
        }
    }

    /// The app has opened, by the system at login or by the person: said once the system can say which, which on a Mac
    /// is as the app finishes launching.
    pub fn opened(&self, at_login: bool) {
        let install = &self.install;
        self.record(
            &json!({ "name": "app_opened", "properties": {
                "launch": if at_login { "login" } else { "foreground" },
                "install": if install.first { "new" } else { "returning" },
            }}),
            SystemTime::now(),
        );
        if let Some(from) = &install.updated_from {
            self.record(
                &json!({ "name": "update_installed", "properties": { "from": from } }),
                SystemTime::now(),
            );
        }
    }

    /// This install's one id, whether or not the switch is on.
    pub fn install(&self) -> &Install {
        &self.install
    }

    /// Records what happened, at `at`, while the switch is on and was so when it happened; anything Althar doesn't
    /// name is dropped.
    pub fn record(&self, said: &Value, at: SystemTime) {
        let Some(posthog) = &self.posthog else { return };
        if !self.preferences.usage_allowed() || millis(at) <= self.preferences.usage_since() {
            return;
        }
        let Some((name, mut properties)) = usage_event_of(said) else {
            return;
        };
        properties.extend(self.base.clone());
        let generation = self.preferences.usage_generation();
        let preferences = self.preferences.clone();
        posthog.send(
            posthog::event(&self.install.id, name, properties, at),
            Arc::new(move || {
                preferences.usage_allowed() && preferences.usage_generation() == generation
            }),
        );
    }

    /// A window of Althar's shown or brought to the front: recorded once a day at most.
    pub fn window_opened(&self) {
        if !self.preferences.usage_allowed() {
            return;
        }
        let at = SystemTime::now();
        let day = millis(at) / 86_400_000;
        {
            let mut seen = self.seen.lock().unwrap_or_else(|held| held.into_inner());
            if millis(at) <= self.preferences.usage_since() || seen.0 == Some(day) {
                return;
            }
            seen.0 = Some(day);
        }
        self.record(&json!({ "name": "app_window_opened" }), at);
    }

    /// What the welcome says of itself: a project tried, a step seen (once each), or the welcome completed (once).
    pub fn welcome(&self, action: &str, value: Option<&str>, outcome: Option<&str>) {
        if !self.preferences.usage_allowed() {
            return;
        }
        let at = SystemTime::now();
        match action {
            "project" => {
                if let (
                    Some(source @ ("folder" | "clone" | "new")),
                    Some(outcome @ ("created" | "not_created")),
                ) = (value, outcome)
                {
                    self.record(&json!({ "name": "onboarding_project_attempt", "properties": { "source": source, "outcome": outcome } }), at);
                }
            }
            "step" | "completed" => {
                let key = if action == "step" {
                    value.filter(|step| WELCOME_STEPS.contains(step))
                } else {
                    Some("completed")
                };
                let Some(key) = key else { return };
                {
                    let mut seen = self.seen.lock().unwrap_or_else(|held| held.into_inner());
                    if seen.1.iter().any(|one| one == key) {
                        return;
                    }
                    seen.1.push(key.to_owned());
                }
                if action == "step" {
                    self.record(
                        &json!({ "name": "onboarding_step_seen", "properties": { "step": key } }),
                        at,
                    );
                } else {
                    self.record(&json!({ "name": "onboarding_completed" }), at);
                }
            }
            _ => {}
        }
    }

    /// Lets what is on its way go, briefly, as Althar quits.
    pub fn stop(&self) {
        if let Some(posthog) = &self.posthog {
            posthog.stop(Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_the_events_and_properties_althar_names_each_as_it_may_be_held() {
        let said = json!({ "name": "task_started", "properties": {
            "as": "planned", "agent": "my-own-acp", "family": "opus", "path": "/Users/dana/secret", "extra": 1,
        }});
        let (name, kept) = usage_event_of(&said).unwrap();
        assert_eq!(name, "task_started");
        assert_eq!(
            Value::Object(kept),
            json!({ "as": "planned", "agent": "other", "family": "opus" })
        );
        assert_eq!(usage_event_of(&json!({ "name": "secret_event" })), None);
        let (_, kept) = usage_event_of(
            &json!({ "name": "project_made", "properties": { "repositories": 1.5 } }),
        )
        .unwrap();
        assert!(kept.is_empty());
        let (_, kept) = usage_event_of(
            &json!({ "name": "update_installed", "properties": { "from": "0.2.0-beta.1" } }),
        )
        .unwrap();
        assert_eq!(kept["from"], "0.2.0-beta.1");
        assert!(!is_version("0.2") && !is_version("1.2.3-has space"));
        assert_eq!(USAGE_EVENTS.len(), 31);
    }

    #[test]
    fn keeps_one_install_id_and_says_an_update_was_installed_when_the_version_changes() {
        let profile = tempfile::tempdir().unwrap();
        let first = install_of(profile.path(), "0.1.0");
        assert!(first.first && is_install_id(&first.id) && first.updated_from.is_none());
        let again = install_of(profile.path(), "0.1.0");
        assert_eq!(
            again,
            Install {
                id: first.id.clone(),
                first: false,
                updated_from: None
            }
        );
        let updated = install_of(profile.path(), "0.2.0");
        assert_eq!(updated.updated_from.as_deref(), Some("0.1.0"));
        assert_eq!(
            file::read(profile.path()).value("usage"),
            json!({ "id": first.id, "version": "0.2.0" })
        );
        assert!(!is_install_id("ABCDEF00-0000-4000-8000-000000000000"));
    }

    #[test]
    fn records_the_launch_and_what_happens_while_the_switch_is_on_and_the_welcome_s_steps_once() {
        let (host, heard) = posthog::fake::serve();
        let profile = tempfile::tempdir().unwrap();
        let folder = profile.path().to_owned();
        let preferences = Preferences::read(move || folder.clone());
        let app = AppFacts {
            version: "0.3.0".into(),
            platform: "linux".into(),
            arch: "x64".into(),
        };
        let usage = Usage::start(
            Target {
                key: "phc_fake".into(),
                host,
            },
            preferences.clone(),
            &app,
        );
        usage.opened(false);
        usage.welcome("step", Some("projects"), None);
        usage.welcome("step", Some("projects"), None);
        usage.welcome("step", Some("/etc/passwd"), None);
        usage.window_opened();
        usage.window_opened();
        usage.stop();
        let heard = heard.lock().unwrap().clone();
        let names: Vec<&str> = heard
            .iter()
            .filter_map(|event| event["event"].as_str())
            .collect();
        if preferences.usage_allowed() {
            assert_eq!(
                names,
                vec!["app_opened", "onboarding_step_seen", "app_window_opened"]
            );
            assert_eq!(heard[0]["properties"]["install"], "new");
            assert_eq!(heard[0]["properties"]["$os"], "Linux");
            assert_eq!(heard[0]["properties"]["$process_person_profile"], false);
            assert_eq!(heard[0]["distinct_id"], usage.install().id.as_str());
        } else {
            // DO_NOT_TRACK is set where this runs: nothing goes.
            assert!(names.is_empty());
        }
    }
}
