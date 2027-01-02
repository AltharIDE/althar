//! What the tests stand on: a computer of their own, and Althar's packages laid out in a folder.

use std::path::Path;

use althar_agents::registry::{Adapters, Agent, Registry, Sandbox};
use althar_agents::system::{Computer, Place, Variables};

/// A computer of a test's own.
pub fn computer(place: Place, env: Variables, home: &str) -> Computer {
    let env = match place {
        Place::Flatpak => env.with(&Variables::from_iter([("FLATPAK_ID", "org.althar.Althar")])),
        _ => env,
    };
    Computer {
        system: place.system(),
        arch: "x64".to_owned(),
        musl: false,
        env,
        home: home.to_owned(),
    }
}

/// The registry on a computer, with the adapters' packages found from `packages`.
pub fn registry(computer: Computer, packages: &Path, starts: bool) -> Registry {
    let adapters = Adapters::new("<node>", packages);
    Registry::with_sandbox(computer, adapters, Sandbox::found(starts)).expect("the registry")
}

/// Every agent, on a Linux computer.
pub fn agents() -> Vec<Agent> {
    let packages = packages();
    let computer = computer(Place::Linux, Variables::none(), "/home");
    registry(computer, packages.path(), false).agents().to_vec()
}

/// A folder with a package of each adapter that ships with Althar in it.
pub fn packages() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    for name in ["claude-agent-acp", "codex-acp"] {
        let package = folder
            .path()
            .join("node_modules/@agentclientprotocol")
            .join(name);
        std::fs::create_dir_all(&package).expect("a package's folder");
        std::fs::write(package.join("package.json"), "{}").expect("a manifest");
    }
    folder
}

/// A folder by its real path.
#[cfg(unix)]
pub fn real(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).expect("a real path")
}

/// Waits until `done` says so, looking every 10 ms, for up to `limit`; whether it did.
#[cfg(unix)]
pub async fn until(limit: std::time::Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = std::time::Instant::now() + limit;
    while std::time::Instant::now() < end {
        if done() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    done()
}

/// Where a test's processes start: on a registry of its own, in this process's environment.
#[cfg(unix)]
pub fn processes() -> althar_agents::processes::Processes {
    let clock = althar_kit::clock::SystemClock::shared();
    let background = althar_kit::background::Background::new(clock);
    althar_agents::processes::Processes::new(&background, Variables::of_this_process())
}

/// A folder with a program of this name, and an environment that finds it.
#[cfg(unix)]
pub fn program(name: &str, script: &str) -> (tempfile::TempDir, Variables) {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join(name);
    std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).expect("a program");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&file, mode).expect("one that runs");
    let path = format!("{}:/usr/bin:/bin", folder.path().display());
    let env = [
        ("PATH", path.as_str()),
        ("ALTHAR_TEST_PROVIDER_KEY", "not-for-an-agent"),
        ("CODEX_HOME", "/accounts/usual"),
    ];
    (folder, Variables::from_iter(env))
}
