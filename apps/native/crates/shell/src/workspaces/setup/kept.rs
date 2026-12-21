//! What a setup keeps across a restart of Althar, as `setup.ts` keeps it in the profile's `home-setup.json`: where it is,
//! how far it got, and what it learnt on the way. Reading it back opens the app on a setup stopped where the last run left it;
//! writing it is queued behind everything written before, on a thread of its own, so no press waits on a file.
//!
//! The file's shape is Electron's: camelCase, and an identity saved before workspaces were called so, with its workspace's
//! id as `homeId`, is read as it is now.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use althar_client::elsewhere::model::{SetupIdentity, SetupPhase, SetupTarget, WorkspaceSetup};
use althar_words::words;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::system::SetupSystem;

/// What a setup keeps across a restart of Althar: where, how far, and what it learnt on the way.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    target: SetupTarget,
    at: usize,
    made_user: bool,
    upload: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    linger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    systemd: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<SetupIdentity>,
}

/// The text a setup is kept as; empty for none.
pub fn text_of(setup: Option<&WorkspaceSetup>) -> String {
    let Some(setup) = setup else {
        return String::new();
    };
    serde_json::to_string(&Saved {
        target: setup.target.clone(),
        at: setup.at,
        made_user: setup.made_user,
        upload: setup.upload,
        linger: setup.linger.clone(),
        systemd: setup.systemd,
        version: setup.version.clone(),
        identity: setup.identity.clone(),
    })
    .unwrap_or_default()
}

/// The setup a saved text stands for, stopped where it was, saying Althar quit partway; none where it isn't one.
pub fn setup_of(text: &str) -> Option<WorkspaceSetup> {
    let mut value: Value = serde_json::from_str(text).ok()?;
    // One saved before workspaces were called so names its workspace's id `homeId`.
    if let Some(identity) = value.get_mut("identity").and_then(Value::as_object_mut)
        && let Some(home) = identity
            .get("homeId")
            .filter(|home| home.is_string())
            .cloned()
    {
        identity.remove("homeId");
        identity.insert("workspaceId".to_owned(), home);
    }
    let saved: Saved = serde_json::from_value(value).ok()?;
    let said = &words().main.app.setup;
    let quit = if saved.target.is_wsl() {
        said.wsl.quit_partway
    } else {
        said.quit_partway
    };
    Some(WorkspaceSetup {
        target: saved.target,
        phase: SetupPhase::Stopped,
        at: saved.at,
        progress: None,
        upload: saved.upload,
        host_key: None,
        problem: None,
        facts: None,
        made_user: saved.made_user,
        linger: saved.linger,
        systemd: saved.systemd,
        version: saved.version,
        identity: saved.identity,
        log: vec![quit.to_owned()],
    })
}

enum Job {
    Write(String),
    Flush(Sender<()>),
}

/// The file's writes, one after another on a thread of its own.
pub struct Writes {
    jobs: Sender<Job>,
}

impl Writes {
    pub fn new(system: Arc<dyn SetupSystem>, path: PathBuf) -> Writes {
        let (jobs, work) = channel::<Job>();
        std::thread::spawn(move || {
            for job in work {
                match job {
                    // A write that fails is let go, as the TS does: the next change writes again.
                    Job::Write(text) => {
                        let _ =
                            system.write_file(&path, (!text.is_empty()).then_some(text.as_str()));
                    }
                    Job::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        Writes { jobs }
    }

    /// Queues the file's next text: empty takes it away.
    pub fn write(&self, text: String) {
        let _ = self.jobs.send(Job::Write(text));
    }

    /// Waits until everything queued before it is written.
    pub fn flush(&self) {
        let (done, wait) = channel();
        if self.jobs.send(Job::Flush(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}
