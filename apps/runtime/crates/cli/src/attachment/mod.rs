//! `althar inspect` and `althar attach` (apps/cli/src/attachment/attachment.ts): a terminal on a workspace already running,
//! which keeps its store and runs its agents, so this may come and go. Each command it gives is durable and named before
//! it goes, so one whose answer was lost can be given again and is done once.

pub mod options;
mod printer;
pub mod reach;

use std::collections::HashMap;
use std::fmt::Write as _;

use althar_contract::{
    Client, CreateTaskPayload, Disposition, FeedPosition, FeedPositions, GetThreadPayload,
    HeardEvent, SendPayload, SetModelPayload, StartSessionPayload, StopSessionPayload,
    SwitchAgentPayload, WatchFromPayload,
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncRead;

use crate::failure::Failure;
use crate::lines::Lines;
use crate::terminal::{Action, Output, parse_line, terminal_text};
use options::{ATTACH_USAGE, At, AttachmentOptions, Command, Selection};
use printer::Printer;

/// The longest line taken here.
const MOST_TYPED: usize = 1024 * 1024;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

pub fn new_command() -> Result<String, Failure> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| Failure::said(error.to_string()))?;
    Ok(format!("cmd_{}", hex(&random)))
}

/// The command that starts a new task's agent, made of the one that creates it: a creation tried again starts none twice.
fn start_command(create: &str) -> String {
    let digest = Sha256::digest(format!("althar.attach.start.v1:{create}"));
    format!("cmd_{}", hex(&digest[..16]))
}

/// What `--json` prints: each workspace's id under the key every release printed it by, `homeId`, which scripts read.
fn printed(value: Value) -> Value {
    match value {
        Value::Object(fields) => (fields.into_iter())
            .map(|(name, field)| match name.as_str() {
                "workspaceId" => ("homeId".to_owned(), printed(field)),
                _ => (name, printed(field)),
            })
            .collect(),
        Value::Array(all) => all.into_iter().map(printed).collect(),
        value => value,
    }
}

pub async fn run(
    options: AttachmentOptions,
    input: impl AsyncRead + Unpin,
    out: &Output,
) -> Result<(), Failure> {
    let target = &options.target;
    if let (Command::Inspect { json }, At::Ssh(to), None) =
        (&options.command, &target.at, &target.workspace_id)
    {
        let status = reach::inspect_ssh(to).await?;
        let said = match json {
            true => {
                let said = json!({
                    "homeId": status.workspace_id,
                    "state": "ready",
                    "hostDeviceId": status.host_device_id,
                    "apiVersion": status.api_version,
                    "version": status.version,
                });
                format!("{said}\n")
            }
            false => format!(
                "Workspace: {}\nHost: {}\nVersion: {} (API {})\nUse this verified workspace with attach.\n",
                status.workspace_id,
                status.host_device_id,
                terminal_text(&status.version),
                status.api_version
            ),
        };
        return out.write(&said).await;
    }
    let reached = reach::reach(target).await?;
    let (client, info) = (&reached.client, reached.client.shared_info());
    let workspace_id = info.as_ref().map(|info| info.identity.workspace_id.clone());
    let workspace_id = workspace_id.unwrap_or_default();
    match options.command {
        Command::Attach(selection) => {
            let session = Session {
                client,
                workspace_id,
                out,
            };
            session.run(selection, input).await
        }
        Command::Inspect { json } => {
            let projects = client.list_projects(()).await?;
            let said = match json {
                true => {
                    let whole = serde_json::to_value(
                        json!({ "info": info.as_deref(), "projects": projects }),
                    );
                    let whole = whole.map_err(|error| Failure::said(error.to_string()))?;
                    format!("{}\n", printed(whole))
                }
                false => {
                    let named = projects.projects.iter();
                    let named = named
                        .map(|project| format!("{}: {}", project.id, terminal_text(&project.name)));
                    let named: Vec<String> = named.collect();
                    format!("Workspace: {workspace_id}\n{}\n", named.join("\n"))
                }
            };
            out.write(&said).await
        }
    }
}

/// A terminal on one thread.
struct Session<'a> {
    client: &'a Client,
    workspace_id: String,
    out: &'a Output,
}

/// Where it stands in each of the workspace's logs: watched again from there.
type Places = HashMap<String, FeedPosition>;

