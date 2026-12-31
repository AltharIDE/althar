//! What reaches the person outside the window (packages/runtime/src/api/attention.ts, packages/runtime/src/read/host/
//! nudges.ts): a nudge each time something comes to need them, each said by its kind; how many such things wait, for the app's
//! badge; and whether any work runs, so the app can keep the Mac awake while it does. Never for progress. Read again whenever
//! a change that can bear on it is recorded; what already waited when Althar started isn't nudged again.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_kit::background::{Listeners, Loop, Queue, Scope};
use althar_rt_read::nudges::{Copy, Kind, Needs, Nudge, Works, moved_since, needs, works};
use althar_rt_read::ready::ReadyKind;
use althar_rt_read::{Connection, Reading, feed};
use althar_rt_store::{Lane, ReadError};
use althar_wire::generated::{
    HeardAttention, HeardAttentionNudge, HeardAttentionNudgeCopy, HeardAttentionNudgeKind,
    HeardAttentionWaiting, HeardAttentionWorking, HomeEventStepResultStep as Step,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;
use althar_words::words;
use futures_util::{Stream, stream};

use crate::{Asked, Services};

/// How long changes are gathered, so a burst is read once.
const GATHER: Duration = Duration::from_millis(250);

/// How many things wait, and whether work runs, as last read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stands {
    count: i64,
    working: bool,
}

/// What needs the person, as it changes. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Nudges {
    said: Listeners<HeardAttention>,
    stands: Arc<Mutex<Stands>>,
}

fn waiting(count: i64) -> HeardAttention {
    HeardAttention::Waiting(HeardAttentionWaiting {
        count,
        ..Default::default()
    })
}

fn working(working: bool) -> HeardAttention {
    HeardAttention::Working(HeardAttentionWorking {
        working,
        ..Default::default()
    })
}

impl Nudges {
    fn stands(&self) -> MutexGuard<'_, Stands> {
        // Each change of it is whole before the lock is let go of.
        self.stands.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads what needs the person at once, then as the record grows, which `grown` says.
    pub fn begin(&self, services: Arc<Services>, grown: Queue<()>, scope: &Scope) {
        let nudges = self.clone();
        let background = services.background.clone();
        background.run("Nudges.read", scope, move |looping| async move {
            // Its first read comes before it listens: what grows the record meanwhile is its work already.
            looping.claim(&grown);
            let mut seen = Seen::default();
            loop {
                let round = nudges.round(&services, &looping, &mut seen);
                if let Err(error) = looping.round(round).await {
                    // After a read that failed, the next change is read at once.
                    tracing::warn!(%error, "Could not read what needs the person");
                    seen.cursor = None;
                }
                if looping.listen(&grown).await.is_err() {
                    return;
                }
            }
        });
    }

    /// Changes are gathered for a moment, so a burst is read once, and read only where one bears on it.
    async fn round(
        &self,
        services: &Services,
        looping: &Loop,
        seen: &mut Seen,
    ) -> Result<(), ReadError> {
        let queries = &services.queries;
        if let Some(cursor) = seen.cursor {
            looping.sleep(GATHER).await;
            let moved = queries.read(Lane::Background, move |connection, _| {
                moved_since(connection, cursor)
            });
            if !moved.await? {
                return Ok(());
            }
        }
        let is_first = seen.keys.is_none();
        let read = |connection: &Connection, reading: &Reading| {
            Ok((
                feed::cursor(connection)?,
                needs(connection, reading)?,
                works(connection)?,
            ))
        };
        // Every card is looked at once as Althar opens. From then the watcher keeps them, and this only reads them.
        let read = match is_first {
            true => {
                queries
                    .read_cards_like(Lane::Background, "nudges", read)
                    .await
            }
            false => {
                queries
                    .read_cards_unseen(Lane::Background, "nudges", read)
                    .await
            }
        };
        let (cursor, Needs { nudges, count }, works) = read?;
        if let Some(before) = &seen.keys {
            for nudge in nudges.iter().filter(|nudge| !before.contains(&nudge.key)) {
                self.said.tell(said(services, nudge));
            }
        }
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        let was = std::mem::replace(&mut self.stands().count, count);
        if is_first || was != count {
            self.said.tell(waiting(count));
        }
        let runs = match works {
            Works::Yes => true,
            Works::IfTurning(threads) => threads.iter().any(|thread_id| {
                let on = services.sessions.on(thread_id);
                on.is_some_and(|running| running.now().turn.is_some())
            }),
        };
        let was = std::mem::replace(&mut self.stands().working, runs);
        if is_first || was != runs {
            self.said.tell(working(runs));
        }
        seen.keys = Some(nudges.into_iter().map(|nudge| nudge.key).collect());
        seen.cursor = Some(cursor);
        Ok(())
    }
}

