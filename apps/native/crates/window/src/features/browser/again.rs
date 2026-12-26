//! Whether the run a page shows has stopped, and running it again (`PageView.tsx`'s `useRunAgain`): by the
//! conversation's runs as the runtime says them now, one ended, or gone from them as a stopped one goes, as every run is
//! once Althar restarts. A run on a worker is the one the page opened with; one on this computer, the conversation's run
//! that answered at the page's port. Run again runs it where it ran, shown starting at once, and the page goes on to the
//! new run, where it was, once it says where it answers; one that ends first, or is refused, says it didn't start.

use std::cell::RefCell;

use althar_contract::Launch;
use url::Url;

use super::opener::{ConversationRuns, PageRun, run_at, run_opened_of, spot_on};
use crate::shared::cards::run_of::RunOpen;

/// A run asked for again from its page or a link to it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Restart {
    /// The run as the page knew it, ended or stopped.
    run: PageRun,
    /// Where the page goes back to on the new run: its path, query and fragment kept.
    at: String,
    /// The runs known of as it was asked for, so one that started since is told from them.
    before: Vec<String>,
    /// Refused, or it ended before it said where it answers.
    failed: bool,
}

/// What the page's line says of its run, over what the page itself says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunLine {
    /// It stopped: run it again. Where it answered, where that is known.
    Stopped { run: PageRun, at: Option<String> },
    /// Asked for again, and on its way.
    Starting,
    /// It didn't start: try again, or ask the lead, by where it answered.
    NotStarted { run: PageRun, at: Option<String> },
}

/// What the page does as the conversation's runs change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoesOn {
    /// To the run started again, where it was.
    To { address: String, run: RunOpen },
    /// Nowhere: the run didn't start.
    NotStarted,
}

/// How a page stands, as far as its run goes.
#[derive(Clone, Copy, Debug)]
pub struct Shows<'a> {
    /// Its address; empty before anything loaded.
    pub address: &'a str,
    /// What didn't answer, where its page didn't load.
    pub failed: Option<&'a str>,
    /// Its address is the tunnel's a run on a worker opens through, which says nothing of whose it is.
    pub tunnelled: bool,
}

impl Shows<'_> {
    /// Where the page answers, as its line says it: its address's host and port, else those of what didn't answer.
    pub fn at(&self) -> Option<String> {
        host_in(self.address).or_else(|| {
            let failed = self.failed.filter(|host| !host.is_empty())?;
            Some(failed.to_owned())
        })
    }
}

