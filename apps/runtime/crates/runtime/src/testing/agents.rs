//! The fake agents, in place of this computer's (apps/desktop/src/runtime/fakeAgents.ts): Claude Code and Codex by their own
//! ids and names, each the scripted fake agent's program (`althar_rt_sessions::testing`). A harness's take what they say from
//! its socket; an end-to-end spec's, what they do from the settings it starts the app with, which each reads itself
//! (packages/provider-adapters/src/testing/fakeSettings.ts), told besides which agent it is, when the app was launched, and
//! where they keep what outlasts one of them.

use std::path::Path;
use std::sync::Arc;

use althar_agents::registry::{Agent, Entry, Registry};
use althar_agents::system::Variables;
use althar_agents::usage::{
    AccountUsage, CredentialsRead, EndpointRead, UsageAccount, UsageRead, UsageSource, UsageWindow,
    WindowKind,
};
use althar_kit::clock::{Clock as _, SystemClock, iso_of_millis};
use althar_rt_place::agents::accounts::usage::{Sources, UsageSources};
use althar_rt_sessions::testing::{Program, entry_of, scripted};
use althar_rt_store::ReadError;
use futures_util::future::BoxFuture;
use serde_json::json;

use super::is_faked;

/// What a harness's agents are given of the runtime's environment.
const HARNESS_GIVES: [&str; 3] = [
    "ALTHAR_FAKE_SCRIPT",
    "GIT_AUTHOR_DATE",
    "GIT_COMMITTER_DATE",
];

/// What a spec's are: its settings of what they do.
const SPECS_GIVE: [&str; 7] = [
    "ALTHAR_FAKE_AGENT_HELD",
    "ALTHAR_FAKE_AGENT_SCRIPT",
    "ALTHAR_FAKE_CONNECTION",
    "ALTHAR_FAKE_FAIL_START",
    "ALTHAR_FAKE_OUT",
    "ALTHAR_FAKE_SLOW_START",
    "CODEX_HOME",
];

/// A command that isn't there: a status that can't be checked.
const NOT_THERE: &str = "althar-e2e-not-started";

/// The fake agents, as the environment names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fakes {
    /// The program each is (`ALTHAR_FAKE_AGENT`).
    program: String,
    /// They take what they say from a harness's socket (`ALTHAR_FAKE_SCRIPT`), and are nothing a spec sets.
    harness: bool,
    /// They run in the background, as real agents do (`ALTHAR_FAKE_BACKGROUND`): a spec that keeps every core busy would
    /// otherwise starve them, where the TypeScript's play within the runtime itself.
    background: bool,
    /// Agents whose sign-in can't be checked, as where their status command isn't there (`ALTHAR_FAKE_UNCHECKED`).
    unchecked: Vec<String>,
    /// Agents whose sign-in reads as signed out (`ALTHAR_FAKE_SIGNED_OUT`).
    signed_out: Vec<String>,
    /// Where their service is, a test's own server (`ALTHAR_FAKE_SERVICE`); without it they have none, and only whether the
    /// computer is online counts.
    service: Option<String>,
    /// Every other agent the registry has is there too, as it is (`ALTHAR_FAKE_EVERY_AGENT`): for what the window shows with
    /// all of them. None is started.
    pub every: bool,
    /// How much of each plan's five hours is used, in percent (`ALTHAR_FAKE_PLAN`).
    plan: Option<String>,
    /// What the computer is called (`ALTHAR_COMPUTER_NAME`).
    pub computer: Option<String>,
    /// The root its phones' attestations end in, in Google's place: a certificate's DER in base64
    /// (`ALTHAR_FAKE_ATTESTATION_ROOT`).
    pub attestation_root: Option<String>,
}

