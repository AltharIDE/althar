//! What an agent reads of a project's canvases: the list of them, and one's versions and comments (`listTool` and
//! `readTool`, packages/runtime/src/coordinator/canvases/canvases.ts).

use std::path::{Path, PathBuf};

use althar_kit::js::{length, trim};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{Lane, ReadError};
use althar_rules::json::Json;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};
use althar_wire::generated::CanvasSummary;
use serde_json::Value;

use super::reading;
use crate::{Queries, canvases};

/// Where a folder keeps its copies of canvases.
const FOLDER: [&str; 2] = [".althar", "canvases"];
/// The most characters a canvas's name has.
const NAME: usize = 60;
/// The most read of what an agent gives for one.
const LONGEST: usize = 200;

/// What the canvases' tools fail with, other than by refusing, is in the log alone.
fn died(error: ReadError) -> Failure {
    Failure::Died(error.to_string())
}

fn refuse(why: impl Into<String>) -> Failure {
    Failure::Refused(why.into())
}

/// A field of what the agent gave; none for null, as for one left out.
fn field<'a>(input: &'a Option<Json>, key: &str) -> Option<&'a Json> {
    let value = input.as_ref().and_then(|input| input.field(key));
    value.filter(|value| !matches!(value, Json::Null))
}

fn flag(input: &Option<Json>, key: &str) -> Result<bool, Failure> {
    match field(input, key) {
        None => Ok(false),
        Some(Json::Bool(flag)) => Ok(*flag),
        Some(_) => Err(refuse(format!("{key} should be true or false."))),
    }
}

fn text<'a>(input: &'a Option<Json>, key: &str) -> Result<Option<&'a str>, Failure> {
    let Some(value) = field(input, key) else {
        return Ok(None);
    };
    let Some(text) = value.text().map(trim) else {
        return Err(refuse(format!("{key} should be text.")));
    };
    let long = length(text);
    if long > LONGEST {
        let why = format!("{key} is {long} characters long; it can be at most {LONGEST}.");
        return Err(refuse(why));
    }
    if text.contains('\0') {
        return Err(refuse(format!("{key} can’t hold a null character.")));
    }
    Ok((!text.is_empty()).then_some(text))
}

