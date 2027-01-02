//! Where people keep keys, tokens and sign-ins under their home folder: no agent reads them, in any role or project. One
//! list, the TypeScript's (`registry/secrets.ts`), so what a session is told to deny and what the rules refuse never drift.

use serde::{Deserialize, Serialize};

/// The places, as paths from the home folder: a file, or a folder and everything in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Secrets {
    /// Every one.
    pub places: Vec<String>,
    /// The code-host command-line tools' own folders among them, which an agent's sandbox lets those tools read.
    pub cli_sign_ins: Vec<String>,
}

impl Secrets {
    /// Those an agent's sandboxed commands don't read: all but the code-host tools' own.
    pub fn from_sandboxes(&self) -> impl Iterator<Item = &str> {
        self.places
            .iter()
            .filter(|place| !self.cli_sign_ins.contains(place))
            .map(String::as_str)
    }

    /// The places as Claude Code's read rules name them: each, and everything in it.
    pub fn read_rules(&self) -> Vec<String> {
        self.from_sandboxes()
            .flat_map(|place| [format!("Read(~/{place})"), format!("Read(~/{place}/**)")])
            .collect()
    }

    /// The folders a lead's sandbox writes to beyond its own (`~/…`), without any of, in or over these places.
    pub fn writes_of(&self, writes: &[String]) -> Vec<String> {
        let kept = |folder: &&String| {
            let Some(path) = folder.strip_prefix("~/") else {
                return false;
            };
            let path = path.trim_end_matches('/');
            !path.is_empty()
                && !path.split('/').any(|part| part == "..")
                && !self.places.iter().any(|place| {
                    path == place
                        || path.starts_with(&format!("{place}/"))
                        || place.starts_with(&format!("{path}/"))
                })
        };
        writes.iter().filter(kept).cloned().collect()
    }
}
