//! A call's input read before its tool runs, as `defineTool` has it read (packages/runtime/src/store/tools/toolDefinition.ts):
//! by the tool's schema ([`crate::takes`]), or by a reading of its own, which is here. What a reading answers is JSON of
//! the same shape as the TypeScript's, so the two are compared as they are; a tool's area reads its own types from it.

mod computer;
mod page;
mod plain;
mod screenshot;

use althar_rules::json::Json;

use crate::catalog::{Catalog, Reads, Tool, Without};
use crate::takes::How;

/// A reading of a tool's own: what its call is given, or why it isn't called.
type Own = fn(&Catalog, &str, &Json) -> Result<Option<Json>, String>;

/// The reading of its own a tool has, by its key.
fn own(key: &str) -> Option<Own> {
    Some(match key {
        "computer" => |catalog, _, input| computer::read(catalog, input).map(Some),
        "install_dependencies" => |_, _, input| Ok(plain::repository(input)),
        "record_setup" => |_, _, input| Ok(Some(plain::setup(input))),
        "report_goal" => |_, _, input| plain::goal_report(input).map(Some),
        "run_it" => |_, _, input| Ok(plain::how_far(input)),
        "screenshot" => |_, _, input| screenshot::read(input).map(Some),
        // Read where it goes: its own tag's name there, or the host's tag on the person's word.
        "push_tag (lead)" => |_, _, input| Ok(Some(input.clone())),
        key if key.starts_with("page_") => |_, name, input| page::read(name, input).map(Some),
        key if key.starts_with("canvas_") => |_, _, input| Ok(Some(plain::record(input))),
        _ => return None,
    })
}

/// What a tool's call is given of its input: none where it takes none, or its reading says so; else why it isn't called, in
/// the words its agent is told.
pub fn read(catalog: &Catalog, tool: &Tool, input: &Json) -> Result<Option<Json>, String> {
    match &tool.takes {
        Reads::Said(Without::Nothing) => Ok(None),
        Reads::Said(Without::ItsOwn) => match own(&tool.key) {
            Some(own) => own(catalog, &tool.name, input),
            // A test holds every tool that says so to have one.
            None => Err(format!(
                "Althar can’t read what {} is given yet.",
                tool.name
            )),
        },
        Reads::Takes(takes) => match takes.read(input, How::default()) {
            Ok(read) => Ok(Some(read)),
            Err(issues) => {
                let unreadable = tool.unreadable.as_deref().unwrap_or("{why}");
                Err(unreadable.replacen("{why}", &issues.written(), 1))
            }
        },
    }
}

/// The tools that say they read their input themselves and have no reading here.
pub fn unread(catalog: &Catalog) -> Vec<&str> {
    (catalog.tools.iter())
        .filter(|tool| matches!(tool.takes, Reads::Said(Without::ItsOwn)))
        .filter(|tool| own(&tool.key).is_none())
        .map(|tool| tool.key.as_str())
        .collect()
}
