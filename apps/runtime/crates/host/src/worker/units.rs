//! A worker's systemd units (apps/host/src/setup/workerSetup.ts), for its user: the worker itself, its check, started beside it
//! each time it starts, and its update, which the worker alone starts, as its workspace asks.

use std::path::{Path, PathBuf};

use super::{Failed, Line, Worker, made_folder};
use crate::config::error::HostError;
use althar_kit::files::write_private;

pub(super) const SERVICE: &str = "althar-worker.service";
const CHECK_SERVICE: &str = "althar-worker-check.service";
const UPDATE_SERVICE: &str = "althar-worker-update.service";
/// The hourly timer releases before this one updated on: removed where it's still there.
const OLD_TIMER: &str = "althar-worker-update.timer";

impl Worker {
    /// How the release the worker runs runs its worker's setup commands: a worker's own release by its own entry; a workspace's,
    /// which workers were installed from before they had their own, as `althar-host worker …`.
    fn commands(&self) -> String {
        let current = self.current();
        let own = current.join("dist").join("althar-worker.js");
        let entry = match own.is_file() {
            true => own.to_string_lossy().into_owned(),
            false => {
                let whole = current.join("dist").join("althar-host.js");
                format!("{} worker", whole.display())
            }
        };
        let node = current.join("node").join("bin").join("node");
        format!("{} {entry}", node.display())
    }

    /// Its units' files, for the release `current` points at.
    pub(super) fn write_units(&self) -> Result<(), Failed> {
        made_folder(&self.units)?;
        let commands = self.commands();
        let serve = self.current().join("althar-worker");
        let (serve, folder) = (serve.display(), self.folder.display());
        let once = |what: &str, command: &str| {
            format!(
                "[Unit]\nDescription=Althar worker {what}\n\n[Service]\nType=oneshot\nExecStart={commands} {command}\n"
            )
        };
        let units = [
            // Each time it starts, its check runs again beside it: what an administrator let since is said to the workspace
            // within seconds.
            (
                SERVICE,
                format!(
                    "[Unit]
Description=Althar worker
Wants=network-online.target
After=network-online.target

[Service]
ExecStart={serve} serve {folder}
ExecStartPost=-systemctl --user --no-block start {CHECK_SERVICE}
Restart=always
RestartSec=5
UMask=0077

[Install]
WantedBy=default.target
"
                ),
            ),
            (CHECK_SERVICE, once("check", "check")),
            (UPDATE_SERVICE, once("update", "update")),
        ];
        for (name, unit) in units {
            write_private(&self.units.join(name), unit.as_bytes()).map_err(HostError::from)?;
        }
        Ok(())
    }

    /// The hourly timer, stopped and gone: the worker's workspace brings it to its own release as it connects now.
    pub(super) async fn drop_timer(&self) {
        let timer = self.units.join(OLD_TIMER);
        if !timer.exists() {
            return;
        }
        let _ = self.systemctl(&["disable", "--now", OLD_TIMER]).await;
        let _ = std::fs::remove_file(timer);
        let _ = self.systemctl(&["daemon-reload"]).await;
    }

    /// Points `current` at a release: a link made beside it and renamed over it.
    pub(super) fn point_at(&self, release: &Path) -> Result<(), Failed> {
        let link = self
            .program
            .join(format!(".current-{}", std::process::id()));
        let _ = std::fs::remove_file(&link);
        made_link(release, &link)?;
        Ok(std::fs::rename(&link, self.current())?)
    }

    /// What the release this runs from ships for its agents' sandbox: its own `tools/bin`; from a release before workers had
    /// their own, bubblewrap and ripgrep beside Codex's program.
    fn shipped_sandbox(&self) -> [(&'static str, Option<PathBuf>); 3] {
        let tools = self.running.join("tools").join("bin");
        // Codex's program is <vendor>/<target>/bin/codex; its bubblewrap and ripgrep sit beside that folder.
        let codex = self.registry().get("codex");
        let codex = codex.and_then(|codex| codex.bundled());
        let beside = codex.as_deref().and_then(|codex| codex.parent()?.parent());
        let own = |name: &str, folder: &str| {
            let own = tools.join(name);
            match own.exists() {
                true => Some(own),
                false => Some(beside?.join(folder).join(name)),
            }
        };
        [
            ("bwrap", own("bwrap", "codex-resources")),
            ("rg", own("rg", "codex-path")),
            ("socat", Some(tools.join("socat"))),
        ]
    }

    /// Links what the release ships for its agents' sandbox into the worker's `bin`, through `current`, so the links hold across
    /// an update. What the release doesn't carry is left out, and the check says so.
    pub(super) fn link_shipped(&self) -> Result<(), Failed> {
        let bin = self.folder.join("bin");
        made_folder(&bin)?;
        let running = std::fs::canonicalize(&self.running)?;
        for (name, program) in self.shipped_sandbox() {
            let link = bin.join(name);
            let at = program.map(|program| {
                let program = std::fs::canonicalize(&program).unwrap_or(program);
                match program.strip_prefix(&running) {
                    Ok(rest) => self.current().join(rest),
                    Err(_) => program,
                }
            });
            let at = at.filter(|at| {
                althar_agents::programs::installs::is_executable(&at.to_string_lossy())
            });
            let Some(at) = at else {
                let _ = std::fs::remove_file(link);
                continue;
            };
            let next = bin.join(format!(".{name}-{}", std::process::id()));
            let _ = std::fs::remove_file(&next);
            made_link(&at, &next)?;
            std::fs::rename(next, link)?;
        }
        Ok(())
    }

    pub(super) fn is_setting_up(&self, step: &str) {
        self.out.line(Line::state(step, "started"));
    }
}

#[cfg(unix)]
fn made_link(to: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(to, link)
}

#[cfg(not(unix))]
fn made_link(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
