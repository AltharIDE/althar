//! The environment a child of Althar's is given (docs/architecture/07): an allowlist, never the whole environment.
//!
//! Provider API keys are not on it: one could decide which account pays, over the plan the sign-in check reported.
//! Code-host sign-ins and the SSH agent are inherited (ADR-097), as are `ANTHROPIC_BASE_URL` and `OPENAI_BASE_URL`, which
//! point agents at a local replay server when set.

use althar_kit::js::patterns;
use sha2::{Digest as _, Sha256};

use crate::json;
use crate::registry::LaunchSpec;
use crate::system::Variables;

patterns! {
    INHERITED = new(r"^(ALTHAR_WORKER|PATH|HOME|USER|LOGNAME|SHELL|TMPDIR|TMP|TEMP|LANG|LANGUAGE|TERM|TZ|COLORTERM|NODE_EXTRA_CA_CERTS|SSL_CERT_FILE|SSL_CERT_DIR|LC_[A-Z_]+|XDG_[A-Z_]+|(HTTPS?|NO|ALL)_PROXY|(https?|no|all)_proxy|GH_(TOKEN|ENTERPRISE_TOKEN|CONFIG_DIR|HOST)|GITHUB_(TOKEN|ENTERPRISE_TOKEN)|GLAB_(TOKEN|CONFIG_DIR)|GITLAB_(TOKEN|ACCESS_TOKEN|HOST)|(ANTHROPIC|OPENAI)_BASE_URL|SSH_AUTH_SOCK|SSH_AGENT_PID|SSH_ASKPASS|GIT_(SSH|SSH_COMMAND|ASKPASS|CONFIG_GLOBAL|CONFIG_SYSTEM|CONFIG_NOSYSTEM))$");
}

/// What Windows programs need to start at all, which Node gives a child whatever its caller left out (libuv's
/// `required_vars`).
const REQUIRED: [&str; 11] = [
    "HOMEDRIVE",
    "HOMEPATH",
    "LOGONSERVER",
    "PATH",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "USERDOMAIN",
    "USERNAME",
    "USERPROFILE",
    "WINDIR",
];

/// What a command is given of the environment Althar runs in, `parent`: the common ones, those it names, and its own.
pub fn child_environment(spec: &LaunchSpec, parent: &Variables) -> Variables {
    let inherited: Variables = parent
        .iter()
        .filter(|(name, _)| INHERITED.test(name) || spec.inherit_env.iter().any(|one| one == name))
        .collect();
    inherited.with(&spec.env)
}

/// The environment as the system is given it: on Windows with what every program there needs.
pub(super) fn started_with(env: &Variables, parent: &Variables) -> Variables {
    let mut env = env.clone();
    if cfg!(windows) {
        for name in REQUIRED {
            if let (None, Some(value)) = (env.get(name), parent.get(name)) {
                env.set(name, value);
            }
        }
    }
    env
}

/// A digest of the environment a child started with, for the process record: which variables, and their values.
pub fn environment_digest(env: &Variables) -> String {
    let entries: serde_json::Value = env.iter().map(|(name, value)| [name, value]).collect();
    sha256(&json::stringify(&entries))
}

/// A text's SHA-256, in hexadecimal.
pub(crate) fn sha256(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(env: &Variables) -> Vec<&str> {
        env.iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn passes_on_only_the_allowlist_what_the_agent_names_and_its_own() {
        let parent = Variables::from_iter([
            ("PATH", "/bin"),
            ("LC_ALL", "C"),
            ("https_proxy", "http://p"),
            ("ANTHROPIC_API_KEY", "made-up-for-a-test"),
            ("ANTHROPIC_BASE_URL", "http://127.0.0.1:1"),
            ("OPENAI_API_KEY", "made-up-for-a-test"),
            ("GH_TOKEN", "made-up-for-a-test"),
            ("SSH_AUTH_SOCK", "/s"),
            ("ALTHAR_SECRET", "made-up-for-a-test"),
            ("CODEX_HOME", "/c"),
            ("PATHS", "x"),
        ]);
        let mut spec = LaunchSpec::new("x", [""; 0]);
        spec.inherit_env = vec!["CODEX_HOME".to_owned()];
        spec.env = Variables::from_iter([("PATH", "/own"), ("MINE", "1")]);
        let env = child_environment(&spec, &parent);
        let given = [
            "ANTHROPIC_BASE_URL",
            "CODEX_HOME",
            "GH_TOKEN",
            "LC_ALL",
            "MINE",
            "PATH",
            "SSH_AUTH_SOCK",
            "https_proxy",
        ];
        assert_eq!(names(&env), given);
        assert_eq!(env.get("PATH"), Some("/own"));
    }

    #[test]
    fn digests_an_environment_as_the_typescript_does() {
        // node -e "crypto.createHash('sha256').update('[[\"A\",\"1\"],[\"B\",\"é\\\"\"]]').digest('hex')"
        let env = Variables::from_iter([("B", "é\""), ("A", "1")]);
        assert_eq!(
            environment_digest(&env),
            "9f8b75cc1ef0d82972d5a3e214174487941b67411c8040110d46d62d379b8cf2"
        );
    }
}
