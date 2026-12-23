//! What a turn hands back, as the thread shows it beside its words (the renderer's `shared/items/handed.ts`): the
//! pictures it made, as one set of screenshots; the markdown documents it wrote or pointed at, each a card that opens in
//! the side panel; and other files it pointed at, each a card, a CSV or TSV in the task's folder with its first rows as a
//! small table. A command's output stays in its tool call. Files it changed in passing are the task's change, not
//! something it handed back, so they make no card.
//!
//! Only what the person can open is a document: a markdown file written outside the task's folder (an agent's own
//! bookkeeping) is not handed back, and one it merely pointed at from there is a plain file line, not a card that can't
//! be read.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use althar_contract::{
    CommandOutput, FileMention, FileMentionHow, Picture, PictureUnkept, ThreadItem,
};
use althar_words::words;

use super::images::picture_url;
use super::model::{id_of, tool_call};
use crate::shared::thread::model::{ToolKind, ToolState};

/// A command's output as far as it has come, while it runs: its last lines, and how many came before them.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputSoFar {
    pub text: String,
    pub dropped: f64,
}

/// What a command shows in its tool call: its output so far while it runs, or how much it printed once it ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ran {
    Running { text: String, dropped: f64 },
    Ended { output: CommandOutput },
}

/// A command's state for its tool call: none for a call that isn't a command, or one from before Althar kept output.
pub fn ran_of(
    tool_kind: &str,
    output: Option<&CommandOutput>,
    state: ToolState,
    so_far: Option<&OutputSoFar>,
) -> Option<Ran> {
    if let Some(output) = output {
        return Some(Ran::Ended {
            output: output.clone(),
        });
    }
    if state != ToolState::Running || (tool_kind != "execute" && so_far.is_none()) {
        return None;
    }
    Some(Ran::Running {
        text: so_far.map(|so_far| so_far.text.clone()).unwrap_or_default(),
        dropped: so_far.map_or(0.0, |so_far| so_far.dropped),
    })
}

/// Whether a screenshot failed to be kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotStatus {
    Failed,
}

/// A screenshot, as Shots and the lightbox draw it.
// kit: thread/ImageRef once ported.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Shot {
    pub id: String,
    pub name: String,
    pub src: Option<String>,
    pub thumb: Option<String>,
    pub meta: Option<String>,
    pub status: Option<ShotStatus>,
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// A file a turn handed back: by the path it named, and that path as the person reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct HandedFile {
    pub id: String,
    pub path: String,
    pub shown: String,
    /// Its whole path: which file it is, what it is read by, and what follows its edits.
    pub whole: String,
    /// Its whole path, where it is in the task's folder, for the editor to open; none elsewhere.
    pub local: Option<String>,
    /// What kind of file, from its name: Markdown, CSV.
    pub kind: String,
    /// Its size, in words, where the agent said.
    pub size: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Handed {
    pub pictures: Vec<Shot>,
    /// Markdown documents: each reads in the side panel.
    pub documents: Vec<HandedFile>,
    /// Any other file it pointed at.
    pub files: Vec<HandedFile>,
}

impl Handed {
    /// Nothing handed back (the renderer's `NOTHING_HANDED`).
    pub fn is_nothing(&self) -> bool {
        self.pictures.is_empty() && self.documents.is_empty() && self.files.is_empty()
    }
}

/// A size in bytes, as people read it.
pub fn bytes_text(bytes: f64) -> String {
    let text = &words().app.conversation.handed;
    if bytes < 1024.0 {
        return text.bytes(bytes);
    }
    if bytes < 1024.0 * 1024.0 {
        return text.kilobytes((bytes / 1024.0 + 0.5).floor());
    }
    text.megabytes(bytes / (1024.0 * 1024.0))
}

fn has_extension(path: &str, any: &[&str]) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| any.iter().any(|one| extension.eq_ignore_ascii_case(one)))
}

pub fn is_markdown(path: &str) -> bool {
    has_extension(path, &["md", "markdown", "mdx"])
}

/// A CSV or TSV, which reads as a table (the runtime's `ReadTable`).
pub fn is_table(path: &str) -> bool {
    has_extension(path, &["csv", "tsv"])
}

fn name_of(path: &str) -> &str {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// A file's kind, from the end of its name.
pub fn kind_of(path: &str) -> String {
    let text = &words().app.conversation.handed;
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase())
        .filter(|extension| {
            !extension.is_empty() && extension.chars().all(|c| c.is_ascii_alphanumeric())
        });
    match extension {
        None => text.file.to_owned(),
        Some(extension) => text
            .kinds
            .get(&extension)
            .map_or_else(|| extension.to_uppercase(), str::to_owned),
    }
}

