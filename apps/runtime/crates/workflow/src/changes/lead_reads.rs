//! What a task's lead reads of its pull requests with its tools (`read`, `readOne`, packages/runtime/src/workflow/changes/
//! listening.ts; `readChecks`, `readCheckLog`, `readBaseChecks`, changeLeadTools.ts): how each stands, its checks and their
//! logs, and what people said on it. In a review, the pull request it reviews. It only reads, on the host.

use althar_connectors::model::{Activity, ChangeRequest, CodeHost, LeftQueue};
use althar_kit::background::contained;
use althar_kit::js::{patterns, slice_to};
use althar_rt_place::code_hosts::check_logs::{Build, LOGS_TO_LEAD, failed_logs, queue_detail_of};
use althar_rt_place::code_hosts::checks::checks_of;
use althar_rt_place::code_hosts::checks_words::base_checks_for_lead;
use althar_rt_place::code_hosts::queue_words::left_queue_for_lead;
use althar_rt_place::code_hosts::read_checks::{
    ChecksAsked, LogAsked, Unread, check_log_page, inspect_checks, no_queue_build,
};
use althar_rt_place::code_hosts::read_reviewed::{SaidAt, checks_read, latest, read_reviewed};
use althar_rt_place::code_hosts::said_words::{
    Said, bot_findings_for_lead, comment_line, outsiders_line, quiet_bots_line, review_line,
    standing,
};
use althar_rt_place::connections::git_target;
use althar_rt_place::policy::bots::{reviewer_bot, trusts};
use althar_rt_place::reviewing::{ReviewOf, review_of};
use althar_rt_store::ReadError;

use super::Changes;
use super::reaching::Reached;
use super::records::{Snapshot, seen_of};
use super::redescribing::refusal_of;
use super::turns::Listening;
use super::voices::{Spoke, Voice, replies_of, voice_of};
use crate::failed::Failed;

/// How many of what people said on a pull request its lead reads at once, the newest.
const COMMENTS_SHOWN: usize = 30;

patterns! {
    COMMIT = any_case(r"^[0-9a-f]{40,64}$");
}

/// Whether what an agent names is a commit, which every host reads checks at.
pub(crate) fn is_commit(reference: &str) -> bool {
    COMMIT.test(reference)
}

impl From<Unread> for Failed {
    fn from(unread: Unread) -> Self {
        match unread {
            Unread::Host(failed) => Self::Host(failed),
            Unread::Refused(words) => Self::Refused(words.into()),
        }
    }
}

/// A pull request by its repository and number, as the lead names one among several: web#3.
pub(super) fn short_name_of(seen: &Snapshot) -> String {
    let repository = seen.repository();
    let (_, number) = seen.called();
    format!("{}{number}", repository.last().map_or("", String::as_str))
}

/// Whether the lead names this pull request: by its repository and number, as read_pull_request does (web#3), its whole path,
/// or its number.
pub(super) fn is_named(seen: &Snapshot, asked: &str) -> bool {
    let (_, number) = seen.called();
    let whole = format!("{}{number}", seen.repository().join("/"));
    asked == short_name_of(seen).to_lowercase()
        || asked == whole.to_lowercase()
        || asked == seen.number().to_string()
        || asked == number
}

/// Its merge queue, as its lead reads it: in it, or its sendback as it failed, with its jobs, their log tails, and the default
/// branch on the same jobs.
async fn queue_read(on: &Reached, now: &ChangeRequest) -> Option<String> {
    let sha = now.queue_sha.as_ref().and_then(Option::as_deref);
    if now.queued == Some(true) {
        let build = sha.map_or_else(String::new, |sha| format!(" (build {})", slice_to(sha, 7)));
        return Some(format!(
            "In the merge queue{build}. Read its build with read_checks (queue: true)."
        ));
    }
    if now.left_queue != Some(Some(LeftQueue::Checks)) {
        return None;
    }
    let build = Build {
        sha,
        unread: now.queue_error.as_ref().and_then(Option::as_deref),
        unconfirmed: now.queue_unconfirmed == Some(true),
    };
    let detail = queue_detail_of(on.host.as_ref(), &on.repository, build).await;
    let why = Some(LeftQueue::Checks);
    Some(left_queue_for_lead(&on.seen.name(), why, Some(&detail)))
}

/// Who spoke on a pull request, for what of it its lead reads.
struct Heard<'a> {
    account_id: &'a str,
    replies: &'a std::collections::HashSet<String>,
    /// The bots the project trusts.
    trusted: &'a [String],
}

