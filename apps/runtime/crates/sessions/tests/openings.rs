//! What a session starts with, what one that is replaced leaves undone, and what Try again reads of a thread, held to the
//! TypeScript's (packages/runtime/tests/sessions/briefs/openingVectors.test.ts).

mod common;

use std::path::Path;
use std::sync::Arc;

use althar_record::json::Json;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::repository_instructions::Instructions;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_sessions::briefs::opening::{Replaced, turn_at};
use althar_rt_sessions::briefs::{BriefNeeds, SessionBriefs};
use althar_rt_sessions::retries::{failed_start_of, last_turn, retries_nothing_of_theirs};
use althar_rt_store::Reads;
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, ready};

use common::place::git;
use common::support::home::{Home, list, text};
use common::support::{Vector, vectors};
use common::threads::{thread, why};
use common::{home, instance};

const THREAD: &str = "thr_00000000000000000000000000000002";
const SESSION: &str = "sess_00000000000000000000000000000001";

/// The rest of the runtime, with nothing going on.
struct Nothing;

impl BriefNeeds for Nothing {
    fn working(&self, _: &str) -> bool {
        false
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, String>> {
        ready(Ok(ModelNames(Vec::new()))).boxed()
    }

    fn evidence<'a>(&'a self, _: &'a str, _: &'a str, _: bool) -> BoxFuture<'a, String> {
        ready(String::new()).boxed()
    }

    fn while_held<'a>(
        &'a self,
        _: &'a Path,
        reading: BoxFuture<'a, Vec<Instructions>>,
    ) -> BoxFuture<'a, Vec<Instructions>> {
        reading
    }
}

async fn holds(home: &Home, shared: &Json, input: &Json, output: &Json, name: &str) {
    let reads = Reads::new(home.ledger.store().clone());
    let policies = Policies::new(home.ledger.clone(), reads.clone(), instance());
    let briefs = SessionBriefs::new(instance(), reads, policies, git(), Arc::new(Nothing));
    let thread = thread(input.get("thread").unwrap());

    let openings = list(output.get("openings"));
    for (starts, theirs) in list(shared.get("whys")).iter().zip(openings) {
        for (goes_on, theirs) in [false, true].into_iter().zip(list(Some(theirs))) {
            let of = format!("{name}: {} {goes_on}", starts.text());
            let starts = why(Some(starts));
            let opening = briefs.opening_brief(&thread, &starts, goes_on);
            let opening = opening.await.unwrap();
            let is = |name: &str| theirs.get(name) == Some(&Json::Bool(true));
            assert_eq!(!opening.text.is_empty(), is("written"), "{of}");
            assert_eq!(opening.waits_for_words, is("waits"), "{of}");
            let carries_on = theirs.get("carriesOn").filter(|on| **on != Json::Null);
            assert_eq!(
                opening.carries_on,
                carries_on.map(|on| why(Some(on))),
                "{of}"
            );
        }
    }

    let undone = list(output.get("undone"));
    for (replaced, theirs) in list(shared.get("replaced")).iter().zip(undone) {
        let previous = replaced.text_of("session").map(|session_id| Replaced {
            session_id: session_id.to_owned(),
            begins: replaced.get("begins").is_some(),
            cut: replaced.text_of("cut").map(str::to_owned),
        });
        let mine = briefs.left_undone(THREAD, previous).await.unwrap();
        assert_eq!(&Json::Bool(mine), theirs, "{name}: {}", replaced.text());
    }

    let at = turn_at(&home.beside, SESSION).unwrap();
    assert_eq!(at.as_deref(), output.text_of("turnAt"), "{name}");
    let last = last_turn(&home.beside, THREAD).unwrap();
    let last = last.map(|last| (last.id, last.state, Json::Bool(last.own)));
    let theirs = output.get("last").filter(|last| **last != Json::Null);
    let theirs = theirs.map(|last| {
        let field = |name: &str| last.text_of(name).unwrap().to_owned();
        (
            field("id"),
            field("state"),
            last.get("own").unwrap().clone(),
        )
    });
    assert_eq!(last, theirs, "{name}");
    // Said only where no session was ever recorded: one that was is what the thread was last started on.
    let sessions = "SELECT count(*) FROM provider_sessions";
    let sessions: i64 = (home.beside)
        .query_row(sessions, [], |row| row.get(0))
        .unwrap();
    if sessions == 0 {
        let started = failed_start_of(&home.beside, THREAD).unwrap();
        let started = started.map(|on| (Some(on.agent_id), on.model, on.effort, Some(on.stands)));
        let theirs = output.get("started").filter(|on| **on != Json::Null);
        let theirs = theirs.map(|on| {
            let field = |name: &str| on.text_of(name).map(str::to_owned);
            let stands = on.get("stands").map(|stands| *stands == Json::Bool(true));
            (field("agentId"), field("model"), field("effort"), stands)
        });
        assert_eq!(started, theirs, "{name}");
    }
    let failed = failed_start_of(&home.beside, THREAD).unwrap();
    let failed = failed.map_or(Json::Null, |on| Json::Bool(on.stands));
    assert_eq!(output.get("startFailed"), Some(&failed), "{name}");
    let nothing = retries_nothing_of_theirs(&home.beside, THREAD).unwrap();
    let theirs = output.get("nothingOfTheirs");
    assert_eq!(Some(&Json::Bool(nothing)), theirs, "{name}");
}

#[tokio::test]
async fn each_thread_is_gone_on_with_as_the_typescript_goes_on() {
    let all = vectors("openings.json");
    let (shared, cases) = all.split_first().unwrap();
    assert_eq!(text(&Json::from(shared.name.as_str())), "shared");
    for Vector {
        name,
        input,
        output,
    } in cases
    {
        let home = home(&shared.input, input);
        holds(&home, &shared.input, &home.placed(input), output, name).await;
    }
}
