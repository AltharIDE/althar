//! Where Althar keeps a secret, such as a code host's token or an account's own sign-in (docs/architecture/06, "Signing in";
//! packages/runtime/src/connections/secrets.ts): sealed, in a file of its own in the profile, never in the record or a log.
//! The app seals it with the system's keychain; the runtime never holds the key and asks the app to seal and open.
//!
//! Under load a secret can fail to be kept or given back for a moment: the app too busy to answer in time, the keychain slow
//! to hand over its key, or the system out of open files. Each is tried again, a moment apart, before Althar says it
//! couldn't. A secret the keychain answers it can no longer open is another matter: it is lost, not late.

use std::collections::HashMap;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_agents::processes::remove_fully;
use althar_kit::clock::SharedClock;
use althar_web::Secret;
use futures_util::future::BoxFuture;

use crate::agents::off_thread;

/// Secrets couldn't be kept or given back.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct SecretsUnavailable {
    /// Why. It never holds the secret.
    pub reason: String,
    /// The app's own refusal, its keyring away: its words are the person's, and only these are shown as they are.
    pub keyring: bool,
    /// The secret is there, and its key is gone: no ask changes that, so it isn't tried again, and its person signs in anew.
    pub unreadable: bool,
}

impl SecretsUnavailable {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            keyring: false,
            unreadable: false,
        }
    }
}

/// What seals a secret so that only Althar can open it, and opens it again: the app.
pub trait Sealer: Send + Sync {
    /// The secret, sealed, as text a file may hold.
    fn seal(&self, value: Secret) -> BoxFuture<'_, Result<String, SecretsUnavailable>>;
    /// What was sealed.
    fn open(&self, sealed: String) -> BoxFuture<'_, Result<Secret, SecretsUnavailable>>;
}

/// The secrets, each by its name.
pub trait Secrets: Send + Sync {
    /// Keeps one, in place of what it was.
    fn set<'a>(
        &'a self,
        name: &'a str,
        value: Secret,
    ) -> BoxFuture<'a, Result<(), SecretsUnavailable>>;
    /// One; none where there is none by that name.
    fn get<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, SecretsUnavailable>>;
    /// Lets go of one.
    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<(), SecretsUnavailable>>;
}

/// Secrets in memory, gone with the process: for tests.
#[derive(Default)]
pub struct InMemory(Mutex<HashMap<String, Secret>>);

impl Secrets for InMemory {
    fn set<'a>(
        &'a self,
        name: &'a str,
        value: Secret,
    ) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        held(&self.0).insert(name.to_owned(), value);
        Box::pin(async { Ok(()) })
    }

    fn get<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, SecretsUnavailable>> {
        let kept = held(&self.0).get(name).cloned();
        Box::pin(async move { Ok(kept) })
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        held(&self.0).remove(name);
        Box::pin(async { Ok(()) })
    }
}

/// How long a secret opened is kept open in memory before the keychain is asked again: a code host's or tracker's every
/// call reads its token.
const KEPT_OPEN: Duration = Duration::from_secs(5 * 60);

/// How long is waited before each of the two more tries.
const AGAIN: [Duration; 2] = [Duration::from_millis(200), Duration::from_millis(400)];

/// Secrets the app seals, each in a file of its own in a folder only this person can read; a file is replaced whole, so a
/// secret is never half written.
pub struct Sealed {
    folder: PathBuf,
    sealer: Arc<dyn Sealer>,
    clock: SharedClock,
    names: Arc<Names>,
}

/// The names, and the disk under them.
#[derive(Default)]
struct Names {
    known: Mutex<HashMap<String, Name>>,
    /// Held while a secret is put in place or removed, so what is kept open is what is on disk. Only off the threads that
    /// answer.
    disk: Mutex<()>,
}