/// What a bot the project trusts said there.
struct Bot<'a> {
    login: &'a str,
    name: String,
    said: Vec<Said<'a>>,
}

const fn at_of<'a>(said: &Said<'a>) -> &'a String {
    match said {
        Said::Review(review) => &review.at,
        Said::Comment(comment) => &comment.at,
    }
}

fn spoke_of<'a>(said: &Said<'a>) -> Spoke<'a> {
    match said {
        Said::Review(one) => Spoke {
            id: &one.id,
            author: &one.author,
            member: one.member,
            body: &one.body,
        },
        Said::Comment(one) => Spoke {
            id: &one.id,
            author: &one.author,
            member: one.member,
            body: &one.body,
        },
    }
}

impl Heard<'_> {
    /// What was said, in parts. What anyone else said isn't read to the lead: on a public repository, anyone can comment. Nor
    /// what a bot the project doesn't trust said; a trusted one's words are its findings, named by it and framed as data
    /// (code-hosts § Review and triage bots).
    fn read(&self, name: &str, activity: &Activity) -> Vec<String> {
        let reviews = activity.reviews.iter().map(Said::Review);
        let comments = activity.comments.iter().map(Said::Comment);
        let mut said = Vec::new();
        let mut bots: Vec<Bot<'_>> = Vec::new();
        let mut quiet: Vec<String> = Vec::new();
        let (mut other_bots, mut outsiders) = (0, 0);
        for one in reviews.chain(comments) {
            let spoke = spoke_of(&one);
            let voice = voice_of(spoke, self.account_id, self.replies);
            let login = spoke.author.login.as_str();
            match voice {
                Voice::Outsider => outsiders += 1,
                Voice::Bot => match reviewer_bot(login) {
                    known if trusts(self.trusted, login) => {
                        match bots.iter_mut().find(|bot| bot.login == login) {
                            Some(bot) => bot.said.push(one),
                            None => bots.push(Bot {
                                login,
                                name: known.unwrap_or_else(|| login.to_owned()),
                                said: vec![one],
                            }),
                        }
                    }
                    None => other_bots += 1,
                    Some(known) if quiet.contains(&known) => {}
                    Some(known) => quiet.push(known),
                },
                _ => {
                    let who = (voice == Voice::Althar).then_some("you, through Althar");
                    said.push(SaidAt {
                        at: at_of(&one).clone(),
                        text: match one {
                            Said::Review(review) => review_line(review),
                            Said::Comment(comment) => comment_line(comment, who),
                        },
                    });
                }
            }
        }
        let said = latest(said, COMMENTS_SHOWN);
        let mut parts = vec![if said.is_empty() {
            "Nobody has said anything on it.".to_owned()
        } else {
            format!("What people said, oldest first:\n{}", said.join("\n"))
        }];
        for mut bot in bots {
            bot.said.sort_by(|a, b| at_of(a).cmp(at_of(b)));
            let earlier = bot.said.len().saturating_sub(COMMENTS_SHOWN);
            parts.push(bot_findings_for_lead(&bot.name, name, &bot.said[earlier..]));
        }
        if outsiders > 0 {
            parts.push(outsiders_line(outsiders));
        }
        if !quiet.is_empty() || other_bots > 0 {
            parts.push(quiet_bots_line(&quiet, other_bots));
        }
        parts
    }
}

