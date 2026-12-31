//! Each project's coordinator copies as a session and its turns read them (`freshCopies`, packages/runtime/src/sessions/
//! turns/turns.ts): made fresh in the background as a turn of the coordinator's ends, so the next goes out at once, and
//! again before a turn where they are older than [`COPIES_FRESH`] or from before the code host moved (DEV-324). Nothing makes
//! them again under a turn that reads them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_kit::background::{Background, Latch, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::files::TaskRoot;
use althar_kit::time::{Zone, local_time_words};
use althar_rt_place::worktrees::coordinator_folder::{
    CoordinatorFolder, RepositoryCopy, coordinator_folder, coordinator_place,
};
use althar_rt_place::worktrees::copies::{Copies, Fetched, SignIns};
use althar_rt_store::{ActError, Lane, ReadError, Reads};

use crate::state::limits::COPIES_FRESH;

/// How a project's copies stand.
#[derive(Default)]
struct Kept {
    /// When they were last made fresh with no turn of the coordinator's since, which may have written in them, nor a merge
    /// or a push Althar made or heard of; none where either may have.
    at: Option<i64>,
    /// The refresh under way, which a turn waits for rather than making its own.
    under: Option<Arc<Latch>>,
    /// How many times the host moved, so a refresh it moved during isn't taken for fresh.
    moved: u64,
    /// Whether a turn reads them now.
    reading: bool,
    made: Option<CoordinatorFolder>,
    /// What the coordinator was last told of a host that didn't answer.
    told: Option<String>,
}

pub struct Parts {
    pub copies: Arc<Copies>,
    pub reads: Reads,
    pub device_id: String,
    pub worktree_root: TaskRoot,
    /// Althar's own sign-ins, where the person's git can't reach a host.
    pub signed_in: Option<Arc<dyn SignIns>>,
    pub background: Background,
    pub scope: Scope,
}

struct Shared {
    parts: Parts,
    kept: Mutex<HashMap<String, Kept>>,
}

/// The coordinators' copies, made fresh. Cloning it shares it.
#[derive(Clone)]
pub struct FreshCopies(Arc<Shared>);

/// A refresh under way: over however it ends.
struct Refreshing {
    copies: FreshCopies,
    project_id: String,
    over: Arc<Latch>,
}

impl Drop for Refreshing {
    fn drop(&mut self) {
        self.copies.with(&self.project_id, |kept| kept.under = None);
        self.over.open();
    }
}

