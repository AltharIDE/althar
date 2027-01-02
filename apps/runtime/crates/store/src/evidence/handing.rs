//! What a lead shows of its work when it finishes a step, as it hands it (packages/runtime/src/store/artifacts/evidence.ts):
//! evidence that the change does what it should, in whatever form fits the task, each with a caption saying what it shows, and
//! what it couldn't show. And the pictures it shows in its thread at any time. A picture is a file in the task's worktree,
//! read as the call comes and kept in the artifact store once the step is taken; the file itself stays where it is, and
//! needn't be committed. What can't be kept is refused, with what to do about it.

use std::collections::HashMap;
use std::path::Path;

use althar_kit::js::{self, length, patterns, slice, to_tenth, trim};
use althar_record::fields;
use althar_record::json::Json;
use rusqlite::Connection;

use crate::artifacts::handed::{Keeper, PICTURE_KEPT, Place, inside, unkept};
use crate::artifacts::picture_type;
use crate::reads::{ReadError, first};
use crate::system::paths;

/// How much of a command's output, or a text, is kept: its end, cut at a line.
const TEXT_KEPT: usize = 12_000;
/// How many pieces of evidence a step keeps, and how many pictures one show does.
const MOST: usize = 24;

patterns! {
    PICTURE_NAME = any_case(r"\.(png|jpe?g|gif|webp)$");
    /// What a note's caption says where it says only that there was nothing to show: "Nothing to show", "No evidence to check".
    NOTHING_TO_SHOW = any_case(r"^(?:there (?:is|was|'s) )?(?:nothing|none|no evidence)\b[^.\n]{0,40}?\b(?:show|shown|check|checked|verify|verified|test|tested|evidence)\b");
}

/// What the lead is told of what it handed that can't be kept, in the tool's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(pub String);

fn refuse<T>(words: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal(words.into()))
}

/// A piece of evidence, as `finish_step` was given it.
#[derive(Clone, Debug, PartialEq)]
pub struct Given(Json);

impl Given {
    fn text(&self, name: &str) -> Option<&str> {
        self.0.text_of(name)
    }

    fn kind(&self) -> &str {
        self.text("kind").unwrap_or_default()
    }

    fn caption(&self) -> &str {
        trim(self.text("caption").unwrap_or_default())
    }

    fn is(&self, name: &str) -> bool {
        self.0.get(name) == Some(&Json::Bool(true))
    }

    /// Whether it is shown as a picture.
    fn is_pictured(&self) -> bool {
        matches!(self.kind(), "screenshot" | "recording")
    }

    /// The picture of the computer's screen it names, taken in this task.
    fn capture(&self) -> Option<&str> {
        self.text("computer_capture")
    }

    /// Whether it says only that there was nothing to show: blank, or captioned "Nothing to show" over a line of why. It shows
    /// nothing, so it isn't kept, and a step with nothing else draws no "What it checked". Every other note is kept.
    fn says_nothing(&self) -> bool {
        let text = trim(self.text("text").unwrap_or_default());
        self.kind() == "note"
            && ((self.caption().is_empty() && text.is_empty())
                || (NOTHING_TO_SHOW.test(self.caption()) && length(text) <= 280))
    }
}

/// The evidence a call gave.
pub fn given_in(evidence: Option<&Json>) -> Vec<Given> {
    match evidence {
        Some(Json::List(pieces)) => pieces.iter().cloned().map(Given).collect(),
        _ => Vec::new(),
    }
}

/// A picture named, found and read, before it is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its bytes; none for one too large to keep.
    bytes: Option<Vec<u8>>,
    size: usize,
    name: String,
    /// The worktree it is in, as the task names it, and where in it, the way git and the person write it; none for one of the
    /// computer's screen.
    at: Option<(String, String)>,
}

/// A piece of evidence, with its picture where it shows one.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    given: Given,
    found: Option<Found>,
}

/// The computer screenshots a call names, each as it was kept, or why it can't be used.
pub type Captures = HashMap<String, Result<Found, Refusal>>;

/// The screenshots of the computer a call names, by id.
pub fn captures_named(given: &[Given]) -> Vec<String> {
    let named = given.iter().filter_map(Given::capture);
    named.map(str::to_owned).collect()
}

