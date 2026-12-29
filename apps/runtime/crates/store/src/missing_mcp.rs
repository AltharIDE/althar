//! The person's MCP servers a lead started without on its worker, said in its thread (`sayMissingMcp`,
//! packages/runtime/src/store/threads/threads.ts, in the words of store/words/words.ts).

use althar_record::json::Json;
use althar_record::{Writing, fields, sql};

use crate::acts::ActError;
use crate::content;
use crate::items::{At, Content, add_item};
use crate::reads::first;

/// Why a server of the person's isn't given to an agent on a worker, with the program it starts where that is why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftWhy {
    /// The worker's release is older than the person's servers running there.
    Update,
    /// Its program isn't on the worker, and isn't one the worker installs (or couldn't).
    Missing(String),
    /// The worker hasn't looked for its program yet: it was asked for it just now.
    Checking(String),
    /// An address the workspace couldn't pass on to the worker.
    Unreachable,
}

/// A server left out of a start on a worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub name: String,
    pub why: LeftWhy,
}

/// A program as the line names it: an absolute path of the person's computer by its name alone.
fn program_name(program: &str) -> &str {
    let name = program.rsplit('/').find(|part| !part.is_empty());
    name.unwrap_or(program)
}

impl LeftOut {
    fn word(&self) -> &'static str {
        match self.why {
            LeftWhy::Update => "update",
            LeftWhy::Missing(_) => "missing",
            LeftWhy::Checking(_) => "checking",
            LeftWhy::Unreachable => "unreachable",
        }
    }

    fn program(&self) -> Option<&str> {
        match &self.why {
            LeftWhy::Missing(program) | LeftWhy::Checking(program) => Some(program_name(program)),
            LeftWhy::Update | LeftWhy::Unreachable => None,
        }
    }

    /// Why it isn't on the worker, a sentence naming it.
    fn sentence(&self, worker: &str) -> String {
        let (name, program) = (&self.name, self.program().unwrap_or_default());
        match self.why {
            LeftWhy::Update => format!("Update {worker} to give its leads {name}."),
            LeftWhy::Missing(_) => {
                format!("{name} starts {program}, which isn’t installed on {worker}.")
            }
            LeftWhy::Checking(_) => {
                format!("{worker} is still getting {program} ready for {name}.")
            }
            LeftWhy::Unreachable => format!("{name} can’t be reached from {worker}."),
        }
    }
}

/// The quiet line for them, each with why, in the worker's name as Settings shows it. The window says it in its language by
/// its key, with each server's name, why and program as JSON; the title and description are the English an older window
/// shows.
pub fn missing_mcp_line(worker: &str, left: &[LeftOut]) -> Content {
    let title = match left {
        [one] => format!("{} isn’t on {worker}.", one.name),
        _ => format!("{} of its MCP servers aren’t on {worker}.", left.len()),
    };
    let sentences: Vec<String> = left.iter().map(|one| one.sentence(worker)).collect();
    let server = |one: &LeftOut| {
        let program = one.program();
        fields! { "name" => &one.name, "why" => one.word(), "program" if program }
    };
    let servers = Json::List(left.iter().map(server).collect()).text();
    content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => title,
        "description" => sentences.join(" "),
        "copy" => fields! {
            "key" => "mcpLeftOut",
            "with" => fields! { "worker" => worker, "servers" => servers },
        },
    )
}

/// What a start lacked on its worker, to compare with the last: the worker's id, and each server's name and why, sorted;
/// none where nothing was.
pub fn missing_mcp_key(worker_id: &str, left: &[LeftOut]) -> Option<String> {
    let mut left: Vec<&LeftOut> = left.iter().collect();
    left.sort_by(|a, b| althar_kit::js::by_units(&a.name, &b.name));
    let pair = |one: &&LeftOut| Json::from(vec![one.name.as_str(), one.word()]);
    let pairs = left.iter().map(pair).collect();
    (!left.is_empty()).then(|| Json::List(vec![worker_id.into(), Json::List(pairs)]).text())
}

/// Says the MCP servers a lead started without on its worker, each with why, once: a quiet line when the set (with the
/// worker and each why) differs from what the thread's last start lacked, and nothing where it is the same. A start that
/// lacks none keeps that too, so a server missing again after it is said again. `worker` is its id, where it is on one, and
/// `worker_name` the worker as Settings › Computers shows it.
pub fn say_missing_mcp(
    writing: &Writing<'_>,
    at: &At,
    worker: Option<&str>,
    worker_name: &str,
    left: &[LeftOut],
) -> Result<(), ActError> {
    let key = worker.and_then(|worker| missing_mcp_key(worker, left));
    let last: Option<Option<String>> = writing.read(|connection| {
        first(
            connection,
            "SELECT worker_mcp_missing FROM threads WHERE id = ?1",
            [&at.thread_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if last.is_none_or(|last| last == key) {
        return Ok(());
    }
    writing.run(
        sql!("UPDATE threads SET worker_mcp_missing = ?1 WHERE id = ?2"),
        (&key, &at.thread_id),
    )?;
    if key.is_some() {
        add_item(writing, at, &missing_mcp_line(worker_name, left))?;
    }
    Ok(())
}
