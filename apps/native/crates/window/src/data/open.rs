//! The window opening (the renderer's `data/open.ts`): it connects to the runtime, starts its store, which holds the
//! projects for as long as the window is open and watches every change after its read, reads the projects as listed,
//! then reads what the place it opens on shows, and opens. Every other open tab's place is read once it has opened, so
//! going to any of them is instant without the launch waiting on the slowest; one clicked before its read is done joins
//! that read. Each agent is asked again, once a launch, without holding up the window. Models are read ahead for a
//! workspace with projects, and otherwise on demand.
//!
//! The connecting itself is the app's (`althar_client::Workspaces::open`); what is the window's is what it says when it
//! can't open, and what it reads once it has.

use std::cell::Cell;
use std::collections::HashSet;

use althar_client::Failed;

use crate::navigation::tabs::{Kept, TabPlace};

/// Why the window didn't open.
pub enum OpenFailure {
    /// A refusal by its code, in the window's words.
    Refused(Failed),
    /// Anything else, as it was said.
    Said(String),
}

/// Why the window didn't open, in words: a refusal by its code in the window's words, else as it was said.
pub fn failed_open_words(failure: &OpenFailure) -> String {
    match failure {
        OpenFailure::Refused(failed) => failed.words(),
        OpenFailure::Said(said) => said.clone(),
    }
}

/// What a tab opened on is read ahead as the window has opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadAhead {
    /// A task's thread.
    Thread(String),
    /// A project.
    Project(String),
}

/// What every other open tab's place needs read once the window has opened: only those of projects the workspace lists,
/// each by where it was left.
pub fn read_ahead(kept: Option<&Kept>, known: &HashSet<String>) -> Vec<ReadAhead> {
    let Some(kept) = kept else { return Vec::new() };
    kept.open
        .iter()
        .filter(|project_id| known.contains(*project_id))
        .map(|project_id| match kept.places.get(project_id) {
            Some(TabPlace::Thread { thread_id }) => ReadAhead::Thread(thread_id.clone()),
            _ => ReadAhead::Project(project_id.clone()),
        })
        .collect()
}

/// What the window does once it has opened, at most once.
#[derive(Debug, PartialEq, Eq)]
pub struct AfterOpen {
    /// The agents' status: joined by a mounted screen's read instead of starting a second set of cold CLIs.
    pub status: bool,
    /// The models, ahead, for a workspace with projects.
    pub models: bool,
    pub places: Vec<ReadAhead>,
}

/// The window's once-only follow-up to opening.
pub struct Opened {
    has_projects: bool,
    places: Vec<ReadAhead>,
    started: Cell<bool>,
}

impl Opened {
    pub fn new(listed: &[String], kept: Option<&Kept>) -> Opened {
        let known: HashSet<String> = listed.iter().cloned().collect();
        Opened {
            has_projects: !listed.is_empty(),
            places: read_ahead(kept, &known),
            started: Cell::new(false),
        }
    }

    /// Whether the workspace lists any project.
    pub fn has_projects(&self) -> bool {
        self.has_projects
    }

    /// What to read now that the window opened: the first time only.
    pub fn after_open(&self) -> Option<AfterOpen> {
        if self.started.replace(true) {
            return None;
        }
        Some(AfterOpen {
            status: true,
            models: self.has_projects,
            places: self.places.clone(),
        })
    }
}
