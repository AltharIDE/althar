//! Starting the runtime's process: the Node it runs on, its bundle, the environment Electron's main gives it today
//! (docs/plans/native/main.md, 1.2), and its end of the control channel on fd 3.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Command, Stdio};

use super::RuntimeOptions;

/// The descriptor the runtime finds its end of the control channel on, after stdin, stdout and stderr
/// (apps/desktop/src/runtime/parent/pipeParent.ts).
#[cfg(unix)]
pub const CONTROL_FD: i32 = 3;

/// What Node is called, on the PATH.
const NODE: &str = if cfg!(windows) { "node.exe" } else { "node" };

/// The Node the runtime runs on, and its agents' adapters with it: the one named, else `ALTHAR_NODE`, which a packaged
/// app sets to the Node it ships, else, in development, `node` on the PATH.
pub fn find_node(named: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(named) = named {
        return Ok(named.to_owned());
    }
    if let Some(node) = std::env::var_os("ALTHAR_NODE").filter(|node| !node.is_empty()) {
        return Ok(PathBuf::from(node));
    }
    std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join(NODE))
        .find(|node| node.is_file())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no Node to run Althar's runtime on: set ALTHAR_NODE",
            )
        })
}

/// The runtime's bundle (`dist/runtime/runtime.js`, built by apps/desktop's `vite.node.config.ts`): the one named, else
/// `ALTHAR_RUNTIME`, else where a packaged app keeps it beside its binary, else, in development, the desktop's build in
/// this repository.
pub fn find_bundle(named: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(named) = named {
        return Ok(named.to_owned());
    }
    if let Some(bundle) = std::env::var_os("ALTHAR_RUNTIME").filter(|bundle| !bundle.is_empty()) {
        return Ok(PathBuf::from(bundle));
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_owned));
    let packaged = beside.into_iter().flat_map(|folder| {
        [
            folder.join("resources/runtime/runtime.js"),
            folder.join("../Resources/runtime/runtime.js"),
        ]
    });
    let repository =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../desktop/dist/runtime/runtime.js");
    packaged
        .chain([repository])
        .find(|bundle| bundle.is_file())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no runtime bundle: build apps/desktop, or set ALTHAR_RUNTIME",
            )
        })
}

/// The environment the runtime is given beside the app's own, as Electron's main gives it.
pub fn environment(options: &RuntimeOptions, node: &Path) -> Vec<(OsString, OsString)> {
    let path = |path: &Path| path.as_os_str().to_owned();
    let mut env = vec![
        ("ALTHAR_PROFILE".into(), path(&options.profile)),
        // Where new tasks' folders go: the default, and the folder the person chose, which the runtime checks as each is made.
        ("ALTHAR_WORKTREES".into(), path(&options.worktrees)),
        (
            "ALTHAR_CHOSEN_WORKTREES".into(),
            options
                .chosen_worktrees
                .as_deref()
                .map(path)
                .unwrap_or_default(),
        ),
        (
            "ALTHAR_APP_VERSION".into(),
            options.app_version.clone().into(),
        ),
        ("ALTHAR_LOCALE_IN_USE".into(), options.locale.clone().into()),
        ("ALTHAR_LOGS".into(), path(&options.logs)),
        ("ALTHAR_COMPILE_CACHE".into(), path(&options.compile_cache)),
        // The runtime logs when its thread ran late, packaged or not, so a slowness someone reports has its evidence.
        ("ALTHAR_LAG_LOG".into(), "1".into()),
        // Said either way, so nothing inherited turns the person's account on.
        (
            "ALTHAR_ACCOUNTS".into(),
            if options.accounts { "1" } else { "0" }.into(),
        ),
        // The Node the agents' adapters run on: the runtime's own.
        ("ALTHAR_NODE".into(), path(node)),
    ];
    env.extend(options.env.iter().cloned());
    env
}

/// Starts the runtime: Node, trusting the certificates the system does, as Chromium's network did; its stdout and
/// stderr piped, for runtime.log; `control` as its fd 3. Nothing may steer it through `NODE_OPTIONS` (ADR-033).
#[cfg(unix)]
pub fn spawn(
    options: &RuntimeOptions,
    node: &Path,
    bundle: &Path,
    control: std::os::unix::net::UnixStream,
) -> io::Result<Child> {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::process::CommandExt as _;

    // Moved above the descriptors the child's stdio and fd 3 take, so setting those up never overwrites it first; still
    // closed on exec, so only the copy made on fd 3 crosses.
    let moved = unsafe { libc::fcntl(control.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) };
    if moved < 0 {
        return Err(io::Error::last_os_error());
    }
    let control = unsafe { OwnedFd::from_raw_fd(moved) };
    let raw = control.as_raw_fd();
    let mut command = Command::new(node);
    command
        .arg("--use-system-ca")
        .arg(bundle)
        .env_remove("NODE_OPTIONS")
        .envs(environment(options, node))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Between fork and exec, so only what is safe there: dup2 gives fd 3 a copy that stays open across exec.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(raw, CONTROL_FD) < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let child = command.spawn();
    // The app's copy goes at once: the runtime then holds the only one, and the channel ends when it does.
    drop(control);
    child
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> RuntimeOptions {
        RuntimeOptions {
            node: None,
            bundle: None,
            profile: "/p".into(),
            worktrees: "/w".into(),
            chosen_worktrees: None,
            logs: "/l".into(),
            compile_cache: "/c".into(),
            app_version: "0.12.0".into(),
            locale: "en".into(),
            accounts: false,
            env: vec![("ALTHAR_FAKE_AGENTS".into(), "1".into())],
        }
    }

    #[test]
    fn gives_the_runtime_what_electrons_main_gives_it() {
        let env = environment(&options(), Path::new("/n/node"));
        let said = |name: &str| {
            env.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_str().unwrap().to_owned())
        };
        assert_eq!(said("ALTHAR_PROFILE").as_deref(), Some("/p"));
        assert_eq!(said("ALTHAR_WORKTREES").as_deref(), Some("/w"));
        assert_eq!(said("ALTHAR_CHOSEN_WORKTREES").as_deref(), Some(""));
        assert_eq!(said("ALTHAR_APP_VERSION").as_deref(), Some("0.12.0"));
        assert_eq!(said("ALTHAR_LOCALE_IN_USE").as_deref(), Some("en"));
        assert_eq!(said("ALTHAR_LOGS").as_deref(), Some("/l"));
        assert_eq!(said("ALTHAR_COMPILE_CACHE").as_deref(), Some("/c"));
        assert_eq!(said("ALTHAR_LAG_LOG").as_deref(), Some("1"));
        assert_eq!(said("ALTHAR_ACCOUNTS").as_deref(), Some("0"));
        assert_eq!(said("ALTHAR_NODE").as_deref(), Some("/n/node"));
        assert_eq!(said("ALTHAR_FAKE_AGENTS").as_deref(), Some("1"));
    }

    #[test]
    fn takes_the_node_and_bundle_named_before_any_other() {
        assert_eq!(
            find_node(Some(Path::new("/n/node"))).unwrap(),
            PathBuf::from("/n/node")
        );
        assert_eq!(
            find_bundle(Some(Path::new("/b/runtime.js"))).unwrap(),
            PathBuf::from("/b/runtime.js")
        );
    }
}
