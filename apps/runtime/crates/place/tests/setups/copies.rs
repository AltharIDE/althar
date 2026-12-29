//! What a setup takes from the person's checkout: nothing of theirs is written over or through, nor half of it left.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

use serde_json::json;

use crate::yard::{TASK, Yard, put, text};

fn mode(at: &Path) -> u32 {
    fs::metadata(at).unwrap().permissions().mode() & 0o777
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn copies_stay_inside_the_checkout_and_the_folder_and_go_over_nothing() {
    let yard = Yard::new();
    let outside = yard.home.root().join("outside");
    put(&outside.join("secret"), "the person’s\n");
    put(&yard.repo.join("config/a"), "a\n");
    put(&yard.repo.join("linked/a"), "a\n");
    put(&yard.repo.join("mine"), "the checkout’s\n");
    symlink(outside.join("secret"), yard.repo.join("leads-out")).unwrap();
    // Links a commit made in the task's folder, and a file the task has.
    symlink(&outside, yard.tree.join("linked")).unwrap();
    symlink(outside.join("made"), yard.tree.join("config")).unwrap();
    put(&yard.tree.join("mine"), "the task’s\n");
    yard.recorded(
        &["config", "linked/a", "leads-out", "mine", "gone"],
        &[],
        &[],
    );
    yard.launch().await.setups.ready(TASK).await;
    let kept = yard.kept();
    let said = "Not copied, as it leads outside the task's folder: config
Not copied, as it leads outside the task's folder: linked/a
Not copied, as it leads outside the checkout: leads-out
Already there: mine
Not in the checkout: gone";
    assert_eq!(kept["last"], said);
    assert_eq!(
        kept["missing"],
        json!(["config", "linked/a", "leads-out", "gone"])
    );
    assert_eq!(text(&yard.tree.join("mine")), "the task’s\n");
    let left: Vec<_> = fs::read_dir(&outside)
        .unwrap()
        .flatten()
        .map(|one| one.file_name())
        .collect();
    assert_eq!(left, ["secret"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_comes_whole_with_its_modes_and_links_or_not_at_all() {
    let yard = Yard::new();
    let data = yard.repo.join("data");
    put(&data.join("deep/run.sh"), "echo\n");
    fs::set_permissions(data.join("deep/run.sh"), PermissionsExt::from_mode(0o750)).unwrap();
    symlink("deep/run.sh", data.join("run")).unwrap();
    symlink("/nowhere/at/all", data.join("away")).unwrap();
    // Nothing may be written in it, once it is there.
    put(&data.join("sealed/one"), "one\n");
    fs::set_permissions(data.join("sealed"), PermissionsExt::from_mode(0o555)).unwrap();
    put(&yard.repo.join("busy/a"), "a\n");
    put(&yard.tree.join("kept/there"), "there\n");
    put(&yard.repo.join("kept/more/a"), "a\n");
    for pipe in ["busy/pipe", "kept/more/pipe"] {
        let made = Command::new("mkfifo").arg(yard.repo.join(pipe)).status();
        assert!(made.unwrap().success());
    }
    yard.recorded(&["data", "busy", "kept/more"], &[], &[]);
    yard.launch().await.setups.ready(TASK).await;
    let came = yard.tree.join("data");
    assert_eq!(text(&came.join("deep/run.sh")), "echo\n");
    assert_eq!(mode(&came.join("deep/run.sh")), 0o750);
    assert_eq!(mode(&came.join("sealed")), 0o555);
    assert_eq!(text(&came.join("sealed/one")), "one\n");
    // A relative link leads where it did, in the checkout, as the TypeScript's copy has it.
    assert_eq!(
        fs::read_link(came.join("run")).unwrap(),
        data.join("deep/run.sh")
    );
    assert_eq!(
        fs::read_link(came.join("away")).unwrap(),
        Path::new("/nowhere/at/all")
    );
    // A pipe is never read: what holds one doesn't come, and only what was made for it goes.
    assert_eq!(yard.kept()["missing"], json!(["busy", "kept/more"]));
    assert!(!yard.tree.join("busy").exists());
    assert!(!yard.tree.join("kept/more").exists());
    assert_eq!(text(&yard.tree.join("kept/there")), "there\n");
    for sealed in [data.join("sealed"), came.join("sealed")] {
        fs::set_permissions(sealed, PermissionsExt::from_mode(0o755)).unwrap();
    }
}

/// Where the disk clones, they are there before the install; where it can't, nothing of them is left for it to find.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn installed_packages_come_whole_where_the_lockfile_is_the_same_or_not_at_all() {
    let commands = ["ls -A node_modules > found.txt 2>/dev/null; true"];
    for (ours, same) in [("one\n", true), ("two\n", false)] {
        let yard = Yard::new();
        for (path, text) in [
            ("bun.lock", "one\n"),
            ("package.json", "{}"),
            ("node_modules/left/index.js", "left\n"),
            ("node_modules/.bin/left", "left\n"),
        ] {
            put(&yard.repo.join(path), text);
        }
        put(&yard.tree.join("bun.lock"), ours);
        put(&yard.tree.join("package.json"), "{}");
        yard.recorded(&[], &commands, &[]);
        yard.launch().await.setups.ready(TASK).await;
        let found = text(&yard.tree.join("found.txt"));
        let cloned = yard.shown()[0].get("cloned").is_some();
        assert_eq!(found, if cloned { ".bin\nleft\n" } else { "" });
        assert!(same || !cloned);
        assert_eq!(yard.tree.join("node_modules").exists(), cloned);
    }
}
