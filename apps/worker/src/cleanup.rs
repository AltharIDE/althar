//! What a run leaves in its project's folder, taken away once nothing can need it.
//!
//! A run makes these in `<workspaces>/<project>/`, named by its ID:
//!
//! - its checkout, `<workspace>-<run>` (a repository set's, with each repository inside);
//! - each helper's own copy, `<run>-<command>`;
//! - its scratch: `.<run>.import`, `.<run>.workspaces`, `.<run>.checkpoint`, `.<run>.skills`, and a helper's
//!   `.<run>-<command>.…`.
//!
//! A checkout is kept while the home may still ask for the run: until the run's end is confirmed and the home has
//! recorded it, which is when the journal forgets the run's control group (agent.rs). Nothing reads a checkout once its
//! run has ended, so then it all goes. A worker that stopped mid-run keeps the run's checkout until its home reconciles
//! it. Anything else named for a run is left over from a crash, and the sweep at start takes it. A workspace an operator
//! set up by hand, `<workspace>` alone, is never the worker's to remove.
//!
//! A task whose home has this worker keep its folder has one of its own, `<workspace>.task`, which every run of the
//! task opens: the task's, not a run's, it outlasts its runs, its home's restarts and the worker's, and goes only as its
//! home no longer names it to keep (`let_go_task_folders`): once the task settles, or its work is where it moved to. The
//! teardown its latest start sent, kept beside it as `.<workspace>.teardown`, runs first (agent_teardown.rs).

use std::{
    fs::{self, File},
    io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use crate::{
    agent_reservation::{hold_folder, others_live, release},
    diagnostic::DiagnosticJournal,
    valid_id,
};

const RUN_ID: usize = "war_".len() + 32;

/// The run a folder in a project's folder was made for, where its name says one.
fn run_of(name: &str) -> Option<&str> {
    let name = name.strip_prefix('.').unwrap_or(name);
    let run = if let Some(rest) = name.strip_prefix("ws_") {
        // `<workspace>-<run>`: a workspace ID, a dash, then the run.
        let (workspace, run) = rest.split_at_checked(32)?;
        if !valid_id(&format!("ws_{workspace}"), "ws_") {
            return None;
        }
        run.strip_prefix('-')?
    } else {
        // `<run>`, `<run>.<what>` or `<run>-<command>…`.
        let (run, rest) = name.split_at_checked(RUN_ID)?;
        if !(rest.is_empty() || rest.starts_with('.') || rest.starts_with('-')) {
            return None;
        }
        run
    };
    valid_id(run, "war_").then_some(run)
}

/// What a task's own folder is called.
const TASK: &str = ".task";

/// The name of a task's own folder in its project's folder: its workspace's.
pub(crate) fn task_folder(workspace: &str) -> String {
    format!("{workspace}{TASK}")
}

/// The workspace a task's own folder is of, where its name says one.
pub(crate) fn task_of(name: &str) -> Option<&str> {
    name.strip_suffix(TASK)
        .filter(|workspace| valid_id(workspace, "ws_"))
}

/// A task's folder its home no longer names to keep, held while it goes: no run opens it meanwhile.
pub(crate) struct Letting {
    pub(crate) project_id: String,
    pub(crate) workspace_id: String,
    path: PathBuf,
    _held: File,
}

/// Of the task folders of `projects`, those `keep` doesn't name, each by its project and workspace, held to go: each
/// that no run has open. One a run has open stays, as does one it couldn't hold, which it says.
pub(crate) fn let_go_task_folders(
    root: &Path,
    projects: &[String],
    keep: &[(String, String)],
) -> Vec<Letting> {
    let mut going = Vec::new();
    for project in projects.iter().filter(|project| valid_id(project, "proj_")) {
        for entry in entries(&root.join(project)) {
            let name = entry.file_name();
            let Some(workspace) = name.to_str().and_then(task_of) else {
                continue;
            };
            if keep
                .iter()
                .any(|(of, kept)| of == project && kept == workspace)
            {
                continue;
            }
            let path = entry.path();
            match hold_folder(&path) {
                Ok(Some(held)) => going.push(Letting {
                    project_id: project.clone(),
                    workspace_id: workspace.to_owned(),
                    path,
                    _held: held,
                }),
                Ok(None) => {}
                Err(error) => eprintln!("Couldn't remove {}: {error}", path.display()),
            }
        }
    }
    going
}

/// Removes a task's folder held to go, held until it has: whether it went. One it couldn't remove it says, and leaves.
pub(crate) fn remove_task_folder(going: Letting) -> bool {
    match remove_tree(&going.path) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("Couldn't remove {}: {error}", going.path.display());
            false
        }
    }
}

