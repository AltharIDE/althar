//! An agent's sign-in on a worker, as `workerSetup.ts`'s `signIn` and `signInAct` do it: `ssh.sh`'s `worker-sign-in`
//! over a connection of its own, whose input stays open for a code the person pastes back. One at a time: a new sign-in
//! ends the one before. What the connection says is told to the window as the sign-in's steps; the log has each step's kind
//! only, never a device code, a link, who signed in or a refusal's words, and a failure's words, cut as every line is.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use althar_client::elsewhere::model::WorkerSignInEvent;
use althar_contract::transport::ssh::quote;
use althar_words::words;
use serde_json::{Value, json};

use super::events::{agents_of, check_of, text_of};
use super::lines::{for_the_log, last_units, ssh_target_of, terminal_line};
use super::over::Over;
use super::system::{Child, Interactive};
use crate::workspaces::run::Cancel;
use crate::workspaces::setup::ssh::remote_args;
use crate::workspaces::setup::steps::{Event, worker_events_in};

/// What the person does to a sign-in that waits on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInAction {
    /// The code the provider's page gave, pasted back.
    Paste(String),
    Cancel,
}

/// What a sign-in is told to the window by: each step as it comes.
pub type Said = Arc<dyn Fn(WorkerSignInEvent) + Send + Sync>;

struct Going {
    id: u64,
    cancel: Cancel,
    child: Arc<dyn Child>,
}