/// A computer screenshot a thread's agent took, by its item: its digest and what it is.
pub fn capture_of(
    connection: &Connection,
    thread_id: &str,
    capture: &str,
) -> Result<Option<(String, String)>, ReadError> {
    first(
        connection,
        "SELECT a.sha256, a.media_type FROM thread_items i
      JOIN artifact_links l ON l.subject_id = i.id AND l.project_id = i.project_id AND l.subject_type = 'thread_item'
      JOIN artifacts a ON a.id = l.artifact_id AND a.project_id = i.project_id AND a.kind = 'image'
      WHERE i.id = ?1 AND i.thread_id = ?2 AND a.size <= ?3
        AND i.kind = 'pictures' AND json_extract(i.content, '$.source') = 'computer'
      LIMIT 1",
        (capture, thread_id, PICTURE_KEPT as i64),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// A computer screenshot as it was kept, its bytes read; refused where it isn't there any more.
pub fn captured(kept: Option<(Vec<u8>, String)>) -> Result<Found, Refusal> {
    let Some((bytes, media_type)) = kept else {
        return refuse("That computer screenshot is unavailable in this task.");
    };
    let name = match media_type.as_str() {
        "image/jpeg" => "computer.jpg",
        _ => "computer.png",
    };
    Ok(Found {
        size: bytes.len(),
        bytes: Some(bytes),
        name: name.to_owned(),
        at: None,
    })
}

/// Reads the picture a path names, from inside the task's worktrees (or the coordinator's copies). A relative path is of
/// whichever folder holds it, in order: a task of several repositories, or the coordinator in any of its copies, names it as it
/// sees it.
fn find_picture(path: &str, worktrees: &[String], place: &str) -> Result<Found, Refusal> {
    let Some(at_first) = worktrees.first() else {
        return refuse(format!(
            "Althar keeps a screenshot only from {place}, and this has none."
        ));
    };
    let paths = paths();
    let candidates: Vec<String> = match paths.is_absolute(path) {
        true => vec![path.to_owned()],
        false => (worktrees.iter())
            .map(|folder| paths.resolve(&[folder, path]))
            .collect(),
    };
    let there = |one: &&String| std::fs::metadata(one).is_ok();
    let held = (candidates.iter().find(there)).or_else(|| candidates.first());
    let Some(real) = held.and_then(|held| inside(held, worktrees)) else {
        return refuse(format!(
            "Althar couldn’t find {path} in {place}. Save the picture there, and name it from there."
        ));
    };
    if !PICTURE_NAME.test(&real.to_string_lossy()) {
        return refuse(format!(
            "{path} isn’t a picture Althar shows: a PNG, JPEG, GIF or WebP. A recording is kept as a GIF; otherwise describe it in a note."
        ));
    }
    let found = std::fs::metadata(&real)
        .ok()
        .filter(|found| found.is_file());
    let bytes = |size: usize| match size > PICTURE_KEPT {
        true => Some(None),
        false => std::fs::read(&real).ok().map(Some),
    };
    let size = found.map(|found| usize::try_from(found.len()).unwrap_or(usize::MAX));
    let Some((size, bytes)) = size.and_then(|size| Some((size, bytes(size)?))) else {
        return refuse(format!("{path} isn’t a file."));
    };
    let within = |root: &String| {
        let real_root = Path::new(root).canonicalize().ok()?;
        let file = real.strip_prefix(real_root).ok()?;
        let parts = file.components();
        let parts: Vec<_> = parts
            .map(|part| part.as_os_str().to_string_lossy())
            .collect();
        Some((root.clone(), parts.join("/")))
    };
    let at = worktrees.iter().find_map(within);
    let at = at.unwrap_or_else(|| (at_first.clone(), real.to_string_lossy().into_owned()));
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    Ok(Found {
        bytes,
        size,
        name: name.into_owned(),
        at: Some(at),
    })
}

/// A piece without a picture: a run is what ran and how it went; a response or a log, what it said. A claim without them is a
/// note, or unverified.
fn is_whole(piece: &Given, which: &str) -> Result<(), Refusal> {
    let kind = piece.kind();
    let missing = |name: &str| trim(piece.text(name).unwrap_or_default()).is_empty();
    if matches!(kind, "command" | "test_run")
        && (missing("command")
            || !matches!(piece.0.get("exit_code"), Some(Json::Number(_)))
            || piece.text("output").is_none())
    {
        let kind = if kind == "command" { kind } else { "test run" };
        return refuse(format!(
            "{which} is a {kind}: give what you ran in `command`, its `exit_code`, and what it printed in `output` (the part that shows the result; empty if it printed nothing). What you didn't run belongs in `unverified`."
        ));
    }
    let said = piece.text("text").or_else(|| piece.text("output"));
    if matches!(kind, "response" | "log") && trim(said.unwrap_or_default()).is_empty() {
        return refuse(format!(
            "{which} is a {kind}: give what it said, in `text`."
        ));
    }
    Ok(())
}

/// Reads the evidence a lead gave, refusing what can't be kept with what to do about it: a caption is needed, a screenshot
/// names a picture in the worktree, a command says what it ran. It reads files: off the threads that answer.
pub fn read_evidence(
    given: Vec<Given>,
    worktrees: &[String],
    captures: &Captures,
) -> Result<Vec<Read>, Refusal> {
    let count = given.len();
    if count > MOST {
        return refuse(format!(
            "That's {count} pieces of evidence; Althar keeps up to {MOST}. Keep what shows the most."
        ));
    }
    let mut read = Vec::new();
    for (index, piece) in given.into_iter().enumerate() {
        let which = format!("Evidence {}", index + 1);
        if piece.caption().is_empty() {
            return refuse(format!("{which} needs a caption: a line on what it shows."));
        }
        let path = piece.text("path");
        let found = if let Some(capture) = piece.capture() {
            let known = captures.get(capture);
            let Some(known) = known.filter(|_| piece.kind() == "screenshot" && path.is_none())
            else {
                return refuse(format!(
                    "{which} must name either a worktree picture or one computer screenshot captured in this task."
                ));
            };
            Some(known.clone()?)
        } else if piece.is_pictured() {
            let path = trim(path.unwrap_or_default());
            if path.is_empty() {
                return refuse(format!(
                    "{which} is a {}: give the picture’s path in the worktree, in `path`.",
                    piece.kind()
                ));
            }
            Some(find_picture(path, worktrees, "the task’s worktree")?)
        } else {
            is_whole(&piece, &which)?;
            None
        };
        read.push(Read {
            given: piece,
            found,
        });
    }
    Ok(read)
}

/// The files evidence names, each with its worktree: left out of what must be committed.
pub fn evidence_files(read: &[Read]) -> Vec<(String, String)> {
    let found = read.iter().filter_map(|piece| piece.found.as_ref());
    found.filter_map(|found| found.at.clone()).collect()
}

/// A text's end, up to what is kept, from a line; and how many lines before it went.
fn text_kept(whole: &str) -> (String, usize) {
    let all = length(whole);
    if all <= TEXT_KEPT {
        return (whole.to_owned(), 0);
    }
    let mut kept = slice(whole, all - TEXT_KEPT, all);
    let mut from = all - TEXT_KEPT;
    if let Some((cut, rest)) = kept.split_once('\n')
        && !rest.is_empty()
    {
        from += length(cut) + 1;
        kept = rest.to_owned();
    }
    let gone = js::slice_to(whole, from);
    (kept, gone.matches('\n').count())
}

/// The pictures handed, by what names the view each shows, as `keep_evidence` keeps it: known before any is kept.
pub fn views_handed(read: &[Read]) -> Vec<Json> {
    let pictures =
        (read.iter()).filter(|one| one.found.is_some() && !one.given.caption().is_empty());
    let named = |Read { given, .. }: &Read| {
        let view = given.text("view").map(trim);
        fields! {
            "caption" => given.caption(),
            "view" if view.filter(|view| !view.is_empty()),
            "before" if given.is("before").then_some(true),
        }
    };
    pictures.map(named).collect()
}

/// Keeps the evidence read that shows anything: its pictures in the artifact store, for the item they belong to; its texts to
/// their ends. As a step's result keeps it.
pub async fn keep_evidence(keeper: &Keeper, place: &Place, read: Vec<Read>) -> Vec<Json> {
    let mut kept = Vec::new();
    for Read { given, found } in read {
        if given.says_nothing() {
            continue;
        }
        let said = given.text("output").or_else(|| given.text("text"));
        let said = said.filter(|said| !trim(said).is_empty()).map(text_kept);
        let (text, dropped) = said.unzip();
        let pictured = found.is_some();
        let (picture, at) = match found {
            None => (None, None),
            Some(found) => {
                let name = Some(found.name);
                let picture = match found.bytes {
                    Some(bytes) => keeper.picture(place, bytes, "", name).await,
                    None => unkept("", found.size, name, "too_large"),
                };
                (Some(picture), found.at)
            }
        };
        let (worktree, path) = at.unzip();
        let named = |name| Some(trim(given.text(name)?)).filter(|text| !text.is_empty());
        let is = |name| (pictured && given.is(name)).then_some(true);
        kept.push(fields! {
            "kind" => given.kind(),
            "caption" => given.caption(),
            "picture" => picture,
            "path" => path,
            "worktree" => worktree,
            "command" => named("command"),
            "exit" => given.0.get("exit_code").cloned().unwrap_or(Json::Null),
            "text" => text,
            "dropped" => dropped.unwrap_or_default() as f64,
            "view" if named("view").filter(|_| pictured),
            "option" if is("option"),
            "before" if is("before"),
        });
    }
    kept
}

/// What couldn't be shown, as the lead said it: each line once, none empty. None where it gave no list, so what an earlier
/// step said stands.
pub fn unverified_of(given: Option<&Json>) -> Option<Vec<String>> {
    let Some(Json::List(lines)) = given else {
        return None;
    };
    let mut each: Vec<String> = Vec::new();
    for line in lines {
        if let Json::Text(line) = line
            && let line = trim(line)
            && !line.is_empty()
            && !each.iter().any(|one| one == line)
        {
            each.push(line.to_owned());
        }
    }
    Some(each)
}

/// What the lead is told when it finishes without saying what the task built; or, settling, when its round changed the work.
pub fn built_ask(changed: bool) -> String {
    let say = if changed {
        "Settling changed the work, so say again"
    } else {
        "Say"
    };
    format!(
        "{say} what the task has built, as it stands now, in `built`: what it does for the person now, the main changes and where they are, anything left open or decided along the way, and what they should do next. A few lines or a short list, about where it ended, not how it got there. Then call finish_step again."
    )
}

/// A picture to show in the thread, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Showing {
    caption: String,
    bytes: Vec<u8>,
    name: String,
    at: (String, String),
}

/// What a picture's name says it is, by its end.
fn named_type(name: &str) -> &'static str {
    let name = name.to_ascii_lowercase();
    match name.rsplit('.').next().unwrap_or_default() {
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/jpeg",
    }
}

