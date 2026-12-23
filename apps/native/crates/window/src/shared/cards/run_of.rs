//! A run of the project Althar started, in the thread it was asked for in (ADR-023; the renderer's
//! `shared/cards/RunOf.tsx`): where it answers opens beside the conversation (ADR-100); Stop while it runs, Run again once
//! it ended. The card follows the run as the runtime changes it, and stays once the run is gone. What it printed is read
//! only while its console is open, again and again while it runs.
//!
//! The card's own parts (`runCardOf`, `shared/tasks/running`) and the page that opens a run's address (`usePageOpener`)
//! are the views' to draw and open once ported.

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace, refusal_of};
use althar_contract::{
    Lane, OutputText, ReadLaunchOutputPayload, RunItemContent, RunItemContentRefKind, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt as _};

use crate::model::{Scope, State, Task};
use crate::shared::composer::help_me_fix::{Ended, Fix};

/// How often what a run prints is read again while its console is open.
pub const EVERY: u64 = 1_000;

/// What a card asked for, as a run is asked for it again (`RunRef`).
// data/client once ported
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunRef {
    Branch(String),
    PullRequest(String),
}

/// It ended by itself, not well.
pub fn run_failed(run: &RunItemContent) -> bool {
    run.ended
        .as_ref()
        .is_some_and(|ended| !ended.stopped && ended.code.is_none_or(|code| code.get() != 0.0))
}

/// What the project keeps it as, where that is more than its command: a command standing in for a name is shown as code.
pub fn name_of(run: &RunItemContent) -> Option<String> {
    run.name.clone().filter(|name| *name != run.command)
}

/// A failed run, as far as its help needs.
pub fn fix_of(run: &RunItemContent) -> Fix {
    Fix {
        name: run.name.clone(),
        command: run.command.clone(),
        ended: run.ended.as_ref().map(|ended| Ended {
            code: ended.code.map(|code| code.get()),
            last: ended.last.clone(),
        }),
    }
}

/// What a run printed, for its help: none where it can't be read.
pub fn printed_by(workspace: &Workspace, launch_id: &str) -> BoxedLocal<Option<String>> {
    let read = workspace
        .calls()
        .call::<calls::ReadLaunchOutput>(ReadLaunchOutputPayload {
            id: launch_id.to_owned(),
            ..Default::default()
        });
    async move { read.await.ok().map(|output| output.text) }.boxed_local()
}

/// What a card asked for, as a run is asked for it again.
pub fn ref_of(run: &RunItemContent) -> Option<RunRef> {
    run.r#ref.as_ref().map(|one| match one.kind {
        RunItemContentRefKind::Branch => RunRef::Branch(one.which.clone()),
        _ => RunRef::PullRequest(one.which.clone()),
    })
}

/// What a run printed, as its console shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunOutput {
    /// Nothing yet: not open, or being read for the first time.
    Pending,
    Text(String),
    /// Why it couldn't be read.
    Error(String),
}

/// How a run's address opens on the page beside the conversation (`opener.run`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOpen {
    pub id: String,
    pub shown: Option<String>,
    pub task_id: Option<String>,
    pub runnable_id: Option<String>,
}

/// What a card ran, to run it again there: its task's or the project's own place, or the branch or pull request asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RanAt {
    pub task_id: Option<String>,
    pub runnable_id: Option<String>,
    pub at: Option<RunRef>,
}

/// What the card's presses go to.
pub trait RunActions {
    fn on_stop(&self, launch_id: &str);
    /// Runs it again, where it ran: the task's, which of the project's runnables, and the branch or pull request, fetched
    /// afresh, where the card says.
    fn on_run_again(
        &self,
        task_id: Option<&str>,
        runnable_id: Option<&str>,
        run_ref: Option<RunRef>,
    );
    /// Puts a prompt about its failure in the composer, unsent; its output is read when it is wanted.
    fn on_help(&self, run: &RunItemContent, output: BoxedLocal<Option<String>>);
}

struct Reading {
    key: Option<ReadKey>,
    running: bool,
    watch: Option<Watch<OutputText>>,
    /// What the key before showed, while the new one is read (`placeholderData`).
    previous: Option<String>,
    poll: Option<Task>,
}

/// What a run printed, read while its console is open: once for a run that ended, and on and on while it runs
/// (`useRunOutput`).
pub struct RunOutputModel {
    workspace: Rc<Workspace>,
    scope: Scope,
    launch_id: String,
    reading: Rc<RefCell<Reading>>,
    changes: State<u64>,
}

fn launch_output(launch_id: &str, running: bool) -> Read<OutputText> {
    // Ending needs its own snapshot even if a running read is still in flight.
    Read::call::<calls::ReadLaunchOutput>(
        ReadKey::new("launch-output")
            .and(launch_id)
            .and(if running { "true" } else { "false" }),
        ReadLaunchOutputPayload {
            id: launch_id.to_owned(),
            ..Default::default()
        },
    )
    .stale_after(Some(0))
}

