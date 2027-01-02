//! What a Claude Code session is told as it starts (`_meta` on `session/new`), and what holds its shell commands.
//!
//! It reads the person's settings and the repository's, and an allow rule in either would approve an action before Althar
//! sees it. Ask rules win over allow rules, and over a hook that approves, so every session gets these, and bypass mode is
//! made unreachable for its whole life. Its sandbox keeps shell commands inside the worktree. The TypeScript says why each
//! line is as it is (`claudeAsks`, `claudeReads` and `claudeContains` in `registry/registry.ts`).

use serde_json::{Value, json};

use super::held_skills::claude_holding;
use super::secrets::Secrets;
use super::session::{Contained, Role, SandboxHold, SessionOptions, UpFront};
use crate::json::Fields;
use crate::system::Computer;

/// The tools that change a file.
const EDITS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
/// The tools that reach the web.
const WEB: [&str; 2] = ["WebFetch", "WebSearch"];

/// What a session's settings stand on, of this computer.
pub(super) struct Claude<'a> {
    pub computer: &'a Computer,
    pub secrets: &'a Secrets,
    /// Whether its sandbox can start here.
    pub starts: bool,
}

fn texts<'a>(all: impl IntoIterator<Item = &'a str>) -> Value {
    all.into_iter().map(Value::from).collect()
}

/// `sandbox.excludedCommands` for commands by how they start: each whole, and followed by ` *` for what comes after it.
fn excluded(commands: &[String]) -> Value {
    commands
        .iter()
        .flat_map(|command| [json!(command), json!(format!("{command} *"))])
        .collect()
}

