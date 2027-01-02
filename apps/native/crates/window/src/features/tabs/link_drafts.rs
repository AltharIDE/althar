//! A link that opens Althar on a project with a task drafted (`althar://new`), as the window follows it (the renderer's
//! `useLinkDrafts.ts`): its words go under what the project's composer holds, a blank line between, never over it, and
//! once where the same link is opened again. Nothing is sent: the person reads it and sends it, or doesn't. A link whose
//! project isn't here, or is several, or that says too much or starts with a command, is said over the window instead.

use std::collections::HashSet;

use crate::shared::composer::drafts::{Drafts, draft_key};

/// Why a link couldn't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    NoProject,
    TooLong { most: usize },
    Command,
}

/// A link's task, as it waits for its project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drafted {
    /// The project it names: its id, or a repository's address.
    pub project: String,
    pub text: String,
}

/// Why the last link wasn't followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unread(Unread),
    /// No project of the link's here.
    Unknown,
    /// Several projects have its repository: their ids, newest first.
    Several(Vec<String>),
    /// Its project couldn't be looked for; `looking` while it is again.
    Failed {
        why: String,
        looking: bool,
    },
}

/// What the window says of a link: which, and why it wasn't followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub link: Option<Following>,
    pub refusal: Refusal,
}

/// A link being followed, by its order among those handed over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Following {
    at: u64,
    pub drafted: Drafted,
}

/// The links handed over, and what is said of the last.
#[derive(Default)]
pub struct Links {
    /// The link last handed over: what is said is of it alone, an earlier one's refusal coming too late to say.
    latest: u64,
    /// Those whose dialog the person closed as Althar looked again: what it then finds is neither drafted nor said.
    closed: HashSet<u64>,
    shown: Option<Shown>,
    /// Those handed over before this computer's workspace was there to ask.
    waiting: Vec<Drafted>,
}

impl Links {
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// A link that couldn't be read, handed over: said at once.
    pub fn refused(&mut self, why: Unread) {
        self.latest += 1;
        self.shown = Some(Shown {
            link: None,
            refusal: Refusal::Unread(why),
        });
    }

    /// A link handed over before there was a workspace to look for its project in.
    pub fn wait(&mut self, drafted: Drafted) {
        self.waiting.push(drafted);
    }

    /// Those that waited, the workspace there now.
    pub fn waited(&mut self) -> Vec<Drafted> {
        std::mem::take(&mut self.waiting)
    }

    /// A link handed over: its project is to be looked for.
    pub fn follow(&mut self, drafted: Drafted) -> Following {
        self.latest += 1;
        Following {
            at: self.latest,
            drafted,
        }
    }

    /// What was found of a link's project: the project its task is drafted in, where it is one, though another link came
    /// meanwhile.
    pub fn found(&mut self, link: Following, found: Result<Vec<String>, String>) -> Option<String> {
        if self.closed.contains(&link.at) {
            return None;
        }
        let last = link.at == self.latest;
        let refusal = match found {
            Ok(ids) => match <[String; 1]>::try_from(ids) {
                Ok([only]) => {
                    if last {
                        self.shown = None;
                    }
                    return Some(only);
                }
                Err(none) if none.is_empty() => Refusal::Unknown,
                Err(several) => Refusal::Several(several),
            },
            Err(why) => Refusal::Failed {
                why,
                looking: false,
            },
        };
        if last {
            self.shown = Some(Shown {
                link: Some(link),
                refusal,
            });
        }
        None
    }

    /// Looks for its project again, where it couldn't be, the dialog saying so until it is found or not.
    pub fn try_again(&mut self) -> Option<Following> {
        let shown = self.shown.as_mut()?;
        let Refusal::Failed { looking, .. } = &mut shown.refusal else {
            return None;
        };
        *looking = true;
        shown.link.clone()
    }

    /// The dialog goes, the link it was of forgotten.
    pub fn close(&mut self) {
        if let Some(link) = self.shown.take().and_then(|shown| shown.link) {
            self.closed.insert(link.at);
        }
    }

    /// The dialog goes as one of the projects the link names is picked: what is drafted there.
    pub fn picked(&mut self) -> Option<Drafted> {
        Some(self.shown.take()?.link?.drafted)
    }
}

/// Puts the link's words under the project's coordinator's draft, once, and gives that composer the focus.
pub fn draft_in(drafts: &Drafts, project_id: &str, text: &str) {
    let key = draft_key::coordinator(project_id);
    // The same link opened again, as a browser may hand it twice, drafts its words once.
    let now = drafts.text(&key);
    let now = now.trim_end();
    if !text.is_empty() && now != text && !now.ends_with(&format!("\n\n{text}")) {
        drafts.add_to_draft(&key, text);
    }
    drafts.focus_draft(&key, None);
}
