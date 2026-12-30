//! Where an open pull request a Ship goes on to merge stands, read from its host now (`mergeStandingOf`,
//! packages/runtime/src/workflow/runs/shipRoute.ts; `checksNeedOf`, connections/codeHosts/mergeNeeds.ts).

use althar_connectors::model::{
    ChangeRequest, ChangeState, Check, CheckState, HostNeedKind, NeedState, RequiredChecks,
};

use crate::changes::checks::red_on;
use crate::changes::merging::LANDING_EVERY;
use crate::changes::pushed::{caught_up, sent_to};
use crate::changes::reaching::Reached;
use crate::changes::reruns::Again;
use crate::changes::shipping::{Heads, head_of};
use crate::changes::turns::Listening;
use crate::failed::Failed;

/// How many times a host that hasn't read Althar's last push yet is asked again, `LANDING_EVERY` apart.
const CATCHES_UP: u32 = 10;

/// What holds a merge apart from its checks, that waiting on them never clears. Being behind isn't: a queue merges it as it is.
const BLOCKERS: [HostNeedKind; 5] = [
    HostNeedKind::Approvals,
    HostNeedKind::CodeOwners,
    HostNeedKind::ChangesRequested,
    HostNeedKind::Conversations,
    HostNeedKind::Signatures,
];

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Stood {
    /// Merged or closed.
    Gone,
    /// At another commit than the person shipped.
    Moved,
    /// To merge now: its branch's queue waits for the checks itself, or every check it requires has passed (`green`), or its
    /// host can't say which.
    Merge { green: bool },
    /// On the required checks still to finish: optional ones never hold it. `unstarted`: refused with none it is held to queued
    /// or running, so they haven't started, or never will.
    Waiting {
        target: String,
        on: Vec<String>,
        unstarted: bool,
    },
    /// A required check failed, and whether Althar runs it again isn't known, its host not answering when it was looked at: which.
    Unseen { target: String, on: Vec<String> },
    /// Its host didn't answer: it is asked again.
    Unread,
    /// A required check failed, and Althar runs it again no more: which.
    Failed(Vec<String>),
}

/// How the checks it is held to stand: failed ones, or those still to finish, by name.
enum Need {
    Failing(Vec<Check>),
    Pending(Vec<String>),
    Met,
    Unknown,
}

fn is_failed(check: &Check) -> bool {
    matches!(check.state, CheckState::Failed | CheckState::Cancelled)
}

fn is_running(check: &Check) -> bool {
    matches!(check.state, CheckState::Queued | CheckState::Running)
}

/// Its required checks: all passed, one failed, or some still to finish; a required one that hasn't started is still to finish.
/// Where its host names the required ones, the others hold nothing back; where it says all of them, or can't say, each counts.
fn need_of(checks: &[Check], required: &RequiredChecks) -> Need {
    let named = match required {
        RequiredChecks::Named(names) => Some(names),
        RequiredChecks::All | RequiredChecks::Unknown => None,
    };
    let counted: Vec<&Check> = checks
        .iter()
        .filter(|check| named.is_none_or(|names| names.contains(&check.name)))
        .collect();
    let names = |of: fn(&Check) -> bool| -> Vec<String> {
        let those = counted.iter().filter(|check| of(check));
        those.map(|check| check.name.clone()).collect()
    };
    let failing = counted.iter().filter(|check| is_failed(check));
    let failing: Vec<Check> = failing.map(|check| (*check).clone()).collect();
    if !failing.is_empty() {
        return Need::Failing(failing);
    }
    let mut pending = names(is_running);
    let is_missing = |name: &&String| !checks.iter().any(|check| check.name == **name);
    pending.extend(named.into_iter().flatten().filter(is_missing).cloned());
    // None run yet: every check that will run is to come, if its host holds it to them; where it can't say, Althar can't either.
    let none = named.is_none() && counted.is_empty();
    if !pending.is_empty() || (none && *required == RequiredChecks::All) {
        return Need::Pending(pending);
    }
    match none {
        true => Need::Unknown,
        false => Need::Met,
    }
}

impl Listening {
    /// Where one stands for a Ship's merge, with those beneath it in its stack, which merge first: the first of them from the
    /// bottom that can't merge yet, by its own checks at its own commit, else its own; and whose that is, by name.
    pub(super) async fn stack_standing(
        &self,
        on: &Reached,
        heads: &Heads,
        refused: bool,
    ) -> Result<(String, Stood), Failed> {
        let at = |url: &str| head_of(heads, url).unwrap_or_default().to_owned();
        let task = &on.link.task_id;
        let mut green = true;
        let stack = self.stack_of(task, on.seen.url()).await?;
        for url in stack[1..].iter().rev() {
            let below = self.current(task, Some(url)).await?;
            match self.merge_standing(&below, &at(url), refused).await? {
                Stood::Gone => {}
                Stood::Merge { green: its } => green = green && its,
                stood => return Ok((below.seen.name(), stood)),
            }
        }
        let stood = match self.merge_standing(on, &at(on.seen.url()), refused).await? {
            Stood::Merge { green: its } => Stood::Merge {
                green: green && its,
            },
            stood => stood,
        };
        Ok((on.seen.name(), stood))
    }