/// What is known of a name.
#[derive(Default)]
struct Name {
    /// Its secret, opened, and until when it is kept so.
    open: Option<(Secret, i64)>,
    /// How many times it has changed, so an open that began before a change never keeps what it read.
    changes: u64,
    /// The change the disk last followed.
    landed: u64,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Names {
    /// Says a name's secret changes: what was open is forgotten. Which change of it this is.
    fn changed(&self, name: &str) -> u64 {
        let mut known = held(&self.known);
        let known = known.entry(name.to_owned()).or_default();
        known.open = None;
        known.changes += 1;
        known.changes
    }

    /// Makes a change on disk and says so in the same breath, so it is said even where whoever asked has let go. It leaves
    /// `open` kept open. One asked for before a change that is on disk already is over, and does nothing.
    fn land<E>(
        &self,
        name: &str,
        change: u64,
        open: Option<(Secret, i64)>,
        make: impl FnOnce() -> Result<(), E>,
    ) -> Result<(), E> {
        let _one = held(&self.disk);
        if held(&self.known)
            .get(name)
            .is_some_and(|known| known.landed > change)
        {
            return Ok(());
        }
        let made = make();
        self.changed(name);
        if made.is_ok() {
            let mut known = held(&self.known);
            let known = known.entry(name.to_owned()).or_default();
            known.landed = change;
            known.open = open;
        }
        made
    }
}

impl Sealed {
    /// Those in `folder`, sealed by `sealer`.
    pub fn new(folder: PathBuf, sealer: Arc<dyn Sealer>, clock: SharedClock) -> Self {
        Self {
            folder,
            sealer,
            clock,
            names: Arc::default(),
        }
    }

    fn path_of(&self, name: &str) -> Result<PathBuf, SecretsUnavailable> {
        let letter = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-');
        let good = !name.is_empty() && !name.starts_with('.') && name.bytes().all(letter);
        good.then(|| self.folder.join(name))
            .ok_or_else(|| SecretsUnavailable::new(format!("Not a secret's name: {name}")))
    }

    /// A secret as it is kept open from now, and until when.
    fn opened(&self, value: &Secret) -> (Secret, i64) {
        let until = self.clock.now_millis() + KEPT_OPEN.as_millis() as i64;
        (value.clone(), until)
    }

    /// Keeps one open for a while, unless it changed since `at`.
    fn keep(&self, name: &str, value: &Secret, at: u64) {
        let open = self.opened(value);
        let mut names = held(&self.names.known);
        let known = names.entry(name.to_owned()).or_default();
        if known.changes == at {
            known.open = Some(open);
        }
    }

    async fn set_once(
        &self,
        name: &str,
        path: &Path,
        value: &Secret,
    ) -> Result<(), SecretsUnavailable> {
        self.names.changed(name);
        let sealed = self.sealer.seal(value.clone()).await?;
        let (folder, path) = (self.folder.clone(), path.to_owned());
        let (names, of, open) = (self.names.clone(), name.to_owned(), self.opened(value));
        // Its turn is taken here, as those who ask are answered in order; off the thread they may overtake each other.
        let change = names.changed(name);
        let make = move || replace(&folder, &path, &sealed);
        off_thread(move || names.land(&of, change, Some(open), make))
            .await
            .map_err(|error| SecretsUnavailable::new(format!("Couldn't keep the secret: {error}")))
    }

    async fn get_once(
        &self,
        name: &str,
        path: &Path,
    ) -> Result<Option<Secret>, SecretsUnavailable> {
        let at = {
            let mut names = held(&self.names.known);
            let known = names.entry(name.to_owned()).or_default();
            if let Some((secret, until)) = &known.open
                && *until > self.clock.now_millis()
            {
                return Ok(Some(secret.clone()));
            }
            known.changes
        };
        let (folder, path) = (self.folder.clone(), path.to_owned());
        let sealed = off_thread(move || sealed_at(&folder, &path))
            .await
            .map_err(|error| {
                SecretsUnavailable::new(format!("Couldn't read the secret: {error}"))
            })?;
        let Some(sealed) = sealed else {
            return Ok(None);
        };
        let value = self.sealer.open(sealed).await?;
        self.keep(name, &value, at);
        Ok(Some(value))
    }

    /// Runs `once` until it does what it is for, twice more a moment apart; not where there is no keyring to keep it, or where
    /// the key to open it is gone, which a moment doesn't change.
    async fn again<T, F: Future<Output = Result<T, SecretsUnavailable>>>(
        &self,
        mut once: impl FnMut() -> F,
    ) -> Result<T, SecretsUnavailable> {
        for wait in AGAIN {
            match once().await {
                Err(failed) if !failed.keyring && !failed.unreadable => {
                    self.clock.sleep(wait).await;
                }
                done => return done,
            }
        }
        once().await
    }
}

/// Puts a sealed secret in place, whole.
fn replace(folder: &Path, path: &Path, sealed: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut opening = std::fs::OpenOptions::new();
    opening.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
        opening.mode(0o600);
    }
    let mut next = path.as_os_str().to_owned();
    next.push(".next");
    opening.open(&next)?.write_all(sealed.as_bytes())?;
    std::fs::rename(&next, path)
}

