//! A Ship at its merge stop whose host didn't say where a pull request stands (`unreadOf`, packages/runtime/src/workflow/runs/
//! runShipping.ts): one that was down is asked again, and none merges past a check seen red on its head, for as long as checks
//! may take to start.

use althar_connectors::errors::Reason;

use super::standing::Stood;
use super::stops::CHECKS_START_WITHIN;
use crate::changes::Inner;
use crate::changes::checks::red_on;
use crate::changes::records::links_of;
use crate::changes::shipping::{Heads, head_of};
use crate::changes::turns::Listening;
use crate::failed::Failed;

/// What was last seen of a pull request a Ship merges, or of the first beneath it with a check seen red.
struct Known {
    name: String,
    target: String,
    red: Vec<String>,
}

/// Whether its host didn't answer, or won't for a while, rather than say no.
pub(super) fn is_away(failed: &Failed) -> bool {
    matches!(failed, Failed::Host(failed) if matches!(failed.reason, Reason::Unreachable | Reason::RateLimited))
}

impl Listening {
    async fn known(
        &self,
        task_id: &str,
        url: &str,
        heads: &Heads,
    ) -> Result<Option<Known>, Failed> {
        let mut stack = self.stack_of(task_id, url).await?;
        stack.reverse();
        let (task, heads) = (task_id.to_owned(), heads.clone());
        let read = self.read(move |connection| {
            let links = links_of(connection, &task)?;
            let mut known = None;
            for url in &stack {
                for link in &links {
                    let seen = link.seen()?;
                    if seen.url() != url || !seen.is_open() {
                        continue;
                    }
                    let red = match head_of(&heads, url) {
                        Some(at) => red_on(connection, link, at)?,
                        None => Vec::new(),
                    };
                    let found = !red.is_empty();
                    known = Some(Known {
                        name: seen.name(),
                        target: seen.target().unwrap_or("its target").to_owned(),
                        red,
                    });
                    if found {
                        return Ok(known);
                    }
                }
            }
            Ok(known)
        });
        Ok(read.await?)
    }
}

impl Inner {
    /// Where one stands whose host didn't say, `failed`: it is waited for where that was down, or where a check was seen red on
    /// its head, and looked at again; after as long as checks may take to start, one seen red has failed. None where nothing
    /// holds it, so its merge goes as it stands and what comes of it is said.
    pub(super) async fn unread(
        &self,
        (task_id, url, heads, key): (&str, &str, &Heads, &str),
        failed: &Failed,
        at: i64,
    ) -> Result<Option<(String, Stood)>, Failed> {
        let Some(Known { name, target, red }) = self.listening.known(task_id, url, heads).await?
        else {
            return Ok(None);
        };
        // What was seen failed by the Ship itself, whose host didn't say whether Althar runs it again, too.
        let (since, red) = {
            let mut unseen = self.ships.unseen();
            let kept = unseen.get(key).cloned();
            let red = match red.is_empty() {
                true => kept
                    .as_ref()
                    .map(|(_, red)| red.clone())
                    .unwrap_or_default(),
                false => red,
            };
            if red.is_empty() && !is_away(failed) {
                return Ok(None);
            }
            let since = kept.map_or(at, |(since, _)| since);
            unseen.insert(key.to_owned(), (since, red.clone()));
            (since, red)
        };
        tracing::warn!(error = %failed, "Could not look at where a Ship’s pull request stands");
        let waits = ((at - since) as f64) < self.listening.every * CHECKS_START_WITHIN;
        Ok(match (waits, red.is_empty()) {
            (true, true) => Some((name, Stood::Unread)),
            (true, false) => Some((
                name,
                Stood::Waiting {
                    target,
                    on: red,
                    unstarted: false,
                },
            )),
            (false, true) => None,
            (false, false) => Some((name, Stood::Failed(red))),
        })
    }
}