    /// A pull request as its host has it now, asked again for a while where it hasn't read Althar's last push yet, so nothing is
    /// read of the head before; and the commit it is at.
    pub(super) async fn caught_up_to(
        &self,
        on: &Reached,
    ) -> Result<(ChangeRequest, Option<String>), Failed> {
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let (project, url) = (on.link.project_id.clone(), on.seen.url().to_owned());
        let sent = self
            .read(move |connection| sent_to(connection, &project, &url))
            .await?;
        let folder = self.worktree_of(&on.link.task_id, on.seen.url()).await?;
        let mut asked = 0;
        loop {
            let read = host.change(repository, on.seen.number(), true).await?;
            let head = match (&sent, &folder) {
                (Some(sent), Some(folder)) => {
                    let at = (sent.as_str(), folder.path.as_path());
                    caught_up(&self.git, host, repository, &read, at).await
                }
                _ => read.head_sha.clone(),
            };
            asked += 1;
            if head == read.head_sha || asked > CATCHES_UP {
                return Ok((read, head));
            }
            self.clock.sleep(LANDING_EVERY).await;
        }
    }

    /// Where it stands. `refused`: its host refused to merge it or put it in its queue, so its checks are read though its branch
    /// has a queue; those it is held to only missing are checks that haven't started, which it waits for as long as its caller
    /// lets it. One that failed is waited for as well while Althar runs it again, as it does once. `at`: the commit it merges at.
    pub(super) async fn merge_standing(
        &self,
        on: &Reached,
        at: &str,
        refused: bool,
    ) -> Result<Stood, Failed> {
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let (read, head) = self.caught_up_to(on).await?;
        if read.state != ChangeState::Open {
            return Ok(Stood::Gone);
        }
        // In its branch's queue, or merging through one: the queue waits for its checks. Unless the queue refused it, as GitHub's
        // does a pull request whose own checks haven't passed yet.
        if read.queued == Some(true) {
            return Ok(Stood::Merge { green: false });
        }
        if head.as_deref() != Some(at) {
            return Ok(Stood::Moved);
        }
        if !refused
            && let Ok(ways) = host.merge_ways(repository, &read.target).await
            && ways.queue.is_some()
        {
            return Ok(Stood::Merge { green: false });
        }
        let ran = host.checks(repository, at, false).await?;
        let rules = match host.merge_rules(repository, &read) {
            Some(asked) => asked.await.ok(),
            None => None,
        };
        // Refused while something besides its checks holds it, as its host says (a conflict, an approval short), waiting on its
        // checks wouldn't merge it: its refusal is said, in the host's words.
        let blocked = rules.as_ref().is_some_and(|rules| {
            let mut needs = rules.needs.iter();
            needs.any(|need| need.state == NeedState::Unmet && BLOCKERS.contains(&need.kind))
        });
        if refused && (read.conflicts == Some(true) || blocked) {
            return Ok(Stood::Merge { green: false });
        }
        let required = rules.map_or(RequiredChecks::Unknown, |rules| rules.required_checks);
        let counts = |check: &Check| match &required {
            RequiredChecks::Named(names) => names.contains(&check.name),
            _ => true,
        };
        Ok(match need_of(&ran, &required) {
            Need::Failing(failing) => {
                let which = failing.iter().map(|check| check.name.clone()).collect();
                match self.run_again_yet(&on.link, at, failing).await {
                    Again::Yet => Stood::Waiting {
                        target: read.target,
                        on: which,
                        unstarted: false,
                    },
                    Again::Over(over) => Stood::Failed(over),
                    Again::Unseen => Stood::Unseen {
                        target: read.target,
                        on: which,
                    },
                }
            }
            Need::Pending(on) => Stood::Waiting {
                target: read.target,
                on,
                // One queued or running will finish; one only missing may never start.
                unstarted: refused && !ran.iter().any(|check| counts(check) && is_running(check)),
            },
            Need::Met => Stood::Merge { green: true },
            // Its host can't say which are required, or that any ran: not past one seen red.
            Need::Unknown => {
                let (link, sha) = (on.link.clone(), at.to_owned());
                let red = self.read(move |connection| red_on(connection, &link, &sha));
                let red = red.await?;
                match red.is_empty() {
                    true => Stood::Merge { green: false },
                    false => Stood::Unseen {
                        target: read.target,
                        on: red,
                    },
                }
            }
        })
    }
}
