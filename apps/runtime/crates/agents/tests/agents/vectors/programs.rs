//! Finding an agent's program, whether an adapter can drive it, and the public registry read (`programVectors.test.ts`).

use std::path::Path;

use althar_agents::programs::installs::{
    Copies, Looking, locate, names_of, program_name, quoted, usual_dirs,
};
use althar_agents::programs::version::{major_of, version_in};
use althar_agents::registry::{AcpConnection, LaunchSpec, Manifest, NotRegistry};
use althar_agents::system::{Computer, Place, System, Variables};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{cases, held, text};
use crate::support::{computer, real, registry};

fn on(input: &Value) -> Computer {
    let system = System::deserialize(&input["system"]).unwrap_or(System::Linux);
    let place = match system {
        System::MacOs => Place::MacOs,
        System::Linux => Place::Linux,
        System::Windows => Place::Windows,
    };
    let env = Variables::deserialize(&input["env"]).unwrap_or_default();
    let home = if system == System::Windows {
        "C:\\Users\\a"
    } else {
        "/home/a"
    };
    let mut computer = computer(place, env, home);
    if let Some(arch) = input["arch"].as_str() {
        computer.arch = arch.to_owned();
    }
    computer.musl = input["musl"] == true;
    computer
}

/// A folder with these files in it.
fn tree(files: &Value) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    for (name, text) in files.as_object().expect("files") {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        std::fs::write(path, text.as_str().expect("a text")).expect("a file");
    }
    folder
}

fn answer(input: &Value) -> Value {
    let computer = on(input);
    let system = computer.system;
    match text(input, "what") {
        "names" => {
            let names = |scripts| names_of(text(input, "command"), system, &computer.env, scripts);
            json!({
                "names": names(false),
                "scripts": names(true),
                "program": program_name("code", system),
                "dirs": usual_dirs(&computer),
            })
        }
        "locate" => {
            let all = |name: &str| Vec::<String>::deserialize(&input[name]).expect("paths");
            let (there, unfit) = (all("there"), all("unfit"));
            let found = locate(
                "code",
                Copies {
                    bundled: input["bundled"].as_str(),
                    kept: input["kept"].as_str(),
                },
                &Looking {
                    computer: &computer,
                    dirs: None,
                    is_executable: &|path| {
                        there
                            .iter()
                            .any(|one| *one == path.replacen("\\\\", "\\", 1))
                    },
                    fits: &|path| !unfit.iter().any(|one| one == path),
                    scripts: input["scripts"] == true,
                },
            );
            let found = found.map(|one| json!({ "command": one.command, "whose": one.whose }));
            json!({ "found": found })
        }
        "quoted" => json!(quoted(text(input, "path"), system)),
        "version" => {
            let output = text(input, "output");
            json!({ "version": version_in(output), "major": major_of(output) })
        }
        "problem" => {
            let tree = tree(&input["files"]);
            let registry = registry(computer, &real(tree.path()).join("src"), false);
            let problem = |id: &str| {
                let agent = registry.get(id).expect("the agent");
                agent.program_problem(&Variables::none())
            };
            json!({ "claude": problem("claude-code"), "codex": problem("codex") })
        }
        "fits" => {
            let tree = tree(&input["files"]);
            let root = real(tree.path());
            let registry = registry(computer, &root.join("src"), false);
            let path = root.join(text(input, "path"));
            let fits = |id: &str| {
                let agent = registry.get(id).expect("the agent");
                agent.fits(&path.to_string_lossy())
            };
            json!({ "claude": fits("claude-code"), "codex": fits("codex") })
        }
        "registry" => read_registry(input),
        "blocked" => {
            let connection = AcpConnection::deserialize(json!({
                "id": "acp-x", "name": "x",
                "command": input["command"], "args": input["args"],
                "mode": null, "readerMode": null, "modeOption": "mode", "modelOption": "model",
                "effortOption": null, "held": {},
                "registryId": input["registryId"], "registryVersion": null,
            }))
            .expect("a connection");
            let registry = registry(computer, Path::new("/"), false);
            json!(registry.catalog().blocker(&connection))
        }
        other => panic!("no such question: {other}"),
    }
}

fn told(error: &NotRegistry) -> Value {
    match error {
        NotRegistry::Shape(_) => json!({ "error": "shape" }),
        other => json!({ "error": other.to_string() }),
    }
}

fn read_registry(input: &Value) -> Value {
    let given = if input["many"] == true {
        let one = |at: i32| json!({ "id": format!("a{at}"), "name": "One", "version": "1.2.3", "distribution": {} });
        (0..1001).map(one).collect()
    } else {
        input["input"].clone()
    };
    let read = Manifest::read(given);
    let first = read.as_ref().ok().and_then(|all| all.first());
    let commands: Vec<Vec<Value>> = [Place::MacOs, Place::Linux, Place::Windows]
        .into_iter()
        .map(|place| {
            let mut computer = computer(place, Variables::none(), "/home/a");
            if place == Place::MacOs {
                computer.arch = "arm64".to_owned();
            }
            let said = |spec: LaunchSpec| {
                json!({ "command": spec.command, "args": spec.args, "env": spec.env })
            };
            first
                .map(|one| match one.command(&computer) {
                    Ok(spec) => spec.map_or(Value::Null, said),
                    Err(error) => told(&error),
                })
                .into_iter()
                .collect()
        })
        .collect();
    let read = match &read {
        Ok(all) => all.iter().map(|one| json!(one.id)).collect(),
        Err(error) => told(error),
    };
    json!({ "read": read, "commands": commands })
}

#[test]
fn every_program_is_found_as_the_typescript_finds_it() {
    let cases = cases(include_str!("../../vectors/programs.json"));
    assert!(cases.len() > 250, "only {} cases", cases.len());
    held(&cases, cases.iter().map(|case| answer(&case["input"])));
}
