//! What each session is told as it starts, whole, held to the TypeScript's
//! (packages/runtime/tests/sessions/briefs/briefVectors.test.ts), which is said there as it is on Linux.
#![cfg(target_os = "linux")]

mod common;

use std::path::Path;
use std::sync::Arc;

use althar_record::json::Json;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::repository_instructions::Instructions;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_sessions::briefs::{BriefNeeds, SessionBriefs};
use althar_rt_sessions::state::thread::ThreadContext;
use althar_rt_store::Reads;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;

use common::place::git;
use common::repositories::make_all;
use common::support::home::{Home, list, long_words, text};
use common::support::{Vector, vectors};
use common::threads::{thread, why};
use common::{home, instance, models};

/// The rest of the runtime, as a case says it.
struct Beside {
    working: Vec<String>,
    models: Result<ModelNames, String>,
    evidence: Json,
}

impl BriefNeeds for Beside {
    fn working(&self, thread_id: &str) -> bool {
        self.working.iter().any(|working| working == thread_id)
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, String>> {
        async { self.models.clone() }.boxed()
    }

    fn evidence<'a>(
        &'a self,
        lead_thread_id: &'a str,
        folder: &'a str,
        away: bool,
    ) -> BoxFuture<'a, String> {
        assert_eq!(self.evidence.text_of("lead"), Some(lead_thread_id));
        assert_eq!(self.evidence.text_of("folder"), Some(folder));
        assert_eq!(self.evidence.get("away"), Some(&Json::Bool(away)));
        async { self.evidence.text_of("said").unwrap().to_owned() }.boxed()
    }

    fn while_held<'a>(
        &'a self,
        _root: &'a Path,
        reading: BoxFuture<'a, Vec<Instructions>>,
    ) -> BoxFuture<'a, Vec<Instructions>> {
        reading
    }
}

fn beside(shared: &Json, input: &Json) -> Beside {
    Beside {
        working: (list(input.get("working")).iter())
            .map(|working| text(working).to_owned())
            .collect(),
        models: match input.get("unnamed") {
            Some(_) => Err("no models".to_owned()),
            None => Ok(models(shared.get("agents").unwrap())),
        },
        evidence: input.get("evidence").cloned().unwrap_or(Json::Null),
    }
}

/// What the case's session is told.
async fn told(home: &Home, shared: &Json, input: &Json) -> Option<String> {
    let reads = Reads::new(home.ledger.store().clone());
    let policies = Policies::new(home.ledger.clone(), reads.clone(), instance());
    let needs = Arc::new(beside(shared, input));
    let briefs = SessionBriefs::new(instance(), reads, policies, git(), needs);
    let thread = thread(input.get("thread").unwrap());
    match (input.text_of("asks"), &thread) {
        (Some("compaction"), thread) => briefs.after_compaction(thread).await.unwrap(),
        (Some("work"), ThreadContext::Task(thread)) => {
            Some(briefs.work_brief(thread).await.unwrap())
        }
        (Some("handover"), ThreadContext::Coordinator(thread)) => {
            Some(briefs.handover_brief(thread).await.unwrap())
        }
        (_, thread) => Some(
            briefs
                .brief_for(thread, &why(input.get("why")))
                .await
                .unwrap(),
        ),
    }
}

/// A brief as its vector keeps it, whole again: its paragraphs, those several share by their place in the first.
fn whole(shared: &[Json], output: &Json) -> Option<Vec<String>> {
    let Json::List(parts) = output else {
        return None;
    };
    let part = |part: &Json| match part {
        Json::Text(text) => text.clone(),
        place => text(&shared[place.text().parse::<usize>().unwrap()]).to_owned(),
    };
    Some(parts.iter().map(part).collect())
}

/// Tells each case of one part in four, so the tests' threads share them.
async fn told_as_the_typescript_tells(part: usize) {
    let all = vectors("briefs.json");
    let (shared, cases) = all.split_first().unwrap();
    let paragraphs = list(Some(&shared.output));
    for Vector {
        name,
        input,
        output,
    } in cases.iter().skip(part).step_by(4)
    {
        let home = home(&shared.input, input);
        make_all(&home, input);
        let mine = told(&home, &shared.input, &home.placed(input)).await;
        let mine = mine.map(|text| home.said(&Json::from(text)));
        let theirs = whole(paragraphs, output);
        let (Some(mine), Some(theirs)) = (&mine, &theirs) else {
            assert_eq!(mine.is_none(), theirs.is_none(), "{name}");
            continue;
        };
        let theirs = long_words(&Json::from(theirs.join("\n\n")).text());
        for (mine, theirs) in text(mine).split("\n\n").zip(text(&theirs).split("\n\n")) {
            assert_eq!(mine, theirs, "{name}");
        }
        assert_eq!(text(mine).len(), text(&theirs).len(), "{name}");
    }
}

#[tokio::test]
async fn each_session_is_told_what_the_typescript_tells_it() {
    told_as_the_typescript_tells(0).await;
}

#[tokio::test]
async fn so_is_each_of_the_second_part() {
    told_as_the_typescript_tells(1).await;
}

#[tokio::test]
async fn so_is_each_of_the_third_part() {
    told_as_the_typescript_tells(2).await;
}

#[tokio::test]
async fn so_is_each_of_the_last_part() {
    told_as_the_typescript_tells(3).await;
}