fn places_of(positions: FeedPositions) -> Places {
    (positions.logs.into_iter())
        .map(|place| (place.log.clone(), place))
        .collect()
}

impl Session<'_> {
    async fn run(
        &self,
        selection: Selection,
        input: impl AsyncRead + Unpin,
    ) -> Result<(), Failure> {
        let (thread_id, start) = match selection {
            Selection::Thread(thread_id) => (thread_id, None),
            Selection::New {
                project_id,
                title,
                agent_id,
                model,
                command_id,
            } => {
                let command_id = command_id.map_or_else(new_command, Ok)?;
                // Said before it goes: after a connection lost in between, the person can give this id again.
                self.out
                    .write(&format!("Creation command: {command_id}\n"))
                    .await?;
                let command = start_command(&command_id);
                let task = CreateTaskPayload {
                    command_id,
                    project_id,
                    title,
                    ..Default::default()
                };
                let thread_id = self.client.create_task(task).await?.thread_id;
                let start = StartSessionPayload {
                    command_id: command,
                    thread_id: thread_id.clone(),
                    agent_id,
                    model,
                    ..Default::default()
                };
                (thread_id, Some(start))
            }
        };
        let said = format!("Thread: {}\n{ATTACH_USAGE}\n", terminal_text(&thread_id));
        self.out.write(&said).await?;
        let mut printer = Printer::default();
        let places = places_of(self.refresh(&thread_id, &mut printer).await?);
        if let Some(start) = start {
            self.client.start_session(start).await?;
        }
        tokio::select! {
            typed = self.hears(&thread_id, input) => typed,
            watched = self.watches(&thread_id, printer, places) => watched,
        }
    }

    /// Reads the thread again, prints what is new of it, and says where it stands.
    async fn refresh(
        &self,
        thread_id: &str,
        printer: &mut Printer,
    ) -> Result<FeedPositions, Failure> {
        let asked = GetThreadPayload {
            thread_id: thread_id.to_owned(),
            limit: Some(100),
            ..Default::default()
        };
        let snapshot = self.client.get_thread(asked).await?;
        self.out_if(snapshot.positions.as_ref(), &printer.snapshot(&snapshot))
            .await?;
        snapshot.positions.ok_or_else(elsewhere)
    }

    /// Writes what a read of the thread says, where it stands in this workspace.
    async fn out_if(&self, positions: Option<&FeedPositions>, said: &str) -> Result<(), Failure> {
        if positions.is_none_or(|positions| positions.workspace_id != self.workspace_id) {
            return Err(elsewhere());
        }
        self.out.write(said).await
    }

    /// Prints what happens on the thread, until the connection goes.
    async fn watches(
        &self,
        thread_id: &str,
        mut printer: Printer,
        mut places: Places,
    ) -> Result<(), Failure> {
        let mut refreshed = false;
        loop {
            let positions = FeedPositions {
                workspace_id: self.workspace_id.clone(),
                logs: places.values().cloned().collect(),
                ..Default::default()
            };
            let mut events = self.client.watch_from(WatchFromPayload {
                positions,
                ..Default::default()
            });
            let failure = loop {
                match events.next_chunk().await {
                    None => break None,
                    Some(Err(error)) => break Some(error),
                    Some(Ok(chunk)) => {
                        for event in chunk {
                            refreshed = false;
                            self.heard(event, thread_id, &mut printer, &mut places)
                                .await?;
                        }
                    }
                }
            };
            drop(events);
            let Some(error) = failure else {
                return Err(Failure::said(
                    "The workspace disconnected. Its work continues; reattach with --thread.",
                ));
            };
            if error.code_name().as_deref() != Some("SnapshotRequired") || refreshed {
                return Err(error.into());
            }
            refreshed = true;
            self.out
                .write("\n[Feed changed; reading a fresh snapshot]\n")
                .await?;
            places = places_of(self.refresh(thread_id, &mut printer).await?);
        }
    }

    async fn heard(
        &self,
        event: HeardEvent,
        thread_id: &str,
        printer: &mut Printer,
        places: &mut Places,
    ) -> Result<(), Failure> {
        match event {
            HeardEvent::Streaming(event) if event.thread_id == thread_id => {
                self.out.write(&printer.streaming(&event)).await
            }
            // A log the workspace can't go on with from where this stood: anything of the thread may have been missed there.
            HeardEvent::SnapshotRequired(event) => {
                match event.position {
                    None => drop(places.remove(&event.log)),
                    Some(position) => drop(places.insert(event.log, position)),
                }
                self.refresh(thread_id, printer).await.map(drop)
            }
            HeardEvent::Changed(event) => {
                let held = places.get(&event.log).map(|held| held.sequence);
                if held.is_some_and(|held| event.sequence <= held) {
                    return Ok(());
                }
                // One past the next went on without this watch, as a restart would say. A log it held no place in begins here: a
                // project made meanwhile, from its start, or an archived one's, which the workspace only follows.
                let skipped = held.is_some_and(|held| event.sequence > held + 1);
                let place = FeedPosition {
                    log: event.log.clone(),
                    sequence: event.sequence,
                    checkpoint: Some(event.checkpoint),
                    ..Default::default()
                };
                places.insert(event.log, place);
                let may_say = event.thread_id.as_deref() == Some(thread_id)
                    || event.project_id.is_some()
                    || skipped;
                match may_say {
                    true => self.refresh(thread_id, printer).await.map(drop),
                    false => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    /// Does what each line typed asks, one after another, until one leaves or there are no more.
    async fn hears(&self, thread_id: &str, input: impl AsyncRead + Unpin) -> Result<(), Failure> {
        let mut lines = Lines::of(input, Some(MOST_TYPED));
        while let Some(line) = lines.next().await? {
            let action = parse_line(&line);
            if action == Action::Quit {
                return Ok(());
            }
            match self.does(action, thread_id.to_owned()).await {
                // One refused leaves the session where it was; with the connection gone, there is none.
                Err(failure @ Failure::Call(_)) if !failure.is_closed() => {
                    self.out.write(&format!("! {}\n", failure.words())).await?;
                }
                done => done?,
            }
        }
        Ok(())
    }

    async fn does(&self, action: Action, thread_id: String) -> Result<(), Failure> {
        let command_id = new_command()?;
        match action {
            Action::Say(body) => self.sends(body, Disposition::AfterCurrent, thread_id).await,
            Action::Interrupt(body) => {
                self.sends(body, Disposition::InterruptAndContinue, thread_id)
                    .await
            }
            Action::Model(model) => {
                let set = SetModelPayload {
                    command_id,
                    thread_id,
                    model,
                    ..Default::default()
                };
                Ok(self.client.set_model(set).await.map(drop)?)
            }
            Action::Agent {
                agent: agent_id,
                model,
            } => {
                let to = SwitchAgentPayload {
                    command_id,
                    thread_id,
                    agent_id,
                    model,
                    ..Default::default()
                };
                Ok(self.client.switch_agent(to).await.map(drop)?)
            }
            Action::Stop => {
                let stop = StopSessionPayload {
                    command_id,
                    thread_id,
                    ..Default::default()
                };
                Ok(self.client.stop_session(stop).await.map(drop)?)
            }
            Action::Answer { .. } => {
                let said = "This terminal can’t answer permissions or questions: answer them in the Althar window.\n";
                self.out.write(said).await
            }
            Action::Help => self.out.write(&format!("{ATTACH_USAGE}\n")).await,
            Action::Unknown(said) => self.out.write(&format!("{}\n", terminal_text(&said))).await,
            Action::Nothing | Action::Quit => Ok(()),
        }
    }

    async fn sends(
        &self,
        body: String,
        disposition: Disposition,
        thread_id: String,
    ) -> Result<(), Failure> {
        let said = SendPayload {
            command_id: new_command()?,
            thread_id,
            body,
            disposition,
            canvas_comments: None,
            comments: None,
            dictated: None,
            files: None,
            images: None,
            extra: Default::default(),
        };
        Ok(self.client.send(said).await.map(drop)?)
    }
}

fn elsewhere() -> Failure {
    Failure::said("The thread did not return positions belonging to this workspace.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_creation_given_again_starts_its_agent_by_the_same_command() {
        // As apps/cli makes it of the same creation (`startCommand`).
        let create = format!("cmd_{}", "4".repeat(32));
        assert_eq!(start_command(&create), start_command(&create));
        assert_ne!(
            start_command(&create),
            start_command(&new_command().unwrap())
        );
        assert_eq!(start_command(&create).len(), create.len());
    }
}