/// `decodeURIComponent`, for a `file://` address's path.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |byte: u8| (byte as char).to_digit(16);
        if bytes[at] == b'%'
            && at + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[at + 1]), hex(bytes[at + 2]))
        {
            out.push((high * 16 + low) as u8);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether a path is whole as Windows writes one: from a drive, or on a computer of the network.
fn is_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with(r"\\")
        || matches!(bytes, [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
}

/// A path with its folders apart by `/`, as git writes them and Windows takes them too. Only one of Windows' is
/// changed: elsewhere a name may hold a `\`.
fn slashed(path: &str, windows: bool) -> String {
    if windows {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    }
}

/// A `file://` address as its path, and any other as it is, its folders apart by `/`.
fn local_of(path: &str, worktree: Option<&str>) -> String {
    let local = match path.strip_prefix("file://") {
        Some(rest) => {
            let rest = percent_decoded(rest);
            // `file:///D:/a`: the drive's own path starts after the slash.
            match rest.strip_prefix('/') {
                Some(drive) if is_windows(drive) => drive.to_owned(),
                _ => rest,
            }
        }
        None => path.to_owned(),
    };
    let windows = is_windows(&local) || worktree.is_some_and(is_windows);
    slashed(&local, windows)
}

/// A worktree as [`local_of`] writes a path in it.
fn folder_of(worktree: &str) -> String {
    slashed(worktree, is_windows(worktree))
}

/// A path inside the worktree, from the worktree; a `file://` address as its path; any other, whole.
pub fn shown_path(path: &str, worktree: Option<&str>) -> String {
    let local = local_of(path, worktree);
    let inside = worktree.and_then(|worktree| {
        let inside = local.strip_prefix(&folder_of(worktree))?;
        inside.strip_prefix('/').map(str::to_owned)
    });
    inside.unwrap_or(local)
}

/// A file's whole path, which is which file it is: a `file://` address as its path, and one named from the task's
/// worktree put back under it.
pub fn whole_path(path: &str, worktree: Option<&str>) -> String {
    let local = local_of(path, worktree);
    match worktree {
        Some(worktree) if !local.starts_with('/') && !is_windows(&local) => {
            format!("{}/{local}", folder_of(worktree))
        }
        _ => local,
    }
}

/// A file's whole path, as the editor opens it: one named from the task's worktree is put back under it. Only one
/// inside the task's folder, where all its worktrees are, opens; none for anywhere else.
pub fn editor_path(path: &str, worktree: Option<&str>) -> Option<String> {
    let whole = whole_path(path, worktree);
    let worktree = folder_of(worktree?);
    // `slice(0, lastIndexOf('/'))`: with no slash, the index is -1 and the slice drops the last character.
    let folder = match worktree.rfind('/') {
        Some(at) => &worktree[..at],
        None => worktree
            .char_indices()
            .next_back()
            .map_or("", |(at, _)| &worktree[..at]),
    };
    (!folder.is_empty() && whole.starts_with(&format!("{folder}/"))).then_some(whole)
}

/// What one part of a turn handed back: its pictures and files, and, for a tool call, whether it finished.
#[derive(Clone, Debug, Default)]
pub struct PartHanded {
    pub id: String,
    pub pictures: Vec<Picture>,
    pub files: Vec<FileMention>,
    /// A tool call that didn't do what it set out to (declined, failed, stopped): what it would have written isn't
    /// there.
    pub undone: bool,
    /// What names a picture that doesn't name itself: a tool call's target.
    pub target: Option<String>,
}

fn is_picture_name(name: &str) -> bool {
    has_extension(name, &["png", "jpg", "jpeg", "gif", "webp"])
}

/// Everything a turn handed back, in order, each once: pictures by their digest, files by their path. A file a call
/// wrote counts only once the call finished.
pub fn handed_by(parts: &[PartHanded], worktree: Option<&str>) -> Handed {
    let text = &words().app.conversation.handed;
    let mut handed = Handed::default();
    let mut seen: HashSet<String> = HashSet::new();
    for part in parts {
        for (index, picture) in part.pictures.iter().enumerate() {
            let key = picture
                .digest
                .clone()
                .unwrap_or_else(|| format!("{}:{index}", part.id));
            if !seen.insert(key.clone()) {
                continue;
            }
            let named = picture.name.clone().or_else(|| {
                part.target
                    .as_deref()
                    .filter(|target| is_picture_name(target))
                    .map(|target| name_of(target).to_owned())
            });
            let name = named.unwrap_or_else(|| text.picture((handed.pictures.len() + 1) as f64));
            let mut facts = Vec::new();
            if let (Some(width), Some(height)) = (picture.width, picture.height) {
                facts.push(text.size(width.get(), height.get()));
            }
            facts.push(bytes_text(picture.bytes.get()));
            let mut shot = Shot {
                id: key,
                name,
                width: picture.width.map(|width| width.get()),
                height: picture.height.map(|height| height.get()),
                ..Default::default()
            };
            match &picture.digest {
                None => {
                    shot.status = Some(ShotStatus::Failed);
                    shot.meta = Some(
                        match picture.unkept.unwrap_or(PictureUnkept::Unkept) {
                            PictureUnkept::TooLarge => text.unkept.too_large,
                            PictureUnkept::Unsupported => text.unkept.unsupported,
                            PictureUnkept::Unkept => text.unkept.unkept,
                        }
                        .to_owned(),
                    );
                }
                Some(digest) => {
                    shot.src = Some(picture_url(digest, false));
                    shot.thumb = Some(picture_url(digest, true));
                    shot.meta = Some(facts.join(" · "));
                }
            }
            handed.pictures.push(shot);
        }
        for file in &part.files {
            let wrote = file.how == FileMentionHow::Wrote;
            if wrote && part.undone {
                continue;
            }
            let shown = shown_path(&file.path, worktree);
            if seen.contains(&format!("file:{shown}")) {
                continue;
            }
            let local = editor_path(&file.path, worktree);
            // Outside the task's folder it can't be read: written there it is the agent's own, pointed at there it
            // is a plain file.
            let markdown = is_markdown(&shown) && local.is_some();
            if is_markdown(&shown) && local.is_none() && wrote {
                continue;
            }
            // A file written in passing is the task's change; only a document it wrote, or a file it pointed at, is
            // handed back.
            if !markdown && wrote {
                continue;
            }
            seen.insert(format!("file:{shown}"));
            let card = HandedFile {
                id: format!("{}:{shown}", part.id),
                path: file.path.clone(),
                whole: whole_path(&file.path, worktree),
                local,
                kind: kind_of(&shown),
                size: file.bytes.map(|bytes| bytes_text(bytes.get())),
                shown,
            };
            if markdown {
                handed.documents.push(card);
            } else {
                handed.files.push(card);
            }
        }
    }
    handed
}

/// A command's output as the kit's Terminal takes it: its last lines shown, those before them a click away.
pub const LINES_SHOWN: usize = 8;

/// A command's output as lines: the last few, and those before them.
pub fn lines_of(output: &str) -> (Vec<&str>, Vec<&str>) {
    let mut all: Vec<&str> = output.split('\n').collect();
    if all.last() == Some(&"") {
        all.pop();
    }
    let split = all.len().saturating_sub(LINES_SHOWN);
    (all[split..].to_vec(), all[..split].to_vec())
}

/// A part of a turn, as far as what last changed a document is concerned.
#[derive(Clone, Debug, Default)]
pub struct VersionPart {
    pub kind: String,
    pub id: String,
    pub state: Option<ToolState>,
    pub tool_kind: Option<ToolKind>,
    pub touches: Vec<String>,
}

/// What each document a thread shows was last changed by, as far as the thread can tell, by its whole path: the last
/// tool call that named it, and the last command that ended, which may have rewritten it without naming it, as a script
/// or `sed` does. A document is read again when this changes, so a card and the panel follow its edits; only documents
/// shown are read.
pub fn document_versions(
    parts: &[VersionPart],
    worktree: Option<&str>,
) -> impl Fn(&str) -> String + use<> {
    let mut touched: HashMap<String, String> = HashMap::new();
    let mut ran = String::new();
    for part in parts {
        for path in &part.touches {
            touched.insert(
                whole_path(path, worktree),
                format!("{}:{}", part.id, part.state.map_or("", ToolState::as_str)),
            );
        }
        if part.tool_kind == Some(ToolKind::Run)
            && part.state != Some(ToolState::Running)
            && part.state != Some(ToolState::Declined)
        {
            ran = part.id.clone();
        }
    }
    move |whole| format!("{} {ran}", touched.get(whole).map_or("", String::as_str))
}

/// Commands' output so far that the store now has whole: a call that ended no longer streams.
pub fn outputs_caught_up<'a>(
    outputs: &'a BTreeMap<String, OutputSoFar>,
    items: &[ThreadItem],
) -> Cow<'a, BTreeMap<String, OutputSoFar>> {
    let mut kept = outputs.clone();
    for item in items {
        if tool_call(item).is_some_and(|call| call.output.is_some()) {
            kept.remove(id_of(item));
        }
    }
    if kept.len() == outputs.len() {
        Cow::Borrowed(outputs)
    } else {
        Cow::Owned(kept)
    }
}

/// A command's output so far, as a watch event says it, kept by its item.
pub fn with_output(
    outputs: &BTreeMap<String, OutputSoFar>,
    item_id: &str,
    text: &str,
    dropped: f64,
) -> BTreeMap<String, OutputSoFar> {
    let mut next = outputs.clone();
    next.insert(
        item_id.to_owned(),
        OutputSoFar {
            text: text.to_owned(),
            dropped,
        },
    );
    next
}
