//! What the tests stand on: a computer of their own, and Althar's packages laid out in a folder.

use std::path::Path;

use althar_agents::registry::{Adapters, Registry, Sandbox};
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
pub fn real(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).expect("a real path")
}
