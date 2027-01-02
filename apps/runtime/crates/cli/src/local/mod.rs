//! The command line's own task (apps/cli/src/local/local.ts), on a runtime this process starts: a client of the API like the
//! window, with the person's word, since it is the person at this terminal who started it. It opens the folder as a project,
//! starts the task and its agent, says what happens on the thread, and turns each line typed into a call.

mod following;
mod host;
pub mod options;
mod printer;
#[cfg(test)]
mod tests;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_contract::{
    AnswerPayload, AnswerPayloadDecision, Client, CreateTaskPayload, Disposition, GetThreadPayload,
    OpenProjectPayload, SendPayload, SetModelPayload, StartSessionPayload, StopSessionPayload,
    SwitchAgentPayload, ThreadSnapshot, WatchFromPayload,
};
use althar_rt_sessions::goals::command::goal_command;
use tokio::io::AsyncRead;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use crate::attachment::new_command;
use crate::failure::Failure;
use crate::lines::Lines;
use crate::terminal::{Action, HELP, Output, parse_line};
use following::{Step, Tell, in_order, watching};
use printer::Printer;

pub use host::run;

/// The printer, which what follows the thread writes by, and what the person does here tells.
type Shared = Mutex<Printer>;

fn printing(out: &Shared) -> MutexGuard<'_, Printer> {
    // Each of its changes is one call, so a panic while it was held left it whole.
    out.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the session is on: the folder allowed, the task's title, and its agent.
struct Opens<'a> {
    grant: String,
    task: &'a str,
    agent: &'a str,
    model: Option<&'a str>,
}

async fn thread(client: &Client, thread_id: &str, limit: i64) -> Result<ThreadSnapshot, Failure> {
    let asked = GetThreadPayload {
        thread_id: thread_id.to_owned(),
        limit: Some(limit),
        ..Default::default()
    };
    Ok(client.get_thread(asked).await?)
}

/// Opens the folder as a project, starts the task and its agent, and talks to it until the person quits, or `until` is over.
/// `signed_in` checks an agent's own sign-in before the task is handed to it. Ended, by /quit, the terminal closing or Ctrl-C,
/// it writes what it was told first.
async fn session(
    client: &Client,
    opens: Opens<'_>,
    input: impl AsyncRead + Unpin,
    out: &Output,
    signed_in: impl AsyncFn(&str) -> Result<(), Failure>,
    until: impl Future<Output = ()>,
) -> Result<(), Failure> {
    tokio::pin!(until);
    let begun = tokio::select! {
        biased;
        () = &mut until => return Ok(()),
        begun = Box::pin(begins(client, &opens, out)) => begun?,
    };
    let Begun {
        thread_id,
        printer,
        positions,
    } = begun;
    let shared = Mutex::new(printer);
    let (tell, steps) = mpsc::unbounded_channel();
    // What the watch hears and the thread read again after each change, in the order they came.
    let reads = async || thread(client, &thread_id, 100).await;
    let writes = async |text: &str| out.write(text).await;
    let following = in_order(&shared, reads, writes, (tell.clone(), steps));
    let afresh = async || {
        client
            .get_connection_info()
            .await
            .ok()
            .map(|info| info.positions)
    };
    let watch = |positions| {
        client.watch_from(WatchFromPayload {
            positions,
            deltas: Some(true),
            ..Default::default()
        })
    };
    let typed = Typed {
        client,
        thread_id: &thread_id,
        out: &shared,
        tell: &tell,
        signed_in: &signed_in,
    };
    typed.says(HELP);
    let mut following = Box::pin(following);
    let ended = tokio::select! {
        biased;
        () = &mut until => Ok(()),
        followed = &mut following => return followed,
        never = Box::pin(watching(watch, positions, afresh, &thread_id, &tell)) => never,
        typed = Box::pin(typed.reads(input)) => typed,
    };
    // However it ends, what was said before is written first, as lines piped in end with the last one's answer, and a turn's
    // end that waits is said as the thread tells it then.
    let (done, settled) = oneshot::channel();
    let _ = tell.send(Step::Settled(done));
    let leaving = async {
        tokio::select! {
            followed = &mut following => followed,
            _ = settled => Ok(()),
        }
    };
    timeout(Duration::from_secs(5), leaving)
        .await
        .unwrap_or(Ok(()))?;
    ended
}

/// The thread the session is on, as it began.
struct Begun {
    thread_id: String,
    printer: Printer,
    /// Where the thread was read, which it is watched from: each change since is heard, and a message that streams comes whole
    /// the first time a watch hears it.
    positions: althar_contract::FeedPositions,
}

async fn begins(client: &Client, opens: &Opens<'_>, out: &Output) -> Result<Begun, Failure> {
    let open = OpenProjectPayload {
        command_id: new_command()?,
        grant: opens.grant.clone(),
        ..Default::default()
    };
    let project = client.open_project(open).await?;
    // As a template says what isn't there.
    let or_null = |said: &Option<String>| said.clone().unwrap_or_else(|| "null".to_owned());
    let repository = or_null(&project.repository);
    out.write(&format!("Project {}, {repository}\n", project.name))
        .await?;
    let task = CreateTaskPayload {
        command_id: new_command()?,
        project_id: project.id,
        title: opens.task.to_owned(),
        ..Default::default()
    };
    let thread_id = client.create_task(task).await?.thread_id;
    let first = thread(client, &thread_id, 100).await?;
    let (worktree, branch) = (or_null(&first.task.worktree), or_null(&first.task.branch));
    out.write(&format!(
        "Task \"{}\" in {worktree}, on {branch}\n",
        opens.task
    ))
    .await?;
    let mut printer = Printer::of(&thread_id);
    out.write(&printer.read(&first, None)).await?;
    let start = StartSessionPayload {
        command_id: new_command()?,
        thread_id: thread_id.clone(),
        agent_id: opens.agent.to_owned(),
        model: opens.model.map(str::to_owned),
        ..Default::default()
    };
    let session_id = client.start_session(start).await?;
    // Said with the model the session is on, as the thread reads now; the one asked for where it doesn't say one yet.
    let on = thread(client, &thread_id, 0).await?.session;
    let on = on.filter(|on| on.id == session_id).and_then(|on| on.model);
    let model = on.as_deref().or(opens.model);
    out.write(&printer.started(&session_id, opens.agent, model))
        .await?;
    // A thread read from its latest says where each log stood; where one doesn't, from where each stands now.
    let positions = match first.positions {
        Some(positions) => positions,
        None => client.get_connection_info().await?.positions,
    };
    Ok(Begun {
        thread_id,
        printer,
        positions,
    })
}