/// What the loop saw last.
#[derive(Default)]
struct Seen {
    /// What needed the person, by key; none before the first read.
    keys: Option<HashSet<String>>,
    /// Where the record stood; none before the first read, or after one that couldn't be.
    cursor: Option<i64>,
}

/// A nudge, its body in the workspace's words, and which sentence that is, so the app says it in its own.
fn said(services: &Services, nudge: &Nudge) -> HeardAttention {
    let agent = |agent_id: &str| {
        let agents = services.agents.base.agents.all();
        let its = agents.iter().find(|agent| agent.id == agent_id);
        its.map_or_else(|| agent_id.to_owned(), |agent| agent.name.clone())
    };
    let (body, copy) = sentence(&nudge.copy, agent);
    HeardAttention::Nudge(HeardAttentionNudge {
        tag: Default::default(),
        kind: match nudge.kind {
            Kind::Call => HeardAttentionNudgeKind::Call,
            Kind::Stopped => HeardAttentionNudgeKind::Stopped,
            Kind::Ready => HeardAttentionNudgeKind::Ready,
        },
        key: nudge.key.clone(),
        title: nudge.title.clone(),
        body,
        thread_id: nudge.thread_id.clone(),
        copy: Some(copy),
        extra: Default::default(),
    })
}

fn step_name(step: Step) -> &'static str {
    match step {
        Step::Implement => "implement",
        Step::Review => "review",
        Step::Settle => "settle",
        Step::Publish => "publish",
    }
}

/// A sentence in the workspace's words (`nudgeWords`), and as the wire carries it (`nudgeCopyWire`): its key, and each fact it
/// places as text.
fn sentence(copy: &Copy, agent: impl Fn(&str) -> String) -> (String, HeardAttentionNudgeCopy) {
    let nudges = &words().errors.work.nudges;
    let (key, body, facts): (_, _, Vec<(&str, String)>) = match copy {
        Copy::Usage { agent_id, step } => {
            let during = match step {
                Step::Implement => nudges.during.implement,
                Step::Review => nudges.during.review,
                Step::Settle => nudges.during.settle,
                Step::Publish => nudges.during.publish,
            };
            let agent = agent(agent_id);
            let body = nudges.usage(&agent, during);
            let facts = vec![("agent", agent), ("step", step_name(*step).to_owned())];
            ("usage", body, facts)
        }
        Copy::Stuck(step) => {
            let named = match step {
                Step::Implement => nudges.steps.implement,
                Step::Review => nudges.steps.review,
                Step::Settle => nudges.steps.settle,
                Step::Publish => nudges.steps.publish,
            };
            let facts = vec![("step", step_name(*step).to_owned())];
            ("stuck", nudges.stuck(named), facts)
        }
        Copy::Waiting(asked) => {
            let facts = vec![("asked", asked.clone())];
            ("waiting", nudges.waiting(asked), facts)
        }
        Copy::Question { asked, more } => {
            let facts = vec![("asked", asked.clone()), ("more", more.to_string())];
            ("question", nudges.question(asked, *more as f64), facts)
        }
        Copy::Command(program) => {
            let facts = vec![("program", program.clone())];
            ("command", nudges.command(program), facts)
        }
        Copy::Reason(reason) => {
            let facts = vec![("reason", reason.clone())];
            ("reason", nudges.reason(reason), facts)
        }
        Copy::Issues { drafts, changes } => {
            let body = nudges.issues(*drafts as f64, *changes as f64);
            let facts = vec![
                ("drafts", drafts.to_string()),
                ("changes", changes.to_string()),
            ];
            ("issues", body, facts)
        }
        Copy::Abandoned(title) => {
            let facts = title.iter().map(|title| ("title", title.clone()));
            let body = nudges.abandoned(title.as_deref());
            ("abandoned", body, facts.collect())
        }
        Copy::Ready(said) => ("ready", nudges.ready(said), vec![("said", said.clone())]),
        Copy::Drafted { number, author } => {
            let body = nudges.drafted(*number as f64, author);
            let facts = vec![("number", number.to_string()), ("author", author.clone())];
            ("drafted", body, facts)
        }
        Copy::Word(word) => {
            let mut facts = vec![("word", word.as_str().to_owned())];
            if let ReadyKind::Found(findings) = word {
                facts.push(("findings", findings.to_string()));
            }
            ("word", ready_word(*word), facts)
        }
    };
    let placed = facts
        .into_iter()
        .map(|(name, fact)| (name.to_owned(), fact));
    let copy = HeardAttentionNudgeCopy {
        key: key.to_owned(),
        with: Some(placed.collect()),
        extra: Default::default(),
    };
    (body, copy)
}

