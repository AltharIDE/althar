//! A repository made by the steps a vector gives (`makeRepository`, packages/runtime/tests/support/sessionSeeds.ts), the
//! same commits each time.

use std::path::Path;
use std::process::Command;

use althar_record::json::Json;

use super::support::home::{Home, list, text};

/// Who commits, and when, so a commit is the same wherever it is made.
const COMMITS: [(&str, &str); 8] = [
    ("GIT_AUTHOR_NAME", "Someone"),
    ("GIT_AUTHOR_EMAIL", "someone@example.com"),
    ("GIT_AUTHOR_DATE", "2026-11-01T09:00:00Z"),
    ("GIT_COMMITTER_NAME", "Someone"),
    ("GIT_COMMITTER_EMAIL", "someone@example.com"),
    ("GIT_COMMITTER_DATE", "2026-11-01T09:00:00Z"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
];

pub fn run_git(folder: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    let ran = git
        .args(args)
        .current_dir(folder)
        .envs(COMMITS)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{args:?}: {ran:?}");
    String::from_utf8(ran.stdout).unwrap().trim().to_owned()
}

/// A link; only cases read on a Unix make one.
fn link(to: &str, path: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, path).unwrap();
    #[cfg(not(unix))]
    panic!("no link is made to {to} at {} here", path.display());
}

pub fn make(folder: &Path, steps: &Json) {
    std::fs::create_dir_all(folder).unwrap();
    for step in list(Some(steps)) {
        let step: Vec<&str> = list(Some(step)).iter().map(text).collect();
        if step[0] == "git" {
            run_git(folder, &step[1..]);
            continue;
        }
        let path = folder.join(step[1]);
        if step[0] == "remove" {
            let gone = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            gone.unwrap();
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        if step[0] == "link" {
            link(step[2], &path);
            continue;
        }
        if step[0] == "sized" {
            let sized = std::fs::File::create(path).unwrap();
            sized.set_len(step[2].parse().unwrap()).unwrap();
            continue;
        }
        std::fs::write(path, step[2]).unwrap();
    }
}

/// The repositories a case gives, each by its folder in the case's.
pub fn make_all(home: &Home, input: &Json) {
    let placed = home.placed(input);
    for (name, steps) in placed
        .get("repositories")
        .and_then(Json::fields)
        .unwrap_or_default()
    {
        make(&home.folder.join(name), steps);
    }
}
