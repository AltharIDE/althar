//! Room kept for saying that there is none (packages/runtime/src/store/instance/reserve.ts). With its disk full the store
//! takes nothing: not that a turn ended, nor that an agent couldn't start, and what the record doesn't say no window hears,
//! so a conversation would be "Thinking" until Althar is opened again. So a few megabytes are kept beside the store in a
//! file of no use, and let go the first time a write finds no room: what is written then says what happened, at once and
//! through the record, as anything else is said. Kept again once the disk has plenty.
//!
//! Where that room is gone too, as with a build beside Althar taking all there is, what must be written is held here and
//! tried again until it is (`kept`); Althar opened again before then finds it as it finds any turn left open, as it does
//! what had no room as it quit, which waits for none.

use std::future::Future;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Background, First, Latch, Scope};
use althar_record::rusqlite::{self, ErrorCode};
use althar_record::{StoreError, WriteError};

use crate::acts::ActError;
use crate::reads::ReadError;

/// How much is kept: what says how the turns under way ended, many times over.
const KEPT: usize = 4 * 1024 * 1024;
/// Kept only where the disk has as much free as this: it is no help to be what fills it.
const PLENTY: u64 = 256 * 1024 * 1024;
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How often what must be written is tried again.
pub const TRY_EVERY: Duration = Duration::from_secs(1);

/// What the person reads of a full disk.
pub mod full_words {
    pub const TITLE: &str = "This computer’s disk is full.";
    pub const START: &str =
        "Althar couldn’t save what it needs to start. Free some space, then try again.";
    pub const TURN: &str =
        "Althar couldn’t save all of this answer. Free some space, then try again.";
}

/// Whether something failed because the store's disk is full.
pub trait OutOfRoom {
    fn out_of_room(&self) -> bool;
}

impl OutOfRoom for rusqlite::Error {
    fn out_of_room(&self) -> bool {
        self.sqlite_error_code() == Some(ErrorCode::DiskFull)
    }
}

impl OutOfRoom for StoreError {
    fn out_of_room(&self) -> bool {
        matches!(self, Self::Sqlite(error) if error.out_of_room())
    }
}

impl OutOfRoom for WriteError {
    fn out_of_room(&self) -> bool {
        matches!(self, Self::Store(error) if error.out_of_room())
    }
}

impl OutOfRoom for ReadError {
    fn out_of_room(&self) -> bool {
        matches!(self, Self::Store(error) if error.out_of_room())
    }
}

impl OutOfRoom for ActError {
    fn out_of_room(&self) -> bool {
        match self {
            Self::Read(error) => error.out_of_room(),
            Self::Write(error) => error.out_of_room(),
            Self::Refused(_) | Self::Called { .. } | Self::Said { .. } => false,
        }
    }
}

struct Shared {
    /// Where the room is kept; none beside a store in memory.
    file: Option<PathBuf>,
    background: Background,
    every: Duration,
    leaving: Latch,
}

/// The room kept beside the store.
#[derive(Clone)]
pub struct Reserve(Arc<Shared>);

/// Room taken beside the store, where there is none yet and its disk has plenty.
fn take(file: &Path, free: u64) -> io::Result<()> {
    if free < PLENTY || file.exists() {
        return Ok(());
    }
    // Nothing a disk could keep in less: it is the room that is wanted.
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut room = Vec::with_capacity(KEPT);
    while room.len() < KEPT {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        room.extend_from_slice(&state.to_le_bytes());
    }
    let written = std::fs::File::create(file).and_then(|mut made| made.write_all(&room));
    written.inspect_err(|_| {
        let _ = std::fs::remove_file(file);
    })
}

