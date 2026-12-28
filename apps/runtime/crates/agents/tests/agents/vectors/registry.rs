//! What the registry's entries work out, each case on every system it is said of (`registryVectors.test.ts`).

use std::path::Path;
use std::sync::Arc;

use althar_agents::json;
use althar_agents::programs::installs::{Located, RunOut, Whose};
use althar_agents::registry::{
    AcpConnection, Agent, LaunchSpec, NoLaunch, OutOnDevice, Role, SessionOptions, StartingAt,
};
use althar_agents::system::{Place, Variables};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{cases, held, text};
use crate::support::{computer, packages, real, registry};

/// The files the TypeScript's cases read, in a repository two folders deep and a home folder: `FILES` there.
const FILES: &str = include_str!("../../vectors/registryFiles.json");

fn read<T: for<'de> Deserialize<'de>>(input: &Value, name: &str) -> T {
    T::deserialize(&input[name]).unwrap_or_else(|error| panic!("{name} in {input}: {error}"))
}

fn said(spec: Option<LaunchSpec>, packages: &Path) -> Value {
    let Some(spec) = spec else {
        return Value::Null;
    };
    let from = packages.join("node_modules").to_string_lossy().into_owned();
    let args: Vec<String> = spec
        .args
        .iter()
        .map(|arg| match arg.strip_prefix(&from) {
            Some(rest) => {
                let rest = rest.replace('\\', "/");
                let parts: Vec<&str> = rest.trim_start_matches('/').splitn(3, '/').collect();
                format!("<{}/{}>/{}", parts[0], parts[1], parts[2])
            }
            None => arg.clone(),
        })
        .collect();
    let out = spec.on_device.as_ref().map(|out| {
        let there = out.at(&althar_agents::registry::StartsIn {
            cwd: Some("/w".to_owned()),
            env: Variables::from_iter([("A", "1")]),
        });
        json!({ "command": there.command, "args": there.args })
    });
    json!({
        "command": spec.command,
        "args": args,
        "env": spec.env,
        "inheritEnv": spec.inherit_env,
        "privateTemp": spec.private_temp,
        "onDevice": out,
    })
}

fn commands(agent: &Agent, packages: &Path) -> Value {
    let told =
        |spec: Result<Option<LaunchSpec>, NoLaunch>| said(spec.expect("a command"), packages);
    let launch = match agent.launch() {
        Ok(spec) => Some(spec),
        Err(NoLaunch::Inside(_)) => None,
        Err(error) => panic!("{error}"),
    };
    json!({
        "launch": said(launch, packages),
        "version": told(agent.version()),
        "usageLimits": told(agent.usage_limits()),
        "usage": told(agent.usage_channel()),
        "status": told(agent.sign_in_status()),
        "statusFallback": told(agent.sign_in_status_fallback()),
        "credentials": told(agent.credentials()),
        "inApp": told(agent.sign_in_in_app()),
        "signOut": told(agent.sign_out()),
        "login": agent.login(),
    })
}

/// A copy found, as the TypeScript's cases have it.
fn found(input: &Value) -> Option<Located> {
    let found = input["found"].as_object()?;
    let out: RunOut = Arc::new(|spec: &LaunchSpec| {
        let command = spec.command.clone();
        OutOnDevice::new(move |starts| {
            let mut args = vec![command.clone(), starts.cwd.clone().unwrap_or_default()];
            args.extend(starts.env.iter().map(|(name, _)| name.to_owned()));
            LaunchSpec::new("spawn", args)
        })
    });
    Some(Located {
        command: found["command"].as_str().expect("a command").to_owned(),
        whose: match found["whose"].as_str() {
            Some("theirs") => Whose::Theirs,
            Some("bundled") => Whose::Bundled,
            _ => Whose::Althar,
        },
        out: found.contains_key("out").then_some(out),
    })
}

struct Stage {
    packages: tempfile::TempDir,
    root: tempfile::TempDir,
}

impl Stage {
    fn made() -> Self {
        let root = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(root.path().join("repo/.git")).expect("a repository");
        std::fs::create_dir_all(root.path().join("repo/packages/ui")).expect("its folders");
        let files: Value = serde_json::from_str(FILES).expect("JSON");
        for (name, text) in files.as_object().expect("files") {
            let path = root.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
            std::fs::write(path, text.as_str().expect("a text")).expect("a file");
        }
        Self {
            packages: packages(),
            root,
        }
    }

    fn root(&self) -> String {
        real(self.root.path()).to_string_lossy().into_owned()
    }

    fn variables(&self, input: &Value) -> Variables {
        let env: Variables = serde_json::from_value(input["env"].clone()).unwrap_or_default();
        let root = self.root();
        env.iter()
            .map(|(name, value)| (name.to_owned(), value.replace("<root>", &root)))
            .collect()
    }

