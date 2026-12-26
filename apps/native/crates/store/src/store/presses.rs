//! Presses held until what they caused arrives (docs/plans/sync.md, 1.5): a press shows its result at once, over what
//! the workspace last said, and is let go by cause, not by time. What ends one:
//!
//! - The workspace names the command that caused a change to the client that sent it (`Changed::command`). Once one has,
//!   the press waits only for each object it shows to be said as new as that change: made there or after (its `at`),
//!   or sent with a change that names the command. It goes in the same update as the last of them, so nothing between
//!   shows neither nor both. What Althar writes later for the person names no command, and a press for it ends as one
//!   never named does (below).
//! - The workspace refuses it, by a code: it is taken back at once. A failure that isn't the workspace's word (the
//!   connection broke under the call, or the workspace lost track of it) says nothing of whether the command ran: the
//!   press stays.
//! - Its wait ends, named by nothing or its objects never said again. Then each collection it shows in is read again
//!   (marked out of date), and it goes in the update that brings that read: what shows then is what the workspace has,
//!   never what was before the press. One in no collection held goes at once.
//!
//! What a press shows is worked out from the object as the workspace last said it, each time that changes, as TanStack
//! DB works its optimistic rows out over its synced ones: a card renamed while its agent moves it shows both. An object
//! the press makes itself, such as a message on its way, is the press's own (`made`): nothing the workspace says is it,
//! and it goes once the workspace's own is here.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use crate::wire::{KeptObject, ObjectKind, object_key};

/// What a press shows of an object, from the object as synced (none where the store has none); none hides it.
pub type ShowAs = Arc<dyn Fn(Option<&Arc<KeptObject>>) -> Option<Arc<KeptObject>> + Send + Sync>;
/// A test of an object as the workspace says it.
pub type Test = Arc<dyn Fn(&KeptObject) -> bool + Send + Sync>;

/// How the workspace's own of an object a press made itself is known.
#[derive(Clone)]
pub enum Made {
    /// An object of its kind, in a collection it shows in, that came with a change naming the press; or, where nothing
    /// can tell, each collection it shows in current through that change.
    ByCause,
    /// One the workspace says is it (its words, say, as the client sent them), made as new as the change that named it.
    As(Test),
}

/// What a press changes of one object, worked out from the object as the workspace last said it.
#[derive(Clone)]
pub struct Edit {
    pub kind: ObjectKind,
    pub id: String,
    pub to: ShowAs,
    /// One the press makes itself, which no object the workspace sends is.
    pub made: Option<Made>,
    /// Where what the press caused shows in steps: whether the object as the workspace says it is where the press goes.
    /// Until it is, the press waits past the change that named it, and goes as that wait ends all the same.
    pub until: Option<Test>,
}

impl fmt::Debug for Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Edit({}:{})", self.kind.name(), self.id)
    }
}

impl Edit {
    /// An edit of one object, shown as `to` works it out.
    pub fn new(
        kind: ObjectKind,
        id: impl Into<String>,
        to: impl Fn(Option<&Arc<KeptObject>>) -> Option<Arc<KeptObject>> + Send + Sync + 'static,
    ) -> Edit {
        Edit {
            kind,
            id: id.into(),
            to: Arc::new(to),
            made: None,
            until: None,
        }
    }

    /// The press makes the object itself, known by `made`.
    pub fn made(mut self, made: Made) -> Edit {
        self.made = Some(made);
        self
    }

    /// The press waits until the object is where it goes.
    pub fn until(mut self, until: impl Fn(&KeptObject) -> bool + Send + Sync + 'static) -> Edit {
        self.until = Some(Arc::new(until));
        self
    }

    pub fn key(&self) -> String {
        object_key(self.kind.name(), &self.id)
    }
}

/// A press: the command the client sends, and what it shows until what it caused arrives.
#[derive(Clone, Debug)]
pub struct Press {
    pub command_id: String,
    pub edits: Vec<Edit>,
}