impl Changes {
    /// `read_pull_request`: each of the task's pull requests as its host has it now; in a review, the one it reviews.
    pub(crate) async fn read_for_lead(&self, task_id: &str) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let seen = listening.all_seen(task_id).await?;
        if seen.is_empty()
            && let Some(review) = listening.reviewed_by(task_id).await?
        {
            let host = listening.reviews_host(&review).await?;
            return Ok(read_reviewed(host.as_ref(), &review).await?);
        }
        listening.read_all(task_id, &seen).await
    }

    /// `read_checks`: the checks on one of the task's pull requests, on its merge-queue build, or at a commit or branch.
    pub(crate) async fn checks_for_lead(
        &self,
        task_id: &str,
        asked: &ChecksAsked,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        if listening.all_seen(task_id).await?.is_empty()
            && let Some(review) = listening.reviewed_by(task_id).await?
        {
            return listening.checks_of_review(&review, asked).await;
        }
        listening.checks_of_task(task_id, asked).await
    }

    /// `read_check_log`: a check's whole log on one of the task's pull requests, a page at a time (ADR-041). Never more than a
    /// page into its context at once.
    pub(crate) async fn check_log_for_lead(
        &self,
        task_id: &str,
        asked: &LogAsked,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let on = listening
            .named_in(task_id, asked.pull_request.as_deref())
            .await?;
        let (host, number) = (on.host.as_ref(), on.seen.number());
        let now = host.change(&on.repository, number, asked.queue).await?;
        let of = (host, &on.repository);
        Ok(check_log_page(of, (&now, &on.seen.name()), asked).await?)
    }

    /// `read_default_branch_checks`: the checks on the latest commit of the branch the task's pull request goes into (ADR-070),
    /// the default branch or the one it works toward (ADR-093), with the ends of the failed ones' logs, for the lead to tell a
    /// failure of its change's from one that is broken there already.
    pub(crate) async fn base_checks_for_lead(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let on = listening.named_in(task_id, named).await?;
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let base = on.seen.target().unwrap_or(&repository.default_branch);
        let folder = listening.worktree_of(task_id, on.seen.url()).await?;
        let tip = match &folder {
            Some(folder) => {
                let to = git_target(host.push_target(repository).await?);
                listening.git.remote_tip(&folder.path, &to, base).await
            }
            None => None,
        };
        let Some(tip) = tip else {
            let path = repository.path.join("/");
            return Ok(format!(
                "Althar couldn't find which commit {base} is on in {path}."
            ));
        };
        let all = host.checks(repository, &tip, false).await?;
        let logs = failed_logs((host, repository), &all, LOGS_TO_LEAD).await;
        Ok(base_checks_for_lead(&checks_of(&tip, &all), base, &logs))
    }
}

impl Listening {
    /// The task's pull requests as last seen, oldest first.
    pub(super) async fn all_seen(&self, task_id: &str) -> Result<Vec<Snapshot>, ReadError> {
        let task = task_id.to_owned();
        self.read(move |connection| seen_of(connection, &task))
            .await
    }

    async fn reviewed_by(&self, task_id: &str) -> Result<Option<ReviewOf>, ReadError> {
        let task = task_id.to_owned();
        self.read(move |connection| review_of(connection, &task))
            .await
    }

    async fn reviews_host(
        &self,
        review: &ReviewOf,
    ) -> Result<std::sync::Arc<dyn CodeHost>, Failed> {
        let id = &review.connection_id;
        let (_, adapters) = self.connections.adapters(id).await?;
        let gone = || Failed::from(ReadError::not_found("connection", id));
        adapters.host.ok_or_else(gone)
    }

