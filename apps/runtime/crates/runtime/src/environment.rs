//! What the app starts the runtime with, in its environment (apps/desktop/src/runtime/runtime.ts, `options`;
//! parent/pipeParent.ts, `giveBack`), read once as the program starts.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use althar_kit::background::lag_logged;
use althar_kit::files::TaskRoot;
#[cfg(unix)]
use althar_rt_host::config::options::HostOptions;
use althar_rt_reach::phones::PhonesGiven;
use althar_web::Proxies;
use serde_json::Value;

use crate::agents::AgentsGiven;
use crate::connections::ConnectionsGiven;
use crate::reach::phones_given;
#[cfg(feature = "testing")]
use crate::testing::specs::Specs;

/// What the runtime is started for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunFor {
    /// Althar's app, whose person is in front of this computer.
    #[default]
    App,
    /// A workspace's own service on a server ([`crate::standalone`]): its person is on another computer, so nothing opens on this
    /// one, and it is reached as its operator set it up.
    Service,
    /// That workspace's operator setting it up: nothing reaches it yet.
    SettingUp,
}

/// The environment as the runtime read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Environment {
    pub run_for: RunFor,
    /// The profile's folder.
    pub profile: PathBuf,
    /// Where new tasks' folders go: the place the person chose while it can be used, which the app says as they choose another.
    pub worktrees: TaskRoot,
    /// The Althar the app is.
    pub app_version: String,
    /// The person's language and country ("en-GB"), which says how a time is written; none where the app doesn't say.
    pub language: Option<String>,
    /// Where the agents run from.
    pub agents: AgentsGiven,
    /// What the person can connect to.
    pub connections: ConnectionsGiven,
    /// The proxies the runtime's own requests go by, until the app says another (`proxy`).
    pub proxies: Proxies,
    /// Where phones reach this computer.
    pub phones: PhonesGiven,
    /// Whether the person's Althar account is on.
    pub accounts: bool,
    /// Where Althar Cloud is, where that isn't its own address: a developer's, or a harness's.
    pub cloud_origin: Option<String>,
    /// Whether this Althar is one being developed, which takes a phone app that is too.
    pub development: bool,
    /// Whether the app asks the log to say what ran late, as the desktop app does, packaged or not.
    pub says_late: bool,
    /// What an end-to-end spec sets of it.
    #[cfg(feature = "testing")]
    pub specs: Specs,
}

