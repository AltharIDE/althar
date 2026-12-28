//! What the model can do: read, list, write and edit files, run commands, and what the person's servers offer. Nothing
//! here asks for permission; the loop does, before any of it runs.

mod child;
mod files;
mod node_error;
mod server_http;
mod servers;

use std::sync::Arc;

use althar_kit::js;
use serde::Serialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub use child::{NativeProcess, NativeProcesses};
pub(super) use files::{listed, piece};
pub(super) use servers::{Reach, Servers, start_servers};

use super::Failed;
use crate::json::Fields;
use crate::processes::Processes;
use crate::system::Variables;

/// The most a tool answers, in JavaScript's units, and the most of a file that is read at once, in bytes.
const LIMIT: usize = 64_000;

/// The largest whole number JavaScript counts with (`Number.MAX_SAFE_INTEGER`).
const SAFE: f64 = 9_007_199_254_740_991.0;

/// A text, no longer than a tool answers.
pub(super) fn bounded(text: String) -> String {
    if text.len() <= LIMIT || js::length(&text) <= LIMIT {
        return text;
    }
    js::slice_to(&text, LIMIT) + "\n[Output truncated; request a smaller range.]"
}

/// A random id, as `randomUUID()` writes one.
pub(super) fn random_id() -> Result<String, Failed> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| Failed(error.to_string()))?;
    let bits = u128::from_be_bytes(bytes);
    // Its version, 4, and its variant.
    let bits = bits & !(0xF << 76) & !(0x3 << 62) | (4 << 76) | (0x2 << 62);
    let hex = format!("{bits:032x}");
    let part = |from, to| hex.get(from..to).unwrap_or_default();
    let parts = [
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32),
    ];
    Ok(parts.join("-"))
}

/// What a session's tools work with.
pub(super) struct Bench {
    /// The session's folder.
    pub cwd: String,
    /// What a command's environment is given.
    pub env: Variables,
    pub processes: Processes,
    /// Records what is started.
    pub keeper: Option<Arc<dyn NativeProcesses>>,
}

/// What a tool is, to whoever allows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Read,
    Edit,
    Execute,
    Other,
}

enum Does {
    Read,
    List,
    Write,
    Edit,
    Run,
    Asks(servers::ServerTool),
}

/// An image a tool answered with.
pub(super) struct Image {
    pub data: String,
    pub mime_type: String,
}

/// How a command went.
pub(super) struct Terminal {
    pub code: Option<i64>,
    pub signal: Option<String>,
}

/// What a tool answered.
#[derive(Default)]
pub(super) struct Output {
    pub text: String,
    pub images: Vec<Image>,
    pub terminal: Option<Terminal>,
}

impl From<String> for Output {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// Something the model can do.
pub(super) struct Tool {
    pub name: String,
    /// What the model calls it, where that isn't its name.
    pub model_name: Option<String>,
    pub description: String,
    pub input_schema: Value,
    pub kind: Kind,
    /// Whether it changes anything: not offered where the session only reads.
    pub writes: bool,
    does: Does,
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn text<'a>(input: &'a Fields, name: &str) -> Result<&'a str, Failed> {
    let given = input.get(name).and_then(Value::as_str);
    given.ok_or_else(|| Failed(format!("Expected {name} to be text.")))
}

/// A whole number it was given, no less than one and no more than another; none where it gave no such thing.
fn whole(input: &Fields, name: &str, least: f64, most: f64) -> Option<f64> {
    let given = input.get(name)?.as_f64()?;
    (given.fract() == 0.0 && given.abs() <= SAFE).then(|| given.clamp(least, most))
}

/// Work on files, on a thread that may wait. It is waited for to its end, so nothing changes once a turn is over.
async fn at_files<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Failed> + Send + 'static,
) -> Result<T, Failed> {
    let done = tokio::task::spawn_blocking(work).await;
    done.unwrap_or_else(|stopped| Err(Failed(stopped.to_string())))
}

impl Tool {
    /// What the model calls it.
    pub fn called(&self) -> &str {
        self.model_name.as_deref().unwrap_or(&self.name)
    }

