//! Each conversation's pages keep their cookies and storage in a session of their own (ADR-100): a task's in
//! `persist:task-<id>`, a project's coordinator's in `persist:project-<id>`, apart from Althar's, the person's
//! browser's and each other's. How long they keep them is the person's choice (Settings › Browser); what is kept goes
//! at the moment that choice names.
//!
//! Ports `apps/desktop/src/main/browser/cookies.ts`. The whole file is pure, so all of it is here; wiring the
//! partitions to CEF's request contexts is the helper's.

use serde_json::Value;

/// How long pages keep cookies and storage: until the page closes, until Althar quits, until the task is done, or as long as each site asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieKeep {
    Page,
    Quit,
    Task,
    Site,
}

pub const COOKIE_KEEPS: [CookieKeep; 4] = [
    CookieKeep::Page,
    CookieKeep::Quit,
    CookieKeep::Task,
    CookieKeep::Site,
];

impl CookieKeep {
    /// The word it is saved as in the person's preferences.
    pub fn as_str(self) -> &'static str {
        match self {
            CookieKeep::Page => "page",
            CookieKeep::Quit => "quit",
            CookieKeep::Task => "task",
            CookieKeep::Site => "site",
        }
    }
}

/// Whether a value is one of the four words.
pub fn is_cookie_keep(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|word| COOKIE_KEEPS.iter().any(|keep| keep.as_str() == word))
}

/// The moments a session's data can go: its page closed beside the conversation, Althar quitting, Althar starting
/// (what a quit cut short left), and its task done or abandoned, or its project removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Closed,
    Quit,
    Started,
    Settled,
}

/// Whether a session's data goes at a moment, as the person keeps it: each choice at its own moment, and a page's at
/// every one; what a task done or a project removed kept goes too, but where sites keep their own.
pub fn clears_at(keep: CookieKeep, moment: Moment) -> bool {
    match keep {
        CookieKeep::Page => true,
        CookieKeep::Quit => moment != Moment::Closed,
        CookieKeep::Task => moment == Moment::Settled,
        CookieKeep::Site => false,
    }
}

/// Whose pages: a task's, or a project's coordinator's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerKind {
    Task,
    Project,
}

impl OwnerKind {
    /// `task` or `project`, as a partition names it.
    pub fn as_str(self) -> &'static str {
        match self {
            OwnerKind::Task => "task",
            OwnerKind::Project => "project",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub kind: OwnerKind,
    /// Its id, as the runtime has it: `task_…` or `proj_…`.
    pub id: String,
}

/// Thirty-two lowercase hex digits, and nothing else.
fn is_hex32(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The owner an id names, where it is a task's or a project's; `None` for anything else, which never gets a page.
pub fn owner_of(id: &Value) -> Option<Owner> {
    owner_of_str(id.as_str()?)
}

/// [`owner_of`] for an id already known to be text.
pub fn owner_of_str(id: &str) -> Option<Owner> {
    if id.strip_prefix("task_").is_some_and(is_hex32) {
        return Some(Owner {
            kind: OwnerKind::Task,
            id: id.to_string(),
        });
    }
    if id.strip_prefix("proj_").is_some_and(is_hex32) {
        return Some(Owner {
            kind: OwnerKind::Project,
            id: id.to_string(),
        });
    }
    None
}

/// The persistent partition an owner's pages keep their data in.
pub fn partition_of(owner: &Owner) -> String {
    let rest = owner
        .id
        .find('_')
        .map_or(owner.id.as_str(), |at| &owner.id[at + 1..]);
    format!("persist:{}-{rest}", owner.kind.as_str())
}

/// The owner a partition's folder belongs to (`task-<hex>`, as the engine names it on disk), or `None` for one that isn't a page's.
pub fn owner_of_folder(folder: &str) -> Option<Owner> {
    if let Some(hex) = folder.strip_prefix("task-").filter(|hex| is_hex32(hex)) {
        return Some(Owner {
            kind: OwnerKind::Task,
            id: format!("task_{hex}"),
        });
    }
    let hex = folder
        .strip_prefix("project-")
        .filter(|hex| is_hex32(hex))?;
    Some(Owner {
        kind: OwnerKind::Project,
        id: format!("proj_{hex}"),
    })
}