/// The sealed secret on disk; none where none is kept.
fn sealed_at(folder: &Path, path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(sealed) => Ok(Some(sealed)),
        // None kept, unless its folder is a file: Windows says a name under one isn't there, others that it isn't a folder.
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let blocked = std::fs::metadata(folder).is_ok_and(|there| !there.is_dir());
            if blocked { Err(error) } else { Ok(None) }
        }
        Err(error) => Err(error),
    }
}

impl Secrets for Sealed {
    fn set<'a>(
        &'a self,
        name: &'a str,
        value: Secret,
    ) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        Box::pin(async move {
            let path = self.path_of(name)?;
            self.again(|| self.set_once(name, &path, &value)).await
        })
    }

    fn get<'a>(
        &'a self,
        name: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, SecretsUnavailable>> {
        Box::pin(async move {
            let path = self.path_of(name)?;
            self.again(|| self.get_once(name, &path)).await
        })
    }

    fn remove<'a>(&'a self, name: &'a str) -> BoxFuture<'a, Result<(), SecretsUnavailable>> {
        Box::pin(async move {
            let path = self.path_of(name)?;
            let (names, of, change) = (
                self.names.clone(),
                name.to_owned(),
                self.names.changed(name),
            );
            // Said once it is gone too: an open that read it meanwhile keeps nothing.
            let gone = off_thread(move || names.land(&of, change, None, || remove_fully(&path)));
            gone.await.map_err(|error| {
                SecretsUnavailable::new(format!("Couldn't remove the secret: {}", error.reason))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use althar_kit::clock::SteppedClock;

    use super::*;

    /// Seals by turning a text around, and refuses as many times as it is told to first.
    #[derive(Default)]
    struct Turning {
        asked: AtomicUsize,
        refuses: Mutex<Vec<SecretsUnavailable>>,
    }

    impl Turning {
        fn turned(&self, text: &str) -> Result<String, SecretsUnavailable> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            match held(&self.refuses).pop() {
                Some(refused) => Err(refused),
                None => Ok(text.chars().rev().collect()),
            }
        }
    }

    impl Sealer for Turning {
        fn seal(&self, value: Secret) -> BoxFuture<'_, Result<String, SecretsUnavailable>> {
            Box::pin(async move { self.turned(value.told()) })
        }
        fn open(&self, sealed: String) -> BoxFuture<'_, Result<Secret, SecretsUnavailable>> {
            Box::pin(async move { self.turned(&sealed).map(Secret::new) })
        }
    }

    struct Home {
        folder: tempfile::TempDir,
        sealer: Arc<Turning>,
        clock: SteppedClock,
        secrets: Arc<Sealed>,
    }

    fn home() -> Home {
        let folder = tempfile::tempdir().unwrap();
        let (sealer, clock) = (Arc::new(Turning::default()), SteppedClock::new());
        let at = folder.path().join("secrets");
        let secrets = Arc::new(Sealed::new(at, sealer.clone(), clock.shared()));
        Home {
            folder,
            sealer,
            clock,
            secrets,
        }
    }

    #[tokio::test]
    async fn keeps_a_secret_sealed_and_open_only_for_a_while() {
        let home = home();
        let secrets = &home.secrets;
        assert_eq!(secrets.get("one").await, Ok(None));
        secrets
            .set("one", Secret::new("made-up-for-a-test"))
            .await
            .unwrap();
        let path = home.folder.path().join("secrets/one");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "tset-a-rof-pu-edam"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
        }
        let asked = || home.sealer.asked.load(Ordering::Relaxed);
        assert_eq!(asked(), 1);
        let told = async || secrets.get("one").await.unwrap().unwrap().told().to_owned();
        assert_eq!((told().await.as_str(), asked()), ("made-up-for-a-test", 1));
        home.clock.advance(KEPT_OPEN).await;
        assert_eq!((told().await.as_str(), asked()), ("made-up-for-a-test", 2));
        secrets.remove("one").await.unwrap();
        assert_eq!(secrets.get("one").await, Ok(None));
        for name in ["", ".one", "../one", "a/b", "a b"] {
            assert!(secrets.get(name).await.is_err(), "{name}");
        }
    }

    #[tokio::test]
    async fn tries_again_what_a_moment_changes_and_nothing_else() {
        let home = home();
        let refused = |keyring, unreadable| SecretsUnavailable {
            reason: "Busy.".to_owned(),
            keyring,
            unreadable,
        };
        let set = |times: usize, with: SecretsUnavailable| {
            *held(&home.sealer.refuses) = vec![with; times];
            home.sealer.asked.store(0, Ordering::Relaxed);
            let secrets = home.secrets.clone();
            let clock = home.clock.clone();
            async move {
                let setting = secrets.set("one", Secret::new("made-up"));
                tokio::pin!(setting);
                loop {
                    tokio::select! {
                        done = &mut setting => break done,
                        () = tokio::time::sleep(Duration::from_millis(5)) => {
                            clock.advance(Duration::from_millis(200)).await;
                        }
                    }
                }
            }
        };
        let asked = || home.sealer.asked.load(Ordering::Relaxed);
        assert_eq!(set(2, refused(false, false)).await, Ok(()));
        assert_eq!(asked(), 3);
        assert!(set(3, refused(false, false)).await.is_err());
        assert_eq!(asked(), 3);
        for lost in [refused(true, false), refused(false, true)] {
            assert_eq!(set(1, lost.clone()).await, Err(lost));
            assert_eq!(asked(), 1);
        }
    }

    impl Home {
        fn on_disk(&self) -> Option<String> {
            std::fs::read_to_string(self.folder.path().join("secrets/one")).ok()
        }

        async fn told(&self) -> Option<String> {
            let got = self.secrets.get("one").await.unwrap();
            got.map(|secret| secret.told().to_owned())
        }

        /// Begins to keep one and lets go of it once it is sealed, its file being put in place.
        async fn lets_go_of(&self, value: &str) {
            let asked = self.sealer.asked.load(Ordering::Relaxed);
            let mut setting = self.secrets.set("one", Secret::new(value));
            let _ = futures_util::poll!(&mut setting);
            assert_eq!(self.sealer.asked.load(Ordering::Relaxed), asked + 1);
        }

        async fn until(&self, holds: impl Fn() -> bool) {
            for _ in 0..2_000 {
                if holds() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            panic!("it never came");
        }
    }

    #[tokio::test]
    async fn says_a_change_whose_asker_let_go() {
        let home = home();
        home.secrets
            .set("one", Secret::new("before"))
            .await
            .unwrap();
        let names = home.secrets.names.clone();
        let ((held_now, is_held), (free, freed)) = (mpsc::channel(), mpsc::channel::<()>());
        let holding = std::thread::spawn(move || {
            let _disk = held(&names.disk);
            held_now.send(()).unwrap();
            let _ = freed.recv();
        });
        is_held.recv().unwrap();
        home.lets_go_of("after").await;
        // Opened again while the change waits: it is what is there.
        assert_eq!(home.told().await.as_deref(), Some("before"));
        drop(free);
        holding.join().unwrap();
        home.until(|| home.on_disk().as_deref() == Some("retfa"))
            .await;
        // The disk is free again once the change was said.
        drop(held(&home.secrets.names.disk));
        assert_eq!(home.told().await.as_deref(), Some("after"));
    }

    #[tokio::test]
    async fn never_brings_back_what_was_removed_after() {
        for _ in 0..50 {
            let home = home();
            home.lets_go_of("made-up").await;
            home.secrets.remove("one").await.unwrap();
            // Whatever still waits for the disk is over once no work holds the names but the store itself.
            home.until(|| Arc::strong_count(&home.secrets.names) == 1)
                .await;
            assert_eq!((home.on_disk(), home.told().await), (None, None));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn keeps_the_last_whole_where_several_are_kept_at_once() {
        let home = home();
        for round in 0..50 {
            let each = ["a", "bb", "ccc", "dddd"].map(|one| one.repeat(20_000 + round));
            let sets = each
                .iter()
                .map(|value| home.secrets.set("one", Secret::new(value.as_str())));
            let done = futures_util::future::join_all(sets).await;
            assert!(done.iter().all(Result::is_ok));
            assert!(home.on_disk().as_ref() == each.last(), "round {round}");
            assert!(home.told().await.as_ref() == each.last(), "round {round}");
        }
    }
}
