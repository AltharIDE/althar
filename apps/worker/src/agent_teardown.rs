//! A task's folder torn down the way it was set up, just before it goes (the workspace's `teardowns.ts`, ADR-023).
//!
//! The teardown a lead recorded beside its repository's setup undoes what the setup started outside the folder that
//! would outlive it, such as a Compose stack and its volumes. Each start of a task's folder sends it (`teardown`), and
//! the worker keeps the latest beside the folder, in its project's folder, `.<workspace>.teardown`: outside the task's
//! folder, where no agent at work in it reaches, as what is kept there is run outside any sandbox. A start with none
//! leaves none kept. Each repository's folder is kept as a path from the task's folder, resolved as the start laid it
//! out, so it runs where its setup ran.
//!
//! It runs as the folder goes (`keep_task_folders`), held meanwhile: each command in its own shell, one after another
//! until one fails, from the repository's folder, as the worker's own account, with its PATH and the folder's own
//! Compose stack, for two minutes at most, after which what it started is stopped. A set's repositories each run theirs,
//! one failing not stopping the next. A teardown never holds a folder: the folder goes however it went, and the home
//! hears how (`AgentTaskFoldersKept.torn`).

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use prost::Message;
use tokio::{
    io::AsyncReadExt,
    process::Command,
    time::{Instant, timeout_at},
};

use crate::{
    agent_setup::{
        GROUP_OUTPUT_BYTES, OUTPUT_BYTES, WorkspaceSetup, append_tail, worker_environment,
    },
    agent_workspace_set::AgentWorkspace,
    cleanup::{task_folder, task_of},
    valid_id,
    wire::{
        AgentRepositorySetup, AgentRepositorySetupResult, AgentWorkspaceSetupResult,
        AgentWorkspaceTeardown,
    },
};

/// How long a task folder's teardown may run, a set's repositories' all together, before what it started is stopped.
pub(crate) const LIMIT: Duration = Duration::from_secs(2 * 60);
/// The variable Docker Compose names a stack by, its containers, networks and volumes after it.
pub(crate) const COMPOSE: &str = "COMPOSE_PROJECT_NAME";
/// The most a kept teardown may be: a setup's descriptor is bounded by less.
const RECORD_BYTES: u64 = 256 * 1024;
const REPOSITORIES: usize = 8;

/// What a task's teardown is kept as, beside its folder.
const TEARDOWN: &str = ".teardown";

/// Where the teardown kept for a task's folder is, in its project's folder.
pub(crate) fn teardown_record(project: &Path, workspace: &str) -> PathBuf {
    project.join(format!(".{workspace}{TEARDOWN}"))
}