/// A ready task's word (`readyKindWord`).
fn ready_word(word: ReadyKind) -> String {
    let work = &words().errors.work;
    let (waiting, ready) = (&work.waiting, &work.ready);
    let said = match word {
        ReadyKind::Found(findings) => return work.found(findings),
        ReadyKind::Drafted => waiting.drafted,
        ReadyKind::Blocked => ready.blocked,
        ReadyKind::NotShipped => waiting.not_shipped,
        ReadyKind::Finished => waiting.finished,
        ReadyKind::Replied => waiting.replied,
        ReadyKind::MergeConflict => ready.merge_conflict,
        ReadyKind::NothingBuilt => waiting.nothing_built,
        ReadyKind::Unshipped => waiting.unshipped,
        ReadyKind::Ready => waiting.ready,
        ReadyKind::ReadyOnPush => ready.ready_on_push,
        ReadyKind::ToPush => ready.to_push,
        ReadyKind::ChecksStuck => ready.checks_stuck,
    };
    said.to_owned()
}

/// `WatchAttention`: how many things wait on the person now and whether work runs, then each nudge and each change of either.
pub fn watch_attention(
    (services, _, _): Asked<NoPayload>,
) -> impl Stream<Item = Answered<Vec<HeardAttention>>> + Send + 'static {
    // Listening before it looks, so nothing between is missed.
    let heard = services.nudges.said.listen();
    let now = *services.nudges.stands();
    let begun = Watching {
        now: Some(now),
        told: now,
    };
    stream::unfold((begun, heard), |(mut watching, heard)| async move {
        if let Some(Stands {
            count,
            working: runs,
        }) = watching.now.take()
        {
            return Some((Ok(vec![waiting(count), working(runs)]), (watching, heard)));
        }
        loop {
            let event = heard.take().await.ok()?;
            // Said only where it changed from what this watch was told last: it would hear it again from a first read.
            let is_news = match &event {
                HeardAttention::Waiting(waiting) => {
                    std::mem::replace(&mut watching.told.count, waiting.count) != waiting.count
                }
                HeardAttention::Working(work) => {
                    std::mem::replace(&mut watching.told.working, work.working) != work.working
                }
                _ => true,
            };
            if is_news {
                return Some((Ok(vec![event]), (watching, heard)));
            }
        }
    })
}

/// A watch: where things stood as it began, until it is told, and what it was told last.
struct Watching {
    now: Option<Stands>,
    told: Stands,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn step(given: &Value) -> Step {
        serde_json::from_value(given["step"].clone()).unwrap()
    }

    /// The word a vector names, by what it is called on the wire.
    fn word(given: &Value) -> ReadyKind {
        let named = given["key"].as_str().unwrap();
        let all = [
            ReadyKind::Found(given["findings"].as_f64().unwrap_or_default()),
            ReadyKind::Drafted,
            ReadyKind::Blocked,
            ReadyKind::NotShipped,
            ReadyKind::Finished,
            ReadyKind::Replied,
            ReadyKind::MergeConflict,
            ReadyKind::NothingBuilt,
            ReadyKind::Unshipped,
            ReadyKind::Ready,
            ReadyKind::ReadyOnPush,
            ReadyKind::ToPush,
            ReadyKind::ChecksStuck,
        ];
        let its = all.into_iter().find(|word| word.as_str() == named);
        its.unwrap()
    }

    fn copy(given: &Value) -> Copy {
        let own = |name: &str| given[name].as_str().unwrap().to_owned();
        let count = |name: &str| given[name].as_i64().unwrap();
        match given["key"].as_str().unwrap() {
            "usage" => Copy::Usage {
                agent_id: own("agent"),
                step: step(given),
            },
            "stuck" => Copy::Stuck(step(given)),
            "waiting" => Copy::Waiting(own("asked")),
            "question" => Copy::Question {
                asked: own("asked"),
                more: count("more") as usize,
            },
            "command" => Copy::Command(own("program")),
            "reason" => Copy::Reason(own("reason")),
            "issues" => Copy::Issues {
                drafts: count("drafts"),
                changes: count("changes"),
            },
            "abandoned" => Copy::Abandoned(given["title"].as_str().map(str::to_owned)),
            "ready" => Copy::Ready(own("said")),
            "drafted" => Copy::Drafted {
                number: count("number"),
                author: own("author"),
            },
            "word" => Copy::Word(word(&given["word"])),
            other => panic!("no sentence is {other}"),
        }
    }

    /// What the TypeScript says of the same (`apps/runtime/compare/nudgeVectors.test.ts`).
    #[test]
    fn each_sentence_is_said_and_carried_as_the_typescript_has_it() {
        let cases = include_str!("../tests/vectors/nudgeSentences.json");
        let cases: Vec<Value> = serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 40);
        for case in cases {
            let (body, copy) = sentence(&copy(&case["input"]), str::to_owned);
            assert_eq!(
                case["output"],
                json!({ "body": body, "copy": copy }),
                "{case}"
            );
        }
    }
}