    /// One of the task's pull requests, as the lead names it, or its only one; refused where the name is none of them,
    /// and said where it has none yet.
    pub(super) async fn named_in(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<Reached, Failed> {
        let Some(named) = named else {
            return self.current(task_id, None).await;
        };
        let asked = althar_kit::js::trim(named).to_lowercase();
        let seen = self.all_seen(task_id).await?;
        if seen.is_empty() {
            return self.current(task_id, None).await;
        }
        let Some(chosen) = seen.iter().find(|one| is_named(one, &asked)) else {
            let names: Vec<_> = seen.iter().map(short_name_of).collect();
            let names = names.join(", ");
            let words = format!("This task's pull requests are {names}. Name one of those.");
            return Err(Failed::Refused(words.into()));
        };
        self.current(task_id, Some(chosen.url())).await
    }

    /// Each of the task's pull requests, one after another: one that can't be read says why on its own, in the words the tool
    /// would have for it or, where it has none, in the runtime's, and the rest are read.
    async fn read_all(&self, task_id: &str, seen: &[Snapshot]) -> Result<String, Failed> {
        if seen.len() <= 1 {
            return self.read_one(task_id, None).await;
        }
        let mut all = Vec::new();
        for one in seen {
            let read = match contained(self.read_one(task_id, Some(one.url()))).await {
                Some(Ok(read)) => read,
                Some(Err(error)) => {
                    let why = refusal_of(&error).unwrap_or_else(|| {
                        let of = one.url();
                        tracing::warn!(%error, of, "Could not read one of a task’s pull requests");
                        (self.says)(error)
                    });
                    let why = why.strip_suffix('.').unwrap_or(&why);
                    format!("Althar couldn’t read it ({why}).")
                }
                None => "Althar couldn’t read it (why is in its log).".to_owned(),
            };
            all.push(format!("{}: {read}", short_name_of(one)));
        }
        Ok(all.join("\n\n"))
    }

    async fn read_one(&self, task_id: &str, url: Option<&str>) -> Result<String, Failed> {
        let on = self.current(task_id, url).await?;
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let (name, number) = (on.seen.name(), on.seen.number());
        let now = host.change(repository, number, true).await?;
        let stands = standing(now.state, now.draft);
        let mut lines = vec![format!("{name}, \"{}\" ({stands}): {}", now.title, now.url)];
        lines.extend(now.queue_error.clone().flatten());
        if let Some(head) = &now.head_sha {
            lines.extend(checks_read((host, repository), head).await?);
        }
        lines.extend(queue_read(&on, &now).await);
        let activity = host.activity(repository, number, None).await?;
        let id = on.link.id.clone();
        let replies = self
            .read(move |connection| replies_of(connection, &id))
            .await?;
        let current = self.policies.current(&on.link.project_id).await?;
        let connection_id = on.link.connection_id.as_deref().unwrap_or_default();
        let (account, _) = self.connections.adapters(connection_id).await?;
        let heard = Heard {
            account_id: &account.account_id,
            replies: &replies,
            trusted: current.rules.trusted_bots(),
        };
        lines.extend(heard.read(&name, &activity));
        Ok(lines.join("\n\n"))
    }

    async fn checks_of_review(
        &self,
        review: &ReviewOf,
        asked: &ChecksAsked,
    ) -> Result<String, Failed> {
        let seen = &review.reviewed;
        if let Some(named) = &asked.pull_request {
            let repository = seen.repository.last().map_or("", String::as_str);
            let short = format!("{repository}{}{}", seen.words.prefix, seen.number);
            if ![seen.number.to_string(), seen.url.clone(), short].contains(named) {
                return Ok("This task reads only the pull request it reviews.".to_owned());
            }
        }
        let (_, adapters) = self.connections.adapters(&review.connection_id).await?;
        let Some(host) = adapters.host else {
            return Ok("The review host is not connected.".to_owned());
        };
        let host = host.as_ref();
        let number = althar_connectors::json::Num(seen.number as f64);
        let repository = host.repository(&seen.repository).await?;
        let now = host.change_to_review(&repository, number).await?.change;
        let reference = if asked.queue {
            let queued = host.change(&repository, number, true).await?;
            queued.queue_sha.flatten()
        } else {
            asked.reference.clone().or(now.head_sha)
        };
        let Some(reference) = reference else {
            return Ok("No commit to read checks for.".to_owned());
        };
        let hosting = host.hosting();
        let names = asked.reference.as_deref();
        if !hosting.branch_checks && names.is_some_and(|named| !is_commit(named)) {
            return Ok(format!(
                "Resolving a {} branch needs a worktree; use a commit SHA.",
                hosting.service
            ));
        }
        Ok(inspect_checks(host, &repository, &reference, None, asked).await?)
    }

    async fn checks_of_task(&self, task_id: &str, asked: &ChecksAsked) -> Result<String, Failed> {
        let on = self
            .named_in(task_id, asked.pull_request.as_deref())
            .await?;
        if asked.queue && asked.reference.is_some() {
            return Ok("Choose queue or ref, not both.".to_owned());
        }
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let now = host
            .change(repository, on.seen.number(), asked.queue)
            .await?;
        let reference = if asked.queue {
            now.queue_sha.clone().flatten()
        } else {
            asked.reference.clone().or_else(|| now.head_sha.clone())
        };
        let Some(mut reference) = reference else {
            return Ok(match asked.queue {
                true => no_queue_build(&on.seen.name(), &now),
                false => "No commit to read checks for.".to_owned(),
            });
        };
        let folder = self.worktree_of(task_id, on.seen.url()).await?;
        let folder = folder.as_ref().map(|folder| folder.path.as_path());
        // A host that reads checks only at a commit has a branch read to its commit first, from the worktree's remote.
        let branch = asked.reference.as_deref().filter(|named| !is_commit(named));
        let hosting = host.hosting();
        if let Some(branch) = branch.filter(|_| !hosting.branch_checks) {
            let service = hosting.service;
            let Some(folder) = folder else {
                return Ok(format!("Resolving a {service} branch needs a worktree."));
            };
            let to = git_target(host.push_target(repository).await?);
            let Some(tip) = self.git.remote_tip(folder, &to, branch).await else {
                return Ok(format!(
                    "Could not resolve that {service} branch to a commit."
                ));
            };
            reference = tip;
        }
        Ok(inspect_checks(host, repository, &reference, folder, asked).await?)
    }
}
