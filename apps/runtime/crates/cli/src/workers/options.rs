//! What `althar workers` is given (`runWorkers`, apps/cli/src/workers/workers.ts), read as Node's `parseArgs` reads it.

use std::path::PathBuf;

use althar_contract::transport::ssh::is_identity;
use althar_kit::js;
use althar_rt_workers::network::WORKER_PORT;
use althar_rt_workers::operator::Named;

use crate::attachment::options::{Given, Target, target, verified};
use crate::failure::Failure;
use crate::here::resolved;
use crate::local::options::Places;

pub const WORKER_USAGE: &str = "Usage:
  althar workers configure --ca <pem> --certificate <pem> --key <pem>
                         [--address <ip>] [--port <port>] [--relay <file>]
  althar workers disable
  althar workers enroll --certificate <pem> --project <id>
  althar workers revoke --worker <id> [--project <id>]
  althar workers fetch-file --thread <id> --path <checkout-relative>
                           --out <local-file> [--folder <id>] [--ssh <host> --workspace <workspace-id>]
  althar workers test-copy --thread <id> --into <folder>
                           [--folder <id>] [--ssh <host> --workspace <workspace-id>] -- <program> [args...]

Use --profile <dir> for another local Desktop profile. Configure also accepts
--worktrees <dir> if the profile uses a custom worktree directory. For a remote
file or folder, use the same SSH options as attach. You can supply
--project <id> --task <id> in place of --thread.";

/// What is asked of a workspace's workers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Who a profile's workspace takes for its workers from its next start; none, and it takes no workers.
    Configure {
        profile: PathBuf,
        worktrees: PathBuf,
        named: Option<Named>,
    },
    Enroll {
        profile: PathBuf,
        certificate: PathBuf,
        project_id: String,
    },
    Revoke {
        profile: PathBuf,
        worker_id: String,
        project_id: Option<String>,
    },
    /// Something of a task's files, from the worker that has them.
    Files {
        target: Target,
        task: Task,
        folder_id: Option<String>,
        does: Does,
    },
}

/// The task whose files they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Task {
    Thread(String),
    Named { project_id: String, task_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Fetch { path: String, out: PathBuf },
    Test { into: PathBuf, program: Program },
}

/// What the person runs in the copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub command: String,
    pub args: Vec<String>,
}

const KNOWN: [&str; 23] = [
    "profile",
    "worktrees",
    "address",
    "port",
    "ca",
    "certificate",
    "key",
    "relay",
    "project",
    "worker",
    "task",
    "thread",
    "folder",
    "path",
    "out",
    "into",
    "workspace",
    "home",
    "ssh",
    "ssh-config",
    "ssh-port",
    "remote-launcher",
    "remote-profile",
];
/// --home is --workspace's name from before 0.13, which scripts still give.
const CONNECTION: [&str; 7] = [
    "workspace",
    "home",
    "ssh",
    "ssh-config",
    "ssh-port",
    "remote-launcher",
    "remote-profile",
];
const TASK: [&str; 4] = ["project", "task", "thread", "folder"];

fn invalid<T>(words: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::said(words))
}

/// Whether a command takes an option.
fn takes(command: &str, name: &str) -> bool {
    let of_task = || TASK.contains(&name) || CONNECTION.contains(&name);
    match command {
        "configure" => [
            "worktrees",
            "address",
            "port",
            "ca",
            "certificate",
            "key",
            "relay",
        ]
        .contains(&name),
        "enroll" => ["certificate", "project"].contains(&name),
        "revoke" => ["worker", "project"].contains(&name),
        "fetch-file" => of_task() || ["path", "out"].contains(&name),
        "test-copy" => of_task() || name == "into",
        _ => false,
    }
}

/// The options given, each once, in the order they came, as `parseArgs` reads them where each takes a value and nothing else is
/// taken: its words, where it refuses them.
fn values(args: &[String]) -> Result<Vec<(String, String)>, Failure> {
    let mut given: Vec<(String, String)> = Vec::new();
    let mut args = args.iter().map(String::as_str);
    let positional = |said: &str| {
        invalid(format!(
            "Unexpected argument '{said}'. This command does not take positional arguments"
        ))
    };
    while let Some(arg) = args.next() {
        if arg == "--" {
            return args.next().map_or(Ok(given), positional);
        }
        let unknown = |name: &str| invalid(format!("Unknown option '{name}'"));
        let Some(long) = arg.strip_prefix("--") else {
            return match arg.strip_prefix('-').and_then(|short| short.chars().next()) {
                Some(short) => unknown(&format!("-{short}")),
                None => positional(arg),
            };
        };
        let (name, inline) = match long.split_once('=') {
            Some((name, value)) if !name.is_empty() => (name, Some(value)),
            _ => (long, None),
        };
        if !KNOWN.contains(&name) {
            return unknown(&format!("--{name}"));
        }
        let value = match inline {
            Some(value) => value,
            None => match args.next() {
                None => return invalid(format!("Option '--{name} <value>' argument missing")),
                Some(value) if value.len() > 1 && value.starts_with('-') => {
                    return invalid(format!(
                        "Option '--{name}' argument is ambiguous.\nDid you forget to specify the option argument for '--{name}'?\nTo specify an option argument starting with a dash use '--{name}=-XYZ'."
                    ));
                }
                Some(value) => value,
            },
        };
        match given.iter_mut().find(|(known, _)| known == name) {
            Some((_, last)) => value.clone_into(last),
            None => given.push((name.to_owned(), value.to_owned())),
        }
    }
    Ok(given)
}