fn megabytes(bytes: usize) -> String {
    format!("{} MB", to_tenth(bytes as f64 / (1024.0 * 1024.0)))
}

/// Reads the pictures shown, in order, refusing the whole show with why where one can't be: too large, or not what its name
/// says. `place` names the folders for the agent. It reads files: off the threads that answer.
pub fn read_shown(
    given: &[Json],
    worktrees: &[String],
    place: Option<&str>,
) -> Result<Vec<Showing>, Refusal> {
    if given.is_empty() {
        return refuse(
            "Name the pictures to show, each with its path in the worktree and a caption.",
        );
    }
    if given.len() > MOST {
        return refuse(format!(
            "That's {} pictures; Althar shows up to {MOST} at once. Show what matters most, or show them in turns.",
            given.len()
        ));
    }
    let mut read = Vec::new();
    for (index, piece) in given.iter().enumerate() {
        let which = format!("Picture {}", index + 1);
        let text = |name| trim(piece.text_of(name).unwrap_or_default());
        let (caption, path) = (text("caption"), text("path"));
        if caption.is_empty() {
            return refuse(format!("{which} needs a caption: a line on what it shows."));
        }
        if path.is_empty() {
            return refuse(format!(
                "{which} needs its path in the worktree, in `path`."
            ));
        }
        let found = find_picture(path, worktrees, place.unwrap_or("the task’s worktree"))?;
        let (Some(bytes), Some(at)) = (found.bytes, found.at) else {
            return refuse(format!(
                "{path} is {}; Althar shows pictures up to {} MB. Take it smaller, or of only the part that matters.",
                megabytes(found.size),
                PICTURE_KEPT / (1024 * 1024)
            ));
        };
        let named = named_type(&found.name);
        if picture_type(&bytes) != Some(named) {
            let named = named.trim_start_matches("image/").to_uppercase();
            return refuse(format!(
                "{path} isn’t the picture its name says: its contents aren’t a {named}."
            ));
        }
        read.push(Showing {
            caption: caption.to_owned(),
            bytes,
            name: found.name,
            at,
        });
    }
    Ok(read)
}

/// Keeps the pictures read, in the artifact store, for the item that shows them: each as the item keeps it, by its place in the
/// store, and where it was, so it needn't be committed.
pub async fn keep_shown(keeper: &Keeper, place: &Place, read: Vec<Showing>) -> Vec<Json> {
    let mut kept = Vec::new();
    for one in read {
        let picture = keeper.picture(place, one.bytes, "", Some(one.name)).await;
        let (worktree, path) = one.at;
        kept.push(fields! { "caption" => one.caption, "picture" => picture, "path" => path, "worktree" => worktree });
    }
    kept
}
