//! The edge checks of the runtime's `move` and `make` (packages/runtime/src/store/records/records.ts), without the SQL,
//! which is `althar-record`'s: whether a move from where a row stood, or a row made in a state, is one its lifecycle
//! draws, and what happens where it isn't. Under the tests a move nobody drew is refused, so the test that makes it
//! fails rather than drifting from the lifecycle; in a release it is said in the log as an error and made all the same,
//! so an edge nobody foresaw never breaks the person's work.
//!
//! The store calls `MovePolicy::check_move` inside the transaction that moves the row, with the state it read there,
//! and takes the move back where it is refused; `MovePolicy::check_make` before it makes one.

use std::error::Error;
use std::fmt::{self, Display};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use crate::lifecycle::Lifecycle;
use crate::vocabulary::Vocabulary;

/// What the tests' setup sets to have every move its lifecycle forbids refused (`ALTHAR_REFUSE_FORBIDDEN_MOVES=1`).
pub const REFUSE_FORBIDDEN_MOVES: &str = "ALTHAR_REFUSE_FORBIDDEN_MOVES";

/// The file an app's end-to-end run names for each move refused to be written to, a line each, read as the app closes
/// to fail the spec that made one (apps/desktop/e2e/support.ts).
pub const REFUSED_MOVES: &str = "ALTHAR_REFUSED_MOVES";

/// What a move refused says: the same words the TypeScript's `ForbiddenMove` says, so a test or a spec reads the same
/// refusal from either runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForbiddenMove {
    message: String,
}

impl ForbiddenMove {
    /// What it says: `A task may not move from done to draft, which its lifecycle doesn't draw: by Runs.started (task_…)`.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Display for ForbiddenMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for ForbiddenMove {}

/// The refusal of a move from where a row stood to `to`, or `None` where its lifecycle draws it (`Lifecycle::drawn`).
/// `by` says whose move it is, the module and function that make it, as `Runs.started`, and `id` is the row's.
pub fn refusal_of_move<S: Vocabulary>(
    lifecycle: &Lifecycle<S>,
    stood: &str,
    to: S,
    by: &str,
    id: &str,
) -> Option<ForbiddenMove> {
    (!lifecycle.drawn(stood, to)).then(|| ForbiddenMove {
        message: format!(
            "{} may not move from {stood} to {to}, which its lifecycle doesn't draw: by {by} ({id})",
            lifecycle.an()
        ),
    })
}

/// The refusal of a row made in `state`, or `None` where its lifecycle starts there. `by` says whose it is.
pub fn refusal_of_make<S: Vocabulary>(
    lifecycle: &Lifecycle<S>,
    state: S,
    by: &str,
) -> Option<ForbiddenMove> {
    (!lifecycle.starts_in(state)).then(|| ForbiddenMove {
        message: format!(
            "{} may not be made {state}, where its lifecycle doesn't start: by {by}",
            lifecycle.an()
        ),
    })
}

/// Where moves refused are heard, as the TypeScript's tests' setup hears them on a list it puts on the global
/// (`@althar/testing`'s `takeRefused`): a test that makes one on purpose takes it, and one that doesn't fails on it.
/// Clones share one list.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    refused: Arc<Mutex<Vec<String>>>,
}

impl Heard {
    /// A list of its own, for a test that wants to hear only its own refusals while other tests run beside it.
    pub fn new() -> Self {
        Self::default()
    }

    /// The process's list, which every policy hears by unless it is given another.
    pub fn process() -> Self {
        static PROCESS: OnceLock<Heard> = OnceLock::new();
        PROCESS.get_or_init(Heard::new).clone()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<String>> {
        self.refused
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The moves refused so far, taken, so they aren't heard twice.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.lock())
    }

    fn tell(&self, refused: &ForbiddenMove) {
        self.lock().push(refused.message.clone());
    }
}

/// The moves refused so far on the process's list, taken (`Heard::process`).
pub fn take_refused() -> Vec<String> {
    Heard::process().take()
}

/// Whether a move or a make its lifecycle forbids is refused, as the TypeScript's `RefuseForbidden` says: under the
/// tests, as their setup says (`ALTHAR_REFUSE_FORBIDDEN_MOVES`), and an app's end-to-end runs, as their launch says;
/// never in a release, which a packaged app starts its runtime as, whatever the environment says.
#[derive(Clone, Debug)]
pub struct MovePolicy {
    refuse: bool,
    refused_file: Option<PathBuf>,
    heard: Heard,
}

impl MovePolicy {
    /// The runtime's policy: a release never refuses, whatever the environment says; otherwise as the environment says
    /// (`from_env`).
    pub fn for_runtime(release: bool) -> Self {
        if release {
            Self::release()
        } else {
            Self::from_env()
        }
    }