    /// Whether its answer is words alone, rather than parts.
    pub fn answers_words(&self) -> bool {
        !matches!(self.does, Does::Run | Does::Asks(_))
    }

    /// The file or folder it is about, through its links; none where it isn't about one.
    pub async fn path(&self, bench: &Bench, input: &Fields) -> Result<Option<String>, Failed> {
        if matches!(self.does, Does::Run | Does::Asks(_)) {
            return Ok(None);
        }
        let (cwd, path) = (bench.cwd.clone(), text(input, "path")?.to_owned());
        at_files(move || files::native_path(&cwd, &path))
            .await
            .map(Some)
    }

    /// Does it. Told to stop, it stops all it began before this is over.
    pub async fn run(
        &self,
        bench: &Bench,
        input: &Fields,
        signal: &CancellationToken,
    ) -> Result<Output, Failed> {
        match &self.does {
            Does::Run => return bench.command(text(input, "command")?, signal).await,
            Does::Asks(tool) => return tool.call(input, signal).await,
            Does::Read | Does::List | Does::Write | Does::Edit => {}
        }
        let path = self.path(bench, input).await?.unwrap_or_default();
        let signal = signal.clone();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "each is a whole number from nothing up to one that fits"
        )]
        let answered = match self.does {
            Does::Read => {
                let offset = whole(input, "offset", 0.0, SAFE).unwrap_or_default() as u64;
                let most = LIMIT as f64;
                let length = whole(input, "length", 1.0, most).unwrap_or(most) as usize;
                at_files(move || files::read(&path, offset, length)).await?
            }
            Does::List => at_files(move || files::list(&path)).await?,
            Does::Write => {
                let content = text(input, "content")?.to_owned();
                let write = move || {
                    files::write(&path, &content, &signal)?;
                    Ok(format!("Wrote {path}"))
                };
                at_files(write).await?
            }
            _ => {
                let input = input.clone();
                let edit = move || {
                    let before = files::whole(&path)?;
                    let old = text(&input, "old_text")?;
                    // Refused for the place before it is for what goes there.
                    files::replaced(&before, old, "")?;
                    let after = files::replaced(&before, old, text(&input, "new_text")?)?;
                    files::write(&path, &after, &signal)?;
                    Ok(format!("Edited {path}"))
                };
                at_files(edit).await?
            }
        };
        Ok(answered.into())
    }
}

/// The tools of Althar's own.
pub(super) fn native_tools() -> Vec<Tool> {
    let words = json!({ "type": "string" });
    let tool = |name: &str, description: &str, kind, writes, input_schema, does| Tool {
        name: name.to_owned(),
        model_name: None,
        description: description.to_owned(),
        input_schema,
        kind,
        writes,
        does,
    };
    vec![
        tool(
            "read_file",
            "Read a UTF-8 file. Offset and length are byte ranges; use them for a large file.",
            Kind::Read,
            false,
            schema(
                json!({
                    "path": words,
                    "offset": { "type": "integer", "minimum": 0 },
                    "length": { "type": "integer", "minimum": 1, "maximum": LIMIT },
                }),
                &["path"],
            ),
            Does::Read,
        ),
        tool(
            "list_directory",
            "List a directory’s files and folders.",
            Kind::Read,
            false,
            schema(json!({ "path": words }), &["path"]),
            Does::List,
        ),
        tool(
            "write_file",
            "Create or replace a UTF-8 file. Read existing files first.",
            Kind::Edit,
            true,
            schema(
                json!({ "path": words, "content": words }),
                &["path", "content"],
            ),
            Does::Write,
        ),
        tool(
            "edit_file",
            "Replace one exact occurrence in an existing UTF-8 file. Refuses ambiguous matches.",
            Kind::Edit,
            true,
            schema(
                json!({ "path": words, "old_text": words, "new_text": words }),
                &["path", "old_text", "new_text"],
            ),
            Does::Edit,
        ),
        tool(
            "run_command",
            "Run a shell command in the session’s working directory. A command has its own shell; cd does not carry into the next call.",
            Kind::Execute,
            true,
            schema(json!({ "command": words }), &["command"]),
            Does::Run,
        ),
    ]
}