/// Lowercase words, with one hyphen between two.
fn is_name(name: &str) -> bool {
    let word = |word: &str| {
        !word.is_empty()
            && (word.bytes()).all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    name.len() <= NAME && name.split('-').all(word)
}

fn name(input: &Option<Json>) -> Result<String, Failure> {
    let Some(name) = text(input, "name")? else {
        return Err(refuse(
            "Give the canvas’s name, in lowercase words and hyphens, such as login-flow.",
        ));
    };
    if is_name(name) {
        return Ok(name.to_owned());
    }
    Err(refuse(format!(
        "{name} isn’t a canvas’s name: lowercase letters, digits and single hyphens, at most {NAME} characters, such as login-flow."
    )))
}

fn plural(many: f64, one: &str, others: &str) -> String {
    format!("{many} {}", if many == 1.0 { one } else { others })
}

/// Whose a version is, or a copy.
fn whose(coordinator: bool, task: Option<&str>) -> String {
    if coordinator {
        "the coordinator".to_owned()
    } else {
        format!("the lead of {}", task.unwrap_or("a task"))
    }
}

/// A copy of a canvas in a folder an agent works in.
struct Copy {
    canvas_id: String,
    at: PathBuf,
    /// Beside the one it is of, where its agent had edits of its own.
    aside: bool,
    says: String,
}

/// `canvas_list`.
pub(super) async fn list(queries: Queries, call: Call) -> Result<Answer, Failure> {
    let archived = flag(&call.input, "archived")?;
    let project = call.access.project_id;
    let said = queries.read_kept(
        Lane::Background,
        move |connection, _| {
            let all = canvases::list(connection, &project, archived)?;
            let copies = rows(
                connection,
                "SELECT k.canvas_id, k.folder, k.path, k.version, t.title AS task_title, h.kind AS thread_kind
              FROM canvas_copies k JOIN threads h ON h.id = k.thread_id LEFT JOIN tasks t ON t.id = k.task_id
              JOIN canvases c ON c.id = k.canvas_id WHERE c.project_id = ?1",
                [&project],
                |row| {
                    let (folder, path): (String, String) = (row.get(1)?, row.get(2)?);
                    let (version, task): (i64, Option<String>) = (row.get(3)?, row.get(4)?);
                    let kind: String = row.get(5)?;
                    Ok(Copy {
                        canvas_id: row.get(0)?,
                        at: Path::new(&folder).join(FOLDER[0]).join(FOLDER[1]).join(&path),
                        aside: path.contains('@'),
                        says: format!(
                            "{} has a copy of v{version}",
                            whose(kind == "coordinator", task.as_deref())
                        ),
                    })
                },
            )?;
            Ok((all, copies))
        },
        // Whether a copy is still there is asked of the disk.
        |(all, copies), _| Ok(listed(&all, &copies)),
    );
    said.await.map(Answer::Text).map_err(died)
}

fn listed(all: &[CanvasSummary], copies: &[Copy]) -> String {
    if all.is_empty() {
        return "This project has no canvases yet. Draw one: write its files in .althar/canvases/<name>/ in your folder, then canvas_publish.".to_owned();
    }
    let mut lines = vec!["The project’s canvases, newest first:".to_owned()];
    for one in all {
        // As the wire has it: its words are read by their names there.
        let latest = serde_json::to_value(&one.latest).unwrap_or_default();
        let by = whose(
            latest["by"]["role"] == "coordinator",
            latest["by"]["taskTitle"].as_str(),
        );
        lines.push(format!(
            "- {}: {} ({}), v{} by {by}, {}",
            one.name,
            said(&latest["title"]),
            said(&latest["kind"]),
            said(&latest["number"]),
            said(&latest["at"])
        ));
        if let Some(group) = &one.group {
            lines.push(format!("  in the group {group}"));
        }
        let open = f64::from(one.open_comments);
        if open != 0.0 {
            let open = plural(open, "open comment", "open comments");
            lines.push(format!("  {open}: canvas_read shows them"));
        }
        let held: Vec<&str> = (copies.iter())
            .filter(|copy| copy.canvas_id == one.id && !copy.aside && copy.at.exists())
            .map(|copy| copy.says.as_str())
            .collect();
        if !held.is_empty() {
            lines.push(format!("  {}", held.join("; ")));
        }
        if one.archived {
            lines.push("  archived".to_owned());
        }
    }
    lines.join("\n")
}

/// A value as a template writes it.
fn said(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        value => (value.as_f64()).map_or_else(|| value.to_string(), |number| number.to_string()),
    }
}

/// `canvas_read`.
pub(super) async fn read(queries: Queries, call: Call) -> Result<Answer, Failure> {
    let name = name(&call.input)?;
    let project = call.access.project_id;
    let asked = name.clone();
    let found = reading(&queries, move |connection, _| {
        let canvas = first(
            connection,
            "SELECT id, name, title, group_name, archived_at FROM canvases WHERE project_id = ?1 AND name = ?2",
            [&project, &asked],
            |row| {
                let group: Option<String> = row.get(3)?;
                let archived: Option<String> = row.get(4)?;
                let (name, title): (String, String) = (row.get(1)?, row.get(2)?);
                let archived = archived.map_or("", |_| " (archived)");
                let group = group.map_or(String::new(), |group| format!(", in the group {group}"));
                let head = format!("{name}: {title}{archived}{group}.");
                Ok((row.get::<_, String>(0)?, head))
            },
        )?;
        let Some((id, head)) = canvas else {
            return Ok(None);
        };
        let versions = canvases::versions(connection, &id, "ORDER BY v.number")?;
        let comments = canvases::comments(connection, &id)?;
        Ok(Some(told(head, &versions, &comments)))
    });
    match found.await.map_err(died)? {
        Some(said) => Ok(Answer::Text(said)),
        None => Err(refuse(format!(
            "No canvas is called {name} in this project. canvas_list lists them."
        ))),
    }
}

