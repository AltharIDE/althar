//! What a packaged Althar carries beside its program (apps/native/scripts/package lays it out): the runtime and the
//! Node it runs on, dictation's and the computer's processes, the packages they load, and what web content injects. On
//! Linux and Windows they are in `resources` beside the program; on a Mac in the bundle's `Contents/Resources`.
//!
//! A packaged app runs what it carries, whatever the environment names: an agent, or a terminal of Althar's, has
//! `ALTHAR_NODE` in its environment, and an Althar opened from there must not run on another's Node or bundle.

use std::path::{Path, PathBuf};

/// The runtime's bundle in the resources: a folder with one, or with the [`PROGRAM`] in its place, is a packaged app's.
const RUNTIME: &str = "runtime/runtime.js";
/// The runtime in Rust, beside where the bundle is or would be: what runs in its place is told the same folder, which the
/// agents' adapters are found from.
const PROGRAM: &str = if cfg!(windows) {
    "runtime/althar-runtime.exe"
} else {
    "runtime/althar-runtime"
};
/// The Node in the resources, as Electron's package keeps it (`NODE_IN_APP`).
const NODE: &str = if cfg!(windows) {
    "node/bin/node.exe"
} else {
    "node/bin/node"
};

/// The resources of the app whose program is in `folder`; none where it is a build from source.
fn beside(folder: &Path) -> Option<PathBuf> {
    [folder.join("resources"), folder.join("../Resources")]
        .into_iter()
        .find(|resources| {
            [RUNTIME, PROGRAM]
                .iter()
                .any(|it| resources.join(it).is_file())
        })
}

/// This app's resources; none in a build from source.
pub fn folder() -> Option<PathBuf> {
    beside(std::env::current_exe().ok()?.parent()?)
}

/// The runtime's bundle a packaged app carries.
pub fn runtime() -> Option<PathBuf> {
    Some(folder()?.join(RUNTIME))
}

/// The runtime in Rust a packaged app carries, beside the bundle or in its place (`scripts/package/runtimes.ts`).
pub fn program() -> Option<PathBuf> {
    Some(folder()?.join(PROGRAM)).filter(|program| program.is_file())
}

/// The runtime in Rust a packaged app runs: the one it carries where it has no bundle. One that carries both runs the
/// bundle until it is told otherwise.
pub fn program_alone() -> Option<PathBuf> {
    alone_in(&folder()?)
}

fn alone_in(resources: &Path) -> Option<PathBuf> {
    let program = resources.join(PROGRAM);
    (program.is_file() && !resources.join(RUNTIME).is_file()).then_some(program)
}

/// The Node a packaged app carries.
pub fn node() -> Option<PathBuf> {
    Some(folder()?.join(NODE))
}

/// The licences of what a packaged app is made with (`scripts/package/notices.ts` gathers them).
pub fn notices() -> Option<PathBuf> {
    Some(folder()?.join("THIRD-PARTY-NOTICES.txt"))
}

/// A resource of a packaged app, or, in a build from source, the desktop's build of it (`apps/desktop/dist`).
pub fn or_built(name: &str) -> PathBuf {
    match folder() {
        Some(resources) => resources.join(name),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../desktop/dist")
            .join(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn are_beside_the_program_or_in_a_macs_bundle_and_only_with_the_runtime_in_them() {
        let root = std::env::temp_dir().join(format!("althar-resources-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let linux = root.join("opt/Althar");
        std::fs::create_dir_all(linux.join("resources/node")).unwrap();
        assert_eq!(beside(&linux), None);
        std::fs::create_dir_all(linux.join("resources/runtime")).unwrap();
        std::fs::write(linux.join("resources/runtime/runtime.js"), "").unwrap();
        assert_eq!(beside(&linux), Some(linux.join("resources")));

        let mac = root.join("Althar.app/Contents");
        std::fs::create_dir_all(mac.join("MacOS")).unwrap();
        std::fs::create_dir_all(mac.join("Resources/runtime")).unwrap();
        std::fs::write(mac.join("Resources/runtime/runtime.js"), "").unwrap();
        assert_eq!(
            beside(&mac.join("MacOS")),
            Some(mac.join("MacOS").join("../Resources"))
        );

        // The runtime in Rust runs where it is alone, and makes a package of its folder.
        let resources = linux.join("resources");
        assert_eq!(alone_in(&resources), None);
        std::fs::write(resources.join(PROGRAM), "").unwrap();
        assert_eq!(alone_in(&resources), None);
        std::fs::remove_file(resources.join(RUNTIME)).unwrap();
        assert_eq!(alone_in(&resources), Some(resources.join(PROGRAM)));
        assert_eq!(beside(&linux), Some(resources));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_build_from_source_carries_none_and_takes_the_desktops() {
        assert_eq!(folder(), None);
        assert!(or_built("overlay/overlay.js").ends_with("desktop/dist/overlay/overlay.js"));
    }
}
