//! Where the finder ranks (the renderer's `features/finder/rank.worker.ts`): on a thread of its own, so a large catalog
//! never holds up what is typed. The thread starts with the first words and stays, waiting, for the finders after it: it
//! keeps what matching makes of each title, for as long as the entries ranked have it. Of what is asked while it ranks, only the last is ranked: the rest is no
//! longer wanted.

use std::sync::{Arc, OnceLock, mpsc};

use futures_lite::future::{BoxedLocal, FutureExt as _, yield_now};

use super::finder::{Hit, hit_of};
use super::matching::searched_changed;
use super::model::{Ask, Context, Entry, search};

/// What is ranked, for which words.
#[derive(Clone)]
pub struct Job {
    pub entries: Arc<Vec<Entry>>,
    pub query: String,
    pub context: Context,
    pub ask: Ask,
    pub now: f64,
}

impl Job {
    fn done(&self) -> Vec<Hit> {
        search(
            &self.entries,
            &self.query,
            &self.context,
            &self.ask,
            self.now,
        )
        .into_iter()
        .map(hit_of)
        .collect()
    }
}

type Asked = (Job, async_channel::Sender<Vec<Hit>>);

/// The app's ranking thread, once asked for: none where it can't start.
static THREAD: OnceLock<Option<mpsc::Sender<Asked>>> = OnceLock::new();

/// Where the finder ranks what it is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ranker {
    /// On a thread of its own.
    Apart,
    /// On the thread it is asked on, at its next turn: for a test, which steps what runs.
    Here,
}

impl Ranker {
    /// What `job` finds, best first. One not waited for by the time the thread comes to it isn't ranked.
    pub fn rank(self, job: Job) -> BoxedLocal<Vec<Hit>> {
        let thread = match self {
            Ranker::Apart => THREAD.get_or_init(started).as_ref(),
            Ranker::Here => None,
        };
        let told = thread.and_then(|thread| {
            let (tells, told) = async_channel::bounded(1);
            thread.send((job.clone(), tells)).ok().map(|()| told)
        });
        async move {
            if let Some(told) = told
                && let Ok(found) = told.recv().await
            {
                return found;
            }
            // No thread, or another finder asked after this one did.
            yield_now().await;
            job.done()
        }
        .boxed_local()
    }
}

/// The thread, waiting for what is asked.
fn started() -> Option<mpsc::Sender<Asked>> {
    let (asks, asked) = mpsc::channel::<Asked>();
    let ranking = move || {
        let mut ranked: Arc<Vec<Entry>> = Arc::default();
        while let Ok(mut last) = asked.recv() {
            while let Ok(newer) = asked.try_recv() {
                last = newer;
            }
            let (job, tells) = last;
            if !tells.is_closed() {
                if !Arc::ptr_eq(&ranked, &job.entries) {
                    searched_changed();
                    ranked = job.entries.clone();
                }
                let _ = tells.send_blocking(job.done());
            }
        }
    };
    let started = std::thread::Builder::new()
        .name("finder ranking".into())
        .spawn(ranking);
    started.ok().map(|_| asks)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use futures_lite::future::block_on;

    use super::super::model::{Ask, Context, Entry, Go, IconName, Kind};
    use super::{Job, Ranker};

    fn job(query: &str) -> Job {
        let entry = |title: &str| {
            let go = Go::Home;
            Entry::new(title, Kind::Task, title, IconName::Work, go)
        };
        Job {
            entries: Arc::new(vec![
                entry("Add a retry to checkout"),
                entry("Tidy the docs"),
            ]),
            query: query.to_owned(),
            context: Context::default(),
            ask: Ask::default(),
            now: 0.,
        }
    }

    fn titles(found: Vec<super::Hit>) -> Vec<String> {
        found.into_iter().map(|hit| hit.entry.title).collect()
    }

    /// The same answer, wherever it is ranked; and one asked after another, each the answer to its own words.
    #[test]
    fn ranks_on_its_own_thread_as_it_would_here() {
        let (apart, here) = (Ranker::Apart, Ranker::Here);
        for query in ["retry", "docs", "nothing like it"] {
            let found = titles(block_on(apart.rank(job(query))));
            assert_eq!(found, titles(block_on(here.rank(job(query)))), "{query}");
        }
    }

    /// Asked again and again as one types, the last is answered.
    #[test]
    fn answers_the_last_asked() {
        for _ in 0..50 {
            drop(Ranker::Apart.rank(job("retry")));
        }
        let found = block_on(Ranker::Apart.rank(job("docs")));
        assert_eq!(titles(found), ["Tidy the docs"]);
    }
}
