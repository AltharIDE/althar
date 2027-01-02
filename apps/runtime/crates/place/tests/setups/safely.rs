//! An outside pull request's packages installed: its scripts off, from main's registries, and nothing of the person's written
//! over by a link it brought (packages/runtime/tests/workflow/reviews/runIt.test.ts).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::git;
use crate::common::support::home::PROJECT;
use crate::yard::Yard;

const OURS: &str = "registry=https://registry.example/\n";
const THEIRS: &str = "registry=https://evil.example/\n";

fn run(folder: &Path, args: &[&str]) -> String {
    let made = [
        "-c",
        "user.name=Sam",
        "-c",
        "user.email=sam@example.com",
        "-c",
        "commit.gpgsign=false",
    ];
    let mut git = Command::new("git");
    git.current_dir(folder).args(made).args(args);
    git.env("GIT_CONFIG_GLOBAL", "/dev/null");
    let ran = git.output().unwrap();
    assert!(ran.status.success(), "{args:?}: {ran:?}");
    String::from_utf8(ran.stdout).unwrap().trim().to_owned()
}

/// The person's shell, with package managers that say how they were started and install nothing.
fn shell_with(yard: &Yard, managers: &[&str]) -> PathBuf {
    let bin = yard.repo.parent().unwrap().join("bin");
    fs::create_dir(&bin).unwrap();
    let script = |name: &str, says: &str| {
        let path = bin.join(name);
        fs::write(&path, format!("#!/bin/sh\n{says}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    for manager in managers {
        let says = format!(
            "echo \"{manager} $*\"; echo \"env $COREPACK_ENV_FILE\"; cat .npmrc 2>/dev/null; exit 0"
        );
        script(manager, &says);
    }
    let on_path = format!(
        "for line; do :; done\nPATH=\"{}:$PATH\" exec /bin/sh -c \"$line\"",
        bin.display()
    );
    script("sh", &on_path)
}

/// Main as the person has it, and its first commit; what the pull request changes is written after.
fn based(yard: &Yard, files: &[(&str, &str)]) -> String {
    run(&yard.tree, &["init", "-q", "-b", "main"]);
    for (path, text) in files {
        fs::write(yard.tree.join(path), text).unwrap();
    }
    run(&yard.tree, &["add", "-A"]);
    run(
        &yard.tree,
        &["commit", "-q", "--allow-empty", "-m", "Start"],
    );
    run(&yard.tree, &["rev-parse", "HEAD"])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goes_by_mains_registries_with_no_script_and_writes_through_no_link() {
    let yard = Yard::new();
    let base = based(&yard, &[(".npmrc", OURS)]);
    let persons = yard.repo.join("theirs");
    fs::write(&persons, "kept").unwrap();
    fs::remove_file(yard.tree.join(".npmrc")).unwrap();
    symlink(&persons, yard.tree.join(".npmrc")).unwrap();
    // One main has none of goes, and so does what it would run as it installs.
    fs::write(yard.tree.join("bunfig.toml"), "[install]\n").unwrap();
    fs::write(yard.tree.join("pnpm-lock.yaml"), "lockfileVersion: '9.0'\n").unwrap();
    let shell = shell_with(&yard, &["pnpm"]);
    let launch = yard.launch_in(shell.to_str().unwrap(), None).await;
    let of = (PROJECT, yard.tree.as_path());
    let installed = launch.setups.install_safely(&git(), of, &base).await;
    let installed = installed.unwrap().unwrap();
    assert!(installed.ok, "{installed:?}");
    let ran = "pnpm install --frozen-lockfile --ignore-scripts --ignore-pnpmfile";
    assert_eq!(installed.command, Some(ran));
    assert_eq!(
        installed.printed.trim(),
        format!("{ran}\nenv 0\n{}", OURS.trim())
    );
    assert_eq!(fs::read_to_string(&persons).unwrap(), "kept");
    assert_eq!(fs::read_to_string(yard.tree.join(".npmrc")).unwrap(), OURS);
    assert!(!yard.tree.join("bunfig.toml").exists());
    assert!(yard.processes().contains("exited"), "{}", yard.processes());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn says_so_where_it_fails_and_runs_nothing_without_a_lockfile() {
    let yard = Yard::new();
    let base = based(&yard, &[]);
    fs::write(yard.tree.join(".npmrc"), THEIRS).unwrap();
    let launch = yard.launch().await;
    let of = (PROJECT, yard.tree.as_path());
    let installed = launch.setups.install_safely(&git(), of, &base).await;
    let installed = installed.unwrap().unwrap();
    assert!(installed.ok && installed.command.is_none());
    // Main has no registry of its own, so theirs is gone, not only written over.
    assert!(!yard.tree.join(".npmrc").exists());

    let shell = shell_with(&yard, &[]);
    fs::write(
        yard.repo.parent().unwrap().join("bin/npm"),
        "#!/bin/sh\necho no; exit 3\n",
    )
    .unwrap();
    let npm = yard.repo.parent().unwrap().join("bin/npm");
    fs::set_permissions(&npm, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(yard.tree.join("package-lock.json"), "{}").unwrap();
    let launch = yard.launch_in(shell.to_str().unwrap(), None).await;
    let installed = launch.setups.install_safely(&git(), of, &base).await;
    let installed = installed.unwrap().unwrap();
    assert!(!installed.ok);
    assert_eq!(installed.printed.trim(), "no");
}
