//! The runtime's read layer (packages/runtime/src/read; docs/plans/native/runtime.md, 1.2 and 1.4): what each screen
//! reads, a module a screen as the TypeScript has them, and the change feed ([`feed`]).
//!
//! A read is a function on a reader's connection: [`Queries`] runs it on the lane its caller waits on, all its statements
//! in one read transaction, so everything an answer says is of one moment. (The TypeScript's statements each read what
//! was committed by then, and its answers say the feed's place from before the first, which holds here too.) The SQL is
//! the TypeScript's own, but for its parameters; where it isn't, the module says so.
//!
//! [`tools`] is what agents read through Althar's tools, over the same reads.

pub mod attention;
pub mod automations;
pub mod board;
pub mod calls;
pub mod canvases;
pub mod card_watcher;
pub mod cards;
pub mod change;
pub mod code;
pub mod collections;
pub mod devices;
pub mod documents;
pub mod feed;
pub mod files;
pub mod finder;
pub mod handed_back;
pub mod home;
pub mod host;
pub mod items;
mod json;
pub mod links;
pub mod load;
pub mod looked;
pub mod looked_at;
mod merge_needs;
pub mod moved;
#[cfg(test)]
mod nudge_vectors;
pub mod nudges;
mod nulls;
pub mod objects;
pub mod output;
pub mod placement;
pub mod presets;
pub mod project;
pub mod projects;
pub mod ready;
pub mod search;
pub mod sent;
pub mod standing;
pub mod storage_sizes;
pub mod tasks;
pub mod thread;
pub mod tools;
pub mod usage_data;
pub mod workers;
pub mod worktrees;

use std::sync::{Arc, Mutex, PoisonError};

use althar_git::Git;
use althar_kit::clock::SharedClock;
use althar_rt_place::worktrees::file_bytes::HeldFiles;
use althar_rt_store::{Artifacts, Config, Cpu, Instance, Lane, ReadError, Reads};

use crate::looked::Looked;
use crate::standing::asked::Asked;
use crate::standing::keeping::Keeping;
use crate::standing::line::minding::Minding;
use crate::standing::looked_for::LookedFor;
use althar_rt_place::workers::back::NotBack;

/// How many times a read's cards may ask git more: what a stack of changes carries is asked a change at a time.
const ASKS: usize = 12;

/// A reader's connection, as a read is given it.
pub use nulls::said_null;
pub use rusqlite::Connection;

/// Whether a connection's conversations take a picture, by its product, its API's address and its pages'.
pub type TakesPictures = fn(product: &str, api_url: &str, web_url: &str) -> bool;

/// What a read reads beside the record: whose workspace it is, what the runtime was started with, and the time.
#[derive(Clone)]
pub struct Reading {
    pub instance: Arc<Instance>,
    pub config: Arc<Config>,
    pub clock: SharedClock,
    /// Who is at work here, as only memory knows it: what waits for a place says so.
    pub minding: Minding,
    /// What looking for tasks' conflicts found that the record doesn't say.
    pub looked_for: Arc<LookedFor>,
    /// Which connections' conversations take a picture.
    pub takes_pictures: TakesPictures,
    /// Which tasks' work on their workers didn't come back when last asked for, and why.
    pub not_back: Arc<NotBack>,
    /// How far each card was worked out here.
    pub looked: Arc<Looked>,
    /// What a read asks git of its cards: nothing, but in [`Queries::read_cards`].
    pub asked: Arc<Asked>,
    /// The cards a read showed, kept until it is over where it may be read again.
    showing: Option<Arc<Mutex<Vec<Showing>>>>,
    /// What git said of tasks' worktrees, kept between reads.
    pub keeping: Arc<Keeping>,
}

impl Reading {
    pub fn new(instance: Instance, config: Config, clock: SharedClock) -> Self {
        Self {
            instance: Arc::new(instance),
            config: Arc::new(config),
            clock,
            minding: Minding::default(),
            looked_for: Arc::default(),
            takes_pictures: standing::pictures::by_product,
            not_back: Arc::default(),
            looked: Arc::default(),
            asked: Arc::new(Asked::nothing()),
            showing: None,
            keeping: Arc::default(),
        }
    }

    /// A read shows a task's card so, the feed read to `at` (`Looked::shown`): said once the read is over, as one read again
    /// with what git answered showed it to nobody.
    pub(crate) fn shows(&self, task_id: &str, view: &str, at: i64) {
        match &self.showing {
            None => (self.looked).shown(task_id, view, (at, self.clock.now_millis())),
            Some(showing) => {
                let mut showing = showing.lock().unwrap_or_else(PoisonError::into_inner);
                showing.push((task_id.to_owned(), view.to_owned(), at));
            }
        }
    }
}

