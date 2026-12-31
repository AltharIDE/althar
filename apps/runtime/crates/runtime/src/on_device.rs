//! The device outside a Flatpak (apps/desktop/src/runtime/onDevice.ts): its sandbox can't see the person's own agents and
//! editors, and through `flatpak-spawn --host` they are found and run where they are installed, as the person would run
//! them. What reaches the device is put together here: the sandbox's own environment stays out (no ssh agent, no signed-in
//! tools), while the account's home, Althar's settings and the few names every process needs cross. A project the person
//! picked is at `/run/flatpak/doc/…` in the sandbox, and at `/run/user/<uid>/doc/…` on the device.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use althar_agents::paths::join;
use althar_agents::programs::installs::usual_dirs;
use althar_agents::registry::{LaunchSpec, StartsIn};
use althar_agents::system::{Computer, System, Variables};
use althar_kit::machine::spawner::{Command, Spawner};
use althar_rt_place::agents::installs::OnDevice;

use crate::editors;

/// What reaches the device from the sandbox.
pub const SPAWN: &str = "flatpak-spawn";
/// Where a picked project is in the sandbox: the document portal, under a path that exists only here.
const PORTAL: &str = "/run/flatpak/doc";
/// How long the device has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(15);

/// What the device's session says: the names every process needs, and only those.
const FROM_THE_DEVICE: [&str; 9] = [
    "HOME",
    "PATH",
    "TMPDIR",
    "LANG",
    "LANGUAGE",
    "TZ",
    "USER",
    "LOGNAME",
    "XDG_RUNTIME_DIR",
];

/// Where a replay server points agents: they cross whenever set, even where the sandbox has the same, as the device's
/// session doesn't.
const BASE_URLS: [&str; 2] = ["ANTHROPIC_BASE_URL", "OPENAI_BASE_URL"];

/// What was set for the agent itself, an account's home and what its launch sets: these cross where they differ from the
/// sandbox's own.
const FOR_THE_AGENT: [&str; 47] = [
    "CODEX_HOME",
    "CODEX_CONFIG",
    "CLAUDE_CONFIG_DIR",
    "NODE_USE_ENV_PROXY",
    "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
    "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS",
    "OPENCODE_EXPERIMENTAL_BACKGROUND_SUBAGENTS",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "OPENCODE_CONFIG_DIR",
    "OPENCODE_CONFIG_CONTENT",
    "GH_CONFIG_DIR",
    "GLAB_CONFIG_DIR",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_KEY_0",
    "GIT_CONFIG_VALUE_0",
    "GIT_CONFIG_KEY_1",
    "GIT_CONFIG_VALUE_1",
    "GIT_CONFIG_KEY_2",
    "GIT_CONFIG_VALUE_2",
    "GIT_TERMINAL_PROMPT",
    "COPILOT_HOME",
    "COPILOT_AUTO_UPDATE",
    "COPILOT_DISABLE_LOGIN_SHELL_ENV",
    "GH_HOST",
    "COPILOT_GH_HOST",
    "JUNIE_HOME",
    "JUNIE_SKIP_UPDATE_CHECK",
    "JUNIE_CONFIG_DEFAULT_LOCATIONS",
    "JUNIE_MCP_DEFAULT_LOCATIONS",
    "GROK_HOME",
    "GROK_DISABLE_AUTOUPDATER",
    "GROK_SUBAGENTS",
    "GROK_CLAUDE_MCPS_ENABLED",
    "GROK_CURSOR_MCPS_ENABLED",
    "GROK_CLAUDE_HOOKS_ENABLED",
    "GROK_CURSOR_HOOKS_ENABLED",
    "KIMI_CODE_HOME",
    "KIMI_CODE_NO_AUTO_UPDATE",
    "VIBE_HOME",
    "VIBE_DEFAULT_AGENT",
    "VIBE_BYPASS_TOOL_PERMISSIONS",
    "VIBE_SMART_APPROVE_DEFAULT",
    "VIBE_SMART_APPROVE_AVAILABLE",
    "VIBE_ENABLE_UPDATE_CHECKS",
    "VIBE_ENABLE_SUBAGENTS",
    "QWEN_HOME",
];

/// The agents the person may have installed themselves, by their commands (`HOST_COMMANDS`).
const AGENTS: [&str; 9] = [
    "opencode", "claude", "codex", "copilot", "junie", "grok", "kimi", "vibe-acp", "qwen",
];

/// A path as the device sees it: the portal's becomes the one that exists there; every other is the same on both sides.
fn portal_path(path: &str, uid: u32) -> String {
    match path.strip_prefix(PORTAL) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("/run/user/{uid}/doc{rest}")
        }
        _ => path.to_owned(),
    }
}