/// A variable the runtime can't start without.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} isn't set")]
pub struct Missing(&'static str);

impl Environment {
    /// Reads it, through `variable`.
    pub fn read(variable: impl Fn(&str) -> Option<OsString>) -> Result<Self, Missing> {
        let set = |name: &str| variable(name).filter(|value| !value.is_empty());
        let required = |name| set(name).map(PathBuf::from).ok_or(Missing(name));
        let chosen = set("ALTHAR_CHOSEN_WORKTREES")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let worktrees = required("ALTHAR_WORKTREES")?;
        Ok(Self {
            run_for: RunFor::App,
            profile: required("ALTHAR_PROFILE")?,
            worktrees: TaskRoot::new(worktrees, chosen),
            app_version: set("ALTHAR_APP_VERSION")
                .and_then(|version| version.into_string().ok())
                .unwrap_or_else(|| "0.0.0".to_owned()),
            language: set("ALTHAR_LANGUAGE").and_then(|language| language.into_string().ok()),
            agents: AgentsGiven::read(&variable),
            connections: ConnectionsGiven::read(&variable),
            proxies: Proxies::of(|name| variable(name)?.into_string().ok()),
            phones: phones_given(&variable),
            accounts: set("ALTHAR_ACCOUNTS").is_some_and(|on| on == "1"),
            cloud_origin: set("ALTHAR_CLOUD_ORIGIN").and_then(|origin| origin.into_string().ok()),
            development: set("ALTHAR_DEVELOPMENT").is_some_and(|on| on == "1"),
            says_late: lag_logged(
                set("ALTHAR_LAG_LOG")
                    .and_then(|on| on.into_string().ok())
                    .as_deref(),
            ),
            #[cfg(feature = "testing")]
            specs: Specs::read(&|name| set(name)?.into_string().ok()),
        })
    }

    /// A workspace's own service, as its operator's options have it. Its person's browser is on another computer, so no sign-in comes
    /// back to this one's own address.
    #[cfg(unix)]
    pub fn of_service(
        options: &HostOptions,
        version: &str,
        run_for: RunFor,
        proxies: Proxies,
        variable: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        let connections = ConnectionsGiven::read(|name| match name {
            "ALTHAR_LOOPBACK_SIGN_IN" => Some("0".into()),
            _ => variable(name),
        });
        Self {
            run_for,
            profile: PathBuf::from(&options.profile),
            worktrees: TaskRoot::new(PathBuf::from(&options.worktrees), None),
            app_version: version.to_owned(),
            language: None,
            agents: AgentsGiven {
                logs: None,
                home: None,
                ..AgentsGiven::read(&variable)
            },
            connections,
            proxies,
            phones: PhonesGiven::default(),
            accounts: false,
            cloud_origin: None,
            development: false,
            says_late: false,
            #[cfg(feature = "testing")]
            specs: Specs::read(&|name| variable(name)?.into_string().ok()),
        }
    }

    /// The command line's own runtime ([`crate::within`]), for a task its person types to: on this computer, as the app's is, and with
    /// no phones and no account of its own.
    pub fn of_command_line(
        profile: PathBuf,
        worktrees: PathBuf,
        agents: AgentsGiven,
        proxies: Proxies,
        variable: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        Self {
            run_for: RunFor::App,
            profile,
            worktrees: TaskRoot::new(worktrees, None),
            app_version: "0.0.0".to_owned(),
            language: None,
            agents,
            connections: ConnectionsGiven::read(variable),
            proxies,
            phones: PhonesGiven::default(),
            accounts: false,
            cloud_origin: None,
            development: false,
            says_late: false,
            #[cfg(feature = "testing")]
            specs: Specs::default(),
        }
    }

    /// Whether Althar's app is at its side.
    pub fn has_app(&self) -> bool {
        self.run_for == RunFor::App
    }

    /// The profile's store: under its earlier name where only that is there (`databaseIn`).
    pub fn database(&self) -> PathBuf {
        let earlier = self.profile.join("charrette.sqlite");
        let database = self.profile.join("althar.sqlite");
        if !database.exists() && earlier.exists() {
            earlier
        } else {
            database
        }
    }

    /// Where the store copies itself before an update migrates it.
    pub fn backups(&self) -> PathBuf {
        self.profile.join("backups")
    }

    /// Where the bytes the record names are kept.
    pub fn artifacts(&self) -> PathBuf {
        self.profile.join("artifacts")
    }
}

/// The worker release built from the same commit as this runtime, which the workspace brings its workers to: the one its app
/// packages beside it.
pub fn worker_release() -> Option<String> {
    let package: Value =
        serde_json::from_str(include_str!("../../../../host/package.json")).ok()?;
    Some(package.get("version")?.as_str()?.to_owned())
}

/// The version of Althar that opened a profile's store last, kept beside it (`lastOpenedBy`); none where none said, or
/// what is kept is no version.
pub fn last_opened_by(profile: &Path) -> Option<String> {
    let kept = std::fs::read(profile.join("opened-by.json")).ok()?;
    let kept: Value = serde_json::from_slice(&kept).ok()?;
    let version = kept.get("version")?.as_str()?;
    is_version(version).then(|| version.to_owned())
}

/// Kept as the store has opened (`openedBy`). A build with no version of its own (0.0.0) says nothing.
pub fn opened_by(profile: &Path, version: &str) -> std::io::Result<()> {
    if version == "0.0.0" || last_opened_by(profile).as_deref() == Some(version) {
        return Ok(());
    }
    let said = format!("{}\n", serde_json::json!({ "version": version }));
    std::fs::write(profile.join("opened-by.json"), said)
}

/// `/^\d+\.\d+\.\d+(-[\w.]+)?$/`.
fn is_version(text: &str) -> bool {
    let (numbers, tag) = match text.split_once('-') {
        Some((numbers, tag)) => (numbers, Some(tag)),
        None => (text, None),
    };
    let parts: Vec<&str> = numbers.split('.').collect();
    let number = |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.';
    parts.len() == 3
        && parts.iter().all(number)
        && tag.is_none_or(|tag| !tag.is_empty() && tag.bytes().all(word))
}

/// What the app set in the runtime's environment for its own process alone, given back as the person had it, so what the
/// runtime starts inherits what it did under Electron.
const GIVEN_BACK: [&str; 5] = [
    "HTTP_PROXY",
    "http_proxy",
    "HTTPS_PROXY",
    "https_proxy",
    "GLIBC_TUNABLES",
];
/// Of Node's own, those that would steer a Node started with them as the runtime's was are never given back.
const NODES: [&str; 4] = [
    "NODE_OPTIONS",
    "NODE_CHANNEL_FD",
    "NODE_UNIQUE_ID",
    "NODE_TLS_REJECT_UNAUTHORIZED",
];

/// Each variable `given` (`ALTHAR_GIVE_BACK`) names as the person had it: its value, or gone where they had none.
pub fn given_back(given: Option<&str>) -> Vec<(String, Option<String>)> {
    let Some(Ok(Value::Object(was))) = given.map(serde_json::from_str) else {
        return Vec::new();
    };
    was.into_iter()
        .filter(|(name, _)| {
            let upper = name.to_uppercase();
            GIVEN_BACK.contains(&name.as_str())
                || (upper.starts_with("NODE_") && !NODES.contains(&upper.as_str()))
        })
        .filter_map(|(name, value)| match value {
            Value::Null => Some((name, None)),
            Value::String(value) => Some((name, Some(value))),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_app_sets() {
        let set = |name: &str| match name {
            "ALTHAR_PROFILE" => Some("/p".into()),
            "ALTHAR_WORKTREES" => Some("/w".into()),
            "ALTHAR_LANGUAGE" => Some("en-GB".into()),
            // Not there, so the default it is.
            "ALTHAR_CHOSEN_WORKTREES" => Some("/nowhere/at/all".into()),
            _ => None,
        };
        let read = Environment::read(set).unwrap();
        assert_eq!(read.worktrees.now(), PathBuf::from("/w"));
        assert_eq!(read.app_version, "0.0.0");
        assert_eq!(read.language.as_deref(), Some("en-GB"));
        assert_eq!(read.database(), PathBuf::from("/p/althar.sqlite"));
        assert_eq!(
            Environment::read(|_| None).unwrap_err().to_string(),
            "ALTHAR_WORKTREES isn't set"
        );
    }

    #[test]
    fn says_which_version_opened_a_profile_last() {
        let profile = tempfile::tempdir().unwrap();
        let kept = |text: &str| {
            std::fs::write(profile.path().join("opened-by.json"), text).unwrap();
            last_opened_by(profile.path())
        };
        assert_eq!(last_opened_by(profile.path()), None);
        opened_by(profile.path(), "0.0.0").unwrap();
        assert_eq!(last_opened_by(profile.path()), None);
        opened_by(profile.path(), "0.14.0").unwrap();
        let said = std::fs::read_to_string(profile.path().join("opened-by.json")).unwrap();
        assert_eq!(said, "{\"version\":\"0.14.0\"}\n");
        assert_eq!(kept(r#"{"version":"1.2.3"}"#), Some("1.2.3".into()));
        assert_eq!(
            kept(r#"{"version":"1.2.3-beta.1"}"#),
            Some("1.2.3-beta.1".into())
        );
        for not in ["1.2", "1.2.3-", "1.2.3/x", "v1.2.3", ""] {
            assert_eq!(kept(&format!(r#"{{"version":"{not}"}}"#)), None, "{not}");
        }
        assert_eq!(kept("{"), None);
    }

    #[test]
    fn gives_back_only_what_the_app_took() {
        let given = r#"{"HTTP_PROXY":null,"node_extra_ca_certs":"/ca","NODE_OPTIONS":"x","PATH":"/evil","GLIBC_TUNABLES":3}"#;
        let mut back = given_back(Some(given));
        back.sort();
        assert_eq!(
            back,
            [
                ("HTTP_PROXY".to_owned(), None),
                ("node_extra_ca_certs".to_owned(), Some("/ca".to_owned())),
            ]
        );
        assert!(given_back(Some("[]")).is_empty());
        assert!(given_back(None).is_empty());
    }
}
