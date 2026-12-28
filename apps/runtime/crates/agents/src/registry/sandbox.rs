//! Whether Claude Code's own sandbox can start on this computer: macOS's own, or bubblewrap and socat on Linux, outside a
//! Flatpak (no nested user namespaces there), where bubblewrap starts a namespace, as some distributions keep
//! unprivileged user namespaces off. Not yet on Windows, where Althar hasn't tried it.

use std::time::Duration;

use althar_kit::machine::spawner::{Command, Spawner};
use tokio::sync::OnceCell;

use crate::paths::join;
use crate::system::{Computer, System};

/// How long bubblewrap is given.
const TRIED_FOR: Duration = Duration::from_secs(5);

/// What is known of the sandbox without trying it: nothing where bubblewrap and socat are there to try.
fn untried(computer: &Computer, exists: &dyn Fn(&str) -> bool) -> Option<bool> {
    match computer.system {
        System::MacOs => return Some(exists("/usr/bin/sandbox-exec")),
        System::Linux if computer.flatpak().is_none() => {}
        _ => return Some(false),
    }
    let path = computer.env.get("PATH").unwrap_or_default();
    let on_path = |name: &str| {
        path.split(':')
            .any(|folder| !folder.is_empty() && exists(&join(System::Linux, &[folder, name])))
    };
    if on_path("bwrap") && on_path("socat") {
        None
    } else {
        Some(false)
    }
}

/// Whether it can start, worked out once a launch: the app asks as its runtime starts, and a session waits for it where
/// it isn't in yet. On Linux it starts bubblewrap, which can take seconds on a busy computer.
#[derive(Debug, Default)]
pub struct Sandbox {
    starts: OnceCell<bool>,
}

impl Sandbox {
    /// What has been found, or is known here without trying.
    pub fn known(&self, computer: &Computer) -> Option<bool> {
        let exists = |path: &str| std::path::Path::new(path).exists();
        self.starts
            .get()
            .copied()
            .or_else(|| untried(computer, &exists))
    }

    /// Finds out whether it can start, trying bubblewrap (`tried`, what it is asked to do) where only that says.
    pub async fn probe(
        &self,
        computer: &Computer,
        tried: &[String],
        spawner: &dyn Spawner,
    ) -> bool {
        let work = async {
            if let Some(known) = self.known(computer) {
                return known;
            }
            let mut command = Command::new("bwrap").args(tried).with_env_of_this_process();
            command.detached = true;
            let started = spawner.start(command);
            let stopper = started.stopper();
            match tokio::time::timeout(TRIED_FOR, started.ended()).await {
                Ok(ended) => ended.error.is_none() && ended.code == Some(0),
                Err(_) => {
                    stopper.stop();
                    false
                }
            }
        };
        *self.starts.get_or_init(|| work).await
    }

    /// What a test, or a worker that has tried itself, says it is.
    pub fn found(starts: bool) -> Self {
        Self {
            starts: OnceCell::new_with(Some(starts)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Variables;

    fn on(system: System, env: &[(&str, &str)]) -> Computer {
        Computer {
            system,
            arch: "x64".to_owned(),
            musl: false,
            env: env.iter().copied().collect::<Variables>(),
            home: "/h".to_owned(),
        }
    }

    #[test]
    fn is_known_untried_but_where_bubblewrap_and_socat_are() {
        let has = |all: &'static [&'static str]| move |path: &str| all.contains(&path);
        let mac = on(System::MacOs, &[]);
        assert_eq!(untried(&mac, &has(&["/usr/bin/sandbox-exec"])), Some(true));
        assert_eq!(untried(&mac, &has(&[])), Some(false));
        assert_eq!(untried(&on(System::Windows, &[]), &|_| true), Some(false));
        let linux = on(System::Linux, &[("PATH", ":/a:/b")]);
        assert_eq!(untried(&linux, &has(&["/a/bwrap", "/b/socat"])), None);
        assert_eq!(untried(&linux, &has(&["/a/bwrap"])), Some(false));
        assert_eq!(untried(&on(System::Linux, &[]), &|_| true), Some(false));
        let flatpak = on(System::Linux, &[("PATH", "/a"), ("FLATPAK_ID", "")]);
        assert_eq!(untried(&flatpak, &|_| true), Some(false));
    }
}