/// What is asked, or what is wrong with it.
pub fn parse<V: Fn(&str) -> Option<String>>(
    args: &[String],
    places: &Places<V>,
) -> Result<Asked, Failure> {
    const COMMANDS: [&str; 6] = [
        "configure",
        "disable",
        "enroll",
        "revoke",
        "fetch-file",
        "test-copy",
    ];
    let Some((command, args)) = args
        .split_first()
        .filter(|(command, _)| COMMANDS.contains(&command.as_str()))
    else {
        return invalid("Choose configure, disable, enroll, revoke, fetch-file or test-copy.");
    };
    let command = command.as_str();
    let apart = (command == "test-copy")
        .then(|| args.iter().position(|arg| arg == "--"))
        .flatten();
    let (own, program) = match apart {
        Some(at) => (&args[..at], Some(&args[at + 1..])),
        None => (args, None),
    };
    let values = values(own)?;
    let barred = values
        .iter()
        .find(|(name, _)| name != "profile" && !takes(command, name));
    if let Some((name, _)) = barred {
        return invalid(format!("--{name} is unavailable for workers {command}."));
    }
    let said = |name: &str| {
        values
            .iter()
            .find(|(given, _)| given == name)
            .map(|(_, value)| value.clone())
    };
    let required = |name: &str| match said(name).filter(|value| !js::trim(value).is_empty()) {
        Some(value) => Ok(value),
        None => invalid(format!("Give --{name} a value.")),
    };
    let optional = |name: &str| said(name).map(|_| required(name)).transpose();
    let file = |name: &str| required(name).map(|path| resolved(&path));
    let profile = said("profile").map_or_else(|| places.profile(), PathBuf::from);
    let profile = resolved(&profile.to_string_lossy());
    match command {
        "configure" | "disable" => {
            // As JavaScript's `/^[0-9]+$/` and `Number` have it.
            let port = said("port");
            let port = port.map_or(Some(WORKER_PORT), |port| {
                let digits = !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit());
                digits
                    .then(|| port.parse().ok())
                    .flatten()
                    .filter(|port| *port > 0)
            });
            let Some(port) = port else {
                return invalid("Choose a port from 1 to 65535.");
            };
            let named = match command {
                "disable" => None,
                _ => Some(Named {
                    address: said("address").unwrap_or_else(|| "127.0.0.1".to_owned()),
                    port,
                    ca: file("ca")?,
                    certificate: file("certificate")?,
                    key: file("key")?,
                    relay: said("relay").map(|relay| resolved(&relay)),
                }),
            };
            let worktrees =
                said("worktrees").map_or_else(|| places.worktrees(&profile), PathBuf::from);
            let worktrees = resolved(&worktrees.to_string_lossy());
            Ok(Asked::Configure {
                profile,
                worktrees,
                named,
            })
        }
        "enroll" => Ok(Asked::Enroll {
            profile,
            certificate: file("certificate")?,
            project_id: required("project")?,
        }),
        "revoke" => Ok(Asked::Revoke {
            profile,
            worker_id: required("worker")?,
            project_id: optional("project")?,
        }),
        _ => {
            let mut connection = Given::new();
            if said("ssh").is_none() || said("profile").is_some() {
                connection.insert("profile".to_owned(), profile.to_string_lossy().into_owned());
            }
            for name in CONNECTION {
                if let Some(value) = optional(name)? {
                    connection.insert(name.to_owned(), value);
                }
            }
            let target = target(&connection)?;
            verified(&target)?;
            let task = match said("thread") {
                Some(thread)
                    if !is_identity(&thread, "thr")
                        || said("project").is_some()
                        || said("task").is_some() =>
                {
                    return invalid(
                        "Use a thread ID on its own, or give both --project and --task.",
                    );
                }
                Some(thread) => Task::Thread(thread),
                None => Task::Named {
                    project_id: required("project")?,
                    task_id: required("task")?,
                },
            };
            let folder_id = optional("folder")?;
            let does = if command == "test-copy" {
                let program = program.and_then(<[String]>::split_first);
                let Some((command, args)) =
                    program.filter(|(command, _)| !js::trim(command).is_empty())
                else {
                    return invalid("Give the local test program after --.");
                };
                let program = Program {
                    command: command.clone(),
                    args: args.to_vec(),
                };
                Does::Test {
                    into: file("into")?,
                    program,
                }
            } else {
                Does::Fetch {
                    out: file("out")?,
                    path: required("path")?,
                }
            };
            Ok(Asked::Files {
                target,
                task,
                folder_id,
                does,
            })
        }
    }
}
