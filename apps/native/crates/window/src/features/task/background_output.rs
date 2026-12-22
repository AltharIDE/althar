//! What a command the lead left running has printed so far, over the window (the renderer's
//! `features/task/thread/BackgroundOutput.tsx`): where it has no address to open, it is the only way to see what it does.
//! Read again while it is open, as the command keeps printing.

use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace};
use althar_contract::{Lane, OutputText, ReadBackgroundOutputPayload, calls};
use althar_kit::primitives::{ActionButton, Dialog};
use althar_kit_composer::running::RunningProcess;
use althar_kit_thread::terminal::Terminal;
use althar_words::words;
use gpui_kit::{App, IntoElement, ParentElement, SharedString, Window};

use crate::model::{Scope, Task};
use crate::shared::items::handed::lines_of;

/// How often what it printed is read again while it is shown.
const EVERY: u64 = 1_500;

/// The one shown.
pub struct BackgroundOutput {
    name: SharedString,
    command: SharedString,
    watch: Watch<OutputText>,
    _poll: Task,
}

impl BackgroundOutput {
    pub fn new(
        workspace: &Rc<Workspace>,
        scope: &Scope,
        thread_id: &str,
        process: &RunningProcess,
    ) -> BackgroundOutput {
        let read = Read::call::<calls::ReadBackgroundOutput>(
            ReadKey::new("background-output")
                .and(thread_id)
                .and(process.id.as_ref()),
            ReadBackgroundOutputPayload {
                id: process.id.to_string(),
                thread_id: thread_id.to_owned(),
                ..Default::default()
            },
        )
        .stale_after(Some(0));
        let reads = workspace.reads().clone();
        let told = scope.clone();
        let watch = reads.watch(&read, true, move || told.changed());
        let (sleeper, key) = (scope.clone(), read.key.clone());
        let poll = scope.spawn(async move {
            loop {
                sleeper.sleep(EVERY).await;
                reads.refetch(&key, Lane::Immediate);
            }
        });
        BackgroundOutput {
            // What the person calls it: its name, else the command at a glance.
            name: process
                .name
                .clone()
                .or_else(|| process.label.clone())
                .unwrap_or_else(|| process.command.clone()),
            command: process.command.clone(),
            watch,
            _poll: poll,
        }
    }

    pub fn dialog(&self, on_close: impl Fn(&mut Window, &mut App) + Clone + 'static) -> Dialog {
        let text = &words().app.task.background_output;
        let whole = |lines: Vec<&str>| lines.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let printed = match (self.watch.data(), self.watch.failed()) {
            (Some(read), _) => {
                let (lines, earlier) = lines_of(&read.text);
                Terminal::new("printed", whole(lines))
                    .earlier(whole(earlier))
                    .live("")
            }
            (None, Some(failed)) => Terminal::new("printed", Vec::new()).error(failed.words()),
            (None, None) => Terminal::new("printed", Vec::new()).loading(true),
        };
        let closes = on_close.clone();
        Dialog::new("background-output", text.title(&self.name), on_close)
            .width(640.)
            .actions([ActionButton::new("close", text.close)
                .on_click(move |_, window, cx| closes(window, cx))
                .into_any_element()])
            .child(printed.command(self.command.clone()))
    }
}
