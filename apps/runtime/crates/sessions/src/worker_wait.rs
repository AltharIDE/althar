//! What a lead's thread says as it waits for its worker (packages/runtime/src/sessions/workerWaitWords.ts): the worker by
//! the person's name for it, what holds it, and the notice that says so, which keeps what waits on the lead from reading as
//! unsent.

use althar_kit::js::slice_last;
use althar_record::Writing;
use althar_rt_store::ActError;
use althar_rt_store::content;
use althar_rt_store::items::{Added, At, add_item};
use althar_rt_store::worker_wait::WaitWords;

/// What a worker runs on, as it said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkerSystem {
    Mac,
    Windows,
    #[default]
    Linux,
}

/// A worker the workspace knows of: by its own list of the workers it enrolled, which has one away too, or the project's,
/// which has only those connected.
#[derive(Clone, Copy, Debug, Default)]
pub struct Named<'a> {
    /// Its name on the workspace's list.
    pub enrolled: Option<&'a str>,
    /// Its name on the project's list.
    pub listed: Option<&'a str>,
    /// What it runs on, by the project's list.
    pub system: Option<WorkerSystem>,
}

/// A worker by the name the person gave it; else by its system and the end of its id.
pub fn worker_name(worker_id: &str, named: Named<'_>) -> String {
    if let Some(name) = named.enrolled.or(named.listed) {
        return name.to_owned();
    }
    let system = match named.system.unwrap_or_default() {
        WorkerSystem::Mac => "Mac",
        WorkerSystem::Windows => "Windows",
        WorkerSystem::Linux => "Linux",
    };
    format!("{system} worker {}", slice_last(worker_id, 6))
}

/// Says the thread's lead waits for its worker: said so, what waits for it isn't unsent.
pub fn say_waiting(
    writing: &Writing<'_>,
    at: &At,
    worker_id: &str,
    words: WaitWords,
) -> Result<Added, ActError> {
    let content = content! { Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => words.title,
        "description" if words.description,
        "waitsForWorker" => worker_id,
    };
    add_item(writing, at, &content)
}