impl Fakes {
    /// Them, where a test starts the runtime with them.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let listed = |name| -> Vec<String> {
            let ids = text(name).unwrap_or_default();
            let ids = ids.split(',').filter(|id| !id.is_empty());
            ids.map(str::to_owned).collect()
        };
        is_faked(text).then(|| Self {
            // Named or not, never the person's own agents: one that isn't there fails as it starts, by its name.
            program: text("ALTHAR_FAKE_AGENT").unwrap_or_else(|| "ALTHAR_FAKE_AGENT".to_owned()),
            harness: text("ALTHAR_FAKE_SCRIPT").is_some(),
            background: text("ALTHAR_FAKE_BACKGROUND").as_deref() == Some("1"),
            unchecked: listed("ALTHAR_FAKE_UNCHECKED"),
            signed_out: listed("ALTHAR_FAKE_SIGNED_OUT"),
            service: text("ALTHAR_FAKE_SERVICE"),
            every: text("ALTHAR_FAKE_EVERY_AGENT").as_deref() == Some("1"),
            plan: text("ALTHAR_FAKE_PLAN"),
            computer: text("ALTHAR_COMPUTER_NAME"),
            attestation_root: text("ALTHAR_FAKE_ATTESTATION_ROOT"),
        })
    }

    /// Claude Code and Codex, as the program plays them.
    pub fn agents(&self, registry: &Registry, profile: &Path) -> Result<Vec<Agent>, ReadError> {
        let homes = profile.join("fake-homes");
        let agents = if self.harness {
            scripted(registry, &self.program_given(&HARNESS_GIVES), &homes)
        } else {
            self.spec_agents(registry, profile, &homes)
        };
        agents.map_err(|error| ReadError::unreadable("the fake agents", error))
    }

    /// The registry's others, where a spec shows every agent.
    pub fn is_another(&self, id: &str) -> bool {
        self.every && id != "claude-code" && id != "codex"
    }

    /// Whether they run at the runtime's own priority: a spec's, unless it says otherwise.
    pub fn in_front(&self) -> bool {
        !self.harness && !self.background
    }

    fn program_given(&self, inherit: &[&str]) -> Program {
        Program {
            command: "<node>".to_owned(),
            args: vec![self.program.clone()],
            env: Variables::none(),
            inherit: inherit.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    fn spec_agents(
        &self,
        registry: &Registry,
        profile: &Path,
        homes: &Path,
    ) -> Result<Vec<Agent>, serde_json::Error> {
        let launched = SystemClock.now_millis().to_string();
        let kept = profile.join("fake-agents").join(&launched);
        let kept = kept.to_string_lossy();
        let real = ["claude-code", "codex"].into_iter();
        real.filter_map(|id| registry.get(id))
            .map(|real| {
                let program = Program {
                    env: Variables::from_iter([
                        ("ALTHAR_FAKE_ID", real.id.as_str()),
                        ("ALTHAR_FAKE_LAUNCHED", launched.as_str()),
                        ("ALTHAR_FAKE_KEPT", &kept),
                    ]),
                    ..self.program_given(&SPECS_GIVE)
                };
                let entry = entry_of(real, &program, homes)?;
                Ok(registry.agent(self.as_set(real, entry)?))
            })
            .collect()
    }

    /// One of them with its sign-in and its service as the spec has them.
    fn as_set(&self, real: &Entry, entry: Entry) -> Result<Entry, serde_json::Error> {
        let named = |ids: &[String]| ids.contains(&real.id);
        let mut entry = serde_json::to_value(entry)?;
        if named(&self.unchecked) {
            entry["signIn"]["status"] = json!({ "command": NOT_THERE, "args": [] });
        }
        if named(&self.signed_out) {
            entry["signIn"]["read"] = json!({ "always": false });
        }
        let service = serde_json::to_value(real)?["service"].take();
        if let (Some(url), false) = (&self.service, service.is_null()) {
            entry["service"] = json!({ "name": service["name"], "url": url });
        }
        serde_json::from_value(entry)
    }

    /// Plan usage as they have it, over the agents' own channels.
    pub fn usage(&self, sources: Sources) -> FakeEndpoint {
        let used = self.plan.as_deref().and_then(|used| used.parse().ok());
        FakeEndpoint {
            sources,
            used: used.filter(|used: &f64| used.is_finite()),
        }
    }
}

/// Plan usage as a test has it: no sign-in of the person's is read for it, so every provider's endpoint answers that there is
/// none, or, where a spec names a share used, each plan's five hours at that, resetting in two hours (`fakePlan`).
pub struct FakeEndpoint {
    sources: Sources,
    used: Option<f64>,
}

fn five_hours_at(used_percent: f64) -> EndpointRead {
    let now = SystemClock.now_millis();
    EndpointRead::Usage {
        stale: false,
        usage: AccountUsage {
            source: UsageSource::Endpoint,
            observed_at: iso_of_millis(now),
            plan: None,
            windows: vec![UsageWindow {
                kind: WindowKind::FiveHour,
                label: None,
                minutes: Some(300.0),
                used_percent,
                resets_at: Some(iso_of_millis(now + 2 * 3_600_000)),
                model: None,
                spend: None,
                soft: None,
            }],
        },
    }
}

impl UsageSources for FakeEndpoint {
    fn version(&self, agent: Arc<Agent>) -> BoxFuture<'_, Option<String>> {
        self.sources.version(agent)
    }

    fn channel(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.sources.channel(agent, home)
    }

    fn endpoint(&self, _: String, _: UsageAccount, _: bool) -> BoxFuture<'_, EndpointRead> {
        let read = self.used.map_or(EndpointRead::None, five_hours_at);
        Box::pin(async move { read })
    }

    fn credentials(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, CredentialsRead> {
        self.sources.credentials(agent, home)
    }

    fn go(&self, agent: Arc<Agent>, home: Variables) -> BoxFuture<'_, UsageRead> {
        self.sources.go(agent, home)
    }
}