    /// Refusing where `ALTHAR_REFUSE_FORBIDDEN_MOVES` is `1`, and writing each refusal to the file
    /// `ALTHAR_REFUSED_MOVES` names, where it names one. The TypeScript reads both as it refuses; they don't change
    /// while a runtime runs, so they are read once here.
    pub fn from_env() -> Self {
        let refused_file = std::env::var_os(REFUSED_MOVES)
            .filter(|file| !file.is_empty())
            .map(PathBuf::from);
        Self {
            refuse: std::env::var_os(REFUSE_FORBIDDEN_MOVES).is_some_and(|value| value == "1"),
            refused_file,
            heard: Heard::process(),
        }
    }

    /// A release's: nothing refused, each said in the log and made all the same.
    pub fn release() -> Self {
        Self {
            refuse: false,
            refused_file: None,
            heard: Heard::process(),
        }
    }

    /// The tests': each refused, and heard on the process's list.
    pub fn refusing() -> Self {
        Self {
            refuse: true,
            refused_file: None,
            heard: Heard::process(),
        }
    }

    /// This policy, writing each refusal as a line to `file` too.
    pub fn with_refused_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.refused_file = Some(file.into());
        self
    }

    /// This policy, telling each refusal to `heard` rather than the process's list.
    pub fn heard_by(mut self, heard: Heard) -> Self {
        self.heard = heard;
        self
    }

    /// Whether it refuses a move its lifecycle forbids.
    pub fn refuses(&self) -> bool {
        self.refuse
    }

    /// Where its refusals are heard.
    pub fn heard(&self) -> &Heard {
        &self.heard
    }

    /// Checks a move of the row `id` from where it stood, as read in the transaction that moves it, to `to`. Drawn,
    /// or staying where it stands, it is `Ok`. Forbidden, under the tests it is refused, told where refusals are heard,
    /// and the transaction takes the move back; in a release it is said in the log as an error, with where the row
    /// stood and whose move it was, and `Ok`, to make all the same.
    pub fn check_move<S: Vocabulary>(
        &self,
        lifecycle: &Lifecycle<S>,
        stood: &str,
        to: S,
        by: &str,
        id: &str,
    ) -> Result<(), ForbiddenMove> {
        let Some(refused) = refusal_of_move(lifecycle, stood, to, by, id) else {
            return Ok(());
        };
        if self.refuse {
            self.tell(&refused);
            return Err(refused);
        }
        tracing::error!(
            id,
            from = stood,
            to = to.as_str(),
            by,
            "{} moved along an edge its lifecycle forbids",
            lifecycle.an()
        );
        Ok(())
    }

    /// Checks a row about to be made in `table` in `state`. Where its lifecycle starts, it is `Ok`. Elsewhere, under the
    /// tests it is refused, told where refusals are heard, and nothing is made; in a release it is said in the log as
    /// an error, with whose it was, and `Ok`, to make all the same.
    pub fn check_make<S: Vocabulary>(
        &self,
        lifecycle: &Lifecycle<S>,
        table: &str,
        state: S,
        by: &str,
    ) -> Result<(), ForbiddenMove> {
        let Some(refused) = refusal_of_make(lifecycle, state, by) else {
            return Ok(());
        };
        if self.refuse {
            self.tell(&refused);
            return Err(refused);
        }
        tracing::error!(
            table,
            state = state.as_str(),
            by,
            "{} was made where its lifecycle doesn't start",
            lifecycle.an()
        );
        Ok(())
    }

    /// Tells the tests' setup of a move refused, and an app's end-to-end run, in the file it names, a line each. A
    /// file already taken away as its app closes is no matter: the refusal still fails where the move was made.
    fn tell(&self, refused: &ForbiddenMove) {
        self.heard.tell(refused);
        let Some(file) = &self.refused_file else {
            return;
        };
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(file) {
            let line = format!("{}\n", refused.message.replace('\n', " "));
            let _ = file.write_all(line.as_bytes());
        }
    }
}