impl FreshCopies {
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Shared {
            parts,
            kept: Mutex::default(),
        }))
    }

    fn clock(&self) -> &SharedClock {
        self.0.parts.background.clock()
    }

    fn all(&self) -> MutexGuard<'_, HashMap<String, Kept>> {
        (self.0.kept.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, project_id: &str, change: impl FnOnce(&mut Kept) -> T) -> T {
        change(self.all().entry(project_id.to_owned()).or_default())
    }

    /// Reserves the copies before a refresh starts; none where one is under way, with what is open once it is over.
    fn claim(&self, project_id: &str) -> Result<Refreshing, Arc<Latch>> {
        self.with(project_id, |kept| {
            if let Some(under) = &kept.under {
                return Err(under.clone());
            }
            let over = Arc::new(Latch::default());
            kept.under = Some(over.clone());
            Ok(over)
        })
        .map(|over| Refreshing {
            copies: self.clone(),
            project_id: project_id.to_owned(),
            over,
        })
    }

    /// Makes them, and knows them fresh unless the host moved meanwhile: its fetch may be from before.
    async fn make(&self, project_id: &str) -> Result<CoordinatorFolder, ActError> {
        let moved = self.with(project_id, |kept| {
            kept.at = None;
            kept.moved
        });
        let parts = &self.0.parts;
        let (device, project) = (parts.device_id.clone(), project_id.to_owned());
        let place = move |connection: &_| coordinator_place(connection, &device, &project);
        let place = parts.reads.run(Lane::Interactive, place).await?;
        let signed_in = parts.signed_in.as_deref();
        let root = parts.worktree_root.now();
        let folder = coordinator_folder(&parts.copies, &root, &place, signed_in);
        let folder = folder.await.map_err(ReadError::from)?;
        let now = self.clock().now_millis();
        self.with(project_id, |kept| {
            kept.at = (kept.moved == moved).then_some(now);
            kept.made = Some(folder.clone());
        });
        Ok(folder)
    }

    /// The copies, joining any refresh under way: those there are where they still hold and may be used again (`reuse`).
    pub async fn fresh(
        &self,
        project_id: &str,
        reuse: bool,
    ) -> Result<CoordinatorFolder, ActError> {
        let _refreshing = loop {
            let under = match self.claim(project_id) {
                Ok(claimed) => break claimed,
                Err(under) => under,
            };
            under.wait().await;
        };
        let now = self.clock().now_millis();
        let holds = self.with(project_id, |kept| {
            let most = i64::try_from(COPIES_FRESH.as_millis()).unwrap_or(i64::MAX);
            let fresh = kept.at.is_some_and(|at| now - at <= most);
            kept.made.clone().filter(|_| reuse && fresh)
        });
        if let Some(made) = holds {
            return Ok(made);
        }
        loop {
            let folder = self.make(project_id).await?;
            if self.with(project_id, |kept| kept.at.is_some()) {
                return Ok(folder);
            }
        }
    }

    /// Starts making them fresh in the background, by name, while no turn reads them: again where the host moved as they
    /// were made, until it didn't or a turn begins, which makes them itself.
    fn refresh(&self, project_id: &str, name: &'static str) {
        let Ok(refreshing) = self.claim(project_id) else {
            return;
        };
        let parts = &self.0.parts;
        parts.background.fork(name, &parts.scope, async move {
            let (copies, project) = (&refreshing.copies, refreshing.project_id.as_str());
            loop {
                let moved = copies.with(project, |kept| kept.moved);
                if let Err(error) = copies.make(project).await {
                    tracing::warn!(%error, "Could not refresh the coordinator folder");
                }
                if copies.with(project, |kept| kept.moved == moved || kept.reading) {
                    return;
                }
            }
        });
    }

    /// The project's code host moved, as Althar saw: a merge or a push it made or heard of. Made fresh again now where the
    /// coordinator's session is here (`here`) and no turn of its reads them, and otherwise before its next turn.
    pub fn host_moved(&self, project_id: &str, here: bool) {
        let refresh = self.with(project_id, |kept| {
            kept.moved += 1;
            kept.at = None;
            here && !kept.reading && kept.under.is_none()
        });
        if refresh {
            self.refresh(project_id, "Sessions.copiesMoved");
        }
    }

    /// Before a coordinator's turn: its copies as its last turn's end made them, or made fresh now; this turn may write in
    /// them.
    pub async fn ready(&self, project_id: &str) {
        self.with(project_id, |kept| kept.reading = true);
        if let Err(error) = self.fresh(project_id, true).await {
            tracing::warn!(%error, "Could not refresh the coordinator folder");
        }
        self.with(project_id, |kept| kept.at = None);
    }

    /// A turn of the coordinator's no longer reads them: one taken back before it went out, or its session over.
    pub fn left(&self, project_id: &str) {
        self.with(project_id, |kept| kept.reading = false);
    }

    /// As a coordinator's turn ends: made fresh again for the next, in the background.
    pub fn after_turn(&self, project_id: &str) {
        self.left(project_id);
        self.refresh(project_id, "Sessions.copiesAfter");
    }

    /// What the coordinator was last told of a host that didn't answer.
    pub fn told(&self, project_id: &str) -> Option<String> {
        self.with(project_id, |kept| kept.told.clone())
    }

    /// It is told this with the turn going out.
    pub fn tell(&self, project_id: &str, said: Option<String>) {
        self.with(project_id, |kept| kept.told = said);
    }

    /// What the coordinator's turn is told of copies whose host didn't answer as they were made: that they may be out of
    /// date, and as of when. None where every host answered.
    pub fn said(&self, project_id: &str, zone: &Zone) -> Option<String> {
        self.with(project_id, |kept| {
            let made = kept.made.iter().flat_map(|made| &made.repositories);
            let said: Vec<String> = made
                .filter(|copy| copy.fetched.hosted && copy.fetched.fetched != Fetched::All)
                .map(|copy| stale_words(copy, zone))
                .collect();
            (!said.is_empty()).then(|| said.join("\n"))
        })
    }
}

fn stale_words(copy: &RepositoryCopy, zone: &Zone) -> String {
    let since = match copy.fetched.last_fetched {
        None => "as this computer has them, which Althar never fetched".to_owned(),
        Some(at) => format!(
            "as Althar last fetched them, on {}",
            local_time_words(at, zone)
        ),
    };
    let (name, base) = (&copy.name, &copy.base);
    if copy.fetched.fetched == Fetched::Base {
        format!(
            "({name}'s host didn't answer the person's git as its copy was made: the copy is at {base} as the host has it \
            now, fetched with Althar's own sign-in, but its remote's other branches are {since}, and may be out of date.)"
        )
    } else {
        format!(
            "({name}'s host didn't answer as its copy was made: the copy and its remote's branches are {since}, and may be \
            out of date. read_pull_request reads the host as it is now.)"
        )
    }
}
