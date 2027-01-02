//! WSL as it really is: a distribution on this PC, reached through wsl.exe as a workspace there is. Every other test of it
//! stands wsl.exe and the registry in; this one asks them. It needs Windows and a distribution, named in
//! `ALTHAR_WSL_DISTRO`, which it only reads and runs commands in (a file goes in its /tmp, and a sleep keeps it running
//! a moment), so it runs only when asked:
//!
//! ```sh
//! ALTHAR_WSL_DISTRO=Ubuntu-24.04 cargo test --release -p althar-shell --test wsl_live -- --ignored --nocapture
//! ```

#![cfg(windows)]

use std::collections::HashMap;
use std::time::Duration;

use althar_contract::transport::wsl::{WslTarget, wsl_environment, wsl_program};
use althar_shell::workspaces::run::{Cancel, Ran, RunOptions, run_program};
use althar_shell::workspaces::wsl::distros::{look_at_wsl, native_run};
use althar_shell::workspaces::wsl::keeper::{WslKeepers, native_keeper};
use althar_shell::workspaces::wsl::wsl_setup::{Piped, wsl_bootstrap, wsl_copy_in, wsl_login};

fn environment() -> HashMap<String, String> {
    std::env::vars().collect()
}

/// wsl.exe with these arguments, and this on its stdin, as setup runs it.
fn wsl(args: &[String], input: Option<&str>) -> Ran {
    let mut options = RunOptions::new(Cancel::new(), Duration::from_secs(120));
    options.environment = Some(wsl_environment(&environment()));
    options.input = input.map(str::to_owned);
    run_program(&wsl_program(None, &environment()), args, options)
}

fn went(ran: &Ran, what: &str) -> String {
    assert_eq!(ran.code, Some(0), "{what}: {}\n{}", ran.stdout, ran.stderr);
    ran.stdout.clone()
}

#[test]
#[ignore = "needs a WSL distribution on this PC, named in ALTHAR_WSL_DISTRO"]
fn reads_a_distribution_runs_the_bootstrap_in_it_copies_a_file_in_and_keeps_it_running() {
    let distro = std::env::var("ALTHAR_WSL_DISTRO").expect("ALTHAR_WSL_DISTRO names one");
    let target = WslTarget {
        distro: distro.clone(),
        user: None,
    };
    let look = || look_at_wsl(&native_run, &Cancel::new(), &environment(), true);

    // Listed out of the registry, as the window offers it.
    let seen = look();
    println!("WSL: {seen:?}");
    assert!(seen.installed);
    let one = seen
        .distros
        .iter()
        .find(|one| one.name == distro)
        .expect("the distribution is listed");
    assert!(matches!(one.version, 1 | 2));

    // Who it runs as: a login and its uid, a line each.
    let said = went(&wsl(&wsl_login(&target).unwrap(), None), "its login");
    let mut lines = said.lines();
    let (login, uid) = (lines.next().unwrap(), lines.next().unwrap());
    println!("it runs as {login} ({uid})");
    assert!(uid.trim().parse::<u32>().is_ok(), "{said}");

    // The bootstrap asked how its setup stands, piped to its sh: there is none, which it says in a line of its protocol.
    let Piped { args, input } = wsl_bootstrap(&target, "status", &[]).unwrap();
    let looked = wsl(&args, Some(&input));
    println!(
        "the bootstrap said, with {:?}: {}",
        looked.code, looked.stdout
    );
    let events: Vec<serde_json::Value> = looked
        .stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line of the bootstrap's protocol"))
        .collect();
    assert!(!events.is_empty(), "{}", looked.stderr);
    assert!(events.iter().all(|event| event["protocol"] == 1));

    // A file of this PC's, copied in through /mnt, spaces and all.
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("from this PC.txt");
    std::fs::write(&file, "from Windows\n").unwrap();
    let to = format!("/tmp/althar-wsl-live-{}", std::process::id());
    let copy = wsl_copy_in(&target, &file.to_string_lossy(), &to).unwrap();
    went(&wsl(&copy, None), "copying in");
    let read = |script: &str| {
        let args = althar_contract::transport::wsl::wsl_command_arguments(
            &target,
            &["/bin/sh", "-c", script, "sh", &to],
            false,
        )
        .unwrap();
        went(&wsl(&args, None), script)
    };
    assert_eq!(read("cat -- \"$1\" && rm -- \"$1\""), "from Windows\n");

    // Kept running, and let go.
    let keepers = WslKeepers::new(native_keeper());
    keepers.keep(&distro);
    std::thread::sleep(Duration::from_secs(2));
    assert!(keepers.keeps(&distro));
    assert!(
        look()
            .distros
            .iter()
            .any(|one| one.name == distro && one.running)
    );
    keepers.release(&distro);
    assert!(!keepers.keeps(&distro));
}