    /// What an agent answers a case on a system.
    fn answer(&self, place: Place, input: &Value) -> Value {
        let root = self.root();
        let packages = real(self.packages.path());
        let env = self.variables(input);
        let mut own = env.clone();
        if input["what"] == "commands" {
            own.set("PATH", "/usr/bin:/bin");
        }
        let starts = input["starts"].as_bool().unwrap_or_default();
        let home = format!("{root}/home");
        let registry = registry(computer(place, own, &home), &packages, starts);
        if input["what"] == "connected" {
            return connected(&registry, input, &packages);
        }
        let agent = registry
            .get(text(input, "agent"))
            .expect("the agent")
            .clone();
        let at = || StartingAt {
            env: env.clone(),
            home: home.clone(),
            cwd: format!("{root}/repo/packages/ui"),
            in_sandbox: input["inSandbox"] == true,
        };
        let options = || -> SessionOptions { read(input, "options") };
        let answer = match text(input, "what").split(',').next().unwrap_or_default() {
            "commands" => match found(input) {
                None => commands(&agent, &packages),
                Some(found) => {
                    let find = Arc::new(move || Some(found.clone()));
                    commands(&agent.located(find), &packages)
                }
            },
            "home" => json!(agent.home.usual(agent.computer(), &env, &home)),
            "switchers" => json!(agent.strategy.switchers(agent.computer(), &env, &home)),
            "own tools" => json!(agent.without_own_tools(&at())),
            "skill folders" => json!(agent.skill_folders(&at())),
            "skills kept" => json!(agent.skills_kept_in(&at())),
            "shared" => {
                let names: Vec<String> = read(input, "names");
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                json!(agent.home.shared(&names))
            }
            "sign-in" => sign_in(&agent, text(input, "output")),
            "provider" => {
                let providers = agent.sign_in.providers.as_ref().expect("providers");
                let of = providers.of(text(input, "model"));
                json!({ "of": of, "name": providers.name(of.unwrap_or_default()) })
            }
            "meta" => {
                let role: Role = read(input, "role");
                let meta = agent.session_meta(role, &options()).expect("a meta");
                json!({
                    "text": json::stringify(&meta),
                    "holds": agent.holds(role, &options()),
                    "contains": agent.contains(),
                })
            }
            "env" => {
                let own: Variables = read(input, "own");
                let reviewing = agent.reviewing_env(&own);
                let reviewed = agent.session_env(&own.clone().with(&reviewing), &options());
                json!({
                    "session": agent.session_env(&own, &options()),
                    "reviewing": reviewing,
                    "reviewed": reviewed,
                    "skills": agent.skills_env("/run/skills", &own),
                })
            }
            other => panic!("no such question: {other}"),
        };
        let answer = answer.to_string().replace(&root, "<root>");
        serde_json::from_str(&answer).expect("JSON")
    }
}

fn sign_in(agent: &Agent, output: &str) -> Value {
    let signs = &agent.sign_in;
    let providers = signs.providers.as_ref();
    let rejected = [Some(0), Some(1), None].map(|code| signs.status_rejected(output, code));
    json!({
        "read": signs.read(output, Some(0)),
        "readFailed": signs.read(output, Some(1)),
        "rejected": rejected,
        "paidBy": signs.paid_by(output),
        "endsAt": signs.ends_at(output),
        "providers": providers.map(|one| one.read(output)).unwrap_or_default(),
        "notStarted": agent.not_started(output),
    })
}

fn connected(
    registry: &althar_agents::registry::Registry,
    input: &Value,
    packages: &Path,
) -> Value {
    let connection: AcpConnection = read(input, "connection");
    let agent = registry.connected(&connection);
    json!({
        "commands": commands(&agent, packages),
        "read": agent.sign_in.read("", Some(0)),
        "modes": agent.modes,
        "options": agent.options,
        "permissions": agent.permissions,
        "cli": agent.cli,
        "ownHelpers": agent.own_helpers,
        "knownGaps": agent.known_gaps,
        "strategy": agent.strategy,
        "accounts": agent.home.accounts,
        "commandsSaid": agent.entry().commands,
        "skills": agent.skills,
        "untrusted": agent.untrusted_repositories,
        "meta": agent.session_meta(Role::Lead, &SessionOptions::default()),
    })
}

#[test]
fn every_entry_works_out_what_the_typescript_does() {
    let stage = Stage::made();
    let cases = cases(include_str!("../../vectors/registry.json"));
    assert!(cases.len() > 800, "only {} cases", cases.len());
    let asked: Vec<(Value, Place)> = cases
        .iter()
        .flat_map(|case| {
            let places = case["input"]["places"].as_array().expect("places");
            Place::ALL
                .into_iter()
                .filter(|place| places.iter().any(|name| name == place.name()))
                .map(|place| (case.clone(), place))
        })
        .collect();
    let (cases, places): (Vec<Value>, Vec<Place>) = asked.into_iter().unzip();
    let made = cases
        .iter()
        .zip(places)
        .map(|(case, place)| stage.answer(place, &case["input"]));
    held(&cases, made);
}