impl RunOutputModel {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope, launch_id: &str) -> RunOutputModel {
        RunOutputModel {
            workspace,
            scope: scope.clone(),
            launch_id: launch_id.to_owned(),
            reading: Rc::new(RefCell::new(Reading {
                key: None,
                running: false,
                watch: None,
                previous: None,
                poll: None,
            })),
            changes: State::new(0, scope),
        }
    }

    /// The console is open or not, and the run is running or not: what is read follows.
    pub fn show(&self, open: bool, running: bool) {
        let reads = self.workspace.reads().clone();
        let mut reading = self.reading.borrow_mut();
        if !open {
            // Not read while it is closed: what was read stays kept for when it is opened again.
            reading.watch = None;
            reading.key = None;
            reading.poll = None;
            return;
        }
        let read = launch_output(&self.launch_id, running);
        if reading.key.as_ref() == Some(&read.key) {
            return;
        }
        if let Some(text) = reading
            .watch
            .as_ref()
            .and_then(|watch| watch.data())
            .map(|data| data.text.clone())
        {
            reading.previous = Some(text);
        }
        let told = self.changes.clone();
        reading.key = Some(read.key.clone());
        reading.running = running;
        reading.watch = Some(reads.watch(&read, true, move || {
            told.update(|count| *count += 1);
        }));
        reading.poll = running.then(|| {
            let (scope, key) = (self.scope.clone(), read.key.clone());
            let sleeper = self.scope.clone();
            sleeper.spawn(async move {
                loop {
                    scope.sleep(EVERY).await;
                    reads.refetch(&key, Lane::Immediate);
                }
            })
        });
        drop(reading);
        self.changes.update(|count| *count += 1);
    }

    /// What the console shows.
    pub fn output(&self) -> RunOutput {
        let reading = self.reading.borrow();
        let Some(watch) = &reading.watch else {
            return RunOutput::Pending;
        };
        if let Some(data) = watch.data() {
            return RunOutput::Text(data.text.clone());
        }
        if let Some(failed) = watch.failed() {
            return RunOutput::Error(
                if refusal_of(failed.error()).is_some_and(|refusal| refusal.is("NotFound", &[])) {
                    words().app.conversation.run_of.not_kept.to_owned()
                } else {
                    failed.words()
                },
            );
        }
        match &reading.previous {
            Some(text) => RunOutput::Text(text.clone()),
            None => RunOutput::Pending,
        }
    }
}

/// A run of the project, in the thread it was asked for in.
pub struct RunOf {
    workspace: Rc<Workspace>,
    run: RunItemContent,
    actions: Rc<dyn RunActions>,
    open: State<bool>,
    output: RunOutputModel,
}

impl RunOf {
    pub fn new(
        workspace: Rc<Workspace>,
        scope: &Scope,
        run: RunItemContent,
        actions: Rc<dyn RunActions>,
    ) -> RunOf {
        let output = RunOutputModel::new(workspace.clone(), scope, &run.launch_id);
        RunOf {
            workspace,
            run,
            actions,
            open: State::new(false, scope),
            output,
        }
    }

    /// The run as the runtime changes it: the card follows it, and stays once the run is gone.
    pub fn follow(&mut self, run: RunItemContent) {
        self.run = run;
        self.output.show(self.is_open(), self.running());
    }

    pub fn run(&self) -> &RunItemContent {
        &self.run
    }

    pub fn running(&self) -> bool {
        self.run.ended.is_none()
    }

    pub fn is_open(&self) -> bool {
        *self.open.get()
    }

    /// The console is opened or closed.
    pub fn set_open(&self, open: bool) {
        self.open.set(open);
        self.output.show(open, self.running());
    }

    pub fn output(&self) -> RunOutput {
        self.output.output()
    }

    /// Where its address opens beside the conversation, where it answers at one.
    pub fn open_page(&self) -> Option<(&str, RunOpen)> {
        let url = self.run.url.as_deref()?;
        Some((
            url,
            RunOpen {
                id: self.run.launch_id.clone(),
                shown: self.run.shown.clone(),
                task_id: self.run.task_id.clone(),
                runnable_id: self.run.runnable_id.clone(),
            },
        ))
    }

    /// Stop, while it runs.
    pub fn stop(&self) {
        if self.running() {
            self.actions.on_stop(&self.run.launch_id);
        }
    }

    /// Run again, once it ended.
    pub fn run_again(&self) {
        if !self.running() {
            self.actions.on_run_again(
                self.run.task_id.as_deref(),
                self.run.runnable_id.as_deref(),
                ref_of(&self.run),
            );
        }
    }

    /// Whether a failed run offers help.
    pub fn offers_help(&self) -> bool {
        run_failed(&self.run)
    }

    /// Puts a prompt about its failure in the composer, unsent.
    pub fn help(&self) {
        if !self.offers_help() {
            return;
        }
        let read =
            self.workspace
                .calls()
                .call::<calls::ReadLaunchOutput>(ReadLaunchOutputPayload {
                    id: self.run.launch_id.clone(),
                    ..Default::default()
                });
        let output = Box::pin(async move { read.await.ok().map(|read| read.text) });
        self.actions.on_help(&self.run, output);
    }
}