/// A card a read showed: its task, its view, and how far the feed was.
type Showing = (String, String, i64);

/// What is done with a card a read showed: [`Looked::shown`], or nothing where no window shows it.
type Shows = fn(&Looked, &str, &str, (i64, i64));

/// Every screen's reads (`Queries`, packages/runtime/src/read/queries/queries.ts).
#[derive(Clone)]
pub struct Queries {
    pub reading: Reading,
    reads: Reads,
    /// Where an answer that takes the processor is made.
    pub cpu: Cpu,
    /// What a read of a worktree asks once its reader is given back.
    pub git: Git,
    /// Files read whole for the pieces asked of them.
    pub held: Arc<HeldFiles>,
}

impl Queries {
    pub fn new(reading: Reading, reads: Reads, git: Git) -> Self {
        let held = Arc::new(HeldFiles::new(reading.clock.clone()));
        Self {
            reading,
            reads,
            cpu: Cpu::default(),
            git,
            held,
        }
    }

    /// The store's readers, for what reads by itself.
    pub fn reads(&self) -> &Reads {
        &self.reads
    }

    /// Runs a read on `lane`'s reader.
    pub async fn read<T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection, &Reading) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let reading = self.reading.clone();
        self.reads
            .run(lane, move |connection| read(connection, &reading))
            .await
    }

    /// Runs a read that shows cards: what working them out asks of git is answered once the reader is given back, and it is
    /// read again with that, so nothing waits on a reader and all it says is of one moment. Each answer can ask more, as
    /// which worktree to look at; past what cards ask, it says what it has.
    pub async fn read_cards<T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        let asked = Arc::new(Asked::kept(self.reading.keeping.clone()));
        self.read_asking(lane, asked, Looked::shown, read).await
    }

    /// The same, of a screen read again and again, known by `like`: what it asked the last time and is still kept is given it
    /// at once, so where nothing moved it is read once.
    pub async fn read_cards_like<T: Send + 'static>(
        &self,
        lane: Lane,
        like: &str,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        self.read_like(lane, like, Looked::shown, read).await
    }

    /// The same, of what no window shows, as what is counted for the app's badge: its cards are as they were last kept, and are
    /// neither looked at again for it nor shown to anyone.
    pub async fn read_cards_unseen<T: Send + 'static>(
        &self,
        lane: Lane,
        like: &str,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        self.read_like(lane, like, |_, _, _, _| (), read).await
    }

    async fn read_like<T: Send + 'static>(
        &self,
        lane: Lane,
        like: &str,
        shows: Shows,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        let keeping = &self.reading.keeping;
        let asked = Arc::new(Asked::kept(keeping.clone()));
        asked.recall(&self.git, keeping.asked_by(like)).await;
        let read = self.read_asking(lane, asked.clone(), shows, read).await?;
        keeping.now_asks(like, asked.asked());
        Ok(read)
    }

    /// The same, for what acts on what it reads: git is asked all of it now, whatever is kept.
    pub async fn read_afresh<T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        self.read_asking(lane, Arc::default(), Looked::shown, read)
            .await
    }

    async fn read_asking<T: Send + 'static>(
        &self,
        lane: Lane,
        asked: Arc<Asked>,
        shows: Shows,
        read: impl Fn(&Connection, &Reading) -> Result<T, ReadError> + Send + Sync + 'static,
    ) -> Result<T, ReadError> {
        let read = Arc::new(read);
        let mut left = ASKS;
        loop {
            let showing = Arc::new(Mutex::default());
            let reading = Reading {
                asked: asked.clone(),
                showing: Some(showing.clone()),
                ..self.reading.clone()
            };
            let read = read.clone();
            let shown = (self
                .reads
                .run(lane, move |connection| read(connection, &reading)))
            .await?;
            let wanted = asked.wanted();
            if wanted.is_empty() || left == 0 {
                let mut showing = showing.lock().unwrap_or_else(PoisonError::into_inner);
                let now = self.reading.clock.now_millis();
                for (task_id, view, at) in std::mem::take(&mut *showing) {
                    shows(&self.reading.looked, &task_id, &view, (at, now));
                }
                return Ok(shown);
            }
            left -= 1;
            asked.answer(&self.git, wanted).await;
        }
    }

    /// Runs a read, then what reads the artifacts it found: they wait on the disk, so once the reader is given back.
    pub async fn read_kept<F: Send + 'static, T: Send + 'static>(
        &self,
        lane: Lane,
        read: impl FnOnce(&Connection, &Reading) -> Result<F, ReadError> + Send + 'static,
        kept: impl FnOnce(F, &Artifacts) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let found = self.read(lane, read).await?;
        let config = self.reading.config.clone();
        self.cpu
            .run(lane, move || kept(found, &config.artifacts))
            .await
    }
}
