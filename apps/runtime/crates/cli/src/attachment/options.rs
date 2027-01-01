//! What `inspect` and `attach` are given (apps/cli/src/attachment/attachmentOptions.ts): which workspace, and which task of
//! it or what task to start.

use std::collections::BTreeMap;
use std::path::PathBuf;

use althar_contract::transport::ssh::{SshTarget, is_absolute, is_identity};
use althar_kit::js;

use crate::failure::Failure;

pub const ATTACH_USAGE: &str = "althar inspect (--profile <absolute folder> | --ssh <host>) [--json]
althar attach (--profile <absolute folder> | --ssh <host> --workspace <workspace_id>) --thread <thr_id>
althar attach (--profile <absolute folder> | --ssh <host> --workspace <workspace_id>) --project <proj_id> --task <title> [--agent <id>] [--model <id>] [--command-id <cmd_id>]
SSH options: --ssh-config <absolute file>, --ssh-port <port>, --remote-launcher <absolute path>, --remote-profile <absolute path>
inspect prints the running workspace's identity and projects. Verify the workspace before using it in attach.
--home, the name --workspace had before 0.13, still works.
Attached mode: /quit, EOF and Ctrl-C disconnect; remote work continues. /stop stops the session.
Permissions and questions are answered in the Althar window.";

/// A workspace to reach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub at: At,
    pub workspace_id: Option<String>,
}

/// Where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    Profile(PathBuf),
    Ssh(SshTarget),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentOptions {
    pub target: Target,
    pub command: Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Inspect { json: bool },
    Attach(Selection),
}

/// The task a session is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    Thread(String),
    New {
        project_id: String,
        title: String,
        agent_id: String,
        model: Option<String>,
        command_id: Option<String>,
    },
}

/// The options given, each by its name.
pub type Given = BTreeMap<String, String>;

const VALUES: [&str; 14] = [
    "profile",
    "ssh",
    "workspace",
    "home",
    "thread",
    "project",
    "task",
    "agent",
    "model",
    "command-id",
    "ssh-config",
    "ssh-port",
    "remote-launcher",
    "remote-profile",
];
const SELECTS: [&str; 6] = ["thread", "project", "task", "agent", "model", "command-id"];
const SSH_ONLY: [&str; 4] = [
    "ssh-config",
    "ssh-port",
    "remote-launcher",
    "remote-profile",
];

fn invalid<T>(words: &str) -> Result<T, Failure> {
    Err(Failure::said(words))
}

/// A port as JavaScript reads a number; what is none of them is 0, which OpenSSH is never given (`ssh_arguments`).
fn port(given: &str) -> u16 {
    js::trim(given).parse().unwrap_or(0)
}

/// The workspace the options name.
pub fn target(given: &Given) -> Result<Target, Failure> {
    let named = |name: &str| given.get(name).cloned();
    let (profile, ssh) = (named("profile"), named("ssh"));
    if profile.is_none() == ssh.is_none() {
        return invalid("Choose exactly one of --profile or --ssh.");
    }
    // --home is the flag's name from before 0.13, which scripts still give; --workspace was a task's folder then (ws_…).
    let (workspace, before) = (named("workspace"), named("home"));
    if workspace.is_some() && before.is_some() {
        return invalid("Give the workspace once, with --workspace: --home is its old name.");
    }
    let workspace_id = workspace.or(before);
    if let Some(id) = &workspace_id {
        if id.starts_with("ws_") {
            return invalid(
                "--workspace takes a workspace’s id (home_…) since Althar 0.13. A ws_ id is a task’s folder: give it with --folder.",
            );
        }
        if !is_identity(id, "home") {
            return invalid("--workspace must be a workspace identity.");
        }
    }
    if profile
        .as_deref()
        .is_some_and(|profile| !is_absolute(profile))
    {
        return invalid("--profile must be absolute.");
    }
    if ssh.is_none() && SSH_ONLY.iter().any(|name| given.contains_key(*name)) {
        return invalid("SSH options require --ssh.");
    }
    let at = match (profile, ssh) {
        (Some(profile), _) => At::Profile(profile.into()),
        (None, ssh) => At::Ssh(SshTarget {
            target: ssh.unwrap_or_default(),
            profile: named("remote-profile"),
            launcher: named("remote-launcher"),
            config_file: named("ssh-config"),
            port: named("ssh-port").as_deref().map(port),
        }),
    };
    Ok(Target { at, workspace_id })
}

/// Refuses a workspace over SSH whose identity wasn't given: nothing crosses to one that wasn't checked.
pub fn verified(target: &Target) -> Result<(), Failure> {
    if matches!(target.at, At::Ssh(_)) && target.workspace_id.is_none() {
        return invalid("SSH attachment requires --workspace. Use inspect to discover it first.");
    }
    Ok(())
}

pub fn parse(args: &[String]) -> Result<AttachmentOptions, Failure> {
    let (command, rest) = args
        .split_first()
        .map_or(("", args), |(command, rest)| (command, rest));
    let inspects = match command {
        "inspect" => true,
        "attach" => false,
        _ => return invalid("Choose inspect or attach."),
    };
    let (mut given, mut json) = (Given::new(), false);
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        let name = arg.strip_prefix("--");
        let Some(name) =
            name.filter(|name| !given.contains_key(*name) && !(*name == "json" && json))
        else {
            return invalid("Unknown or repeated option.");
        };
        if name == "json" {
            json = true;
            continue;
        }
        if !VALUES.contains(&name) {
            return invalid("Unknown option. See attachment usage.");
        }
        let value = rest
            .next()
            .filter(|value| !js::trim(value).is_empty() && !value.starts_with("--"));
        let Some(value) = value else {
            return invalid("Each option needs a value.");
        };
        given.insert(name.to_owned(), value.clone());
    }
    let target = target(&given)?;
    if inspects {
        if SELECTS.iter().any(|name| given.contains_key(*name)) {
            return invalid("inspect does not start or select a task.");
        }
        return Ok(AttachmentOptions {
            target,
            command: Command::Inspect { json },
        });
    }
    if json {
        return invalid("--json is only available for inspect.");
    }
    verified(&target)?;
    let selection = selection(given)?;
    Ok(AttachmentOptions {
        target,
        command: Command::Attach(selection),
    })
}

fn selection(mut given: Given) -> Result<Selection, Failure> {
    if let Some(thread) = given.remove("thread") {
        if !is_identity(&thread, "thr") || SELECTS.iter().any(|name| given.contains_key(*name)) {
            return invalid("Use --thread alone to join an existing task.");
        }
        return Ok(Selection::Thread(thread));
    }
    let project = given.remove("project").filter(|id| is_identity(id, "proj"));
    let (Some(project_id), Some(title)) = (project, given.remove("task")) else {
        return invalid("Choose --thread, or --project and --task.");
    };
    let command_id = given.remove("command-id");
    if command_id
        .as_deref()
        .is_some_and(|id| !is_identity(id, "cmd"))
    {
        return invalid("--command-id must be a command identity.");
    }
    Ok(Selection::New {
        project_id,
        title: js::trim(&title).to_owned(),
        agent_id: given
            .remove("agent")
            .unwrap_or_else(|| "claude-code".to_owned()),
        model: given.remove("model"),
        command_id,
    })
}
