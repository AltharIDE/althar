//! The lead's evidence for its reviewer (`evidenceForReview`, packages/runtime/src/store/artifacts/evidence.ts), who reads a
//! copy of the work where a screenshot the lead left uncommitted, or kept out by git, isn't: each picture from the store, and
//! each output whole as it was kept, written to a folder made again each time, and in words, with where each is.

use std::io;
use std::path::{Path, PathBuf};

use althar_kit::attachments::clean_up;
use althar_kit::js::{length, slice_last};
use althar_record::json::Json;
use rusqlite::Connection;

use crate::artifacts::Artifacts;
use crate::reads::{Lane, ReadError, Reads, rows};
use crate::system::paths;

/// How much of an output a brief says itself: its end, as much as fits.
const SAID: usize = 4_000;

/// What a lead showed over its steps, as its reviewer is given it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Showed {
    evidence: Vec<Piece>,
    unverified: Vec<String>,
}

/// A picture as it was kept: its digest where it was, and its name where it has one.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    digest: Option<String>,
    name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    kind: &'static str,
    words: &'static str,
    caption: String,
    picture: Option<Picture>,
    command: Option<String>,
    exit: Option<Json>,
    text: Option<String>,
    dropped: Option<Json>,
}

/// Each kind of evidence, as it is kept and as it is said.
const KINDS: [(&str, &str); 7] = [
    ("screenshot", "screenshot"),
    ("recording", "recording"),
    ("command", "command"),
    ("test_run", "test run"),
    ("response", "response"),
    ("log", "log"),
    ("note", "note"),
];

/// A text a report keeps; none where it is empty.
fn said(kept: &Json, name: &str) -> Option<String> {
    let said = kept.text_of(name).filter(|said| !said.is_empty());
    said.map(str::to_owned)
}

fn number(kept: &Json, name: &str) -> Option<Json> {
    kept.get(name)
        .filter(|value| matches!(value, Json::Number(_)))
        .cloned()
}

fn list<'a>(kept: &'a Json, name: &str) -> Option<&'a [Json]> {
    match kept.get(name) {
        Some(Json::List(list)) => Some(list),
        _ => None,
    }
}

impl Picture {
    /// One neither kept nor said why it wasn't is none.
    fn read(kept: &Json) -> Option<Self> {
        let digest = kept.text_of("sha256").map(str::to_owned);
        let unkept = matches!(
            kept.text_of("why"),
            Some("too_large" | "unsupported" | "unkept")
        );
        (unkept || digest.is_some()).then(|| Self {
            digest: digest.filter(|_| !unkept),
            name: kept.text_of("name").map(str::to_owned),
        })
    }

    /// A file name from what a lead called it: its last part, in letters a file name takes.
    fn file_name(&self) -> String {
        let name = self.name.as_deref().unwrap_or("screenshot.png");
        let paths = paths();
        let mut file = String::new();
        let mut left_out = false;
        for one in paths.basename(name).chars() {
            let takes = one.is_ascii_alphanumeric() || matches!(one, '_' | '.' | '-');
            if takes {
                file.push(one);
            } else if !left_out {
                file.push('-');
            }
            left_out = !takes;
        }
        if file.is_empty() {
            return "picture".to_owned();
        }
        file
    }
}

impl Piece {
    fn read(kept: &Json) -> Option<Self> {
        let kind = kept.text_of("kind")?;
        let (kind, words) = *KINDS.iter().find(|(known, _)| *known == kind)?;
        Some(Self {
            kind,
            words,
            caption: said(kept, "caption")?,
            picture: kept.get("picture").and_then(Picture::read),
            command: said(kept, "command"),
            exit: number(kept, "exit"),
            text: said(kept, "text"),
            dropped: number(kept, "dropped").filter(|dropped| *dropped != Json::from(0)),
        })
    }
}

/// What the lead of a task's thread showed: its evidence across its steps, in order, and what it last said it couldn't show.
pub fn showed(connection: &Connection, thread_id: &str) -> Result<Showed, ReadError> {
    let reports: Vec<String> = rows(
        connection,
        "SELECT content FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
        AND step IN ('implement', 'settle') ORDER BY sequence",
        [thread_id],
        |row| row.get(0),
    )?;
    let mut showed = Showed::default();
    for report in reports {
        let report = Json::parse(&report).unwrap_or(Json::Null);
        let evidence = list(&report, "evidence").unwrap_or_default();
        showed
            .evidence
            .extend(evidence.iter().filter_map(Piece::read));
        if let Some(lines) = list(&report, "unverified") {
            let lines = lines.iter().filter_map(|line| match line {
                Json::Text(line) if !line.is_empty() => Some(line.clone()),
                _ => None,
            });
            showed.unverified = lines.collect();
        }
    }
    Ok(showed)
}