/// The Compose stack a task's folder gives what runs in it, wherever in it `folder` is: its workspace's ID, which no other
/// task's folder here has, nor a checkout a person made, which Compose names after its folder. None outside a task's
/// folder, as a run's own: what starts there is named as it was.
pub(crate) fn stack_of(folder: &Path) -> Option<String> {
    folder.ancestors().find_map(|path| {
        let workspace = path.file_name()?.to_str().and_then(task_of)?;
        let project = path.parent()?.file_name()?.to_str()?;
        valid_id(project, "proj_").then(|| workspace.to_owned())
    })
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

/// The teardown a start sends, checked as a setup is, and each repository's folder made a path from the task's folder.
fn resolved(
    workspaces: &AgentWorkspace,
    given: &AgentWorkspaceTeardown,
) -> io::Result<AgentWorkspaceTeardown> {
    let from_root = |folder: &Path| -> io::Result<String> {
        let root = workspaces.root.canonicalize()?;
        folder
            .strip_prefix(&root)
            .ok()
            .and_then(Path::to_str)
            .map(str::to_owned)
            .ok_or_else(|| invalid("The teardown leaves its task's folder"))
    };
    let commands = |commands: &[String]| commands.iter().map(OsString::from).collect::<Vec<_>>();
    if given.repositories.is_empty() {
        let setup = WorkspaceSetup::new(
            &workspaces.root,
            Path::new(&given.directory),
            commands(&given.commands),
        )
        .map_err(|_| invalid("The teardown contains unsupported commands"))?;
        return Ok(AgentWorkspaceTeardown {
            directory: from_root(&setup.folder)?,
            commands: given.commands.clone(),
            repositories: Vec::new(),
        });
    }
    if !given.directory.is_empty()
        || !given.commands.is_empty()
        || given.repositories.len() > REPOSITORIES
    {
        return Err(invalid("The teardown has an invalid repository list"));
    }
    let mut repositories: Vec<AgentRepositorySetup> = Vec::new();
    for one in &given.repositories {
        let checkout = workspaces
            .checkout(&one.workspace_id)
            .ok_or_else(|| invalid("The teardown's repository is outside its task's folder"))?;
        if repositories
            .iter()
            .any(|kept| kept.workspace_id == one.workspace_id)
        {
            return Err(invalid("The teardown repeats a repository"));
        }
        let setup =
            WorkspaceSetup::new(checkout, Path::new(&one.directory), commands(&one.commands))
                .map_err(|_| invalid("The teardown contains unsupported commands"))?;
        repositories.push(AgentRepositorySetup {
            workspace_id: one.workspace_id.clone(),
            directory: from_root(&setup.folder)?,
            commands: one.commands.clone(),
        });
    }
    Ok(AgentWorkspaceTeardown {
        repositories,
        ..Default::default()
    })
}

/// Keeps the teardown a start of a task's folder sent, in place of any kept before; none, keeps none. Written whole or
/// not at all, through no link, readable by the worker's account alone.
pub(crate) fn keep_teardown(
    project: &Path,
    workspace: &str,
    workspaces: &AgentWorkspace,
    given: Option<&AgentWorkspaceTeardown>,
) -> io::Result<()> {
    let record = teardown_record(project, workspace);
    let Some(given) =
        given.filter(|given| !given.commands.is_empty() || !given.repositories.is_empty())
    else {
        return match fs::remove_file(&record) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    let kept = resolved(workspaces, given)?.encode_to_vec();
    let writing = project.join(format!(".{workspace}{TEARDOWN}.new"));
    match fs::remove_file(&writing) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&writing)?;
    file.write_all(&kept)?;
    file.sync_all()?;
    fs::rename(&writing, &record)
}

/// The teardown kept for a task's folder: none where none is, or what is there can't be read as one.
fn kept_teardown(project: &Path, workspace: &str) -> Option<AgentWorkspaceTeardown> {
    let mut bytes = Vec::new();
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(teardown_record(project, workspace))
        .and_then(|file| file.take(RECORD_BYTES).read_to_end(&mut bytes))
        .ok()?;
    AgentWorkspaceTeardown::decode(bytes.as_slice()).ok()
}

/// Forgets the teardown kept for a task's folder, once the folder went. What can't be removed is said and left.
pub(crate) fn forget_teardown(project: &Path, workspace: &str) {
    let record = teardown_record(project, workspace);
    if let Err(error) = fs::remove_file(&record)
        && error.kind() != io::ErrorKind::NotFound
    {
        eprintln!("Couldn't remove {}: {error}", record.display());
    }
}

/// Runs the teardown kept for a task's folder, held by its caller, just before it goes: how it went, or none where none
/// was kept. Never fails: a command that can't start, a folder no longer in the task's, or time running out, is how it
/// went.
pub(crate) async fn tear_down(
    project: &Path,
    workspace: &str,
) -> Option<AgentWorkspaceSetupResult> {
    let kept = kept_teardown(project, workspace)?;
    let root = project.join(task_folder(workspace));
    let stack = stack_of(&root);
    let until = Instant::now() + LIMIT;
    if kept.repositories.is_empty() {
        return Some(
            run_in(
                &root,
                &kept.directory,
                &kept.commands,
                stack.as_deref(),
                until,
            )
            .await,
        );
    }
    let mut result = AgentWorkspaceSetupResult::default();
    for one in &kept.repositories {
        let outcome = run_in(
            &root,
            &one.directory,
            &one.commands,
            stack.as_deref(),
            until,
        )
        .await;
        result.repositories.push(AgentRepositorySetupResult {
            workspace_id: one.workspace_id.clone(),
            exit_code: outcome.exit_code,
            timed_out: outcome.timed_out,
            output_tail: outcome.output_tail
                [outcome.output_tail.len().saturating_sub(GROUP_OUTPUT_BYTES)..]
                .to_vec(),
        });
    }
    Some(result)
}

/// Runs a teardown's commands from its folder in the task's, until one fails or its time is up; then what it started,
/// in its own process group, is stopped.
async fn run_in(
    root: &Path,
    directory: &str,
    commands: &[String],
    stack: Option<&str>,
    until: Instant,
) -> AgentWorkspaceSetupResult {
    let mut output_tail = Vec::with_capacity(OUTPUT_BYTES);
    let failed = |output_tail: Vec<u8>, timed_out: bool| AgentWorkspaceSetupResult {
        exit_code: 1,
        timed_out,
        output_tail,
        ..Default::default()
    };
    // Checked again as it runs: the folder is the task's, and an agent at work in it may have moved what's there.
    let folder = match WorkspaceSetup::new(
        root,
        Path::new(directory),
        commands.iter().map(OsString::from).collect(),
    ) {
        Ok(setup) => setup.folder,
        Err(_) => {
            append_tail(
                &mut output_tail,
                b"The folder its teardown runs in isn't in the task's folder any more.\n",
            );
            return failed(output_tail, false);
        }
    };
    for line in commands {
        // Each command is a separate shell, as a setup's are.
        let mut script = OsString::from("exec 2>&1\n");
        script.push(line);
        let mut shell = Command::new("/bin/sh");
        worker_environment(&mut shell);
        if let Some(stack) = stack {
            shell.env(COMPOSE, stack);
        }
        let spawned = shell
            .args([OsStr::new("-c"), script.as_os_str()])
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true)
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(_) => {
                append_tail(&mut output_tail, b"Althar could not start the teardown.\n");
                return failed(output_tail, false);
            }
        };
        let group = child.id();
        let mut output = child.stdout.take();
        let ran = timeout_at(until, async {
            if let Some(output) = output.as_mut() {
                let mut buffer = [0; 512];
                loop {
                    match output.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(size) => append_tail(&mut output_tail, &buffer[..size]),
                    }
                }
            }
            child.wait().await
        })
        .await;
        match ran {
            Ok(Ok(status)) if status.success() => {}
            Ok(Ok(status)) => {
                return AgentWorkspaceSetupResult {
                    exit_code: status
                        .code()
                        .and_then(|code| u32::try_from(code).ok())
                        .unwrap_or(1),
                    output_tail,
                    ..Default::default()
                };
            }
            Ok(Err(_)) => return failed(output_tail, false),
            Err(_) => {
                // Out of time: all it started goes with it, not its shell alone.
                if let Some(group) = group.and_then(|id| rustix::process::Pid::from_raw(id as i32))
                {
                    let _ =
                        rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
                }
                let _ = child.kill().await;
                return failed(output_tail, true);
            }
        }
    }
    AgentWorkspaceSetupResult {
        output_tail,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn id(prefix: &str, digit: char) -> String {
        format!("{prefix}{}", digit.to_string().repeat(32))
    }

    fn task(root: &Path) -> io::Result<(PathBuf, String, PathBuf)> {
        let project = root.join(id("proj_", '1'));
        let workspace = id("ws_", '2');
        let folder = project.join(task_folder(&workspace));
        fs::create_dir_all(&folder)?;
        Ok((project, workspace, folder))
    }

    fn teardown(directory: &str, commands: &[&str]) -> AgentWorkspaceTeardown {
        AgentWorkspaceTeardown {
            directory: directory.into(),
            commands: commands.iter().map(|one| (*one).to_owned()).collect(),
            repositories: Vec::new(),
        }
    }

    #[test]
    fn a_task_s_folder_names_its_own_stack_and_a_run_s_none() -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (project, workspace, folder) = task(at.path())?;
        assert_eq!(stack_of(&folder), Some(workspace.clone()));
        // Anywhere in it, as a command runs from a repository's project folder.
        assert_eq!(
            stack_of(&folder.join("api/docker")),
            Some(workspace.clone())
        );
        // A run's own checkout, or a folder named so outside a project's, names none.
        assert_eq!(
            stack_of(&project.join(format!("{workspace}-{}", id("war_", '3')))),
            None
        );
        assert_eq!(stack_of(&at.path().join(task_folder(&workspace))), None);
        Ok(())
    }

    #[tokio::test]
    async fn the_latest_teardown_kept_runs_in_its_folder_with_its_stack_and_none_is_none()
    -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (project, workspace, folder) = task(at.path())?;
        fs::create_dir(folder.join("api"))?;
        let workspaces = AgentWorkspace::single(folder.clone());
        keep_teardown(
            &project,
            &workspace,
            &workspaces,
            Some(&teardown("", &["echo first"])),
        )?;
        // A later start's replaces it: what undoes a setup is best known last.
        keep_teardown(
            &project,
            &workspace,
            &workspaces,
            Some(&teardown(
                "api",
                &["echo \"$COMPOSE_PROJECT_NAME\" > ../stack", "pwd"],
            )),
        )?;
        // Beside the folder, never in it, where an agent at work there would reach it.
        assert!(teardown_record(&project, &workspace).is_file());
        assert!(
            fs::read_dir(&folder)?.all(|entry| entry.is_ok_and(|one| one.file_name() == "api"))
        );
        let ran = tear_down(&project, &workspace)
            .await
            .expect("a teardown kept");
        assert_eq!((ran.exit_code, ran.timed_out), (0, false));
        assert_eq!(fs::read_to_string(folder.join("stack"))?.trim(), workspace);
        assert!(
            String::from_utf8_lossy(&ran.output_tail)
                .trim()
                .ends_with("/api")
        );
        // A start with none leaves none kept: nothing runs.
        keep_teardown(&project, &workspace, &workspaces, None)?;
        assert!(tear_down(&project, &workspace).await.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn a_teardown_stops_at_the_first_command_that_fails_and_says_what_it_printed()
    -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (project, workspace, folder) = task(at.path())?;
        let workspaces = AgentWorkspace::single(folder.clone());
        keep_teardown(
            &project,
            &workspace,
            &workspaces,
            Some(&teardown("", &["echo going; exit 3", "touch ran"])),
        )?;
        let ran = tear_down(&project, &workspace)
            .await
            .expect("a teardown kept");
        assert_eq!((ran.exit_code, ran.timed_out), (3, false));
        assert_eq!(String::from_utf8_lossy(&ran.output_tail).trim(), "going");
        assert!(!folder.join("ran").exists());
        Ok(())
    }

    #[tokio::test]
    async fn a_teardown_that_runs_out_of_time_is_stopped_with_all_it_started() -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (_, _, folder) = task(at.path())?;
        let started = Instant::now();
        let ran = run_in(
            &folder,
            "",
            &["sleep 30 & echo $! > child; wait".to_owned()],
            None,
            Instant::now() + Duration::from_millis(500),
        )
        .await;
        assert!(ran.timed_out && ran.exit_code == 1);
        assert!(started.elapsed() < Duration::from_secs(20));
        // What the shell started went with it.
        let child: i32 = fs::read_to_string(folder.join("child"))?
            .trim()
            .parse()
            .map_err(io::Error::other)?;
        let alive = || {
            fs::read_to_string(format!("/proc/{child}/stat"))
                .is_ok_and(|stat| !stat.contains(") Z "))
        };
        for _ in 0..100 {
            if !alive() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive());
        Ok(())
    }

    #[tokio::test]
    async fn a_set_s_repositories_each_run_theirs_where_their_setup_ran() -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (project, workspace, folder) = task(at.path())?;
        let (api, web) = (id("ws_", '4'), id("ws_", '5'));
        for name in ["api", "web"] {
            fs::create_dir(folder.join(name))?;
        }
        let workspaces = AgentWorkspace::set(
            folder.clone(),
            [
                (api.clone(), folder.join("api")),
                (web.clone(), folder.join("web")),
            ]
            .into(),
        );
        let repository = |workspace_id: &str, commands: &[&str]| AgentRepositorySetup {
            workspace_id: workspace_id.to_owned(),
            directory: String::new(),
            commands: commands.iter().map(|one| (*one).to_owned()).collect(),
        };
        let given = AgentWorkspaceTeardown {
            repositories: vec![
                repository(&api, &["exit 1"]),
                repository(&web, &["touch down"]),
            ],
            ..Default::default()
        };
        keep_teardown(&project, &workspace, &workspaces, Some(&given))?;
        let ran = tear_down(&project, &workspace)
            .await
            .expect("a teardown kept");
        let codes: Vec<_> = ran
            .repositories
            .iter()
            .map(|one| (one.workspace_id.clone(), one.exit_code))
            .collect();
        // One failing doesn't stop the next.
        assert_eq!(codes, [(api, 1), (web.clone(), 0)]);
        assert!(folder.join("web/down").is_file());
        // A repository the start doesn't have, or a teardown laid out as both, isn't kept.
        let stray = AgentWorkspaceTeardown {
            repositories: vec![repository(&id("ws_", '6'), &["true"])],
            ..Default::default()
        };
        assert!(keep_teardown(&project, &workspace, &workspaces, Some(&stray)).is_err());
        let both = AgentWorkspaceTeardown {
            commands: vec!["true".into()],
            repositories: vec![repository(&web, &["true"])],
            ..Default::default()
        };
        assert!(keep_teardown(&project, &workspace, &workspaces, Some(&both)).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn a_teardown_never_runs_outside_its_task_s_folder() -> io::Result<()> {
        let at = tempfile::tempdir()?;
        let (project, workspace, folder) = task(at.path())?;
        let elsewhere = at.path().join("elsewhere");
        fs::create_dir(&elsewhere)?;
        fs::create_dir(folder.join("api"))?;
        let workspaces = AgentWorkspace::single(folder.clone());
        // Sent so, it isn't kept.
        assert!(
            keep_teardown(
                &project,
                &workspace,
                &workspaces,
                Some(&teardown("../elsewhere", &["touch here"]))
            )
            .is_err()
        );
        // Kept in a folder that an agent then made a link out of the task's: it doesn't run there.
        keep_teardown(
            &project,
            &workspace,
            &workspaces,
            Some(&teardown("api", &["touch here"])),
        )?;
        fs::remove_dir(folder.join("api"))?;
        symlink(&elsewhere, folder.join("api"))?;
        let ran = tear_down(&project, &workspace)
            .await
            .expect("a teardown kept");
        assert_eq!(ran.exit_code, 1);
        assert!(!elsewhere.join("here").exists());
        // A record an agent made a link of isn't read through it.
        let record = teardown_record(&project, &workspace);
        let planted = at.path().join("planted");
        fs::rename(&record, &planted)?;
        symlink(&planted, &record)?;
        assert!(tear_down(&project, &workspace).await.is_none());
        Ok(())
    }
}
