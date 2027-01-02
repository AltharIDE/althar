//! What an agent's process is given in its environment beyond its launch: the config Codex and OpenCode take from a
//! variable, one text of JSON that each step reads and writes over (`CODEX_CONFIG`, `OPENCODE_CONFIG_CONTENT`). The
//! TypeScript says why each setting is as it is (`registry/registry.ts`).

use serde_json::{Value, json};

use super::held_skills::{codex_holding, open_code_holding};
use super::session::{HeldSkill, SessionOptions};
use crate::json::{self, Fields};
use crate::paths::join;
use crate::system::{System, Variables};

const CODEX: &str = "CODEX_CONFIG";
const OPEN_CODE: &str = "OPENCODE_CONFIG_CONTENT";

/// The config a variable carries. Althar alone writes it, so one that isn't an object is as none.
fn config_in(own: &Variables, name: &str) -> Option<Fields> {
    match json::parse(own.get(name)?) {
        Ok(Value::Object(config)) => Some(config),
        _ => None,
    }
}

fn carried(name: &str, config: Fields) -> (String, String) {
    (name.to_owned(), json::stringify(&Value::Object(config)))
}

/// Codex as the lead of a review: its own web search off, and hooks, as codex-acp trusts every session's folder.
pub(super) fn codex_reviewing(own: &Variables) -> Variables {
    let mut config = config_in(own, CODEX).unwrap_or_default();
    config.insert("web_search".to_owned(), json!("disabled"));
    config.insert("features.hooks".to_owned(), json!(false));
    Variables::from_iter([carried(CODEX, config)])
}

/// A Codex session's: every command it doesn't read as safe reaches Althar, but for a role that only reads, which its
/// sandbox holds (not on Windows, where that isn't one Althar holds a reader to).
pub(super) fn codex_session(
    system: System,
    own: &Variables,
    options: &SessionOptions,
) -> Variables {
    let mut config = config_in(own, CODEX).unwrap_or_default();
    if options.web.is_some() || options.offline {
        let search = if options.has_web() {
            "live"
        } else {
            "disabled"
        };
        config.insert("web_search".to_owned(), json!(search));
    }
    config.insert(
        "sandbox_workspace_write.network_access".to_owned(),
        json!(!options.offline),
    );
    config.insert("features.multi_agent".to_owned(), json!(false));
    codex_holding(&mut config, &options.held_skills);
    let mut made = Variables::from_iter([carried(CODEX, config)]);
    made.set("ALTHAR_APPROVAL_POLICY", "untrusted");
    if system != System::Windows {
        made.set("ALTHAR_READ_ONLY_SANDBOXED", "1");
    }
    made
}

/// OpenCode's config as its launch carries it (`launched`), which each step starts from where its environment has none.
pub(super) struct OpenCode<'a> {
    pub launched: &'a Variables,
}

/// The person's own folder of OpenCode skills, which the Flatpak has in its sandbox at this path.
pub(super) fn persons_open_code_skills(system: System, home: &str) -> String {
    join(system, &[home, ".config", "opencode", "skills"])
}

impl OpenCode<'_> {
    fn base(&self) -> Fields {
        config_in(self.launched, OPEN_CODE).unwrap_or_default()
    }

    fn config(&self, own: &Variables) -> Fields {
        config_in(own, OPEN_CODE).unwrap_or_else(|| self.base())
    }

    /// What asks: an edit, a command and a page fetched.
    fn asks(&self) -> Fields {
        match self.base().get("permission") {
            Some(Value::Object(asks)) => asks.clone(),
            _ => Fields::new(),
        }
    }

    /// What it is started with where it runs. A copy Althar downloaded runs inside a Flatpak, whose config folder is the
    /// app's, so the person's folder of skills is named to it.
    pub fn base_at(&self, system: System, home: &str, in_sandbox: bool) -> Fields {
        let mut base = self.base();
        if in_sandbox {
            let skills = persons_open_code_skills(system, home);
            base.insert("skills".to_owned(), json!({ "paths": [skills] }));
        }
        base
    }

    /// A config with these permissions, for every agent of its own too.
    fn permitted(mut config: Fields, permission: Fields) -> Fields {
        let agent = json!({
            "build": { "permission": permission },
            "plan": { "permission": permission },
        });
        config.insert("permission".to_owned(), Value::Object(permission));
        config.insert("agent".to_owned(), agent);
        config
    }

    /// As the lead of a review: nothing of the repository's own config, plugins or language servers, and its web search
    /// asks too.
    pub fn reviewing(&self, own: &Variables) -> Variables {
        let mut asks = self.asks();
        asks.insert("websearch".to_owned(), json!("ask"));
        let mut config = Self::permitted(self.config(own), asks);
        config.insert("lsp".to_owned(), json!(false));
        let mut made = Variables::from_iter([carried(OPEN_CODE, config)]);
        made.set("OPENCODE_DISABLE_PROJECT_CONFIG", "1");
        made
    }

    /// With the run's folder of skills among its `skills.paths`.
    pub fn skills(&self, folder: &str, own: &Variables) -> Variables {
        let mut config = self.config(own);
        let mut skills = match config.get("skills") {
            Some(Value::Object(skills)) => skills.clone(),
            _ => Fields::new(),
        };
        let mut paths = match skills.get("paths") {
            Some(Value::Array(paths)) => paths.clone(),
            _ => Vec::new(),
        };
        paths.push(json!(folder));
        skills.insert("paths".to_owned(), Value::Array(paths));
        config.insert("skills".to_owned(), Value::Object(skills));
        Variables::from_iter([carried(OPEN_CODE, config)])
    }

    /// A session's: its web tools as the project has them, and the person's skills it isn't given.
    pub fn session(&self, own: &Variables, options: &SessionOptions) -> Variables {
        let mut config = self.config(own);
        let opened = options.web.is_some() || options.offline;
        if opened {
            let web = if options.has_web() { "allow" } else { "ask" };
            let mut permission = self.asks();
            permission.insert("webfetch".to_owned(), json!(web));
            permission.insert("websearch".to_owned(), json!(web));
            config = Self::permitted(config, permission);
        }
        let held: &[HeldSkill] = &options.held_skills;
        if open_code_holding(&mut config, held) || opened {
            Variables::from_iter([carried(OPEN_CODE, config)])
        } else {
            Variables::none()
        }
    }
}