impl Reserve {
    /// Beside the store's file, `database`; none for one in memory, with nothing kept. `free` says how many bytes the disk a
    /// folder is on has free, where it can.
    pub fn new(
        background: Background,
        scope: &Scope,
        database: Option<&Path>,
        free: fn(&Path) -> Option<u64>,
        every: Duration,
    ) -> Self {
        let file = database.and_then(|database| Some(database.parent()?.join("kept-room")));
        if let Some(file) = file.clone() {
            background.every("Reserve.take", scope, LOOK_EVERY, First::Now, move || {
                let file = file.clone();
                async move {
                    let taken =
                        tokio::task::spawn_blocking(move || match file.parent().and_then(free) {
                            Some(room) => take(&file, room),
                            None => Ok(()),
                        });
                    match taken.await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            tracing::warn!(%error, "Could not keep room beside the store");
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Could not keep room beside the store");
                        }
                    }
                }
            });
        }
        Self(Arc::new(Shared {
            file,
            background,
            every,
            leaving: Latch::default(),
        }))
    }

    /// Lets the room go, for what is written after; whether there was any.
    pub fn let_go(&self) -> bool {
        let freed = (self.0.file.as_ref()).is_some_and(|file| std::fs::remove_file(file).is_ok());
        if freed {
            tracing::warn!("The disk is full: the room kept beside the store is let go");
        }
        freed
    }

    /// Runs a write, and once more with the room kept for it where there was none.
    pub async fn written<A, E: OutOfRoom, F>(&self, mut write: impl FnMut() -> F) -> Result<A, E>
    where
        F: Future<Output = Result<A, E>>,
    {
        match write().await {
            Err(error) if error.out_of_room() && self.let_go() => write().await,
            done => done,
        }
    }

    /// The same for what can't be left unwritten: tried again while there is no room, until it is, or Althar quits.
    pub async fn kept<A, E: OutOfRoom, F>(&self, mut write: impl FnMut() -> F) -> Result<A, E>
    where
        F: Future<Output = Result<A, E>>,
    {
        loop {
            match self.written(&mut write).await {
                Err(error) if error.out_of_room() && !self.0.leaving.is_open() => {
                    let clock = self.0.background.clock();
                    tokio::select! {
                        () = clock.sleep(self.0.every) => {}
                        () = self.0.leaving.wait() => {}
                    }
                }
                done => return done,
            }
        }
    }

    /// Althar quits: what waits for room, and what would, is tried once more and no longer waited for.
    pub fn leaving(&self) {
        self.0.leaving.open();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use althar_kit::clock::SteppedClock;

    use super::*;

    fn full() -> ActError {
        let full = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL);
        rusqlite::Error::SqliteFailure(full, None).into()
    }

    fn reserve(folder: &Path, free: fn(&Path) -> Option<u64>) -> (Reserve, SteppedClock, Scope) {
        let (clock, scope) = (SteppedClock::new(), Scope::new());
        let background = Background::new(clock.shared());
        let database = folder.join("althar.sqlite");
        let reserve = Reserve::new(background, &scope, Some(&database), free, TRY_EVERY);
        (reserve, clock, scope)
    }

    #[tokio::test]
    async fn a_write_with_no_room_has_what_was_kept_for_it_once() {
        let folder = tempfile::tempdir().unwrap();
        let (reserve, _, scope) = reserve(folder.path(), |_| Some(PLENTY));
        reserve.0.background.settled().await;
        let file = folder.path().join("kept-room");
        assert_eq!(std::fs::metadata(&file).unwrap().len(), KEPT as u64);
        let tried = Cell::new(0);
        let written = reserve.written(|| {
            tried.set(tried.get() + 1);
            let done = if file.exists() {
                Err(full())
            } else {
                Ok("said")
            };
            async move { done }
        });
        assert_eq!(written.await.unwrap(), "said");
        assert_eq!(tried.get(), 2);
        // With none left, what isn't kept fails as it did.
        let failed = reserve.written(|| async { Err::<(), _>(full()) }).await;
        assert!(failed.unwrap_err().out_of_room());
        // Kept again at the next look.
        reserve.0.background.tick("Reserve.take").await.unwrap();
        assert!(file.exists());
        scope.close().await;
    }

    #[tokio::test]
    async fn no_room_is_taken_where_the_disk_has_little() {
        let folder = tempfile::tempdir().unwrap();
        for free in [|_: &Path| Some(PLENTY - 1), |_: &Path| None] {
            let (reserve, _, scope) = reserve(folder.path(), free);
            reserve.0.background.settled().await;
            assert!(!folder.path().join("kept-room").exists());
            assert!(!reserve.let_go());
            scope.close().await;
        }
    }

    #[tokio::test]
    async fn what_must_be_written_waits_for_room_until_althar_quits() {
        let folder = tempfile::tempdir().unwrap();
        let (reserve, clock, _scope) = reserve(folder.path(), |_| None);
        let tried = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let written = |room_at: u32| {
            let (reserve, tried) = (reserve.clone(), Arc::clone(&tried));
            async move {
                reserve
                    .kept(|| {
                        let now = tried.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        async move { if now < room_at { Err(full()) } else { Ok(now) } }
                    })
                    .await
            }
        };
        let moved = async {
            for _ in 0..5 {
                clock.advance(TRY_EVERY).await;
            }
        };
        let (done, ()) = tokio::join!(written(3), moved);
        assert_eq!(done.unwrap(), 3);
        tried.store(0, std::sync::atomic::Ordering::SeqCst);
        let quits = async {
            clock.advance(TRY_EVERY).await;
            reserve.leaving();
        };
        let (left, ()) = tokio::join!(written(u32::MAX), quits);
        assert!(left.unwrap_err().out_of_room());
        // Tried at first, once a second on, and once more as it quit.
        assert_eq!(tried.load(std::sync::atomic::Ordering::SeqCst), 3);
        // Any other failure isn't waited out.
        let other = reserve.kept(|| async { Err::<(), _>(ActError::not_found("task", "task_1")) });
        assert!(matches!(
            other.await,
            Err(ActError::Read(ReadError::NotFound { .. }))
        ));
    }
}