/// Where a press stands: sent, and not yet answered; answered, and waiting to be named; lost on the way, its outcome
/// unknown; named by the change at `cursor`, waiting for its objects to be said as new; or waited out, and waiting for
/// each collection it shows in (`names`) to be read by a read asked after the store's mark `after`.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    Sent {
        since: u64,
    },
    Answered {
        since: u64,
    },
    Lost {
        since: u64,
    },
    Named {
        cursor: i64,
        since: u64,
    },
    Checking {
        after: i64,
        names: Vec<String>,
        since: u64,
    },
}

impl Standing {
    pub fn since(&self) -> u64 {
        match self {
            Standing::Sent { since }
            | Standing::Answered { since }
            | Standing::Lost { since }
            | Standing::Named { since, .. }
            | Standing::Checking { since, .. } => *since,
        }
    }

    /// How long a press waits here, by the clock (`WAITS`).
    pub fn wait(&self) -> u64 {
        match self {
            Standing::Sent { .. } => WAITS.sent,
            Standing::Answered { .. } => WAITS.answered,
            Standing::Lost { .. } => WAITS.lost,
            Standing::Named { .. } => WAITS.named,
            Standing::Checking { .. } => WAITS.checking,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Holding {
    pub press: Press,
    pub standing: Standing,
    /// The objects that came with a change naming its command, by key: what the workspace says it caused.
    pub caused: HashSet<String>,
}

/// How long a press waits, by the clock, at each standing, in milliseconds.
pub struct Waits {
    /// A send that hangs.
    pub sent: u64,
    /// A command answered and never named.
    pub answered: u64,
    /// One lost on the way.
    pub lost: u64,
    /// One named whose object is never said again.
    pub named: u64,
    /// The read again, which a workspace that can't answer bounds too.
    pub checking: u64,
}

pub const WAITS: Waits = Waits {
    sent: 15_000,
    answered: 5_000,
    lost: 5_000,
    named: 5_000,
    checking: 10_000,
};

/// What a press is done with by, as the store says it.
pub trait Said {
    /// Where the newest the workspace said of an object was made; none where it said none.
    fn made_at(&self, key: &str) -> Option<i64>;
    /// The object as the workspace last said it; none where it said none, or said it gone.
    fn object(&self, key: &str) -> Option<&Arc<KeptObject>>;
    /// Whether the workspace's own of what a press made is here, as new as the change at `cursor` that named the press.
    fn made_here(&self, edit: &Edit, holding: &Holding, cursor: i64) -> bool;
}

/// Whether a press named by a change is done with: every object it shows that the workspace says, said as new as that
/// change (made there or after, or sent with a change naming it), and where it says, as the press waits `until` it is;
/// or gone since; and what it made, the workspace's own of it here. One the store has no object of waits for nothing.
pub fn caught_up(holding: &Holding, said: &impl Said) -> bool {
    let Standing::Named { cursor, .. } = holding.standing else {
        return false;
    };
    holding.press.edits.iter().all(|edit| {
        if edit.made.is_some() {
            return said.made_here(edit, holding, cursor);
        }
        let key = edit.key();
        let there = match (&edit.until, said.object(&key)) {
            (Some(until), Some(object)) => until(object),
            _ => true,
        };
        if holding.caused.contains(&key) {
            return there;
        }
        match said.made_at(&key) {
            None => true,
            Some(at) => at >= cursor && there,
        }
    })
}

/// Whether a press has waited as long as it waits by the clock where it stands.
pub fn waited_out(holding: &Holding, now: u64) -> bool {
    now.saturating_sub(holding.standing.since()) >= holding.standing.wait()
}

/// An object as shown: as synced, with what each press held shows of it, in the order they were pressed.
pub fn shown<'a>(
    key: &str,
    synced: Option<&Arc<KeptObject>>,
    holdings: impl Iterator<Item = &'a Holding>,
) -> Option<Arc<KeptObject>> {
    let mut object = synced.cloned();
    for holding in holdings {
        for edit in &holding.press.edits {
            if edit.key() == key {
                object = (edit.to)(object.as_ref());
            }
        }
    }
    object
}