/// Keeps, of the task folders of `projects`, those `keep` names, and lets each other go that no run has open, with no
/// teardown: those that went.
#[cfg(test)]
pub(crate) fn keep_task_folders(
    root: &Path,
    projects: &[String],
    keep: &[(String, String)],
) -> Vec<(String, String)> {
    let_go_task_folders(root, projects, keep)
        .into_iter()
        .filter_map(|going| {
            let folder = (going.project_id.clone(), going.workspace_id.clone());
            remove_task_folder(going).then_some(folder)
        })
        .collect()
}

/// Removes a folder and all in it, links not followed. What a build left unwritable (Go's module cache, a read-only
/// checkout) is made writable first, so it goes too.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            writable(path)?;
            match fs::remove_dir_all(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        }
        Err(error) => Err(error),
    }
}

/// Lets its owner change each folder in `path` again, not through links.
fn writable(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        return Ok(());
    }
    let mode = metadata.permissions().mode();
    if mode & 0o700 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700))?;
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            writable(&entry.path())?;
        }
    }
    Ok(())
}

/// The entries of a folder, each it can read; says what it can't, and goes on. None where the folder isn't there.
fn entries(folder: &Path) -> Vec<fs::DirEntry> {
    match fs::read_dir(folder) {
        Ok(entries) => entries
            .filter_map(|entry| {
                entry
                    .inspect_err(|error| eprintln!("Couldn't read {}: {error}", folder.display()))
                    .ok()
            })
            .collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            eprintln!("Couldn't read {}: {error}", folder.display());
            Vec::new()
        }
    }
}

/// Removes what each project's folder holds for the runs `remove` picks. What it can't read or remove it says and
/// leaves: cleaning up never stops the worker, nor the rest of the cleanup.
fn remove_runs(root: &Path, remove: impl Fn(&str) -> bool) {
    for project in entries(root) {
        let is_project = project.file_type().is_ok_and(|kind| kind.is_dir())
            && project
                .file_name()
                .to_str()
                .is_some_and(|name| valid_id(name, "proj_"));
        if !is_project {
            continue;
        }
        for entry in entries(&project.path()) {
            let name = entry.file_name();
            let Some(run) = name.to_str().and_then(run_of) else {
                continue;
            };
            if !remove(run) {
                continue;
            }
            let path = entry.path();
            let removed = match entry.file_type() {
                Ok(kind) if kind.is_dir() => remove_tree(&path),
                Ok(_) => fs::remove_file(&path),
                Err(error) => Err(error),
            };
            if let Err(error) = removed {
                eprintln!("Couldn't remove {}: {error}", path.display());
            }
        }
    }
}

/// Whether a run's checkout is still here: what its home may still want of it.
pub(crate) fn holds_folder(root: &Path, run_id: &str) -> bool {
    entries(root)
        .iter()
        .filter(|project| {
            project.file_type().is_ok_and(|kind| kind.is_dir())
                && project
                    .file_name()
                    .to_str()
                    .is_some_and(|name| valid_id(name, "proj_"))
        })
        .flat_map(|project| entries(&project.path()))
        .any(|entry| {
            // Its checkout (`<run>`) or a repository set's (`ws_<workspace>-<run>`), not its scratch or a helper's copy.
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                return false;
            };
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && (name == run_id || (name.starts_with("ws_") && run_of(name) == Some(run_id)))
        })
}

/// Everything a run made, now its end is recorded: its checkout, its helpers' copies and its scratch.
pub(crate) fn forget_run(root: &Path, run_id: &str) -> io::Result<()> {
    if !valid_id(run_id, "war_") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid agent run identity",
        ));
    }
    remove_runs(root, |run| run == run_id);
    release(run_id);
    Ok(())
}

