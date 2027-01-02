//! An agent's sign-in on a worker (apps/host/src/setup/workerSetup.ts), as on a workspace: its steps said, a pasted code read
//! from what the window writes; checked again once it ends.

use std::sync::Arc;

use althar_agents::registry::SignInWay;
use althar_agents::sign_in::{SignInEvent, SignInOptions, SignIns};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, BufReader};

use super::agents::terminal_login;
use super::{Failed, Line, Worker};

fn unknown() -> Failed {
    Failed::new("UnknownAgent", "This worker has no such agent.")
}

impl Worker {
    pub(super) async fn sign_in(&self, id: &str, by_device: bool) -> Result<(), Failed> {
        let find = || self.agents().into_iter().find(|one| one.id() == id);
        // Its own program first, where the worker hasn't it yet.
        self.bring_agent(&find().ok_or_else(unknown)?).await?;
        let agent = find().ok_or_else(unknown)?.agent;
        let way = match by_device {
            true => SignInWay::Device,
            false => SignInWay::Browser,
        };
        let out = self.out.clone();
        let options = SignInOptions {
            // The window opens what it would have opened: this worker has no browser.
            open: Some(Arc::new(move |url: &str| {
                let line = Line::step("sign-in").with("kind", "open");
                out.line(line.with("url", url));
            })),
            ..SignInOptions::new(way)
        };
        let sign_ins = SignIns::new(&self.processes, self.spawner.clone());
        let started = sign_ins.start(&agent, options, None);
        let started = started.map_err(|error| Failed::new("Failed", error.to_string()))?;
        match started {
            None => {
                // Its sign-in is its own command, in a terminal on the worker: what to run there, as it would be typed. The
                // window gives it with the SSH address it reaches the worker by, and checks again once it is run.
                let line = Line::step("sign-in");
                self.out.line(match terminal_login(&agent) {
                    Some(command) => line.with("kind", "terminal").with("command", command),
                    None => line.with("kind", "failed").with(
                        "message",
                        "This agent doesn’t sign in that way on a worker.",
                    ),
                });
            }
            Some((flow, mut events)) => {
                let mut lines = BufReader::new(tokio::io::stdin()).lines();
                loop {
                    let line = tokio::select! {
                        event = events.recv() => {
                            let Some(event) = event else { break };
                            self.say_sign_in(&event);
                            if matches!(event, SignInEvent::Done { .. } | SignInEvent::Failed { .. }) {
                                break;
                            }
                            continue;
                        }
                        line = lines.next_line() => line,
                    };
                    let Ok(Some(line)) = line else {
                        flow.cancel();
                        break;
                    };
                    // What isn't a message for it is nothing.
                    let message: Value = serde_json::from_str(&line).unwrap_or_default();
                    if let Some(code) = message["paste"].as_str() {
                        flow.paste(code);
                    }
                    if message["cancel"] == true {
                        flow.cancel();
                        break;
                    }
                }
            }
        }
        sign_ins.close().await;
        self.list_agents().await?;
        // Signed in: started once, which also says its models there.
        let _ = self.check(&[]).await;
        Ok(())
    }

    fn say_sign_in(&self, event: &SignInEvent) {
        let said = serde_json::to_value(event).unwrap_or_default();
        let fields = said.as_object().into_iter().flatten();
        let line = Line::step("sign-in").with("kind", &said["kind"]);
        let fields = fields.filter(|(name, _)| *name != "kind");
        self.out
            .line(fields.fold(line, |line, (name, value)| line.with(name, value)));
    }
}