/// What the person types.
struct Typed<'a, S> {
    client: &'a Client,
    thread_id: &'a str,
    out: &'a Shared,
    tell: &'a Tell,
    signed_in: &'a S,
}

impl<S: AsyncFn(&str) -> Result<(), Failure>> Typed<'_, S> {
    /// A line of the CLI's own, in its place after what was heard before it.
    fn says(&self, text: &str) {
        let _ = self.tell.send(Step::Said(text.to_owned()));
    }

    /// Does what each line asks, one after another, until one leaves or there are no more.
    async fn reads(&self, input: impl AsyncRead + Unpin) -> Result<(), Failure> {
        let mut lines = Lines::of(input, None);
        while let Ok(Some(line)) = lines.next().await {
            let action = parse_line(&line);
            if action == Action::Quit {
                break;
            }
            if let Err(failure) = self.does(action).await {
                self.says(&format!("! {}", failure.words()));
            }
        }
        Ok(())
    }

    async fn does(&self, action: Action) -> Result<(), Failure> {
        let (command_id, thread_id) = (new_command()?, self.thread_id.to_owned());
        match action {
            Action::Say(text) => {
                self.sends(text, Disposition::AfterCurrent).await?;
                self.warns_idle().await
            }
            // `/goal …` sets the thread's goal, as the window's composer does with it: nothing is sent, and no turn stopped.
            Action::Interrupt(text) if goal_command(&text).is_some() => {
                self.sends(text, Disposition::InterruptAndContinue).await
            }
            Action::Interrupt(text) => {
                let sends = self.sends(text, Disposition::InterruptAndContinue);
                self.stopping(sends).await?;
                self.warns_idle().await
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
            Action::Agent { agent, model } => {
                (self.signed_in)(&agent).await?;
                let to = SwitchAgentPayload {
                    command_id,
                    thread_id,
                    agent_id: agent,
                    model,
                    ..Default::default()
                };
                Ok(self.client.switch_agent(to).await.map(drop)?)
            }
            Action::Answer { allow, reason } => {
                self.answers(command_id, allow, reason).await;
                Ok(())
            }
            Action::Stop => {
                let stop = StopSessionPayload {
                    command_id,
                    thread_id,
                    ..Default::default()
                };
                let stops = async { Ok(self.client.stop_session(stop).await.map(drop)?) };
                self.stopping(stops).await
            }
            Action::Help => {
                self.says(HELP);
                Ok(())
            }
            Action::Unknown(said) => {
                self.says(&said);
                Ok(())
            }
            Action::Nothing | Action::Quit => Ok(()),
        }
    }

    async fn sends(&self, body: String, disposition: Disposition) -> Result<(), Failure> {
        let said = SendPayload {
            command_id: new_command()?,
            thread_id: self.thread_id.to_owned(),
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

    /// Stops the turn running, as the printer is told first, so the turn's end says it ended; not, where the ask failed.
    async fn stopping(
        &self,
        stops: impl Future<Output = Result<(), Failure>>,
    ) -> Result<(), Failure> {
        printing(self.out).stopping(true);
        let stopped = stops.await;
        if stopped.is_err() {
            printing(self.out).stopping(false);
        }
        stopped
    }

    /// The person's answer to the permission waiting, said at once, before anything it brings, and as the printer is told, so its
    /// read doesn't say the permission was withdrawn; taken back, with a line, where it didn't go through.
    async fn answers(&self, command_id: String, allow: bool, reason: Option<String>) {
        let Some(attention_id) = printing(self.out).waits() else {
            return self.says("No permission is waiting.");
        };
        printing(self.out).answering(&attention_id, true);
        if allow {
            printing(self.out).allows();
        }
        let _ = self.tell.send(Step::Answered(allow));
        let answer = AnswerPayload {
            command_id,
            attention_id: attention_id.clone(),
            decision: match allow {
                true => AnswerPayloadDecision::Allow,
                false => AnswerPayloadDecision::Reject,
            },
            always: None,
            reason,
            extra: Default::default(),
        };
        if let Err(error) = self.client.answer(answer).await {
            printing(self.out).answering(&attention_id, false);
            let why = Failure::from(error).words();
            self.says(&format!("! The answer didn’t go through: {why}"));
        }
    }

    /// A message sent with no agent running waits in the queue: said, rather than left silent.
    async fn warns_idle(&self) -> Result<(), Failure> {
        let session = thread(self.client, self.thread_id, 1).await?.session;
        if !session.is_some_and(|session| session.held) {
            self.says(
                "No agent is running; your message waits for one. Start one with /agent <id>.",
            );
        }
        Ok(())
    }
}