/// At start, before any run: what a crash left of runs the home has nothing more to ask of. A run whose control group
/// the journal still records keeps its files until the home reconciles it. Another worker process on this login (a
/// second home's) may be at work in the same folders, with a journal of its own: a run it serves holds its record
/// locked (agent_reservation.rs), and what it made is kept, as is an older worker's run while its unit may be going.
pub async fn sweep(root: &Path, journal: &DiagnosticJournal) {
    let Some(live) = others_live().await else {
        eprintln!(
            "Couldn't tell which runs go on this login: what runs left is cleaned up at the next start."
        );
        return;
    };
    sweep_except(root, journal, live);
}

fn sweep_except(root: &Path, journal: &DiagnosticJournal, live: impl Fn(&str) -> bool) {
    remove_runs(root, |run| {
        // Unsure, keep it: the home may still ask.
        matches!(journal.agent_group(run), Ok(None)) && !live(run)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc::WorkerEnrollment;

    fn id(prefix: &str, digit: char) -> String {
        format!("{prefix}{}", digit.to_string().repeat(32))
    }

    #[test]
    fn names_a_run_made_say_their_run_and_no_other_name_does() {
        let run = id("war_", '1');
        let workspace = id("ws_", '2');
        let command = id("proc_", '3');
        for name in [
            format!("{workspace}-{run}"),
            format!("{run}-{command}"),
            format!(".{run}.import"),
            format!(".{run}.workspaces"),
            format!(".{run}.checkpoint"),
            format!(".{run}.skills"),
            format!(".{run}-{command}.import"),
        ] {
            assert_eq!(run_of(&name), Some(run.as_str()), "{name}");
        }
        for name in [
            workspace.clone(),
            format!("{workspace}-"),
            format!("{workspace}-war_123"),
            format!("{workspace}{run}"),
            format!("{run}x"),
            "war_".into(),
            "notes".into(),
            format!("ws_{}-{run}", "g".repeat(32)),
        ] {
            assert_eq!(run_of(&name), None, "{name}");
        }
    }

    #[test]
    fn a_recorded_run_loses_all_it_made_and_nothing_else() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspaces");
        let project = root.join(id("proj_", 'a'));
        fs::create_dir_all(&project)?;
        let run = id("war_", '1');
        let other = id("war_", '9');
        let workspace = id("ws_", '2');
        let command = id("proc_", '3');
        let checkout = project.join(format!("{workspace}-{run}"));
        // A build's read-only folder inside the checkout, as Go's module cache leaves them.
        let locked = checkout.join("pkg/mod/example");
        fs::create_dir_all(&locked)?;
        fs::write(locked.join("go.mod"), "module example\n")?;
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o500))?;
        fs::set_permissions(locked.parent().unwrap(), fs::Permissions::from_mode(0o500))?;
        fs::create_dir(project.join(format!("{run}-{command}")))?;
        fs::create_dir(project.join(format!(".{run}.import")))?;
        fs::write(
            project.join(format!(".{run}.import/source.bundle")),
            b"bundle",
        )?;
        let kept = [
            project.join(format!("{workspace}-{other}")),
            project.join(&workspace),
            root.join("notes"),
        ];
        for path in &kept {
            fs::create_dir(path)?;
        }
        forget_run(&root, &run)?;
        assert_eq!(
            fs::read_dir(&project)?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<io::Result<std::collections::BTreeSet<_>>>()?,
            kept[..2].iter().cloned().collect()
        );
        assert!(kept[2].is_dir());
        assert!(forget_run(&root, "../war_1").is_err());
        Ok(())
    }

    #[test]
    fn the_sweep_keeps_what_the_home_may_still_ask_for() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let journal_folder = temp.path().join("journal");
        let home = id("home_", '4');
        let worker = id("wrk_", '5');
        let journal = DiagnosticJournal::open(
            &journal_folder,
            &WorkerEnrollment {
                home_id: &home,
                worker_id: &worker,
                home_ca_pem: b"",
                worker_certificate_pem: b"",
                worker_private_key_pem: b"",
                server_name: None,
            },
        )?;
        let root = temp.path().join("workspaces");
        let project = root.join(id("proj_", 'a'));
        fs::create_dir_all(&project)?;
        let workspace = id("ws_", '2');
        let unfinished = id("war_", '1');
        let crashed = id("war_", '6');
        // Another worker process's run on this login, still going: not in this journal, and kept.
        let elsewhere = id("war_", '7');
        journal.record_agent_group(&unfinished, b"/user.slice/althar-agent.service")?;
        for run in [&unfinished, &crashed, &elsewhere] {
            fs::create_dir(project.join(format!("{workspace}-{run}")))?;
            fs::create_dir(project.join(format!(".{run}.import")))?;
        }
        // A file where a project's folder would be is no project, and stops nothing.
        fs::write(root.join(id("proj_", 'f')), b"not a folder")?;
        sweep_except(&root, &journal, |run| run == elsewhere);
        assert!(project.join(format!("{workspace}-{unfinished}")).is_dir());
        assert!(project.join(format!("{workspace}-{elsewhere}")).is_dir());
        assert!(project.join(format!(".{unfinished}.import")).is_dir());
        assert!(!project.join(format!("{workspace}-{crashed}")).exists());
        assert!(!project.join(format!(".{crashed}.import")).exists());
        // No workspaces yet: nothing to sweep.
        sweep_except(&temp.path().join("none"), &journal, |_| false);
        Ok(())
    }

    #[test]
    fn keeps_the_task_folders_its_home_names_and_lets_go_each_other_no_run_holds() -> io::Result<()>
    {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspaces");
        let (project, other) = (id("proj_", 'a'), id("proj_", 'b'));
        let folder =
            |project: &str, workspace: &str| root.join(project).join(task_folder(workspace));
        let (kept, held, gone) = (id("ws_", '1'), id("ws_", '2'), id("ws_", '3'));
        for workspace in [&kept, &held, &gone] {
            fs::create_dir_all(folder(&project, workspace))?;
        }
        // A project the home doesn't name, another home's: its folders aren't this one's to let go.
        fs::create_dir_all(folder(&other, &gone))?;
        // A run's checkout, and a workspace an operator set up by hand: no task's folder.
        let run = format!("{gone}-{}", id("war_", '4'));
        fs::create_dir(root.join(&project).join(&run))?;
        fs::create_dir(root.join(&project).join(&gone))?;
        // A folder its run has open.
        let open = hold_folder(&folder(&project, &held))?.expect("No run holds it yet");
        assert!(
            hold_folder(&folder(&project, &held))?.is_none(),
            "One run holds it at a time"
        );
        let dropped = keep_task_folders(
            &root,
            std::slice::from_ref(&project),
            &[(project.clone(), kept.clone())],
        );
        assert_eq!(dropped, vec![(project.clone(), gone.clone())]);
        assert!(folder(&project, &kept).is_dir());
        assert!(folder(&project, &held).is_dir(), "a run has it open");
        assert!(!folder(&project, &gone).exists());
        assert!(folder(&other, &gone).is_dir());
        assert!(root.join(&project).join(&run).is_dir());
        assert!(root.join(&project).join(&gone).is_dir());
        // Its run ended, a later keep that leaves it out lets it go.
        drop(open);
        // A process another test forks meanwhile holds a copy of the folder's lock until it execs: wait for it to go.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while hold_folder(&folder(&project, &held))?.is_none() && std::time::Instant::now() < until
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let dropped = keep_task_folders(&root, std::slice::from_ref(&project), &[]);
        assert_eq!(dropped.len(), 2);
        assert!(!folder(&project, &held).exists() && !folder(&project, &kept).exists());
        // Neither the sweep nor a run's end takes a task's folder: it is the task's.
        fs::create_dir(folder(&project, &kept))?;
        forget_run(&root, &id("war_", '4')).ok();
        assert!(folder(&project, &kept).is_dir());
        assert!(!root.join(&project).join(&run).exists());
        Ok(())
    }
}
