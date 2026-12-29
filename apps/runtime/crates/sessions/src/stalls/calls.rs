//! An agent's tool calls as the stall watch knows them: what tells the same call from another, and when calls go round in
//! circles (packages/runtime/src/sessions/stalls/stallWatch.ts).

use althar_agents::connection::{
    Held, Says, ToolCall, ToolCallStatus, ToolCallUpdate, ToolContent,
};
use althar_agents::json::stringify;
use althar_kit::js::slice_to;
use althar_record::json::{Json, sha256_hex};
use althar_rt_store::tools::calls::command_in;
use althar_rules::tools::plain_title;
use serde_json::Value;

/// A tool call that finished, as a loop is told by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    pub key: String,
    pub shown: String,
    pub failed: bool,
    /// A digest of what it gave back, as far as it is compared: never the output itself, which may be a whole file.
    pub output: String,
}

/// A tool call as far as the agent has said: its kind, title, command, its whole input as a digest, and what its diffs
/// change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Call {
    kind: String,
    pub(super) title: String,
    pub(super) command: Option<String>,
    input: Option<String>,
    changes: Option<String>,
}

/// How much of what a call gave back is compared, in UTF-16 units.
const COMPARED: usize = 4_000;

fn digest_of(text: &str) -> String {
    let mut digest = sha256_hex(text);
    digest.truncate(16);
    digest
}

/// What a call's diffs change, file by file, where its content has any.
fn changes_in(says: &Says) -> Option<String> {
    let diffs = (says.content.iter().flatten()).filter_map(|entry| match entry {
        ToolContent::Held(Held::Diff { path, change, .. }) => Some(format!("{path}:{change}")),
        _ => None,
    });
    let diffs: Vec<String> = diffs.collect();
    (!diffs.is_empty()).then(|| diffs.join(","))
}

/// The command a call's input names. Only what names it is read: an edit's input may be a whole file.
fn command_of(input: &Value) -> Option<String> {
    let names = ["command", "cmd"].into_iter();
    let said = names.filter_map(|name| Some((name.to_owned(), input.get(name)?.clone())));
    command_in(&Json::from(Value::Object(said.collect())))
}

/// What an agent says of a tool call: that it began, or more of it.
pub(super) struct CallNews<'a> {
    pub(super) id: &'a str,
    /// Its kind, where it is said to begin.
    kind: Option<String>,
    title: Option<&'a str>,
    status: Option<ToolCallStatus>,
    input: Option<&'a Value>,
    /// What came back, as far as an update says; none of one that came whole, which is read for no result.
    output: Option<Option<&'a Value>>,
    says: &'a Says,
}

impl<'a> CallNews<'a> {
    pub(super) fn began(call: &'a ToolCall) -> Self {
        Self {
            id: &call.tool_call_id,
            kind: serde_json::to_value(call.kind)
                .ok()
                .and_then(|kind| kind.as_str().map(str::to_owned)),
            title: Some(&call.title),
            status: Some(call.status),
            input: call.raw_input.as_ref(),
            output: None,
            says: &call.says,
        }
    }

    pub(super) fn more(more: &'a ToolCallUpdate) -> Self {
        Self {
            id: &more.tool_call_id,
            kind: None,
            title: more.title.as_deref(),
            status: more.status,
            input: more.raw_input.as_ref(),
            output: Some(more.raw_output.as_ref()),
            says: &more.says,
        }
    }

    /// The call as it is now. Some agents, Claude Code among them, send a call's input only in a later update, and its
    /// result as content without its diff: what was said before carries on.
    pub(super) fn over(&self, known: Option<&Call>) -> Call {
        let known = known.cloned().unwrap_or_default();
        let input = self.input.filter(|input| !input.is_null());
        Call {
            kind: match (&self.kind, known.kind.as_str()) {
                (Some(kind), _) => kind.clone(),
                (None, "") => "other".to_owned(),
                (None, _) => known.kind,
            },
            title: self.title.map_or(known.title, str::to_owned),
            command: input.and_then(command_of).or(known.command),
            input: (input.map(|input| digest_of(&stringify(input)))).or(known.input),
            changes: changes_in(self.says).or(known.changes),
        }
    }

    /// Whether it says the call runs still: it began, or says how it stands and that isn't ended.
    pub(super) fn says_it_runs(&self) -> bool {
        self.kind.is_some() || self.status.is_some()
    }

    /// The call as one that finished, where it says it did.
    pub(super) fn finished(&self, call: &Call) -> Option<Finished> {
        let failed = match self.status? {
            ToolCallStatus::Completed => false,
            ToolCallStatus::Failed => true,
            _ => return None,
        };
        Some(Finished {
            key: call.key(self.id),
            shown: (call.command.clone()).unwrap_or_else(|| plain_title(&call.title)),
            failed,
            output: self.output.map_or_else(String::new, |output| {
                let whole = output.map_or_else(|| "null".to_owned(), stringify);
                digest_of(&slice_to(&whole, COMPARED))
            }),
        })
    }
}

impl Call {
    /// A tool call, as the same one again is known: its kind and its command, or its whole input with what its diffs change.
    /// Never its title alone: Claude Code titles every edit to a file alike, and leaves the text an edit writes out of its
    /// input for Althar, so only its diff tells two edits to a file apart. A call with nothing else to tell it by is its
    /// own, and never the same as another.
    fn key(&self, id: &str) -> String {
        let kind = &self.kind;
        match (&self.command, &self.input, &self.changes) {
            (Some(command), ..) => format!("{kind}:{command}"),
            (None, None, None) => format!("{kind}:#{id}"),
            (None, input, changes) => {
                let said = |of: &Option<String>| of.clone().unwrap_or_default();
                format!("{kind}:{}|{}", said(input), said(changes))
            }
        }
    }
}

/// What an agent repeats, as it is shown, and how many times it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repeated {
    pub shown: String,
    pub times: usize,
}

/// The same call to the same end, again and again: three times failing, or four however it went, or two calls taking turns
/// three times each.
pub fn repeated(finished: &[Finished]) -> Option<Repeated> {
    let last = finished.last()?;
    let same =
        |a: &Finished, b: &Finished| a.key == b.key && a.output == b.output && a.failed == b.failed;
    let times = (finished.iter().rev())
        .take_while(|call| same(call, last))
        .count();
    if (last.failed && times >= 3) || times >= 4 {
        return Some(Repeated {
            shown: last.shown.clone(),
            times,
        });
    }
    let six = &finished[finished.len().checked_sub(6)?..];
    let other = &six[4];
    let alternates = other.key != last.key
        && (six.iter().enumerate())
            .all(|(at, call)| same(call, if at % 2 == 0 { other } else { last }));
    alternates.then(|| Repeated {
        shown: format!("{}` and `{}", other.shown, last.shown),
        times: 3,
    })
}