/// The one sign-in going.
#[derive(Clone)]
pub struct SignIns {
    over: Over,
    interactive: Arc<dyn Interactive>,
    said: Said,
    going: Arc<Mutex<Option<Going>>>,
    count: Arc<AtomicU64>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl SignIns {
    pub fn new(over: Over, interactive: Arc<dyn Interactive>, said: Said) -> SignIns {
        SignIns {
            over,
            interactive,
            said,
            going: Arc::default(),
            count: Arc::default(),
        }
    }

    /// Starts an agent's sign-in on the worker at its SSH address, by the browser or a device code; it returns once the
    /// connection is open, and the sign-in's steps come through `said`.
    pub fn start(&self, ssh: &str, agent: &str, way: &str) -> Result<(), String> {
        if let Some(before) = lock(&self.going).take() {
            before.cancel.cancel("replaced");
        }
        let cancel = Cancel::new();
        let id = self.count.fetch_add(1, Ordering::SeqCst);
        // The script goes as the command, so the connection's input stays open for a code pasted back.
        let mut args = remote_args(&ssh_target_of(ssh), false)?;
        args.push(format!(
            "sh -c {} sh {}",
            quote(Over::script()),
            ["worker-sign-in", agent, way].map(quote).join(" ")
        ));
        self.over.log.info(
            "Worker sign-in started",
            vec![
                ("target", json!(ssh)),
                ("agent", json!(agent)),
                ("way", json!(way)),
            ],
        );
        let heard = Arc::new(Mutex::new((String::new(), String::new())));
        let stdout = {
            let (this, heard, ssh, agent) = (
                self.clone(),
                heard.clone(),
                ssh.to_owned(),
                agent.to_owned(),
            );
            Box::new(move |data: &str| {
                let lines = {
                    let mut heard = lock(&heard);
                    heard.0.push_str(data);
                    let mut lines: Vec<String> = heard.0.split('\n').map(str::to_owned).collect();
                    heard.0 = lines.pop().unwrap_or_default();
                    lines.join("\n")
                };
                for one in worker_events_in(&lines) {
                    this.hear(&ssh, &agent, &one);
                }
            })
        };
        // What SSH said, kept short, for the log should the connection fail; a code pasted back goes in, never out.
        let stderr = {
            let heard = heard.clone();
            Box::new(move |data: &str| {
                let mut heard = lock(&heard);
                let kept = last_units(&format!("{}{data}", heard.1), 8_000);
                heard.1 = kept;
            })
        };
        let exit = {
            let (this, heard, cancel, ssh, agent) = (
                self.clone(),
                heard,
                cancel.clone(),
                ssh.to_owned(),
                agent.to_owned(),
            );
            Box::new(move |code: Option<i32>| {
                {
                    let mut going = lock(&this.going);
                    if going.as_ref().is_some_and(|going| going.id == id) {
                        *going = None;
                    }
                }
                let aborted = cancel.is_cancelled();
                // It ended by itself: nothing is left for the watcher to stop.
                cancel.cancel("ended");
                if code == Some(255) && !aborted {
                    this.over.log.warn(
                        "Worker sign-in couldn’t reach the worker",
                        vec![
                            ("target", json!(ssh)),
                            ("agent", json!(agent)),
                            ("exit", json!(code)),
                            ("stderr", json!(for_the_log(&lock(&heard).1, 20))),
                        ],
                    );
                    (this.said)(WorkerSignInEvent::Failed {
                        message: words().main.app.worker_setup.sign_in_unreachable.to_owned(),
                    });
                }
            })
        };
        let child: Arc<dyn Child> = Arc::from(self.interactive.spawn(&args, stdout, stderr, exit)?);
        {
            let (cancel, child) = (cancel.clone(), child.clone());
            std::thread::spawn(move || {
                // Stopped as it is called off, and not once it ended by itself.
                while !cancel.wait(Duration::from_secs(3600)) {}
                if cancel.reason().as_deref() != Some("ended") {
                    child.kill();
                }
            });
        }
        *lock(&self.going) = Some(Going { id, cancel, child });
        Ok(())
    }

    /// One event of the connection, told to the window and, by its kind only, to the log.
    fn hear(&self, ssh: &str, agent: &str, one: &Event) {
        let log = &self.over.log;
        let said = &self.said;
        let kind = one.str("kind");
        if one.step() == "sign-in"
            && let Some(kind) = kind
        {
            // Its kind only: a device code, a link, who signed in and a refusal's words stay out of the log; a failure's words
            // go in, cut as every line is.
            if kind == "failed" {
                log.warn(
                    "Worker sign-in failed",
                    vec![
                        ("target", json!(ssh)),
                        ("agent", json!(agent)),
                        (
                            "message",
                            json!(for_the_log(text_of(one.0.get("message")), 3)),
                        ),
                    ],
                );
            } else {
                log.info(
                    "Worker sign-in",
                    vec![
                        ("target", json!(ssh)),
                        ("agent", json!(agent)),
                        ("kind", json!(kind)),
                    ],
                );
            }
            // Its own command, to run on the worker: given as the line that reaches it over this SSH address.
            if kind == "terminal"
                && let Some(command) = one.str("command")
            {
                said(WorkerSignInEvent::Terminal {
                    command: terminal_line(ssh, command),
                });
            } else if let Ok(event) =
                serde_json::from_value::<WorkerSignInEvent>(Value::Object(one.0.clone()))
            {
                said(event);
            }
        } else if one.is("agents", "done") {
            said(WorkerSignInEvent::Agents {
                agents: agents_of(one.0.get("agents")),
            });
        } else if one.is("check", "done") {
            if let Some(check) = check_of(Some(one)) {
                said(WorkerSignInEvent::Checked { check });
            }
        } else if one.failed() {
            log.warn(
                "Worker sign-in failed",
                vec![
                    ("target", json!(ssh)),
                    ("agent", json!(agent)),
                    ("code", json!(text_of(one.0.get("code")))),
                    (
                        "message",
                        json!(for_the_log(text_of(one.0.get("message")), 3)),
                    ),
                ],
            );
            said(WorkerSignInEvent::Failed {
                message: one.str("message").map_or_else(
                    || words().main.app.worker_setup.sign_in_stopped.to_owned(),
                    str::to_owned,
                ),
            });
        }
    }

    /// What the person does to the sign-in going: a code pasted back, or the sign-in given up.
    pub fn act(&self, action: SignInAction) {
        match action {
            SignInAction::Cancel => {
                let ending = lock(&self.going).take();
                if let Some(ending) = ending {
                    ending.child.write(&json!({ "cancel": true }).to_string());
                    // Its moment to say it stopped, then the connection goes.
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(2));
                        ending.cancel.cancel("cancelled");
                    });
                }
            }
            SignInAction::Paste(paste) => {
                if let Some(going) = lock(&self.going).as_ref() {
                    going.child.write(&json!({ "paste": paste }).to_string());
                }
            }
        }
    }

    /// Ends the sign-in going, with the connection.
    pub fn stop(&self) {
        if let Some(going) = lock(&self.going).take() {
            going.cancel.cancel("stopped");
        }
    }
}