/// The host and port a web address answers at; none for any other address.
pub fn host_in(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str().filter(|host| !host.is_empty())?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// The run one owner's page shows, and the one it asked for again.
#[derive(Default)]
pub struct PageAgain {
    /// The run on a worker the page opened with, which its address doesn't say.
    worker: RefCell<Option<RunOpen>>,
    restart: RefCell<Option<Restart>>,
}

impl PageAgain {
    /// The page goes to an address, with the run it is of, where it is one's.
    pub fn opened(&self, run: Option<&RunOpen>) {
        *self.worker.borrow_mut() = run.filter(|run| run.shown.is_some()).cloned();
    }

    /// The run the page shows: one on a worker as it was opened; one on this computer, the conversation's that answered
    /// at its port, read from its address or, where it didn't load, from what didn't answer.
    pub fn run(&self, shows: Shows<'_>, runs: &ConversationRuns<'_>) -> Option<PageRun> {
        // Its address there is one of Althar's own: gone from it, the page is no longer that run's.
        let there = shows.tunnelled
            || shows.address.is_empty()
            || shows.address.starts_with("althar-preview:");
        let worker = self.worker.borrow().clone().filter(|_| there);
        if let (Some(opened), Some(project_id)) = (worker, runs.project_id) {
            return Some(PageRun {
                project_id: project_id.to_owned(),
                opened,
            });
        }
        run_at(shows.address, runs).or_else(|| run_at(&format!("http://{}/", shows.at()?), runs))
    }

    /// How the bar says the page of a run on a worker: where it answers there, and the page's path (`onWorker`).
    pub fn at_worker(&self, shows: Shows<'_>) -> Option<String> {
        let worker = self.worker.borrow();
        let at = (worker.as_ref().filter(|_| shows.tunnelled)?.shown).clone()?;
        let path = Url::parse(shows.address).map_or(String::new(), |url| {
            url[url::Position::BeforePath..].to_owned()
        });
        Some(match path.as_str() {
            "/" => at,
            path => format!("{at}{path}"),
        })
    }

    pub fn line(&self, shows: Shows<'_>, runs: &ConversationRuns<'_>) -> Option<RunLine> {
        if let Some(asked) = self.restart.borrow().as_ref() {
            return Some(if asked.failed {
                RunLine::NotStarted {
                    run: asked.run.clone(),
                    at: asked.run.opened.shown.clone().or(host_in(&asked.at)),
                }
            } else {
                RunLine::Starting
            });
        }
        let run = self.run(shows, runs)?;
        let mut launches = runs.launches.iter();
        let stopped = launches
            .find(|one| one.id == run.opened.id)
            .is_none_or(|launch| launch.ended.is_some());
        // One on this computer is said stopped where its page doesn't answer: something else may answer at its port since.
        let says = stopped && (run.opened.shown.is_some() || shows.failed.is_some());
        says.then(|| RunLine::Stopped {
            at: run.opened.shown.clone().or(shows.at()),
            run,
        })
    }

    /// The person asks for the run again, or a link to it does: shown starting from now.
    pub fn asks(&self, run: PageRun, at: &str, launches: &[Launch]) {
        *self.restart.borrow_mut() = Some(Restart {
            run,
            at: at.to_owned(),
            before: launches.iter().map(|one| one.id.clone()).collect(),
            failed: false,
        });
    }

    /// The run asked for again was refused, where it is still the one asked for.
    pub fn refused(&self, run_id: &str) {
        if let Some(asked) = self.restart.borrow_mut().as_mut()
            && asked.run.opened.id == run_id
        {
            asked.failed = true;
        }
    }

    /// Done with what was asked for again: the person let it be, or the lead is asked.
    pub fn lets_be(&self) {
        self.restart.borrow_mut().take();
    }

    /// What the page does now the conversation's runs are these: once, as it is told.
    pub fn moves(&self, launches: &[Launch]) -> Option<GoesOn> {
        let mut restart = self.restart.borrow_mut();
        let asked = restart.as_mut().filter(|asked| !asked.failed)?;
        let was = &asked.run.opened;
        let again = |one: &&Launch| {
            one.id != was.id && one.task_id == was.task_id && one.runnable_id == was.runnable_id
        };
        let next = launches
            .iter()
            .filter(again)
            .find(|one| one.ended.is_none() && one.url.is_some());
        if let Some(launch) = next {
            let address = spot_on(&asked.at, launch.url.as_deref().unwrap_or_default());
            let run = run_opened_of(launch);
            restart.take();
            return Some(GoesOn::To { address, run });
        }
        let ended = launches
            .iter()
            .filter(again)
            .any(|one| one.ended.is_some() && !asked.before.contains(&one.id));
        ended.then(|| {
            asked.failed = true;
            GoesOn::NotStarted
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn launch(id: &str, url: Option<&str>, ended: Value) -> Launch {
        serde_json::from_value(json!({
            "id": id, "taskId": "t1", "runnableId": "dev", "where": "Fix login", "command": "bun run dev",
            "url": url, "startedAt": "2026-10-14T09:00:00.000Z", "ended": ended,
        }))
        .expect("a launch")
    }

    fn over() -> Value {
        json!({ "at": "2026-10-14T09:05:00.000Z", "code": 1 })
    }

    fn runs(launches: &[Launch]) -> ConversationRuns<'_> {
        ConversationRuns {
            launches,
            project_id: Some("p1"),
            cards: &[],
            again: true,
        }
    }

    const AT: &str = "http://localhost:5173/refunds?page=2#last";

    #[test]
    fn says_the_run_stopped_where_its_page_doesnt_answer_and_nothing_while_it_does() {
        let page = PageAgain::default();
        let (up, down) = (
            [launch("a", Some("http://localhost:5173/"), Value::Null)],
            [launch("a", Some("http://localhost:5173/"), over())],
        );
        let loaded = Shows {
            address: AT,
            failed: None,
            tunnelled: false,
        };
        let failed = Shows {
            address: "",
            failed: Some("localhost:5173"),
            tunnelled: false,
        };
        assert_eq!(page.line(loaded, &runs(&up)), None);
        // Something else may answer at its port since: said stopped only where nothing does.
        assert_eq!(page.line(loaded, &runs(&down)), None);
        assert_eq!(page.line(failed, &runs(&up)), None);
        let Some(RunLine::Stopped { run, at }) = page.line(failed, &runs(&down)) else {
            panic!("it stopped");
        };
        assert_eq!(
            (run.opened.id.as_str(), at.as_deref()),
            ("a", Some("localhost:5173"))
        );
        // None of the conversation's runs answered there: the page's own line says it.
        let elsewhere = Shows {
            address: "",
            failed: Some("localhost:9999"),
            tunnelled: false,
        };
        assert_eq!(page.line(elsewhere, &runs(&down)), None);
    }

    #[test]
    fn a_run_on_a_worker_is_said_stopped_by_where_it_answered_there_as_it_goes() {
        let page = PageAgain::default();
        page.opened(Some(&RunOpen {
            id: "w".into(),
            shown: Some("hermes-box:5173".into()),
            task_id: None,
            runnable_id: None,
        }));
        let shows = Shows {
            address: "althar-preview://proc_1.proj_1/",
            failed: None,
            tunnelled: false,
        };
        assert!(matches!(
            page.line(shows, &runs(&[])),
            Some(RunLine::Stopped { at: Some(at), .. }) if at == "hermes-box:5173"
        ));
        // Loaded, its address is its tunnel's: it is that run's still, and the bar says where it answers there.
        let loaded = |address| Shows {
            address,
            failed: None,
            tunnelled: true,
        };
        let at = loaded("http://127.0.0.1:40123/refunds?page=2#last");
        assert!(matches!(
            page.line(at, &runs(&[])),
            Some(RunLine::Stopped { .. })
        ));
        assert_eq!(
            page.at_worker(at).as_deref(),
            Some("hermes-box:5173/refunds?page=2#last")
        );
        assert_eq!(
            page.at_worker(loaded("http://127.0.0.1:40123/")).as_deref(),
            Some("hermes-box:5173")
        );
        assert_eq!(page.at_worker(shows), None);
        // The page goes elsewhere: it is no longer that run's.
        let elsewhere = Shows {
            address: "https://example.com/",
            failed: None,
            tunnelled: false,
        };
        assert_eq!(page.line(elsewhere, &runs(&[])), None);
        page.opened(None);
        assert_eq!(page.line(shows, &runs(&[])), None);
    }

    #[test]
    fn run_again_it_starts_at_once_and_goes_on_where_it_was_once_the_new_one_answers() {
        let page = PageAgain::default();
        let old = launch("a", Some("http://localhost:5173/"), over());
        let shows = Shows {
            address: AT,
            failed: Some("localhost:5173"),
            tunnelled: false,
        };
        let run = page
            .run(shows, &runs(std::slice::from_ref(&old)))
            .expect("its run");
        page.asks(run, AT, std::slice::from_ref(&old));
        assert_eq!(page.line(shows, &runs(&[])), Some(RunLine::Starting));
        let fresh = |url| [old.clone(), launch("b", url, Value::Null)];
        assert_eq!(page.moves(&fresh(None)), None, "not until it answers");
        let Some(GoesOn::To { address, run }) = page.moves(&fresh(Some("http://localhost:5180/")))
        else {
            panic!("it goes on");
        };
        assert_eq!(address, "http://localhost:5180/refunds?page=2#last");
        assert_eq!(run.id, "b");
        assert_eq!(
            page.moves(&fresh(Some("http://localhost:5180/"))),
            None,
            "once"
        );
    }

    #[test]
    fn one_refused_or_that_ended_first_says_it_didnt_start_until_it_is_let_be() {
        let page = PageAgain::default();
        let old = launch("a", Some("http://localhost:5173/"), over());
        let shows = Shows {
            address: "",
            failed: Some("localhost:5173"),
            tunnelled: false,
        };
        let known = std::slice::from_ref(&old);
        let run = page.run(shows, &runs(known)).expect("its run");
        page.asks(run.clone(), AT, known);
        // One that had ended before it was asked for says nothing of it.
        assert_eq!(page.moves(known), None);
        let ended = [old.clone(), launch("b", None, over())];
        assert_eq!(page.moves(&ended), Some(GoesOn::NotStarted));
        assert!(matches!(
            page.line(shows, &runs(&ended)),
            Some(RunLine::NotStarted { at: Some(at), .. }) if at == "localhost:5173"
        ));
        page.lets_be();
        page.asks(run, AT, known);
        page.refused("another");
        assert_eq!(page.line(shows, &runs(known)), Some(RunLine::Starting));
        page.refused("a");
        assert!(matches!(
            page.line(shows, &runs(known)),
            Some(RunLine::NotStarted { .. })
        ));
    }
}