/// A canvas's versions, and the comments on it: those open, then those answered.
fn told(head: String, versions: &[Value], comments: &[Value]) -> String {
    let mut lines = vec![head, "Versions:".to_owned()];
    lines.extend(versions.iter().map(version));
    let (open, done): (Vec<&Value>, Vec<&Value>) =
        (comments.iter()).partition(|comment| comment["resolved"].is_null());
    lines.push(if open.is_empty() {
        "No open comments.".to_owned()
    } else {
        "Open comments, which the person sent (canvas_resolve them once a version answers them):"
            .to_owned()
    });
    lines.extend(open.into_iter().map(comment));
    if !done.is_empty() {
        lines.push("Answered:".to_owned());
        lines.extend(done.into_iter().map(comment));
    }
    lines.join("\n")
}

fn version(one: &Value) -> String {
    let by = whose(
        one["by"]["taskId"].is_null(),
        one["by"]["taskTitle"].as_str(),
    );
    let based = match &one["base"] {
        Value::Null => String::new(),
        base => format!(" on v{}", said(base)),
    };
    let note = (one["note"].as_str()).map_or(String::new(), |note| format!(" — {note}"));
    let files = plural(one["files"].as_f64().unwrap_or_default(), "file", "files");
    format!(
        "- v{}{based} by {by}, {}: {} ({}), {files}{note}",
        said(&one["number"]),
        said(&one["at"]),
        said(&one["entry"]),
        said(&one["kind"])
    )
}

fn comment(one: &Value) -> String {
    let line = format!(
        "- [{}] on v{}, {}: {}",
        said(&one["id"]),
        said(&one["version"]),
        anchor(&one["anchor"]),
        said(&one["body"]).replace('\n', " ")
    );
    let resolved = &one["resolved"];
    if resolved.is_null() {
        return line;
    }
    let by = match &resolved["byVersion"] {
        Value::Null => String::new(),
        by => format!(" by v{}", said(by)),
    };
    let note = (resolved["note"].as_str()).map_or(String::new(), |note| format!(": {note}"));
    format!("{line}\n  answered{by}{note}")
}

/// Where on a canvas a comment points, in words.
fn anchor(anchor: &Value) -> String {
    // As `Math.round`: a half goes up, and what rounds to nothing has no sign.
    let hundredths =
        |key: &str| (anchor[key].as_f64().unwrap_or(f64::NAN) * 100.0 + 0.5).floor() + 0.0;
    match anchor["kind"].as_str() {
        Some("whole") => "on the whole canvas".to_owned(),
        Some("passage") => {
            let under = (anchor["heading"].as_str())
                .map_or(String::new(), |heading| format!(" under {heading}"));
            format!("on “{}”{under}", said(&anchor["text"]))
        }
        Some("area") => format!(
            "on an area {}% across and {}% down, {}% by {}% of it",
            hundredths("x"),
            hundredths("y"),
            hundredths("width"),
            hundredths("height")
        ),
        Some("element") => {
            let text = match anchor["text"].as_str() {
                None | Some("") => String::new(),
                Some(text) => format!(": “{text}”"),
            };
            let page = (anchor["page"].as_str())
                .map_or(String::new(), |page| format!(" of the page {page}"));
            let board = (anchor["board"].as_str()).map_or(String::new(), |board| {
                format!(" on the board {board}{page}")
            });
            format!(
                "on {} ({}){text}{board}",
                said(&anchor["label"]),
                said(&anchor["selector"])
            )
        }
        // A kind this Althar doesn't know, as the TypeScript says it.
        _ => "undefined".to_owned(),
    }
}
