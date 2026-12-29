//! The brief a turn gives (`asItStands` and `briefAgain`, packages/runtime/src/sessions/turns/turns.ts), written as the turn
//! is made where a chat is carried on, and tried again where it can't be.

use std::sync::Arc;
use std::time::Duration;

use althar_rt_store::items::add_item;
use althar_rt_store::{ActError, ReadError, content};

use super::super::Core;
use super::super::running::{BriefTrouble, Running};
use crate::state::thread::{Brief, ThreadContext};

/// From which failure in a row to write a brief the thread says so: the third, some three seconds on. One that passes isn't
/// worth a word.
const FAILS_SAID: u32 = 3;

/// How long a brief that couldn't be written rests once it failed so many times running: a second at first, and at most half
/// a minute.
fn rest_after(failed: u32) -> Duration {
    Duration::from_secs(1 << failed.saturating_sub(1).min(5)).min(Duration::from_secs(30))
}

impl Core {
    /// The brief the turn being made gives, if any: a compaction says nothing of it, as that is read with the next turn. None
    /// at all where it couldn't be written: no turn goes out then, and it is tried again.
    pub(super) async fn brief_as_it_stands(
        self: &Arc<Self>,
        running: &Arc<Running>,
        compacting: bool,
    ) -> Option<Option<Brief>> {
        let brief = running.now().brief.clone().filter(|_| !compacting);
        let written = match brief {
            None => Ok(None),
            Some(brief) => self.as_it_stands(&running.thread, brief).await.map(Some),
        };
        match written {
            Ok(brief) => {
                let mut now = running.now();
                now.brief_trouble.failed = 0;
                now.brief_trouble.said = false;
                Some(brief)
            }
            Err(error) => {
                self.brief_again(running, &error).await;
                None
            }
        }
    }

    /// A brief as its turn is made: a chat's carried on is written here, from the thread as it stands after the queue was
    /// read, so what the turn says itself is never in the thread so far too, and what its session was given goes after it. Any
    /// other is written already.
    async fn as_it_stands(&self, thread: &ThreadContext, brief: Brief) -> Result<Brief, ReadError> {
        let (Some(why), ThreadContext::Task(task)) = (&brief.carries_on, thread) else {
            return Ok(brief);
        };
        let text = self.briefs.task_brief(task, why).await?;
        Ok(brief.written(text))
    }

    /// A brief that couldn't be written as its turn was made: no turn goes out without it. What waits stays queued and the
    /// brief stays the session's, and the session is woken to try again, since no turn is recorded as failed that Try again
    /// could act on. One that lasts is said in the thread, once, so the person can tell what their message waits for.
    async fn brief_again(self: &Arc<Self>, running: &Arc<Running>, error: &ReadError) {
        tracing::warn!(%error, "Could not write a chat's brief as its turn was made; trying again");
        let BriefTrouble { failed, said, .. } = {
            let mut now = running.now();
            now.brief_trouble.failed = now.brief_trouble.failed.saturating_add(1);
            now.brief_trouble
        };
        if failed >= FAILS_SAID && !said {
            match self.say_unread(running).await {
                Ok(()) => running.now().brief_trouble.said = true,
                // Said with the next try instead, where the record can't be written either.
                Err(error) => {
                    tracing::warn!(%error, "Could not say that a chat's history can't be read");
                }
            }
        }
        // One wait at a time: a message meanwhile is a try of its own, and the wait under way still ends in one.
        if std::mem::replace(&mut running.now().brief_trouble.retrying, true) {
            return;
        }
        let of = running.clone();
        self.background.run(
            "Sessions.briefAgain",
            &running.scope,
            |looping| async move {
                looping.sleep(rest_after(failed)).await;
                of.now().brief_trouble.retrying = false;
                of.wake.offer(());
            },
        );
    }

    async fn say_unread(&self, running: &Running) -> Result<(), ActError> {
        let notice = content! { Notice;
            "source" => "runtime",
            "severity" => "warning",
            "title" => "Althar can't read this chat's history right now.",
            "description" => format!(
                "What waits here is still queued: {} would get it without the conversation so far. Althar keeps trying, and \
                sends it once it can.",
                running.agent.name
            ),
        };
        let at = running.at(None);
        self.ledger
            .write(None, move |writing| {
                add_item(writing, &at, &notice).map(drop)
            })
            .await
    }
}