impl Claude<'_> {
    fn denied(&self, first: &[&str]) -> Value {
        let mut all: Vec<Value> = first.iter().map(|tool| json!(tool)).collect();
        all.extend(self.secrets.read_rules().into_iter().map(Value::from));
        Value::Array(all)
    }

    /// The network a sandboxed command has: any host, localhost to listen on, and the person's own SSH agent's socket,
    /// the one inherited sign-in it needs, never every socket.
    fn network(&self, mut network: Fields, denied: &[String]) -> Value {
        if let Some(socket) = self.computer.env.said("SSH_AUTH_SOCK") {
            network.insert("allowUnixSockets".to_owned(), json!([socket]));
        }
        if !denied.is_empty() {
            network.insert("deniedDomains".to_owned(), json!(denied));
        }
        Value::Object(network)
    }

    /// A session's options: what every one has, `more`, and its settings.
    fn options(options: &SessionOptions, more: Fields, mut settings: Fields) -> Value {
        let mut all = Fields::new();
        all.insert("allowDangerouslySkipPermissions".to_owned(), json!(false));
        all.insert("strictMcpConfig".to_owned(), json!(true));
        if let Some(skills) = &options.skills {
            all.insert(
                "plugins".to_owned(),
                json!([{ "type": "local", "path": skills }]),
            );
        }
        all.extend(more);
        claude_holding(&mut settings, &options.held_skills);
        all.insert("settings".to_owned(), Value::Object(settings));
        json!({ "claudeCode": { "options": all } })
    }

    /// One that asks before acting.
    fn asks(&self, options: &SessionOptions) -> Value {
        let none = UpFront::default();
        let sandbox = options.sandbox.as_ref().unwrap_or(&none);
        let web = options.has_web();
        let mut permissions = Fields::new();
        permissions.insert("deny".to_owned(), self.denied(&[]));
        if web {
            permissions.insert("allow".to_owned(), texts(WEB));
        }
        let asked = if web { &[][..] } else { &WEB[..] };
        let asked = ["Bash"].iter().chain(&EDITS).chain(asked).copied();
        permissions.insert("ask".to_owned(), texts(asked));

        let starts = options.sandbox_starts.unwrap_or(self.starts);
        let mut held = Fields::new();
        held.insert("enabled".to_owned(), json!(true));
        held.insert("autoAllowBashIfSandboxed".to_owned(), json!(false));
        held.insert("allowUnsandboxedCommands".to_owned(), json!(true));
        held.insert("failIfUnavailable".to_owned(), json!(starts));
        if !sandbox.commands.is_empty() {
            held.insert("excludedCommands".to_owned(), excluded(&sandbox.commands));
        }
        let network = Fields::from_iter([
            ("allowLocalBinding".to_owned(), json!(true)),
            ("allowedDomains".to_owned(), json!(["*"])),
        ]);
        let network = self.network(network, &sandbox.denied_hosts);
        held.insert("network".to_owned(), network);
        let writes = self.secrets.writes_of(&sandbox.writes);
        if !writes.is_empty() {
            held.insert("filesystem".to_owned(), json!({ "allowWrite": writes }));
        }
        let settings = Fields::from_iter([
            ("permissions".to_owned(), Value::Object(permissions)),
            ("sandbox".to_owned(), Value::Object(held)),
        ]);
        Self::options(options, Fields::new(), settings)
    }

    /// One that only reads: its edit tools denied, and every shell command asking.
    fn reads(&self, options: &SessionOptions) -> Value {
        let mut permissions = Fields::new();
        if options.offline {
            let denied: Vec<&str> = EDITS.into_iter().chain(WEB).collect();
            permissions.insert("deny".to_owned(), self.denied(&denied));
            permissions.insert("ask".to_owned(), json!(["Bash"]));
        } else {
            permissions.insert("deny".to_owned(), self.denied(&EDITS));
            if options.web == Some(true) {
                permissions.insert("allow".to_owned(), texts(WEB));
            }
            let asked: &[&str] = match options.web {
                Some(true) => &["Bash"],
                Some(false) => &["Bash", "WebFetch", "WebSearch"],
                None => &["Bash", "WebFetch"],
            };
            permissions.insert("ask".to_owned(), json!(asked));
        }
        let mut more = Fields::new();
        let mut settings = Fields::from_iter([
            ("permissions".to_owned(), Value::Object(permissions)),
            (
                "sandbox".to_owned(),
                json!({
                    "enabled": true,
                    "autoAllowBashIfSandboxed": false,
                    "allowUnsandboxedCommands": self.computer.flatpak().is_some(),
                    "failIfUnavailable": false,
                }),
            ),
        ]);
        if options.untrusted {
            more.insert("settingSources".to_owned(), json!([]));
            settings.insert("disableAllHooks".to_owned(), json!(true));
        }
        Self::options(options, more, settings)
    }

    /// The coordinator: a trusted reader whose shell commands run in its sandbox, held to its folder.
    fn contains(&self, options: &SessionOptions, contained: &Contained) -> Value {
        let network = Fields::from_iter([
            ("allowedDomains".to_owned(), json!(["*"])),
            ("allowLocalBinding".to_owned(), json!(true)),
        ]);
        let denied = options.sandbox.as_ref().map(|one| &one.denied_hosts[..]);
        let network = self.network(network, denied.unwrap_or_default());
        let settings = json!({
            "disableAllHooks": true,
            "permissions": { "deny": self.denied(&EDITS), "ask": ["Bash", "WebFetch"] },
            "sandbox": {
                "enabled": self.starts,
                "autoAllowBashIfSandboxed": false,
                "allowUnsandboxedCommands": true,
                "failIfUnavailable": self.starts,
                "network": network,
                "filesystem": {
                    "allowWrite": [contained.folder],
                    "denyRead": contained.reads.denied,
                    "allowRead": contained.reads.allowed,
                },
            },
        });
        let settings = match settings {
            Value::Object(settings) => settings,
            _ => Fields::new(),
        };
        let more = Fields::from_iter([("settingSources".to_owned(), json!([]))]);
        Self::options(options, more, settings)
    }

    /// `_meta` for a session of a role.
    pub fn session_meta(&self, role: Role, options: &SessionOptions) -> Value {
        match (role, options.containing()) {
            (Role::Lead, _) => self.asks(options),
            (Role::Reader, Some(contained)) => self.contains(options, contained),
            (Role::Reader, None) => self.reads(options),
        }
    }

    /// What holds a session's shell commands: a lead's sandbox, but for the commands it runs outside from the start and
    /// those it asks to run outside; the coordinator's, which may only ask to. Nothing for a review's lead, or where the
    /// sandbox can't start: then the rules read every command.
    pub fn holds(&self, role: Role, options: &SessionOptions) -> Option<SandboxHold> {
        if !self.starts {
            return None;
        }
        let outside = match role {
            Role::Lead => options
                .sandbox
                .as_ref()
                .map(|sandbox| sandbox.commands.clone())
                .unwrap_or_default(),
            Role::Reader => options.containing().map(|_| Vec::new())?,
        };
        Some(SandboxHold {
            outside,
            unsandboxed: true,
        })
    }
}