impl Piece {
    /// The whole of its output, as a file of its own holds it.
    fn whole(&self, text: &str) -> String {
        let ran = self.command.as_ref().map(|command| format!("$ {command}"));
        let dropped = self.dropped.as_ref();
        let dropped = dropped.map(|lines| format!("({} earlier lines weren't kept)", lines.text()));
        let exit = self
            .exit
            .as_ref()
            .map(|exit| format!("(exit {})", exit.text()));
        let parts = [ran, dropped, Some(text.to_owned()), exit];
        parts.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }

    /// Where the reviewer finds it, once it is written there; nothing for one that says itself.
    fn written(
        &self,
        number: usize,
        artifacts: &Artifacts,
        (folder, away): (&Path, bool),
    ) -> io::Result<String> {
        let digest = (self.picture.as_ref()).and_then(|picture| picture.digest.as_deref());
        let bytes = digest.and_then(|digest| artifacts.read(digest));
        if let (Some(picture), Some(bytes)) = (&self.picture, bytes) {
            let path = folder.join(format!("{number}-{}", picture.file_name()));
            std::fs::write(&path, bytes)?;
            let path = path.display();
            return Ok(match away {
                true => format!(
                    ": {path}, on the workspace (where you run on the task's worker, you can't open it)"
                ),
                false => format!(": {path}"),
            });
        }
        if let Some(text) = &self.text {
            let path = folder.join(format!("{number}-{}.txt", self.kind));
            let whole = self.whole(text);
            std::fs::write(&path, &whole)?;
            return Ok(match away {
                true => format!(":\n\n```\n{}\n```\n", clipped(&whole)),
                false => format!(": {}", path.display()),
            });
        }
        let unkept = self.picture.as_ref().map(|_| " (not kept)");
        Ok(unkept.unwrap_or_default().to_owned())
    }

    fn ran(&self) -> String {
        let exit = self
            .exit
            .as_ref()
            .map(|exit| format!(", exit {}", exit.text()));
        let exit = exit.unwrap_or_default();
        let command = self.command.as_ref();
        command.map_or(String::new(), |command| format!(" (`{command}`{exit})"))
    }
}

/// What of an output a brief says itself: its last lines, as many as fit.
fn clipped(whole: &str) -> String {
    let said = match length(whole) <= SAID {
        true => whole.to_owned(),
        false => format!("…{}", slice_last(whole, SAID)),
    };
    said.replace("```", "'''")
}

impl Showed {
    /// Writes it to `folder`, made again, and says it, with where each piece is. `away` where the reviewer may run on the task's
    /// worker, which can't open what is written here: each output is then said whole. It waits on the disk.
    pub fn written(&self, artifacts: &Artifacts, folder: &Path, away: bool) -> io::Result<String> {
        // What an earlier review was given goes as best it can: what this one is given is written over it, and its words say what is.
        clean_up(folder, "the evidence an earlier review was given");
        if !self.evidence.is_empty() {
            std::fs::create_dir_all(folder)?;
        }
        let mut lines = Vec::new();
        for (index, piece) in self.evidence.iter().enumerate() {
            let at = piece.written(index + 1, artifacts, (folder, away))?;
            let (words, caption, ran) = (piece.words, &piece.caption, piece.ran());
            lines.push(format!("- {words}: {caption}{ran}{at}"));
        }
        let shown = match lines.is_empty() {
            true => "The lead handed no evidence.".to_owned(),
            false => format!(
                "The lead's evidence, each picture and output where you can read it:\n{}",
                lines.join("\n")
            ),
        };
        let unverified = self.unverified.iter().map(|line| format!("- {line}"));
        let unverified = unverified.collect::<Vec<_>>().join("\n");
        let couldnt = match self.unverified.is_empty() {
            true => "It lists nothing it couldn't show.".to_owned(),
            false => format!("What it says it couldn't show:\n{unverified}"),
        };
        Ok(format!("{shown}\n\n{couldnt}"))
    }
}

/// What the lead of a thread showed, written to `folder` for its reviewer and said (`evidenceForReview`).
pub async fn given(
    reads: &Reads,
    artifacts: &Artifacts,
    lead: &str,
    (folder, away): (&str, bool),
) -> io::Result<String> {
    let (lead, folder, artifacts) = (lead.to_owned(), PathBuf::from(folder), artifacts.clone());
    let read = move |connection: &Connection| showed(connection, &lead);
    let showed: Result<_, ReadError> = reads.run(Lane::Interactive, read).await;
    let showed = showed.map_err(io::Error::other)?;
    tokio::task::spawn_blocking(move || showed.written(&artifacts, &folder, away)).await?
}