/// Where git's folder and the worktree are, as the device sees them: a worktree's `.git` file can name its git folder by a
/// path that exists only in the sandbox.
fn worktree_environment(
    cwd: &str,
    git_file: &str,
    uid: u32,
) -> Option<[(&'static str, String); 2]> {
    let lines = git_file.lines();
    let named = lines
        .filter_map(|line| line.strip_prefix("gitdir:"))
        .map(str::trim)
        .find(|named| !named.is_empty())?;
    let folder = if named.starts_with('/') {
        join(System::Linux, &[named])
    } else {
        join(System::Linux, &[cwd, named])
    };
    let folder = Some(folder.trim_end_matches('/')).filter(|folder| !folder.is_empty());
    Some([
        ("GIT_DIR", portal_path(folder.unwrap_or("/"), uid)),
        ("GIT_WORK_TREE", portal_path(cwd, uid)),
    ])
}

/// What is known of the device, and of Althar here.
struct Facts {
    /// The device's own environment, as its session has it.
    env: Variables,
    uid: u32,
    /// Althar's own environment here: what differs from it was set for the agent, and crosses.
    ambient: Variables,
}

/// A launch taken out to the device (`relayOut`): the same command there, with the names from the device's session and what
/// was set for the agent, and nothing else. `--watch-bus` ends it with this one, even where a kill reaches nothing else.
fn relay_out(
    spec: &LaunchSpec,
    at: &StartsIn,
    git_file: Option<&str>,
    facts: &Facts,
) -> LaunchSpec {
    let mut args: Vec<String> = ["--watch-bus", "--host", "--clear-env"]
        .map(str::to_owned)
        .into();
    let mut env = |name: &str, value: &str| args.push(format!("--env={name}={value}"));
    // What the launch put first on its PATH beyond the sandbox's own (an npm-installed agent's folder, where its Node is)
    // stays first out there.
    let sandbox: Vec<&str> = (facts.ambient.get("PATH").unwrap_or_default().split(':')).collect();
    let own = spec.env.get("PATH").unwrap_or_default().split(':');
    let own: Vec<&str> = own
        .filter(|part| !part.is_empty() && !sandbox.contains(part))
        .collect();
    for name in FROM_THE_DEVICE {
        let there = facts.env.get(name);
        if name == "PATH" && !own.is_empty() {
            let parts: Vec<&str> = own.iter().copied().chain(there).collect();
            env(name, &parts.join(":"));
        } else if let Some(there) = there {
            env(name, there);
        }
    }
    for name in FOR_THE_AGENT {
        let value = at.env.get(name);
        if let Some(value) = value.filter(|value| facts.ambient.get(name) != Some(value)) {
            env(name, &portal_path(value, facts.uid));
        }
    }
    for name in BASE_URLS {
        if let Some(value) = at.env.get(name) {
            env(name, value);
        }
    }
    if let Some(cwd) = &at.cwd {
        let git = git_file.and_then(|file| worktree_environment(cwd, file, facts.uid));
        for (name, value) in git.into_iter().flatten() {
            env(name, &value);
        }
        args.push(format!("--directory={}", portal_path(cwd, facts.uid)));
    }
    args.push(portal_path(&spec.command, facts.uid));
    args.extend(spec.args.iter().map(|arg| portal_path(arg, facts.uid)));
    let mut out = LaunchSpec::new(SPAWN, args);
    out.inherit_env = vec!["DBUS_SESSION_BUS_ADDRESS".to_owned()];
    out
}

/// A shell script for the device that prints each name it finds, and where: one line, a tab apart (`whereScript`).
fn where_script(names: &[&str]) -> String {
    let there = Computer {
        system: System::Linux,
        arch: String::new(),
        musl: false,
        env: Variables::none(),
        home: "$HOME".to_owned(),
    };
    let dirs: Vec<String> = (usual_dirs(&there).iter())
        .map(|dir| format!("\"{dir}\""))
        .collect();
    let (names, dirs) = (names.join(" "), dirs.join(" "));
    [
        &format!("for name in {names}; do"),
        "  found=$(command -v \"$name\" 2>/dev/null || true)",
        "  if [ -z \"$found\" ]; then",
        &format!("    for dir in {dirs}; do"),
        "      if [ -x \"$dir/$name\" ]; then found=\"$dir/$name\"; break; fi",
        "    done",
        "  fi",
        "  if [ -n \"$found\" ]; then printf '%s\\t%s\\n' \"$name\" \"$found\"; fi",
        "done",
    ]
    .join("\n")
}

/// What the device answered: each command it found, and where (`whereFound`).
fn where_found(said: &str) -> HashMap<String, String> {
    let found = said.split('\n').filter_map(|line| {
        let mut parts = line.split('\t');
        let (name, path) = (parts.next()?, parts.next()?);
        (!name.is_empty() && !path.is_empty()).then(|| (name.to_owned(), path.to_owned()))
    });
    found.collect()
}

/// The device's environment, from what `env` said there: a value may have a `=` in it (`envFound`).
fn env_found(said: &str) -> Variables {
    let named = said.split('\n').filter_map(|line| line.split_once('='));
    let named = named.filter(|(name, _)| !name.is_empty());
    let kept: BTreeMap<&str, &str> = named.collect();
    kept.into_iter().collect()
}

/// The device, where Althar runs in a Flatpak.
pub struct Device {
    /// One that can't be reached is still a device: a run out there says what to put right, rather than looking like
    /// something missing.
    reachable: bool,
    found: HashMap<String, String>,
    facts: Facts,
}

impl Device {
    /// The device outside this sandbox, once its reach is measured; none anywhere but in a Flatpak, where everything is
    /// here already.
    pub async fn here(computer: &Computer, spawner: &dyn Spawner) -> Option<Self> {
        computer.flatpak()?;
        let device = |reachable, found, env| Self {
            reachable,
            found,
            facts: Facts {
                env,
                uid: uid(),
                ambient: computer.env.clone(),
            },
        };
        let unreachable = || Some(device(false, HashMap::new(), Variables::none()));
        if ask(spawner, &["true"]).await.is_none() {
            return unreachable();
        }
        let names: Vec<&str> = AGENTS.into_iter().chain(editors::commands()).collect();
        let script = where_script(&names);
        let looked = ["sh", "-c", &script];
        let (env, found) = tokio::join!(ask(spawner, &["env"]), ask(spawner, &looked));
        let (Some(env), Some(found)) = (env, found) else {
            return unreachable();
        };
        Some(device(true, where_found(&found), env_found(&env)))
    }

    /// A path as the device sees it.
    pub fn path(&self, path: &str) -> String {
        portal_path(path, self.facts.uid)
    }
}

impl OnDevice for Device {
    fn reachable(&self) -> bool {
        self.reachable
    }

    fn place_of(&self, command: &str) -> Option<String> {
        self.found.get(command).cloned()
    }

    fn run(&self, spec: &LaunchSpec, starts: &StartsIn) -> LaunchSpec {
        let cwd = starts.cwd.as_deref().map(Path::new);
        let git_file = cwd.and_then(|cwd| std::fs::read_to_string(cwd.join(".git")).ok());
        relay_out(spec, starts, git_file.as_deref(), &self.facts)
    }
}

/// What a command prints out on the device; none where it couldn't be run there, or failed.
async fn ask(spawner: &dyn Spawner, command: &[&str]) -> Option<String> {
    let asked = Command::new(SPAWN)
        .args(["--host"])
        .args(command.iter().copied());
    let started = spawner.start(asked.with_env_of_this_process());
    let ended = started
        .ended_within(|| tokio::time::sleep(ANSWERS_WITHIN))
        .await;
    let ended = ended.filter(|ended| ended.error.is_none() && ended.code == Some(0));
    if ended.is_none() {
        tracing::warn!(
            command = command.first(),
            "The device outside the Flatpak didn't answer"
        );
    }
    Some(ended?.stdout)
}

/// Whose session the portal's folder is in.
#[cfg(unix)]
fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

/// No Flatpak is on Windows.
#[cfg(not(unix))]
fn uid() -> u32 {
    1000
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use althar_kit::machine::spawner::{Ended, Started};
    use serde_json::{Value, json};
    use tokio::sync::oneshot;

    use super::*;

    const VECTORS: &str = include_str!("../tests/vectors/on_device.json");

    fn variables(said: &Value) -> Variables {
        let said = said.as_object().into_iter().flatten();
        said.map(|(name, value)| (name, value.as_str().expect("text")))
            .collect()
    }

    fn text(said: &Value) -> &str {
        said.as_str().expect("text")
    }

    /// What the TypeScript says of each case (apps/runtime/compare/onDeviceVectors.test.ts).
    #[test]
    fn is_reached_as_the_typescript_reaches_it() {
        let vectors: Value = serde_json::from_str(VECTORS).expect("the vectors");
        for vector in vectors.as_array().expect("a list") {
            let input = &vector["input"];
            let answer = match text(&input["kind"]) {
                "path" => json!(portal_path(text(&input["path"]), 1000)),
                "worktree" => {
                    let env = worktree_environment(text(&input["cwd"]), text(&input["file"]), 1000);
                    Value::from_iter(
                        env.into_iter()
                            .flatten()
                            .map(|(name, value)| json!([name, value])),
                    )
                }
                "script" => {
                    let names = input["names"].as_array().expect("names");
                    json!(where_script(&names.iter().map(text).collect::<Vec<_>>()))
                }
                "agents" => json!(AGENTS),
                "found" => {
                    let found = where_found(text(&input["said"]));
                    json!(found.into_iter().collect::<BTreeMap<_, _>>())
                }
                "env" => json!(env_found(text(&input["said"]))),
                "relayed" => {
                    let args = input["args"].as_array().expect("arguments");
                    let mut spec = LaunchSpec::new(text(&input["command"]), args.iter().map(text));
                    spec.env = variables(&input["own"]);
                    let at = StartsIn {
                        cwd: input["cwd"].as_str().map(str::to_owned),
                        env: variables(&input["env"]),
                    };
                    let facts = Facts {
                        env: variables(&input["device"]),
                        uid: 1000,
                        ambient: variables(&input["ambient"]),
                    };
                    let out = relay_out(&spec, &at, None, &facts);
                    json!([out.command, out.args, out.inherit_env])
                }
                other => panic!("no case {other}"),
            };
            assert_eq!(answer, vector["output"], "{vector}");
        }
    }

    /// A device that answers these, and what it was asked.
    #[derive(Default)]
    struct Answers {
        there: HashMap<&'static str, &'static str>,
        asked: Mutex<Vec<String>>,
    }

    impl Spawner for Answers {
        fn start(&self, command: Command) -> Started {
            let args: Vec<String> = (command.args.iter())
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            assert_eq!(command.command, SPAWN);
            assert_eq!(args[0], "--host");
            let answer = self.there.get(args[1].as_str());
            let (says, ended) = oneshot::channel();
            let _ = says.send(Ended {
                code: Some(i64::from(answer.is_none())),
                signal: None,
                error: None,
                stdout: answer.copied().unwrap_or_default().to_owned(),
                stderr: String::new(),
                over: false,
            });
            self.asked.lock().unwrap().push(args.join(" "));
            Started::new(ended, || {})
        }
    }

    fn here(env: &[(&str, &str)]) -> Computer {
        Computer {
            system: System::Linux,
            arch: "x64".to_owned(),
            musl: false,
            env: env.iter().copied().collect(),
            home: "/home/me".to_owned(),
        }
    }

    #[tokio::test]
    async fn is_none_but_in_a_flatpak_and_asked_for_agents_and_editors_in_one() {
        let device = Answers {
            there: HashMap::from([
                ("true", ""),
                ("env", "HOME=/home/me\nPATH=/usr/bin\n"),
                (
                    "sh",
                    "codex\t/home/me/.local/bin/codex\ncode\t/usr/bin/code\n",
                ),
            ]),
            ..Answers::default()
        };
        assert!(Device::here(&here(&[]), &device).await.is_none());
        assert!(device.asked.lock().unwrap().is_empty());

        let flatpak = here(&[("FLATPAK_ID", "dev.althar.app"), ("PATH", "/app/bin")]);
        let found = Device::here(&flatpak, &device).await.unwrap();
        assert!(found.reachable());
        assert_eq!(found.place_of("code").as_deref(), Some("/usr/bin/code"));
        assert_eq!(found.place_of("claude"), None);
        let asked = device.asked.lock().unwrap().join("\n");
        assert!(asked.contains("vibe-acp qwen cursor code "), "{asked}");

        let run = found.run(&LaunchSpec::new("codex", ["acp"]), &StartsIn::default());
        assert!(run.args.contains(&"--env=PATH=/usr/bin".to_owned()));
    }

    #[tokio::test]
    async fn is_still_a_device_where_it_does_not_answer() {
        let flatpak = here(&[("FLATPAK_ID", "dev.althar.app")]);
        for there in [HashMap::new(), HashMap::from([("true", ""), ("sh", "")])] {
            let device = Answers {
                there,
                ..Answers::default()
            };
            let found = Device::here(&flatpak, &device).await.unwrap();
            assert!(!found.reachable());
            assert_eq!(found.place_of("codex"), None);
        }
    }

    #[test]
    fn a_worktree_is_told_where_its_git_folder_is_on_the_device() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = folder.path().to_string_lossy().into_owned();
        std::fs::write(
            folder.path().join(".git"),
            "gitdir: /run/flatpak/doc/a/.git/w\n",
        )
        .unwrap();
        let device = Device {
            reachable: true,
            found: HashMap::new(),
            facts: Facts {
                env: Variables::none(),
                uid: 7,
                ambient: Variables::none(),
            },
        };
        let starts = StartsIn {
            cwd: Some(cwd.clone()),
            env: Variables::none(),
        };
        let run = device.run(&LaunchSpec::new("claude", ["x"]), &starts);
        let given = |arg: &str| run.args.iter().any(|given| given == arg);
        assert!(given("--env=GIT_DIR=/run/user/7/doc/a/.git/w"), "{run:?}");
        assert!(given(&format!("--env=GIT_WORK_TREE={cwd}")));
    }
}