#[cfg(test)]
mod tests {
    use althar_agents::registry::Adapters;
    use althar_agents::system::Computer;

    use super::*;

    fn read(set: &[(&str, &str)]) -> Option<Fakes> {
        Fakes::read(&|name| {
            let found = set.iter().find(|(one, _)| *one == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    fn entries(fakes: &Fakes) -> Vec<serde_json::Value> {
        let adapters = Adapters::new("node", "/packages");
        let registry = Registry::new(Computer::here(), adapters).unwrap();
        let agents = fakes.agents(&registry, Path::new("/profile")).unwrap();
        let entries = agents.iter().map(Agent::entry);
        entries
            .map(|entry| serde_json::to_value(entry).unwrap())
            .collect()
    }

    #[test]
    fn has_each_agent_as_the_spec_sets_it() {
        assert_eq!(read(&[("ALTHAR_FAKE_AGENT", "/fake.js")]), None);
        let fakes = read(&[
            ("ALTHAR_FAKE_AGENTS", "1"),
            ("ALTHAR_FAKE_AGENT", "/fake.js"),
            ("ALTHAR_FAKE_UNCHECKED", "claude-code"),
            ("ALTHAR_FAKE_SIGNED_OUT", "codex"),
            ("ALTHAR_FAKE_SERVICE", "http://127.0.0.1:1"),
        ]);
        let fakes = fakes.unwrap();
        assert!(fakes.in_front());
        let behind = [("ALTHAR_FAKE_AGENTS", "1"), ("ALTHAR_FAKE_BACKGROUND", "1")];
        assert!(!read(&behind).unwrap().in_front());
        let [claude, codex] = &entries(&fakes)[..] else {
            panic!("Claude Code and Codex, and no other")
        };
        assert_eq!(claude["signIn"]["status"]["command"], NOT_THERE);
        assert_eq!(codex["signIn"]["read"], json!({ "always": false }));
        assert_eq!(codex["service"]["url"], "http://127.0.0.1:1");
        assert_eq!(claude["launch"]["args"], json!(["/fake.js"]));
        assert_eq!(claude["launch"]["env"]["ALTHAR_FAKE_ID"], "claude-code");
        let given = claude["launch"]["inheritEnv"].as_array().unwrap();
        assert!(given.contains(&json!("ALTHAR_FAKE_OUT")));
    }

    #[test]
    fn gives_a_harness_what_it_always_did() {
        let fakes = read(&[
            ("ALTHAR_FAKE_AGENTS", "1"),
            ("ALTHAR_FAKE_AGENT", "/fake.js"),
            ("ALTHAR_FAKE_SCRIPT", "/s"),
        ]);
        let fakes = fakes.unwrap();
        assert!(!fakes.in_front());
        for entry in entries(&fakes) {
            assert_eq!(entry["launch"]["inheritEnv"], json!(HARNESS_GIVES));
            assert_eq!(entry["launch"]["env"].get("ALTHAR_FAKE_ID"), None);
            assert_eq!(entry.get("service"), None);
        }
    }
}
